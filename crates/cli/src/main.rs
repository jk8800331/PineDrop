mod mcp;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};
use lan_im_core::mcp_policy::mcp_policy_path;
use lan_im_core::{
    next_event, AppConfig, CoreEngine, CoreEvent, McpPolicyStatus, PeerInfo, TransferStatus,
};

#[derive(Debug, Parser)]
#[command(
    name = "pinedrop",
    about = "PineDrop LAN P2P IM & file transfer CLI / MCP server (慧松云)",
    version
)]
struct Cli {
    /// Emit machine-readable JSON output for scripts and AI agents.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Show local device profile, EndpointId, fingerprint, and download directory.
    Status,

    /// Discover online and trusted peers on the local network.
    Peers {
        /// Seconds to wait for UDP discovery beacons before printing.
        #[arg(long, default_value_t = 3)]
        wait: u64,
    },

    /// Initiate a 6-digit SAS pairing request with a LAN peer.
    Pair {
        /// Target peer EndpointId, prefix, fingerprint, or nickname.
        peer: String,
    },

    /// Send a 1v1 text message to a LAN peer.
    SendText {
        /// Target peer EndpointId, prefix, fingerprint, or nickname.
        peer: String,
        /// Text message to send.
        text: String,
    },

    /// List local SQLite chat history for a peer.
    Messages {
        /// Target peer EndpointId, prefix, fingerprint, or nickname.
        peer: String,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },

    /// Send one or more files to a LAN peer.
    SendFile {
        /// Target peer EndpointId, prefix, fingerprint, or nickname.
        peer: String,
        /// Local file paths to send.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Wait until transfer completes, fails, or is rejected.
        #[arg(long)]
        wait: bool,
        /// Timeout in seconds when --wait is enabled.
        #[arg(long, default_value_t = 120)]
        timeout: u64,
    },

    /// Wait and receive incoming chat messages or file offers.
    Receive {
        /// Automatically accept incoming file offers.
        #[arg(long)]
        auto_accept: bool,
        /// Timeout in seconds (0 waits indefinitely).
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },

    /// Change the default download directory and optionally migrate existing files.
    SetDownloadDir {
        /// New directory path.
        path: PathBuf,
        /// Migrate existing files from the previous download directory.
        #[arg(long)]
        migrate: bool,
    },

    /// Run a Model Context Protocol (MCP) server over stdio for local AI agents.
    Mcp,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Always write logs to stderr so stdout stays pure for `--json` and MCP stdio framing.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init()
        .ok();

    let cli = Cli::parse();

    // The MCP server starts the engine itself, and only once the policy allows a tool call.
    if let Commands::Mcp = cli.command {
        return mcp::run_stdio_server().await;
    }

    let engine = CoreEngine::init(AppConfig::default()).await?;

    match cli.command {
        Commands::Status => {
            let profile = engine.get_profile().await;
            let prefs = engine.get_preferences().await;
            let mcp = McpPolicyStatus::load();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "profile": profile,
                        "preferences": prefs,
                        "mcp": mcp,
                    }))?
                );
            } else {
                println!("PineDrop 本地状态");
                println!("  昵称      : {}", profile.nickname);
                println!("  指纹      : {}", profile.fingerprint);
                println!("  EndpointId: {}", profile.endpoint_id);
                println!("  保存目录  : {}", profile.download_dir.display());
                println!(
                    "  MCP 服务  : {}（策略文件 {}）",
                    if mcp.policy.enabled {
                        "开启"
                    } else {
                        "关闭"
                    },
                    mcp_policy_path().display()
                );
            }
        }
        Commands::Peers { wait } => {
            if wait > 0 {
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
            let peers = engine.list_peers().await;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&peers)?);
            } else if peers.is_empty() {
                println!("暂未发现局域网设备（可加大 --wait 秒数重试）。");
            } else {
                for p in peers {
                    let state = if p.online { "在线" } else { "离线" };
                    println!(
                        "[{}] {} ({:?})  IP={}  指纹={}  ID={}",
                        state,
                        p.nickname,
                        p.os,
                        p.ip_hint.as_deref().unwrap_or("-"),
                        p.fingerprint,
                        &p.endpoint_id[..p.endpoint_id.len().min(12)]
                    );
                }
            }
        }
        Commands::Pair { peer } => {
            let target = resolve_peer(&engine, &peer, Duration::from_secs(3)).await?;
            let challenge = engine.request_pair(&target.endpoint_id).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&challenge)?);
            } else {
                println!("已向 {} 发起配对请求", challenge.nickname);
                println!("6 位安全校验码: {}", challenge.sas_code);
            }
        }
        Commands::SendText { peer, text } => {
            let target = resolve_peer(&engine, &peer, Duration::from_secs(3)).await?;
            let msg = engine.send_text(&target.endpoint_id, text).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&msg)?);
            } else {
                println!(
                    "已发送给 {} [状态: {:?}] id={}",
                    target.nickname, msg.status, msg.msg_id
                );
            }
        }
        Commands::Messages { peer, limit } => {
            let target = resolve_peer(&engine, &peer, Duration::from_secs(1)).await?;
            let msgs = engine.list_messages(&target.endpoint_id, limit).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&msgs)?);
            } else if msgs.is_empty() {
                println!("暂无与 {} 的聊天记录。", target.nickname);
            } else {
                for m in msgs {
                    let dir = if m.incoming { "<-" } else { "->" };
                    println!("{dir} [{}] {} ({:?})", m.ts_ms, m.text, m.status);
                }
            }
        }
        Commands::SendFile {
            peer,
            paths,
            wait,
            timeout,
        } => {
            let target = resolve_peer(&engine, &peer, Duration::from_secs(3)).await?;
            let mut rx = engine.subscribe();
            let offer = engine.send_files(&target.endpoint_id, paths).await?;
            if !wait {
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&offer)?);
                } else {
                    println!(
                        "已向 {} 发起文件发送: {} ({} bytes) task_id={}",
                        target.nickname, offer.file_name, offer.total_bytes, offer.task_id
                    );
                }
                engine.shutdown().await;
                return Ok(());
            }

            let deadline = tokio::time::sleep(Duration::from_secs(timeout));
            tokio::pin!(deadline);
            let final_progress = loop {
                tokio::select! {
                    _ = &mut deadline => {
                        anyhow::bail!("等待传输完成超时（task_id={}）", offer.task_id);
                    }
                    ev = rx.recv() => {
                        if let Ok(CoreEvent::TransferProgress(p)) = ev {
                            if p.task_id != offer.task_id {
                                continue;
                            }
                            if matches!(
                                p.status,
                                TransferStatus::Completed
                                    | TransferStatus::Rejected
                                    | TransferStatus::Cancelled
                                    | TransferStatus::Failed
                            ) {
                                break p;
                            }
                        }
                    }
                }
            };
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&final_progress)?);
            } else {
                println!(
                    "传输结束: {} -> {:?} ({}/{})",
                    final_progress.file_name,
                    final_progress.status,
                    final_progress.bytes_done,
                    final_progress.total_bytes
                );
            }
        }
        Commands::Receive {
            auto_accept,
            timeout,
        } => {
            let mut rx = engine.subscribe();
            let mut events_out = Vec::new();
            let has_timeout = timeout > 0;
            let sleep = tokio::time::sleep(Duration::from_secs(timeout.max(1)));
            tokio::pin!(sleep);

            loop {
                let maybe_event = if has_timeout {
                    tokio::select! {
                        _ = &mut sleep => None,
                        ev = next_event(&mut rx) => ev,
                    }
                } else {
                    next_event(&mut rx).await
                };
                let Some(event) = maybe_event else {
                    break;
                };
                if let CoreEvent::TransferOffered {
                    ref task_id,
                    ref file_name,
                    ref peer_name,
                    total_bytes,
                    ..
                } = event
                {
                    if auto_accept {
                        let _ = engine.accept_transfer(task_id).await;
                    }
                    if !cli.json {
                        println!(
                            "收到文件邀请: {} 发来 {} ({} bytes) task_id={}{}",
                            peer_name,
                            file_name,
                            total_bytes,
                            task_id,
                            if auto_accept {
                                " [已自动接收]"
                            } else {
                                ""
                            }
                        );
                    }
                } else if !cli.json {
                    println!("{:?}", event);
                }
                if cli.json {
                    println!("{}", serde_json::to_string(&event)?);
                }
                events_out.push(event);
            }
            let _ = events_out;
        }
        Commands::SetDownloadDir { path, migrate } => {
            let res = engine.change_download_dir(path, migrate).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!(
                    "保存目录已更新: {}（迁移 {} 个文件，{} bytes，跳过 {} 项）",
                    res.download_dir.display(),
                    res.migrated_files,
                    res.migrated_bytes,
                    res.skipped_files
                );
            }
        }
        // Handled before the engine is created, see the top of `main`.
        Commands::Mcp => unreachable!("MCP server returns before the engine starts"),
    }

    engine.shutdown().await;
    Ok(())
}

/// Resolve a peer by exact EndpointId, prefix, fingerprint, or case-insensitive nickname.
///
/// A freshly started process has not received any beacon yet, and `list_peers`
/// also returns persisted offline peers, so wait for the match to come online
/// before falling back to an offline entry (still usable for local history).
pub async fn resolve_peer(
    engine: &CoreEngine,
    query: &str,
    wait_if_offline: Duration,
) -> Result<PeerInfo> {
    let find = |peers: &[PeerInfo]| -> Option<PeerInfo> {
        let q = query.trim().to_lowercase();
        let by_query = |p: &&PeerInfo| {
            p.endpoint_id.to_lowercase() == q
                || p.fingerprint.to_lowercase() == q
                || p.nickname.to_lowercase() == q
                || p.endpoint_id.to_lowercase().starts_with(&q)
        };
        peers
            .iter()
            .filter(|p| p.online)
            .find(by_query)
            .or_else(|| peers.iter().find(by_query))
            .cloned()
    };

    let peers = engine.list_peers().await;
    if let Some(found) = find(&peers).filter(|p| p.online) {
        return Ok(found);
    }
    if !wait_if_offline.is_zero() {
        // Beacons arrive every 2s; poll so a peer showing up early is used right away.
        let deadline = tokio::time::Instant::now() + wait_if_offline;
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let peers = engine.list_peers().await;
            if let Some(found) = find(&peers).filter(|p| p.online) {
                return Ok(found);
            }
        }
        if let Some(found) = find(&peers) {
            return Ok(found);
        }
    }
    anyhow::bail!("未找到匹配的局域网设备: {query}")
}
