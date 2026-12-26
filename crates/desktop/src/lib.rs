use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lan_im_core::{
    config::AppConfig,
    engine::{next_event, CoreEngine, CoreEvent, TransferProgress},
    network::list_local_ipv4_options,
    pairing::PairingChallenge,
    store::{StoredMessage, StoredTransfer},
    DownloadDirChangeResult, LocalIpOption, LocalProfile, McpPolicy, McpPolicyStatus, PeerInfo,
    RelayConfig, UserPreferences, UserPresence, WebDropServer, WebDropStatus,
};
use serde::Serialize;
use tauri::{
    ipc::Channel,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, State, UserAttentionType, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartExt};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::RwLock;

static SHAKING: AtomicBool = AtomicBool::new(false);

const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
struct ScreenshotCaptureResult {
    file_name: String,
    path: String,
    size: u64,
    preview_data_url: String,
}

struct AppState {
    engine: CoreEngine,
    webdrop: WebDropServer,
    webdrop_dir: Arc<RwLock<PathBuf>>,
    tray: Arc<RwLock<Option<TrayIcon>>>,
}

#[tauri::command]
async fn get_profile(state: State<'_, AppState>) -> Result<LocalProfile, String> {
    Ok(state.engine.get_profile().await)
}

/// App version declared in `tauri.conf.json` (the one installers and the OS report).
#[tauri::command]
async fn get_app_version(app: AppHandle) -> Result<String, String> {
    Ok(app.package_info().version.to_string())
}

#[tauri::command]
async fn update_nickname(
    state: State<'_, AppState>,
    nickname: String,
) -> Result<LocalProfile, String> {
    Ok(state.engine.update_nickname(nickname).await)
}

#[tauri::command]
async fn update_presence(
    state: State<'_, AppState>,
    presence: UserPresence,
    status_text: String,
) -> Result<LocalProfile, String> {
    Ok(state.engine.update_presence(presence, status_text).await)
}

#[tauri::command]
async fn list_peers(state: State<'_, AppState>) -> Result<Vec<PeerInfo>, String> {
    Ok(state.engine.list_peers().await)
}

#[tauri::command]
async fn refresh_peers(state: State<'_, AppState>) -> Result<Vec<PeerInfo>, String> {
    state
        .engine
        .refresh_discovery()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_direct_connect_uri(
    state: State<'_, AppState>,
    ip: Option<String>,
) -> Result<String, String> {
    Ok(state.engine.direct_connect_uri_with_ip(ip.as_deref()).await)
}

#[tauri::command]
async fn list_local_ips() -> Result<Vec<LocalIpOption>, String> {
    Ok(list_local_ipv4_options())
}

#[tauri::command]
async fn manual_connect(
    state: State<'_, AppState>,
    target: String,
    nickname_hint: Option<String>,
) -> Result<String, String> {
    state
        .engine
        .manual_connect(&target, nickname_hint)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn request_pair(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<PairingChallenge, String> {
    state
        .engine
        .request_pair(&peer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_pair(
    state: State<'_, AppState>,
    peer_id: String,
    accept: bool,
) -> Result<(), String> {
    state
        .engine
        .respond_pair(&peer_id, accept)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_messages(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<Vec<StoredMessage>, String> {
    state
        .engine
        .list_messages(&peer_id, 200)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_messages(
    state: State<'_, AppState>,
    peer_id: String,
    query: String,
) -> Result<Vec<StoredMessage>, String> {
    state
        .engine
        .search_messages(&peer_id, &query, 100)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_messages(state: State<'_, AppState>, peer_id: String) -> Result<u64, String> {
    state
        .engine
        .clear_messages(&peer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_text(
    state: State<'_, AppState>,
    peer_id: String,
    text: String,
    reply_to: Option<String>,
) -> Result<StoredMessage, String> {
    state
        .engine
        .send_text_with_reply(&peer_id, text, reply_to)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_nudge(state: State<'_, AppState>, peer_id: String) -> Result<StoredMessage, String> {
    state
        .engine
        .send_nudge(&peer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_transfers(
    state: State<'_, AppState>,
    peer_id: Option<String>,
    limit: Option<i64>,
    include_cleared: Option<bool>,
) -> Result<Vec<StoredTransfer>, String> {
    state
        .engine
        .list_transfers(
            peer_id.as_deref(),
            limit.unwrap_or(200),
            include_cleared.unwrap_or(false),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_transfers_from_queue(
    state: State<'_, AppState>,
    task_ids: Vec<String>,
) -> Result<u64, String> {
    state
        .engine
        .clear_transfers_from_queue(&task_ids)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn trigger_window_shake(app: AppHandle) -> Result<(), String> {
    shake_window(&app);
    Ok(())
}

#[tauri::command]
async fn read_image_preview(
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<String>, String> {
    let pb = PathBuf::from(&path);
    let Some(mime) = image_mime_type(&pb) else {
        return Ok(None);
    };
    if !state.engine.is_allowed_preview_path(&pb).await {
        return Ok(None);
    }
    let meta = match tokio::fs::metadata(&pb).await {
        Ok(m) if m.is_file() && m.len() > 0 && m.len() <= MAX_PREVIEW_BYTES => m,
        _ => return Ok(None),
    };
    let _ = meta;
    let bytes = tokio::fs::read(&pb).await.map_err(|e| e.to_string())?;
    Ok(Some(format!(
        "data:{mime};base64,{}",
        encode_base64(&bytes)
    )))
}

#[tauri::command]
async fn capture_screenshot(
    app: AppHandle,
    hide_window: Option<bool>,
) -> Result<Option<ScreenshotCaptureResult>, String> {
    let hide = hide_window.unwrap_or(true);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_name = format!("screenshot-{ts}.png");
    let cache_dir = AppConfig::data_dir().join("clipboard-outgoing");
    tokio::fs::create_dir_all(&cache_dir)
        .await
        .map_err(|e| e.to_string())?;
    let target = cache_dir.join(&file_name);

    let was_visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true);
    if hide && was_visible {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.hide();
        }
        tokio::time::sleep(Duration::from_millis(240)).await;
    }

    let target_clone = target.clone();
    let capture_res =
        tauri::async_runtime::spawn_blocking(move || run_native_screenshot(&target_clone))
            .await
            .map_err(|e| e.to_string())?;

    if hide && was_visible {
        show_main_window(&app);
    }

    let captured = capture_res?;
    if !captured {
        let _ = tokio::fs::remove_file(&target).await;
        return Ok(None);
    }
    let meta = tokio::fs::metadata(&target)
        .await
        .map_err(|e| e.to_string())?;
    if meta.len() == 0 {
        let _ = tokio::fs::remove_file(&target).await;
        return Ok(None);
    }
    let bytes = tokio::fs::read(&target).await.map_err(|e| e.to_string())?;
    let preview_data_url = format!("data:image/png;base64,{}", encode_base64(&bytes));
    Ok(Some(ScreenshotCaptureResult {
        file_name,
        path: target.to_string_lossy().to_string(),
        size: meta.len(),
        preview_data_url,
    }))
}

#[tauri::command]
async fn broadcast_text(
    state: State<'_, AppState>,
    peer_ids: Vec<String>,
    text: String,
) -> Result<Vec<StoredMessage>, String> {
    Ok(state.engine.broadcast_text(peer_ids, text).await)
}

#[tauri::command]
async fn broadcast_files(
    state: State<'_, AppState>,
    peer_ids: Vec<String>,
    paths: Vec<String>,
) -> Result<Vec<TransferProgress>, String> {
    let pbs = paths.into_iter().map(PathBuf::from).collect();
    Ok(state.engine.broadcast_files(peer_ids, pbs).await)
}

#[tauri::command]
async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let paths = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                p.into_path()
                    .ok()
                    .map(|pb| pb.to_string_lossy().to_string())
            })
            .collect::<Vec<String>>()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(paths)
}

#[tauri::command]
async fn pick_folder_to_send(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|pb| pb.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked)
}

#[tauri::command]
async fn send_clipboard_image(
    state: State<'_, AppState>,
    peer_id: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<TransferProgress, String> {
    let path = state
        .engine
        .save_clipboard_image(&file_name, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    state
        .engine
        .send_files(&peer_id, vec![path])
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_files(
    state: State<'_, AppState>,
    peer_id: String,
    paths: Vec<String>,
) -> Result<TransferProgress, String> {
    let path_bufs = paths.into_iter().map(PathBuf::from).collect();
    state
        .engine
        .send_files(&peer_id, path_bufs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn accept_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .accept_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn reject_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .reject_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .cancel_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pause_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .pause_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resume_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .resume_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_file(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn reveal_in_folder(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_download_dir(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|pb| pb.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked)
}

#[tauri::command]
async fn change_download_dir(
    state: State<'_, AppState>,
    new_dir: String,
    migrate_existing: bool,
) -> Result<DownloadDirChangeResult, String> {
    let res = state
        .engine
        .change_download_dir(PathBuf::from(new_dir), migrate_existing)
        .await
        .map_err(|e| e.to_string())?;
    *state.webdrop_dir.write().await = res.download_dir.clone();
    Ok(res)
}

#[tauri::command]
async fn set_auto_accept_from_trusted(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    state
        .engine
        .set_auto_accept_from_trusted(enabled)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_preferences(state: State<'_, AppState>) -> Result<UserPreferences, String> {
    Ok(state.engine.get_preferences().await)
}

#[tauri::command]
async fn set_preferences(
    state: State<'_, AppState>,
    prefs: UserPreferences,
) -> Result<UserPreferences, String> {
    state
        .engine
        .set_preferences(prefs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_relay_config(state: State<'_, AppState>) -> Result<RelayConfig, String> {
    Ok(state.engine.get_relay_config().await)
}

#[tauri::command]
async fn set_relay_config(
    state: State<'_, AppState>,
    relay: RelayConfig,
) -> Result<RelayConfig, String> {
    state
        .engine
        .set_relay_config(relay)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_mcp_policy(state: State<'_, AppState>) -> Result<McpPolicyStatus, String> {
    Ok(state.engine.get_mcp_policy().await)
}

#[tauri::command]
async fn set_mcp_policy(
    state: State<'_, AppState>,
    policy: McpPolicy,
) -> Result<McpPolicyStatus, String> {
    state
        .engine
        .set_mcp_policy(policy)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_autostart_enabled(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_autostart_enabled(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| e.to_string())?;
    } else {
        mgr.disable().map_err(|e| e.to_string())?;
    }
    Ok(enabled)
}

#[tauri::command]
async fn set_tray_unread_count(state: State<'_, AppState>, count: u32) -> Result<(), String> {
    if let Some(tray) = state.tray.read().await.as_ref() {
        let tip = if count > 0 {
            format!("PineDrop — {count} 条未读消息")
        } else {
            "PineDrop — 局域网直连快传".to_string()
        };
        let _ = tray.set_tooltip(Some(tip));
    }
    Ok(())
}

#[tauri::command]
async fn webdrop_status(state: State<'_, AppState>) -> Result<WebDropStatus, String> {
    Ok(state.webdrop.status().await)
}

#[tauri::command]
async fn start_webdrop(
    state: State<'_, AppState>,
    ip: Option<String>,
) -> Result<WebDropStatus, String> {
    state
        .webdrop
        .start(
            state.webdrop_dir.clone(),
            {
                // Re-use engine broadcast channel via helper getter.
                state.engine.events_sender()
            },
            ip,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_webdrop_ip(state: State<'_, AppState>, ip: String) -> Result<WebDropStatus, String> {
    state.webdrop.set_ip(ip).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_webdrop(state: State<'_, AppState>) -> Result<WebDropStatus, String> {
    Ok(state.webdrop.stop().await)
}

#[tauri::command]
async fn send_test_notification(app: AppHandle) -> Result<(), String> {
    app.notification()
        .builder()
        .title("PineDrop")
        .body("系统通知与提示音已就绪，收到消息或文件时会在此提醒。")
        .show()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_download_dir(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.engine.get_profile().await.download_dir;
    let _ = tokio::fs::create_dir_all(&dir).await;
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Stream throttled (~100 ms) transfer progress snapshots directly to Vue 3.
#[tauri::command]
async fn subscribe_transfer_progress(
    state: State<'_, AppState>,
    on_progress: Channel<TransferProgress>,
) -> Result<(), String> {
    let mut rx = state.engine.subscribe();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = next_event(&mut rx).await {
            if let CoreEvent::TransferProgress(progress) = event {
                if on_progress.send(progress).is_err() {
                    break;
                }
            }
        }
    });
    Ok(())
}

fn image_mime_type(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some("image/png"),
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        Some("bmp") => Some("image/bmp"),
        _ => None,
    }
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn run_native_screenshot(target: &Path) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let escaped = target.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$target = '{escaped}'
function Get-ClipImageHash {{
    try {{
        if (-not [System.Windows.Forms.Clipboard]::ContainsImage()) {{ return '' }}
        $img = [System.Windows.Forms.Clipboard]::GetImage()
        if ($null -eq $img) {{ return '' }}
        $ms = New-Object System.IO.MemoryStream
        $img.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $bytes = $ms.ToArray()
        $ms.Dispose()
        $img.Dispose()
        $sha = [System.Security.Cryptography.SHA256]::Create()
        $hash = [System.BitConverter]::ToString($sha.ComputeHash($bytes))
        $sha.Dispose()
        return $hash
    }} catch {{
        return ''
    }}
}}
$beforeHash = Get-ClipImageHash
$hadClipHost = ($null -ne (Get-Process -Name 'ScreenClippingHost' -ErrorAction SilentlyContinue))
Start-Process 'ms-screenclip:'
$deadline = (Get-Date).AddSeconds(60)
$startedAt = Get-Date
$sawOverlay = $false
$overlayGoneAt = $null
while ((Get-Date) -lt $deadline) {{
    Start-Sleep -Milliseconds 180
    $curHash = Get-ClipImageHash
    if ($curHash -ne '' -and $curHash -ne $beforeHash) {{
        $img = [System.Windows.Forms.Clipboard]::GetImage()
        if ($null -ne $img) {{
            $img.Save($target, [System.Drawing.Imaging.ImageFormat]::Png)
            $img.Dispose()
            exit 0
        }}
    }}
    $hasClipHost = ($null -ne (Get-Process -Name 'ScreenClippingHost' -ErrorAction SilentlyContinue))
    if ($hasClipHost -and -not $hadClipHost) {{
        $sawOverlay = $true
        $overlayGoneAt = $null
    }} elseif ($sawOverlay -and -not $hasClipHost) {{
        if ($null -eq $overlayGoneAt) {{
            $overlayGoneAt = Get-Date
        }} elseif (((Get-Date) - $overlayGoneAt).TotalMilliseconds -gt 900) {{
            exit 2
        }}
    }} elseif (-not $sawOverlay -and ((Get-Date) - $startedAt).TotalSeconds -gt 20) {{
        exit 2
    }}
}}
exit 2
"#
    );

    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("无法启动系统截图工具: {e}"))?;
    Ok(status.success() && target.is_file())
}

#[cfg(target_os = "macos")]
fn run_native_screenshot(target: &Path) -> Result<bool, String> {
    let status = std::process::Command::new("screencapture")
        .arg("-i")
        .arg("-x")
        .arg(target)
        .status()
        .map_err(|e| format!("无法启动系统截图工具: {e}"))?;
    Ok(status.success() && target.is_file())
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn run_native_screenshot(target: &Path) -> Result<bool, String> {
    let attempts: &[(&str, Vec<String>)] = &[
        (
            "gnome-screenshot",
            vec!["-a".into(), "-f".into(), target.to_string_lossy().into()],
        ),
        (
            "spectacle",
            vec!["-rb".into(), "-o".into(), target.to_string_lossy().into()],
        ),
        ("scrot", vec!["-s".into(), target.to_string_lossy().into()]),
    ];
    for (bin, args) in attempts {
        if let Ok(status) = std::process::Command::new(bin).args(args).status() {
            return Ok(status.success() && target.is_file());
        }
    }
    Err("未找到系统截图工具（gnome-screenshot / spectacle / scrot）".into())
}

fn shake_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.request_user_attention(Some(UserAttentionType::Critical));

    if window.is_maximized().unwrap_or(false) {
        return;
    }
    if SHAKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(origin) = window.outer_position() else {
        SHAKING.store(false, Ordering::SeqCst);
        return;
    };
    let win = window.clone();
    tauri::async_runtime::spawn(async move {
        let offsets: &[(i32, i32)] = &[
            (11, -5),
            (-11, 5),
            (9, -4),
            (-9, 4),
            (7, -3),
            (-7, 3),
            (5, -2),
            (-5, 2),
            (3, -1),
            (-3, 1),
            (0, 0),
        ];
        for (dx, dy) in offsets {
            let _ = win.set_position(PhysicalPosition::new(origin.x + dx, origin.y + dy));
            tokio::time::sleep(Duration::from_millis(32)).await;
        }
        let _ = win.set_position(origin);
        SHAKING.store(false, Ordering::SeqCst);
    });
}

fn format_bytes_short(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn maybe_notify(app: &AppHandle, title: &str, body: &str, always: bool) {
    let focused = app
        .get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    if !always && focused {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

fn spawn_event_bridge(app: AppHandle, engine: CoreEngine) {
    let mut rx = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = next_event(&mut rx).await {
            if matches!(event, CoreEvent::TransferProgress(_)) {
                continue;
            }
            if let CoreEvent::NudgeReceived { peer_name, .. } = &event {
                if engine.nudge_enabled().await {
                    shake_window(&app);
                }
                if engine.notify_enabled().await {
                    maybe_notify(
                        &app,
                        "PineDrop · 窗口抖动",
                        &format!("「{peer_name}」抖了你一下！"),
                        true,
                    );
                }
            } else if engine.notify_enabled().await {
                match &event {
                    CoreEvent::PairRequested(ch) => {
                        let body =
                            format!("「{}」请求与本机配对，校验码 {}", ch.nickname, ch.sas_code);
                        maybe_notify(&app, "PineDrop · 配对请求", &body, true);
                    }
                    CoreEvent::MessageReceived(msg) => {
                        if msg.incoming
                            && !msg.text.starts_with("[[PINEDROP_FILE]]")
                            && !msg.text.starts_with("[[PINEDROP_NUDGE]]")
                        {
                            let sender = engine.peer_nickname(&msg.peer_id).await;
                            let body = truncate_preview(&msg.text, 64);
                            maybe_notify(&app, &format!("PineDrop · {sender}"), &body, false);
                        }
                    }
                    CoreEvent::TransferOffered {
                        peer_name,
                        file_name,
                        total_bytes,
                        ..
                    } => {
                        let body = format!(
                            "「{peer_name}」发来 {file_name}（{}）",
                            format_bytes_short(*total_bytes)
                        );
                        maybe_notify(&app, "PineDrop · 收到文件", &body, true);
                    }
                    _ => {}
                }
            }
            let _ = app.emit("core-event", &event);
        }
    });
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let show_item = MenuItem::with_id(app, "show", "打开 PineDrop", true, None::<&str>)?;
    let dir_item = MenuItem::with_id(app, "open_dir", "打开保存目录", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出 PineDrop", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &dir_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("PineDrop — 局域网直连快传")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "open_dir" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<AppState>() {
                        let dir = state.engine.get_profile().await.download_dir;
                        let _ = tokio::fs::create_dir_all(&dir).await;
                        let _ = handle
                            .opener()
                            .open_path(dir.to_string_lossy().to_string(), None::<&str>);
                    }
                });
            }
            "quit" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<AppState>() {
                        state.webdrop.stop().await;
                        state.engine.shutdown().await;
                    }
                    handle.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .try_init()
        .ok();

    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let engine = tauri::async_runtime::block_on(CoreEngine::init(AppConfig::default()))?;
            let profile = tauri::async_runtime::block_on(engine.get_profile());
            let prefs = tauri::async_runtime::block_on(engine.get_preferences());
            spawn_event_bridge(handle.clone(), engine.clone());
            let tray = setup_tray(&handle)?;
            app.manage(AppState {
                engine,
                webdrop: WebDropServer::new(),
                webdrop_dir: Arc::new(RwLock::new(profile.download_dir)),
                tray: Arc::new(RwLock::new(Some(tray))),
            });
            if prefs.start_minimized {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_profile,
            get_app_version,
            update_nickname,
            update_presence,
            list_peers,
            refresh_peers,
            get_direct_connect_uri,
            list_local_ips,
            manual_connect,
            request_pair,
            respond_pair,
            list_messages,
            search_messages,
            clear_messages,
            list_transfers,
            clear_transfers_from_queue,
            send_text,
            send_nudge,
            trigger_window_shake,
            read_image_preview,
            capture_screenshot,
            broadcast_text,
            broadcast_files,
            pick_files,
            pick_folder_to_send,
            send_clipboard_image,
            send_files,
            accept_transfer,
            reject_transfer,
            cancel_transfer,
            pause_transfer,
            resume_transfer,
            open_file,
            reveal_in_folder,
            pick_download_dir,
            change_download_dir,
            set_auto_accept_from_trusted,
            get_preferences,
            set_preferences,
            get_relay_config,
            set_relay_config,
            get_mcp_policy,
            set_mcp_policy,
            get_autostart_enabled,
            set_autostart_enabled,
            set_tray_unread_count,
            webdrop_status,
            start_webdrop,
            set_webdrop_ip,
            stop_webdrop,
            send_test_notification,
            open_download_dir,
            subscribe_transfer_progress,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PineDrop desktop app");
}
