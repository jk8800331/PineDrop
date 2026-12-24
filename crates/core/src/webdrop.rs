//! Embedded LAN WebDrop HTTP server so phones without PineDrop installed can
//! scan a QR code and upload/download files directly via their mobile browser.
//!
//! Zero external web-framework dependencies: built directly on `tokio::net::TcpListener`.

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use lan_im_proto::TransferStatus;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch, RwLock};
use uuid::Uuid;

use crate::engine::{CoreEvent, TransferProgress};
use crate::network::detect_local_ipv4;
use crate::transfer::resolve_safe_target;

const MAX_UPLOAD_BYTES: usize = 2 * 1024 * 1024 * 1024; // 2 GiB safety limit

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebDropStatus {
    pub running: bool,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
    pub selected_ip: Option<String>,
}

pub struct WebDropServer {
    status: Arc<RwLock<WebDropStatus>>,
    shutdown_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
}

impl Default for WebDropServer {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_preferred_ipv4(preferred_ip: Option<&str>) -> Option<Ipv4Addr> {
    preferred_ip
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<Ipv4Addr>().ok())
        .filter(|ip| !ip.is_unspecified())
}

impl WebDropServer {
    pub fn new() -> Self {
        Self {
            status: Arc::new(RwLock::new(WebDropStatus {
                running: false,
                url: None,
                port: None,
                token: None,
                selected_ip: None,
            })),
            shutdown_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn status(&self) -> WebDropStatus {
        self.status.read().await.clone()
    }

    pub async fn start(
        &self,
        download_dir: Arc<RwLock<PathBuf>>,
        events: broadcast::Sender<CoreEvent>,
        preferred_ip: Option<String>,
    ) -> Result<WebDropStatus> {
        if self.status.read().await.running {
            if let Some(ip) = parse_preferred_ipv4(preferred_ip.as_deref()) {
                return self.set_ip(ip.to_string()).await;
            }
            return Ok(self.status.read().await.clone());
        }

        let listener = TcpListener::bind("0.0.0.0:0").await?;
        let port = listener.local_addr()?.port();
        let ip = parse_preferred_ipv4(preferred_ip.as_deref())
            .map(|i| i.to_string())
            .or_else(|| detect_local_ipv4().map(|i| i.to_string()))
            .unwrap_or_else(|| "127.0.0.1".to_string());
        let token = Uuid::new_v4().simple().to_string()[..8].to_string();
        let url = format!("http://{ip}:{port}/?t={token}");

        let (tx, mut rx) = watch::channel(false);
        *self.shutdown_tx.write().await = Some(tx);

        let st = WebDropStatus {
            running: true,
            url: Some(url.clone()),
            port: Some(port),
            token: Some(token.clone()),
            selected_ip: Some(ip),
        };
        *self.status.write().await = st.clone();

        let status_ref = self.status.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let dir = download_dir.clone();
                                let ev = events.clone();
                                let tok = token.clone();
                                tokio::spawn(async move {
                                    let _ = handle_conn(stream, dir, ev, tok).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            *status_ref.write().await = WebDropStatus {
                running: false,
                url: None,
                port: None,
                token: None,
                selected_ip: None,
            };
        });

        Ok(st)
    }

    /// Update the advertised IPv4 address used in the QR URL without restarting the listener
    /// (the server binds to `0.0.0.0`).
    pub async fn set_ip(&self, ip: String) -> Result<WebDropStatus> {
        let parsed = parse_preferred_ipv4(Some(&ip))
            .ok_or_else(|| anyhow::anyhow!("Invalid IPv4 address: {ip}"))?;
        let ip_str = parsed.to_string();
        let mut guard = self.status.write().await;
        if guard.running {
            if let (Some(port), Some(token)) = (guard.port, guard.token.as_deref()) {
                guard.url = Some(format!("http://{ip_str}:{port}/?t={token}"));
                guard.selected_ip = Some(ip_str);
            }
        }
        Ok(guard.clone())
    }

    pub async fn stop(&self) -> WebDropStatus {
        if let Some(tx) = self.shutdown_tx.write().await.take() {
            let _ = tx.send(true);
        }
        let st = WebDropStatus {
            running: false,
            url: None,
            port: None,
            token: None,
            selected_ip: None,
        };
        *self.status.write().await = st.clone();
        st
    }
}

async fn handle_conn(
    stream: TcpStream,
    download_dir: Arc<RwLock<PathBuf>>,
    events: broadcast::Sender<CoreEvent>,
    token: String,
) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let provided_token = query_param(query, "t").unwrap_or_default();
    if provided_token != token {
        let mut stream = reader.into_inner();
        write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Invalid or expired PineDrop QR token.",
        )
        .await?;
        return Ok(());
    }

    let dir = download_dir.read().await.clone();

    if method == "GET" && path == "/" {
        let html = mobile_html(&token);
        let mut stream = reader.into_inner();
        write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
        )
        .await?;
    } else if method == "GET" && path == "/files" {
        let files = list_dir_files(&dir).await;
        let body = serde_json::to_vec(&files)?;
        let mut stream = reader.into_inner();
        write_response(&mut stream, "200 OK", "application/json", &body).await?;
    } else if method == "GET" && path.starts_with("/download/") {
        let raw_name = url_decode(path.trim_start_matches("/download/"));
        let safe = lan_im_proto::sanitize_rel_path(&raw_name)?;
        let file_path = dir.join(&safe);
        let mut stream = reader.into_inner();
        if !file_path.is_file() {
            write_response(&mut stream, "404 Not Found", "text/plain", b"Not found").await?;
            return Ok(());
        }
        let size = tokio::fs::metadata(&file_path).await?.len();
        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename=\"{file_name}\"\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(header.as_bytes()).await?;
        let mut file = tokio::fs::File::open(&file_path).await?;
        tokio::io::copy(&mut file, &mut stream).await?;
    } else if method == "POST" && path == "/upload" {
        if content_length > MAX_UPLOAD_BYTES {
            let mut stream = reader.into_inner();
            write_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                b"File exceeds 2 GiB limit",
            )
            .await?;
            return Ok(());
        }
        let raw_name = query_param(query, "name").unwrap_or_else(|| "mobile-upload.bin".into());
        let decoded_name = url_decode(&raw_name);
        tokio::fs::create_dir_all(&dir).await?;
        let save_target = resolve_safe_target(&dir, &decoded_name)?;
        if let Some(parent) = save_target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let mut out = tokio::fs::File::create(&save_target).await?;
        let mut remaining = content_length;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total_written = 0u64;
        while remaining > 0 {
            let to_read = remaining.min(buf.len());
            let n = reader.read(&mut buf[..to_read]).await?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).await?;
            remaining -= n;
            total_written += n as u64;
        }
        out.flush().await?;

        let display_name = save_target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&decoded_name)
            .to_string();
        let _ = events.send(CoreEvent::TransferProgress(TransferProgress {
            task_id: format!("webdrop-{}", Uuid::new_v4().simple()),
            peer_id: "webdrop-mobile".to_string(),
            file_name: display_name.clone(),
            direction: "receive".to_string(),
            bytes_done: total_written,
            total_bytes: total_written,
            speed_bps: 0,
            status: TransferStatus::Completed,
            saved_path: Some(save_target.to_string_lossy().to_string()),
        }));

        let resp_body = serde_json::to_vec(&serde_json::json!({
            "ok": true,
            "name": display_name,
            "bytes": total_written,
        }))?;
        let mut stream = reader.into_inner();
        write_response(&mut stream, "200 OK", "application/json", &resp_body).await?;
    } else {
        let mut stream = reader.into_inner();
        write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await?;
    }

    Ok(())
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    Ok(())
}

#[derive(Serialize)]
struct DirFileInfo {
    name: String,
    size: u64,
}

async fn list_dir_files(dir: &Path) -> Vec<DirFileInfo> {
    let mut out = Vec::new();
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else {
        return out;
    };
    while let Ok(Some(entry)) = rd.next_entry().await {
        if let Ok(meta) = entry.metadata().await {
            if meta.is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.ends_with(".part") {
                        out.push(DirFileInfo {
                            name: name.to_string(),
                            size: meta.len(),
                        });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn url_decode(input: &str) -> String {
    let mut bytes = Vec::with_capacity(input.len());
    let raw = input.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(val) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                bytes.push(val);
                i += 3;
                continue;
            }
        }
        bytes.push(if raw[i] == b'+' { b' ' } else { raw[i] });
        i += 1;
    }
    String::from_utf8_lossy(&bytes).to_string()
}

fn mobile_html(token: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>PineDrop Mobile Drop</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif; margin: 0; background: #f3f5f3; color: #171c1a; padding: 20px; }}
  .card {{ background: #fff; border: 1px solid #dfe5e1; border-radius: 16px; padding: 18px; max-width: 480px; margin: 0 auto 14px; }}
  h1 {{ font-size: 18px; margin: 0 0 6px; }}
  p {{ font-size: 13px; color: #5a6560; margin: 0 0 14px; }}
  .btn {{ display: block; width: 100%; padding: 13px; border: 0; border-radius: 12px; background: #0f766e; color: #fff; font-size: 15px; font-weight: 600; text-align: center; cursor: pointer; box-sizing: border-box; }}
  .status {{ margin-top: 10px; font-size: 13px; color: #0f766e; }}
  .file {{ display: flex; justify-content: space-between; padding: 10px 0; border-bottom: 1px solid #ebefec; font-size: 13px; gap: 10px; }}
  .file a {{ color: #0f766e; text-decoration: none; font-weight: 500; }}
</style>
</head>
<body>
  <div class="card">
    <h1>PineDrop 局域网快传</h1>
    <p>无需安装 App，直接将手机照片/文件传到电脑。</p>
    <input id="picker" type="file" multiple style="display:none" />
    <button class="btn" onclick="document.getElementById('picker').click()">选择文件 / 照片发送</button>
    <div id="status" class="status"></div>
  </div>
  <div class="card">
    <h1>下载电脑已接收文件</h1>
    <div id="files"><p>加载中…</p></div>
  </div>
<script>
const token = "{token}";
async function loadFiles() {{
  const res = await fetch('/files?t=' + token);
  const list = await res.json();
  const box = document.getElementById('files');
  if (!list.length) {{ box.innerHTML = '<p>暂无文件</p>'; return; }}
  box.innerHTML = list.map(f =>
    `<div class="file"><span>${{f.name}}</span><a href="/download/${{encodeURIComponent(f.name)}}?t=${{token}}">下载</a></div>`
  ).join('');
}}
document.getElementById('picker').addEventListener('change', async (e) => {{
  const status = document.getElementById('status');
  for (const file of e.target.files) {{
    status.textContent = '正在上传: ' + file.name + ' …';
    await fetch('/upload?t=' + token + '&name=' + encodeURIComponent(file.name), {{
      method: 'POST',
      body: file
    }});
  }}
  status.textContent = '上传完成！';
  loadFiles();
}});
loadFiles();
</script>
</body>
</html>"#
    )
}
