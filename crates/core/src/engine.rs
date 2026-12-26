use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use lan_im_proto::{
    derive_sas_code, short_fingerprint, AckStatus, ControlFrame, DiscoveryBeacon, FileOfferItem,
    FileStreamHeader, FileStreamTrailer, PeerInfo, TransferStatus, TrustState, UserPresence,
    ALPN_CTRL, ALPN_FILE, DEFAULT_CHUNK_SIZE, DISCOVERY_MAGIC, PROTO_VERSION,
};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

use crate::config::{current_os, AppConfig, LocalProfile, UserPreferences};
use crate::mcp_policy::{mcp_policy_path, save_mcp_policy, McpPolicy, McpPolicyStatus};
use crate::network::{
    bind_discovery_socket, detect_local_ipv4, parse_beacon, read_ctrl_frame, read_file_header,
    read_file_trailer, send_beacon, send_beacon_to, write_ctrl_frame, write_file_header,
    write_file_trailer, IrohNode,
};
use crate::pairing::PairingChallenge;
use crate::store::{LocalStore, StoredMessage, StoredTransfer};
use crate::transfer::{
    collect_transfer_paths, hash_file_blake3, migrate_download_dir, part_file_path,
    resolve_safe_target, DownloadDirChangeResult,
};

const PEER_OFFLINE_TIMEOUT_MS: i64 = 12_000;
const PROGRESS_THROTTLE: Duration = Duration::from_millis(100);
const NUDGE_COOLDOWN_MS: i64 = 3_000;
/// Payloads up to this size are still hashed before the `FileOffer` so BLAKE3 instant-send
/// deduplication keeps working; anything larger is offered right away and hashed while streaming.
const UPFRONT_HASH_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Wall-clock cap on the pre-offer hashing pass (guards folders full of tiny files).
const UPFRONT_HASH_BUDGET: Duration = Duration::from_millis(200);
/// Peers on an older protocol cannot decode a `Hello` and never answer; don't wait on them long.
const PROTO_PROBE_TIMEOUT: Duration = Duration::from_millis(600);
/// Chunks buffered between disk I/O and the QUIC stream on each side of a transfer.
const FILE_IO_QUEUE_DEPTH: usize = 4;

/// Smoothed instantaneous throughput for progress events.
///
/// Reports the rate since the previous sample instead of a lifetime average, which understates a
/// transfer that spent time waiting for the peer to accept or for a resume hash to finish.
struct SpeedMeter {
    last_bytes: u64,
    last_at: Instant,
    smoothed_bps: f64,
}

impl SpeedMeter {
    fn new(bytes_done: u64) -> Self {
        Self {
            last_bytes: bytes_done,
            last_at: Instant::now(),
            smoothed_bps: 0.0,
        }
    }

    /// Folds the bytes moved since the last call into the smoothed rate, in bytes per second.
    fn sample(&mut self, bytes_done: u64) -> u64 {
        let now = Instant::now();
        let secs = now.duration_since(self.last_at).as_secs_f64();
        self.last_bytes = bytes_done;
        self.last_at = now;
        if secs < 0.001 {
            return self.smoothed_bps as u64;
        }
        let bps = bytes_done.saturating_sub(self.last_bytes) as f64 / secs;
        self.smoothed_bps = 0.6 * bps + 0.4 * self.smoothed_bps;
        self.smoothed_bps as u64
    }
}

/// Reads `len` bytes of `path` starting at `offset` in chunks and hands each to `out`, so the
/// caller can stream a chunk while the next one is still being read. An empty buffer means EOF
/// came before `len` bytes. Returns early once the caller stops receiving.
fn read_ahead(
    path: PathBuf,
    offset: u64,
    len: u64,
    out: tokio::sync::mpsc::Sender<std::io::Result<Vec<u8>>>,
) -> std::io::Result<()> {
    use std::io::{Read, Seek};

    let mut file = std::fs::File::open(&path)?;
    file.seek(std::io::SeekFrom::Start(offset))?;
    let mut left = len;
    while left > 0 {
        let mut buf = vec![0u8; left.min(DEFAULT_CHUNK_SIZE as u64) as usize];
        let mut fill = 0usize;
        while fill < buf.len() {
            let n = file.read(&mut buf[fill..])?;
            if n == 0 {
                break;
            }
            fill += n;
        }
        buf.truncate(fill);
        if out.blocking_send(Ok(buf)).is_err() || fill == 0 {
            return Ok(());
        }
        left -= fill as u64;
    }
    Ok(())
}

/// Writes chunks from `inp` to the `.part` file at `offset` as they arrive. Ends when the sender
/// side drops `inp`; a disk error ends the channel, which the network side surfaces.
fn write_behind(
    part_path: PathBuf,
    offset: u64,
    mut inp: tokio::sync::mpsc::Receiver<Vec<u8>>,
) -> std::io::Result<()> {
    use std::io::{Seek, Write};

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .open(&part_path)?;
    file.seek(std::io::SeekFrom::Start(offset))?;
    while let Some(chunk) = inp.blocking_recv() {
        file.write_all(&chunk)?;
    }
    Ok(())
}

/// Throttled (~100 ms) progress snapshot pushed to the UI via Tauri Channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgress {
    pub task_id: String,
    pub peer_id: String,
    pub file_name: String,
    pub direction: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub status: TransferStatus,
    #[serde(default)]
    pub saved_path: Option<String>,
}

/// Offered incoming or outgoing transfer metadata tracked in memory.
#[derive(Debug, Clone)]
pub struct TransferEntry {
    pub task_id: String,
    pub peer_id: String,
    pub direction: String,
    pub items: Vec<FileOfferItem>,
    pub local_paths: Vec<PathBuf>,
    pub total_bytes: u64,
    pub cancelled: bool,
    pub paused: bool,
}

/// Discrete domain events emitted from the core engine to the UI shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum CoreEvent {
    PeerDiscovered(PeerInfo),
    PeerUpdated(PeerInfo),
    PeerOffline {
        endpoint_id: String,
    },
    /// Every discovery beacon to the LAN failed, e.g. the OS denied local
    /// network access. Chat and transfers to LAN peers will fail too.
    LanAccessBlocked {
        reason: String,
    },
    /// Discovery beacons reach the LAN again after a `LanAccessBlocked`.
    LanAccessRestored,
    PairRequested(PairingChallenge),
    PairUpdated {
        endpoint_id: String,
        trust_state: TrustState,
    },
    MessageReceived(StoredMessage),
    MessageAck {
        msg_id: String,
        peer_id: String,
        status: AckStatus,
    },
    TransferOffered {
        task_id: String,
        peer_id: String,
        peer_name: String,
        file_name: String,
        item_count: usize,
        total_bytes: u64,
        direction: String,
    },
    TransferProgress(TransferProgress),
    NudgeReceived {
        nudge_id: String,
        peer_id: String,
        peer_name: String,
        ts_ms: i64,
    },
}

/// Central headless engine coordinating discovery, pairing, chat, transfers, and SQLite.
#[derive(Clone)]
pub struct CoreEngine {
    profile: Arc<RwLock<LocalProfile>>,
    config: Arc<RwLock<AppConfig>>,
    peers: Arc<RwLock<HashMap<String, PeerInfo>>>,
    peer_addrs: Arc<RwLock<HashMap<String, SocketAddr>>>,
    transfers: Arc<RwLock<HashMap<String, TransferEntry>>>,
    last_nudge_sent: Arc<RwLock<HashMap<String, i64>>>,
    store: LocalStore,
    node: IrohNode,
    discovery_sock: Arc<RwLock<Option<Arc<tokio::net::UdpSocket>>>>,
    events: broadcast::Sender<CoreEvent>,
    /// True while the last beacon burst could not reach the LAN; flipped only on change.
    lan_access_blocked: Arc<AtomicBool>,
}

impl CoreEngine {
    pub async fn init(config: AppConfig) -> Result<Self> {
        let data_dir = AppConfig::data_dir();
        Self::init_with_options(config, data_dir, true).await
    }

    /// Initialize an engine with an explicit data directory and optional UDP auto-discovery.
    /// Useful for isolated tests and headless embedding.
    pub async fn init_with_options(
        mut config: AppConfig,
        data_dir: PathBuf,
        enable_udp_discovery: bool,
    ) -> Result<Self> {
        let db_path = data_dir.join("pinedrop.db");
        let store = LocalStore::open(&db_path).await?;

        // Restore persisted nickname, download dir, and auto-accept flag if previously customized.
        if let Ok(Some(saved_nick)) = store.get_setting("nickname").await {
            if !saved_nick.trim().is_empty() {
                config.nickname = saved_nick;
            }
        }
        if let Ok(Some(saved_dir)) = store.get_setting("download_dir").await {
            let trimmed = saved_dir.trim();
            if !trimmed.is_empty() {
                config.download_dir = PathBuf::from(trimmed);
            }
        }
        if let Ok(Some(saved_auto)) = store.get_setting("auto_accept_from_trusted").await {
            config.auto_accept_from_trusted = saved_auto == "true";
        }
        if let Ok(Some(saved_notify)) = store.get_setting("notify_enabled").await {
            config.notify_enabled = saved_notify != "false";
        }
        if let Ok(Some(saved_sound)) = store.get_setting("sound_enabled").await {
            config.sound_enabled = saved_sound != "false";
        }
        if let Ok(Some(saved_nudge)) = store.get_setting("nudge_enabled").await {
            config.nudge_enabled = saved_nudge != "false";
        }
        if let Ok(Some(saved_min)) = store.get_setting("start_minimized").await {
            config.start_minimized = saved_min == "true";
        }
        if let Ok(Some(saved_bw)) = store.get_setting("bandwidth_limit_mbps").await {
            if let Ok(v) = saved_bw.parse::<u32>() {
                config.bandwidth_limit_mbps = v;
            }
        }
        if let Ok(Some(saved_send_sc)) = store.get_setting("send_shortcut").await {
            if saved_send_sc == "ctrl_enter" || saved_send_sc == "enter" {
                config.send_shortcut = saved_send_sc;
            }
        }
        if let Ok(Some(saved_shot_sc)) = store.get_setting("screenshot_shortcut").await {
            config.screenshot_shortcut = saved_shot_sc;
        }
        if let Ok(Some(saved_nudge_sc)) = store.get_setting("nudge_shortcut").await {
            config.nudge_shortcut = saved_nudge_sc;
        }
        if let Ok(Some(saved_presence)) = store.get_setting("presence").await {
            if let Ok(p) = serde_json::from_str::<UserPresence>(&format!("\"{saved_presence}\"")) {
                config.presence = p;
            }
        }
        if let Ok(Some(saved_status_text)) = store.get_setting("status_text").await {
            config.status_text = saved_status_text;
        }
        if let Ok(Some(saved_relay)) = store.get_setting("relay_config").await {
            if let Ok(parsed) = serde_json::from_str::<lan_im_proto::RelayConfig>(&saved_relay) {
                config.relay = parsed;
            }
        }

        let node = IrohNode::bind(&data_dir, config.relay.clone()).await?;
        let fingerprint = short_fingerprint(&node.endpoint_id);
        let profile = LocalProfile {
            endpoint_id: node.endpoint_id.clone(),
            nickname: config.nickname.clone(),
            os: current_os(),
            fingerprint,
            download_dir: config.download_dir.clone(),
            presence: config.presence,
            status_text: config.status_text.clone(),
        };

        let mut peer_map = HashMap::new();
        for peer in store.list_trusted_peers().await? {
            peer_map.insert(peer.endpoint_id.clone(), peer);
        }

        let (events, _) = broadcast::channel(512);

        let engine = Self {
            profile: Arc::new(RwLock::new(profile)),
            config: Arc::new(RwLock::new(config)),
            peers: Arc::new(RwLock::new(peer_map)),
            peer_addrs: Arc::new(RwLock::new(HashMap::new())),
            transfers: Arc::new(RwLock::new(HashMap::new())),
            last_nudge_sent: Arc::new(RwLock::new(HashMap::new())),
            store,
            node,
            discovery_sock: Arc::new(RwLock::new(None)),
            events,
            lan_access_blocked: Arc::new(AtomicBool::new(false)),
        };

        engine.spawn_background_tasks(enable_udp_discovery);
        Ok(engine)
    }

    /// Return a copyable `endpoint_id@lan_ip:quic_port` string for manual pairing.
    pub async fn direct_connect_uri(&self) -> String {
        self.direct_connect_uri_with_ip(None).await
    }

    /// Return a copyable `endpoint_id@ip:quic_port` string using an optional explicit IPv4.
    pub async fn direct_connect_uri_with_ip(&self, preferred_ip: Option<&str>) -> String {
        let ip = preferred_ip
            .and_then(|s| s.trim().parse::<std::net::Ipv4Addr>().ok())
            .filter(|v4| !v4.is_unspecified())
            .map(std::net::IpAddr::V4)
            .or_else(detect_local_ipv4)
            .map(|i| i.to_string())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        format!(
            "{id}@{ip}:{port}",
            id = self.node.endpoint_id,
            port = self.node.quic_port
        )
    }

    /// Manually add a peer via `endpoint_id@ip:port` or probe an IP via unicast UDP beacon.
    pub async fn manual_connect(&self, raw: &str, nickname_hint: Option<String>) -> Result<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            anyhow::bail!("请输入对方直连地址或局域网 IP");
        }
        if let Some((id_part, addr_part)) = trimmed.split_once('@') {
            let addr: SocketAddr = addr_part
                .trim()
                .parse()
                .with_context(|| format!("无效的地址格式: {addr_part}"))?;
            let peer_id = id_part.trim().to_string();
            let nick = nickname_hint
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Peer {}", short_fingerprint(&peer_id)));
            self.register_peer_addr(peer_id.clone(), addr, nick).await;
            if let Some(peer) = self.peers.read().await.get(&peer_id).cloned() {
                let _ = self.events.send(CoreEvent::PeerDiscovered(peer));
            }
            return Ok(peer_id);
        }

        let ip: std::net::IpAddr = trimmed
            .parse()
            .with_context(|| format!("请输入 IP 或 endpoint_id@ip:port: {trimmed}"))?;
        let profile = self.profile.read().await.clone();
        let beacon = DiscoveryBeacon {
            magic: DISCOVERY_MAGIC.to_string(),
            endpoint_id: profile.endpoint_id,
            nickname: profile.nickname,
            os: profile.os,
            quic_port: self.node.quic_port,
            ts_ms: now_epoch_ms(),
            presence: profile.presence,
            status_text: profile.status_text,
        };
        if let Some(sock) = self.discovery_sock.read().await.clone() {
            send_beacon_to(&sock, &beacon, ip).await;
        } else {
            let tmp = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
            send_beacon_to(&tmp, &beacon, ip).await;
        }
        Ok(format!("probe:{ip}"))
    }

    pub async fn search_messages(
        &self,
        peer_id: &str,
        query: &str,
        limit: i64,
    ) -> Result<Vec<StoredMessage>> {
        self.store.search_messages(peer_id, query, limit).await
    }

    pub async fn clear_messages(&self, peer_id: &str) -> Result<u64> {
        let _ = self.store.clear_transfers(peer_id).await;
        self.store.clear_messages(peer_id).await
    }

    /// `include_cleared` keeps records the user removed from the transfer queue, for callers
    /// that resolve chat attachments.
    pub async fn list_transfers(
        &self,
        peer_id: Option<&str>,
        limit: i64,
        include_cleared: bool,
    ) -> Result<Vec<StoredTransfer>> {
        self.store
            .list_transfers(peer_id, limit, include_cleared)
            .await
    }

    pub async fn clear_transfers_from_queue(&self, task_ids: &[String]) -> Result<u64> {
        self.store.mark_transfers_cleared(task_ids).await
    }

    /// Check whether a local path is safe to read as an inline image preview thumbnail.
    /// Permits files inside `download_dir`, `clipboard-outgoing`, or known transfer records.
    pub async fn is_allowed_preview_path(&self, path: &std::path::Path) -> bool {
        let canonical = match tokio::fs::canonicalize(path).await {
            Ok(p) => p,
            Err(_) => return false,
        };
        let download_dir = self.profile.read().await.download_dir.clone();
        if let Ok(dl_canon) = tokio::fs::canonicalize(&download_dir).await {
            if canonical.starts_with(&dl_canon) {
                return true;
            }
        }
        let clip_dir = AppConfig::data_dir().join("clipboard-outgoing");
        if let Ok(clip_canon) = tokio::fs::canonicalize(&clip_dir).await {
            if canonical.starts_with(&clip_canon) {
                return true;
            }
        }
        let raw_str = path.to_string_lossy().to_string();
        let canon_str = canonical.to_string_lossy().to_string();
        self.store
            .is_known_transfer_path(&raw_str)
            .await
            .unwrap_or(false)
            || self
                .store
                .is_known_transfer_path(&canon_str)
                .await
                .unwrap_or(false)
    }

    pub async fn get_relay_config(&self) -> lan_im_proto::RelayConfig {
        self.config.read().await.relay.clone()
    }

    pub async fn set_relay_config(
        &self,
        relay: lan_im_proto::RelayConfig,
    ) -> Result<lan_im_proto::RelayConfig> {
        self.config.write().await.relay = relay.clone();
        let serialized = serde_json::to_string(&relay)?;
        self.store.set_setting("relay_config", &serialized).await?;
        Ok(relay)
    }

    /// Machine-wide policy for the `pinedrop mcp` AI agent service.
    pub async fn get_mcp_policy(&self) -> McpPolicyStatus {
        tokio::task::spawn_blocking(McpPolicyStatus::load)
            .await
            .unwrap_or(McpPolicyStatus {
                policy: McpPolicy::default(),
                server_binary: None,
            })
    }

    pub async fn set_mcp_policy(&self, policy: McpPolicy) -> Result<McpPolicyStatus> {
        tokio::task::spawn_blocking(move || {
            save_mcp_policy(&mcp_policy_path(), &policy)?;
            Ok(McpPolicyStatus::load())
        })
        .await?
    }

    /// Expose the local bound QUIC listening port.
    pub fn quic_port(&self) -> u16 {
        self.node.quic_port
    }

    /// Register a peer's direct LAN address explicitly (used by loopback tests or manual connect).
    pub async fn register_peer_addr(&self, peer_id: String, addr: SocketAddr, nickname: String) {
        self.peer_addrs.write().await.insert(peer_id.clone(), addr);
        let now_ms = now_epoch_ms();
        let mut peers = self.peers.write().await;
        let entry = peers.entry(peer_id.clone()).or_insert_with(|| PeerInfo {
            endpoint_id: peer_id.clone(),
            nickname: nickname.clone(),
            os: current_os(),
            ip_hint: Some(addr.ip().to_string()),
            online: true,
            trust_state: TrustState::Discovered,
            auto_accept_files: false,
            last_seen_ms: now_ms,
            fingerprint: short_fingerprint(&peer_id),
            presence: UserPresence::Online,
            status_text: String::new(),
        });
        entry.nickname = nickname;
        entry.ip_hint = Some(addr.ip().to_string());
        entry.online = true;
        entry.last_seen_ms = now_ms;
    }

    /// Persist pasted clipboard image bytes into a temp cache folder so they can be
    /// sent via the standard `send_files` BLAKE3 streaming pipeline.
    pub async fn save_clipboard_image(&self, file_name: &str, bytes: &[u8]) -> Result<PathBuf> {
        let safe_name = lan_im_proto::sanitize_rel_path(file_name)?;
        let cache_dir = AppConfig::data_dir().join("clipboard-outgoing");
        tokio::fs::create_dir_all(&cache_dir).await?;
        let target = cache_dir.join(safe_name);
        tokio::fs::write(&target, bytes).await?;
        Ok(target)
    }

    fn spawn_background_tasks(&self, enable_udp_discovery: bool) {
        // 1. Incoming `iroh` QUIC connections loop (`ALPN_CTRL` + `ALPN_FILE`).
        let accept_engine = self.clone();
        tokio::spawn(async move {
            while let Some(incoming) = accept_engine.node.endpoint.accept().await {
                let eng = accept_engine.clone();
                tokio::spawn(async move {
                    if let Err(err) = eng.handle_incoming(incoming).await {
                        tracing::debug!(?err, "incoming connection ended with error");
                    }
                });
            }
        });

        // 2. UDP LAN discovery beacon broadcaster + receiver + offline sweeper.
        if enable_udp_discovery {
            match bind_discovery_socket() {
                Ok(sock) => {
                    let sock = Arc::new(sock);
                    let sock_holder = self.discovery_sock.clone();
                    let sock_for_holder = sock.clone();
                    tokio::spawn(async move {
                        *sock_holder.write().await = Some(sock_for_holder);
                    });

                    let tx_sock = sock.clone();
                    let tx_engine = self.clone();
                    tokio::spawn(async move {
                        let mut interval = tokio::time::interval(Duration::from_secs(2));
                        loop {
                            interval.tick().await;
                            let profile = tx_engine.profile.read().await.clone();
                            if profile.presence == UserPresence::Invisible {
                                continue;
                            }
                            let beacon = DiscoveryBeacon {
                                magic: DISCOVERY_MAGIC.to_string(),
                                endpoint_id: profile.endpoint_id,
                                nickname: profile.nickname,
                                os: profile.os,
                                quic_port: tx_engine.node.quic_port,
                                ts_ms: now_epoch_ms(),
                                presence: profile.presence,
                                status_text: profile.status_text,
                            };
                            tx_engine.report_lan_access(send_beacon(&tx_sock, &beacon).await);
                        }
                    });

                    let rx_sock = sock;
                    let rx_engine = self.clone();
                    tokio::spawn(async move {
                        let mut buf = vec![0u8; 4096];
                        loop {
                            match rx_sock.recv_from(&mut buf).await {
                                Ok((len, from)) => {
                                    if let Some(discovered) = parse_beacon(&buf[..len], from) {
                                        rx_engine.on_beacon_received(discovered).await;
                                    }
                                }
                                Err(err) => {
                                    tracing::debug!(?err, "UDP discovery recv error");
                                    tokio::time::sleep(Duration::from_millis(500)).await;
                                }
                            }
                        }
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "could not bind UDP discovery socket; LAN auto-discovery disabled"
                    );
                }
            }
        }

        // 3. Periodically mark stale peers offline.
        let sweep_engine = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(4));
            loop {
                interval.tick().await;
                let now = now_epoch_ms();
                let mut offline_ids = Vec::new();
                {
                    let mut peers = sweep_engine.peers.write().await;
                    for peer in peers.values_mut() {
                        if peer.online && now - peer.last_seen_ms > PEER_OFFLINE_TIMEOUT_MS {
                            peer.online = false;
                            offline_ids.push(peer.endpoint_id.clone());
                        }
                    }
                }
                for endpoint_id in offline_ids {
                    let _ = sweep_engine
                        .events
                        .send(CoreEvent::PeerOffline { endpoint_id });
                }
            }
        });
    }

    /// Log a change of LAN reachability and tell the UI, so a denied local
    /// network permission is reported instead of silently showing peers offline.
    fn report_lan_access(&self, blocked: Option<std::io::Error>) {
        let now_blocked = blocked.is_some();
        if self.lan_access_blocked.swap(now_blocked, Ordering::SeqCst) == now_blocked {
            return;
        }
        match blocked {
            Some(err) => {
                tracing::warn!(%err, "discovery beacons cannot reach the LAN");
                let _ = self.events.send(CoreEvent::LanAccessBlocked {
                    reason: err.to_string(),
                });
            }
            None => {
                tracing::info!("discovery beacons reach the LAN again");
                let _ = self.events.send(CoreEvent::LanAccessRestored);
            }
        }
    }

    async fn on_beacon_received(&self, discovered: crate::network::DiscoveredPeer) {
        let local_id = self.node.endpoint_id.clone();
        if discovered.beacon.endpoint_id == local_id {
            return;
        }
        let now_ms = now_epoch_ms();
        let peer_id = discovered.beacon.endpoint_id.clone();
        let ip_str = discovered.ip.to_string();
        let quic_addr = discovered.quic_addr();

        self.peer_addrs
            .write()
            .await
            .insert(peer_id.clone(), quic_addr);

        let is_invisible = discovered.beacon.presence == UserPresence::Invisible;
        let (is_new, updated_peer, went_offline) = {
            let mut peers = self.peers.write().await;
            if let Some(existing) = peers.get_mut(&peer_id) {
                let was_online = existing.online;
                let next_online = !is_invisible;
                let changed = existing.online != next_online
                    || existing.nickname != discovered.beacon.nickname
                    || existing.ip_hint.as_deref() != Some(ip_str.as_str())
                    || existing.presence != discovered.beacon.presence
                    || existing.status_text != discovered.beacon.status_text;
                existing.nickname = discovered.beacon.nickname;
                existing.os = discovered.beacon.os;
                existing.ip_hint = Some(ip_str);
                existing.online = next_online;
                existing.presence = discovered.beacon.presence;
                existing.status_text = discovered.beacon.status_text;
                existing.last_seen_ms = now_ms;
                (
                    false,
                    changed.then(|| existing.clone()),
                    was_online && !next_online,
                )
            } else {
                let info = PeerInfo {
                    endpoint_id: peer_id.clone(),
                    nickname: discovered.beacon.nickname,
                    os: discovered.beacon.os,
                    ip_hint: Some(ip_str),
                    online: !is_invisible,
                    trust_state: TrustState::Discovered,
                    auto_accept_files: false,
                    last_seen_ms: now_ms,
                    fingerprint: short_fingerprint(&peer_id),
                    presence: discovered.beacon.presence,
                    status_text: discovered.beacon.status_text,
                };
                peers.insert(peer_id.clone(), info.clone());
                (true, Some(info), false)
            }
        };

        if let Some(peer) = updated_peer {
            if is_new {
                if !is_invisible {
                    let _ = self.events.send(CoreEvent::PeerDiscovered(peer));
                }
            } else {
                let _ = self.events.send(CoreEvent::PeerUpdated(peer));
                if went_offline {
                    let _ = self.events.send(CoreEvent::PeerOffline {
                        endpoint_id: peer_id,
                    });
                }
            }
        }
    }

    async fn handle_incoming(&self, incoming: iroh::endpoint::Incoming) -> Result<()> {
        let conn = incoming.await?;
        let remote_id = conn.remote_id().to_string();
        let alpn = conn.alpn().to_vec();

        if alpn == ALPN_CTRL {
            let (mut send, mut recv) = conn.accept_bi().await?;
            let frame = read_ctrl_frame(&mut recv).await?;
            let reply = self.handle_ctrl_frame(&remote_id, frame).await?;
            if let Some(resp) = reply {
                write_ctrl_frame(&mut send, &resp).await?;
            }
            let _ = send.finish();
            // Keep the connection open briefly so the peer can drain the reply frame before close.
            let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
        } else if alpn == ALPN_FILE {
            let (mut send, mut recv) = conn.accept_bi().await?;
            let header = read_file_header(&mut recv).await?;
            self.receive_file_stream(&remote_id, header, &mut recv)
                .await?;
            let _ = send.write_all(b"OK").await;
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
        }
        Ok(())
    }

    async fn handle_ctrl_frame(
        &self,
        remote_id: &str,
        frame: ControlFrame,
    ) -> Result<Option<ControlFrame>> {
        let now_ms = now_epoch_ms();
        match frame {
            ControlFrame::PairRequest {
                nickname,
                os,
                sas_code: _,
            } => {
                let sas_code = derive_sas_code(&self.node.endpoint_id, remote_id);
                {
                    let mut peers = self.peers.write().await;
                    let entry = peers
                        .entry(remote_id.to_string())
                        .or_insert_with(|| PeerInfo {
                            endpoint_id: remote_id.to_string(),
                            nickname: nickname.clone(),
                            os,
                            ip_hint: None,
                            online: true,
                            trust_state: TrustState::PendingIncoming,
                            auto_accept_files: false,
                            last_seen_ms: now_ms,
                            fingerprint: short_fingerprint(remote_id),
                            presence: UserPresence::Online,
                            status_text: String::new(),
                        });
                    entry.nickname = nickname.clone();
                    entry.os = os;
                    entry.online = true;
                    entry.trust_state = TrustState::PendingIncoming;
                    entry.last_seen_ms = now_ms;
                }
                let _ = self.events.send(CoreEvent::PairUpdated {
                    endpoint_id: remote_id.to_string(),
                    trust_state: TrustState::PendingIncoming,
                });
                let _ = self.events.send(CoreEvent::PairRequested(PairingChallenge {
                    peer_id: remote_id.to_string(),
                    nickname,
                    sas_code,
                    incoming: true,
                    created_at_ms: now_ms,
                }));
                Ok(None)
            }
            ControlFrame::PairAccept { nickname, os } => {
                let peer_snapshot = {
                    let mut peers = self.peers.write().await;
                    let entry = peers
                        .entry(remote_id.to_string())
                        .or_insert_with(|| PeerInfo {
                            endpoint_id: remote_id.to_string(),
                            nickname: nickname.clone(),
                            os,
                            ip_hint: None,
                            online: true,
                            trust_state: TrustState::Trusted,
                            auto_accept_files: false,
                            last_seen_ms: now_ms,
                            fingerprint: short_fingerprint(remote_id),
                            presence: UserPresence::Online,
                            status_text: String::new(),
                        });
                    entry.nickname = nickname;
                    entry.os = os;
                    entry.trust_state = TrustState::Trusted;
                    entry.last_seen_ms = now_ms;
                    entry.clone()
                };
                self.store
                    .upsert_trusted_peer(&peer_snapshot, now_ms)
                    .await?;
                let _ = self.events.send(CoreEvent::PairUpdated {
                    endpoint_id: remote_id.to_string(),
                    trust_state: TrustState::Trusted,
                });
                Ok(None)
            }
            ControlFrame::PairReject { .. } | ControlFrame::Unpair => {
                if let Some(peer) = self.peers.write().await.get_mut(remote_id) {
                    peer.trust_state = TrustState::Discovered;
                }
                self.store.remove_trusted_peer(remote_id).await?;
                let _ = self.events.send(CoreEvent::PairUpdated {
                    endpoint_id: remote_id.to_string(),
                    trust_state: TrustState::Discovered,
                });
                Ok(None)
            }
            ControlFrame::ChatText {
                msg_id,
                ts_ms,
                text,
                reply_to,
            } => {
                let msg = StoredMessage {
                    msg_id: msg_id.clone(),
                    peer_id: remote_id.to_string(),
                    incoming: true,
                    text,
                    ts_ms,
                    status: AckStatus::Delivered,
                    reply_to,
                };
                self.store.save_message(&msg).await?;
                let _ = self.events.send(CoreEvent::MessageReceived(msg));
                Ok(Some(ControlFrame::ChatAck {
                    msg_id,
                    status: AckStatus::Delivered,
                }))
            }
            ControlFrame::ChatAck { msg_id, status } => {
                self.store.update_message_status(&msg_id, status).await?;
                let _ = self.events.send(CoreEvent::MessageAck {
                    msg_id,
                    peer_id: remote_id.to_string(),
                    status,
                });
                Ok(None)
            }
            ControlFrame::FileOffer {
                task_id,
                items,
                total_bytes,
                ts_ms: _,
            } => {
                let file_name = if items.len() == 1 {
                    items[0].rel_path.clone()
                } else {
                    format!("{} 等 {} 个文件", items[0].rel_path, items.len())
                };
                let peer_name = self
                    .peers
                    .read()
                    .await
                    .get(remote_id)
                    .map(|p| p.nickname.clone())
                    .unwrap_or_else(|| "局域网设备".to_string());
                let entry = TransferEntry {
                    task_id: task_id.clone(),
                    peer_id: remote_id.to_string(),
                    direction: "receive".to_string(),
                    items: items.clone(),
                    local_paths: Vec::new(),
                    total_bytes,
                    cancelled: false,
                    paused: false,
                };
                self.transfers.write().await.insert(task_id.clone(), entry);

                let file_msg = StoredMessage {
                    msg_id: format!("file-{task_id}"),
                    peer_id: remote_id.to_string(),
                    incoming: true,
                    text: encode_file_message(&task_id, &file_name, total_bytes, items.len()),
                    ts_ms: now_ms,
                    status: AckStatus::Delivered,
                    reply_to: None,
                };
                let _ = self.store.save_message(&file_msg).await;
                let _ = self
                    .store
                    .upsert_transfer(&StoredTransfer {
                        task_id: task_id.clone(),
                        peer_id: remote_id.to_string(),
                        direction: "receive".to_string(),
                        file_name: file_name.clone(),
                        item_count: items.len(),
                        bytes_done: 0,
                        total_bytes,
                        status: TransferStatus::Offered,
                        saved_path: None,
                        updated_at_ms: now_ms,
                    })
                    .await;
                let _ = self.events.send(CoreEvent::MessageReceived(file_msg));

                let _ = self.events.send(CoreEvent::TransferOffered {
                    task_id: task_id.clone(),
                    peer_id: remote_id.to_string(),
                    peer_name,
                    file_name: file_name.clone(),
                    item_count: items.len(),
                    total_bytes,
                    direction: "receive".to_string(),
                });

                // Auto-accept when configured for trusted peers.
                let auto_accept = {
                    let cfg = self.config.read().await;
                    let is_trusted = self
                        .peers
                        .read()
                        .await
                        .get(remote_id)
                        .map(|p| p.trust_state == TrustState::Trusted)
                        .unwrap_or(false);
                    cfg.auto_accept_from_trusted && is_trusted
                };
                if auto_accept {
                    let eng = self.clone();
                    let tid = task_id.clone();
                    tokio::spawn(async move {
                        let _ = eng.accept_transfer(&tid).await;
                    });
                }
                Ok(None)
            }
            ControlFrame::FileAccept {
                task_id,
                resume_offsets,
            } => {
                let _ = self
                    .store
                    .update_transfer_state(
                        &task_id,
                        TransferStatus::Transferring,
                        None,
                        None,
                        now_epoch_ms(),
                    )
                    .await;
                let eng = self.clone();
                tokio::spawn(async move {
                    if let Err(err) = eng.stream_outgoing_transfer(&task_id, resume_offsets).await {
                        tracing::error!(?err, %task_id, "outgoing file transfer failed");
                        eng.emit_terminal_progress(&task_id, TransferStatus::Failed)
                            .await;
                    }
                });
                Ok(None)
            }
            ControlFrame::FileReject { task_id, .. } => {
                self.emit_terminal_progress(&task_id, TransferStatus::Rejected)
                    .await;
                Ok(None)
            }
            ControlFrame::FileCancel { task_id } => {
                if let Some(t) = self.transfers.write().await.get_mut(&task_id) {
                    t.cancelled = true;
                }
                self.emit_terminal_progress(&task_id, TransferStatus::Cancelled)
                    .await;
                Ok(None)
            }
            ControlFrame::Nudge { nudge_id, ts_ms } => {
                let peer_name = self.peer_nickname(remote_id).await;
                let msg = StoredMessage {
                    msg_id: format!("nudge-{nudge_id}"),
                    peer_id: remote_id.to_string(),
                    incoming: true,
                    text: encode_nudge_message(&nudge_id),
                    ts_ms,
                    status: AckStatus::Delivered,
                    reply_to: None,
                };
                let _ = self.store.save_message(&msg).await;
                let _ = self.events.send(CoreEvent::MessageReceived(msg));
                let _ = self.events.send(CoreEvent::NudgeReceived {
                    nudge_id,
                    peer_id: remote_id.to_string(),
                    peer_name,
                    ts_ms,
                });
                Ok(None)
            }
            ControlFrame::PresenceUpdate {
                presence,
                status_text,
                ts_ms: _,
            } => {
                let is_invisible = presence == UserPresence::Invisible;
                let (updated, went_offline) = {
                    let mut peers = self.peers.write().await;
                    if let Some(entry) = peers.get_mut(remote_id) {
                        let was_online = entry.online;
                        entry.presence = presence;
                        entry.status_text = status_text;
                        entry.online = !is_invisible;
                        entry.last_seen_ms = now_ms;
                        (Some(entry.clone()), was_online && is_invisible)
                    } else {
                        (None, false)
                    }
                };
                if let Some(peer) = updated {
                    let _ = self.events.send(CoreEvent::PeerUpdated(peer));
                }
                if went_offline {
                    let _ = self.events.send(CoreEvent::PeerOffline {
                        endpoint_id: remote_id.to_string(),
                    });
                }
                Ok(None)
            }
            ControlFrame::Hello { .. } => Ok(Some(self.hello_frame().await)),
        }
    }

    /// `Hello` announcing this device and the protocol revision it speaks.
    async fn hello_frame(&self) -> ControlFrame {
        let profile = self.profile.read().await.clone();
        ControlFrame::Hello {
            endpoint_id: profile.endpoint_id,
            nickname: profile.nickname,
            os: profile.os,
            ts_ms: now_epoch_ms(),
            proto_version: PROTO_VERSION,
        }
    }

    async fn send_ctrl_frame(
        &self,
        peer_id: &str,
        frame: &ControlFrame,
    ) -> Result<Option<ControlFrame>> {
        let (expect_reply, reply_timeout) = match frame {
            // Only wait for a reply frame when the protocol expects one (ChatAck, Hello).
            ControlFrame::ChatText { .. } => (true, Duration::from_secs(5)),
            ControlFrame::Hello { .. } => (true, PROTO_PROBE_TIMEOUT),
            _ => (false, Duration::from_millis(80)),
        };
        let addr = *self
            .peer_addrs
            .read()
            .await
            .get(peer_id)
            .with_context(|| format!("peer {peer_id} is not currently reachable on LAN"))?;
        let conn = self.node.connect_alpn(peer_id, addr, ALPN_CTRL).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        write_ctrl_frame(&mut send, frame).await?;
        let _ = send.finish();

        // Only wait for a reply frame when the protocol expects one (e.g. ChatAck).
        let res = if expect_reply {
            match tokio::time::timeout(reply_timeout, read_ctrl_frame(&mut recv)).await {
                Ok(Ok(resp)) => Ok(Some(resp)),
                _ => Ok(None),
            }
        } else {
            // Brief grace wait so the receiver drains the frame before CONNECTION_CLOSE.
            let _ = tokio::time::timeout(reply_timeout, conn.closed()).await;
            Ok(None)
        };
        conn.close(0u32.into(), b"done");
        res
    }

    /// Mark an outgoing transfer that never reached the peer as failed (store + UI event).
    async fn mark_outgoing_failed(
        &self,
        task_id: &str,
        peer_id: &str,
        file_name: &str,
        total_bytes: u64,
        saved_path: Option<String>,
    ) {
        let _ = self
            .store
            .update_transfer_state(
                task_id,
                TransferStatus::Failed,
                Some(0),
                saved_path.as_deref(),
                now_epoch_ms(),
            )
            .await;
        let _ = self
            .events
            .send(CoreEvent::TransferProgress(TransferProgress {
                task_id: task_id.to_string(),
                peer_id: peer_id.to_string(),
                file_name: file_name.to_string(),
                direction: "send".to_string(),
                bytes_done: 0,
                total_bytes,
                speed_bps: 0,
                status: TransferStatus::Failed,
                saved_path,
            }));
    }

    /// Report a broken incoming file stream unless the task already reached a terminal state
    /// (e.g. the sender's `FileCancel` arrived first), so the UI never stalls on "transferring".
    async fn fail_incoming_stream(
        &self,
        task_id: &str,
        peer_id: &str,
        file_name: &str,
        total_bytes: u64,
        bytes_done: u64,
    ) {
        let already_terminal = self
            .transfers
            .read()
            .await
            .get(task_id)
            .map(|t| t.cancelled)
            .unwrap_or(true);
        if already_terminal {
            return;
        }
        let _ = self
            .store
            .update_transfer_state(
                task_id,
                TransferStatus::Failed,
                Some(bytes_done),
                None,
                now_epoch_ms(),
            )
            .await;
        let _ = self
            .events
            .send(CoreEvent::TransferProgress(TransferProgress {
                task_id: task_id.to_string(),
                peer_id: peer_id.to_string(),
                file_name: file_name.to_string(),
                direction: "receive".to_string(),
                bytes_done,
                total_bytes,
                speed_bps: 0,
                status: TransferStatus::Failed,
                saved_path: None,
            }));
    }

    async fn stream_outgoing_transfer(
        &self,
        task_id: &str,
        resume_offsets: Vec<u64>,
    ) -> Result<()> {
        let entry = self
            .transfers
            .read()
            .await
            .get(task_id)
            .cloned()
            .context("transfer task not found")?;
        let addr = *self
            .peer_addrs
            .read()
            .await
            .get(&entry.peer_id)
            .context("peer address unavailable")?;
        let file_name = transfer_label(&entry.items);
        let mut bytes_done = resume_offsets.iter().sum::<u64>();
        let mut last_emit = Instant::now() - PROGRESS_THROTTLE;

        for (idx, (item, path)) in entry.items.iter().zip(entry.local_paths.iter()).enumerate() {
            let offset = resume_offsets.get(idx).copied().unwrap_or(0);
            if offset >= item.size {
                continue;
            }
            let remaining = item.size - offset;
            let conn = self
                .node
                .connect_alpn(&entry.peer_id, addr, ALPN_FILE)
                .await?;
            let (mut send, mut recv) = conn.open_bi().await?;
            write_file_header(
                &mut send,
                &FileStreamHeader {
                    task_id: task_id.to_string(),
                    file_index: idx as u32,
                    offset,
                    length: remaining,
                },
            )
            .await?;

            // Items offered without a digest are BLAKE3-hashed while streaming; the digest
            // follows the bytes as the stream trailer. On resume, the prefix already on the
            // receiver's disk is folded in first so the trailer always covers the whole file.
            let mut hasher = item.blake3.is_none().then(blake3::Hasher::new);
            let mut file = tokio::fs::File::open(path).await?;
            let mut prefix_left = hasher.as_ref().map(|_| offset).unwrap_or(0);
            let mut speed = SpeedMeter::new(bytes_done);
            while prefix_left > 0 {
                let to_read = (prefix_left as usize).min(DEFAULT_CHUNK_SIZE);
                let mut buf = vec![0u8; to_read];
                let n = file.read(&mut buf[..to_read]).await?;
                if n == 0 {
                    break;
                }
                if let Some(hasher) = hasher.as_mut() {
                    hasher.update(&buf[..n]);
                }
                prefix_left -= n as u64;
            }
            drop(file);

            // Chunks are read on a blocking thread ahead of the network send, so the stream
            // never idles while the next chunk comes off disk. Dropping `read_rx` stops the reader.
            let (read_tx, mut read_rx) =
                tokio::sync::mpsc::channel::<std::io::Result<Vec<u8>>>(FILE_IO_QUEUE_DEPTH);
            let read_path = path.clone();
            tokio::task::spawn_blocking(move || {
                let _ = read_ahead(read_path, offset, remaining, read_tx);
            });
            let mut sent_for_file = 0u64;
            let file_started = Instant::now();

            while sent_for_file < remaining {
                loop {
                    let (cancelled, paused) = self
                        .transfers
                        .read()
                        .await
                        .get(task_id)
                        .map(|t| (t.cancelled, t.paused))
                        .unwrap_or((true, false));
                    if cancelled {
                        let _ = send.finish();
                        return Ok(());
                    }
                    if !paused {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(120)).await;
                }
                let chunk = match read_rx.recv().await {
                    Some(Ok(chunk)) if !chunk.is_empty() => chunk,
                    // A short read means EOF before `remaining` bytes; the receiver rejects it.
                    Some(Ok(_)) | None => break,
                    Some(Err(err)) => return Err(err.into()),
                };
                let n = chunk.len() as u64;
                if let Some(hasher) = hasher.as_mut() {
                    hasher.update(&chunk);
                }
                send.write_all(&chunk).await?;
                sent_for_file += n;
                bytes_done += n;

                // Optional bandwidth limit pacing (MiB/s, 0 = unlimited).
                let limit_mbps = self.config.read().await.bandwidth_limit_mbps;
                if limit_mbps > 0 {
                    let bytes_per_sec = (limit_mbps as f64) * 1024.0 * 1024.0;
                    let expected = Duration::from_secs_f64(sent_for_file as f64 / bytes_per_sec);
                    let elapsed = file_started.elapsed();
                    if expected > elapsed {
                        tokio::time::sleep(expected - elapsed).await;
                    }
                }

                if last_emit.elapsed() >= PROGRESS_THROTTLE {
                    let _ = self
                        .events
                        .send(CoreEvent::TransferProgress(TransferProgress {
                            task_id: task_id.to_string(),
                            peer_id: entry.peer_id.clone(),
                            file_name: file_name.clone(),
                            direction: "send".to_string(),
                            bytes_done,
                            total_bytes: entry.total_bytes,
                            speed_bps: speed.sample(bytes_done),
                            status: TransferStatus::Transferring,
                            saved_path: entry
                                .local_paths
                                .first()
                                .map(|p| p.to_string_lossy().to_string()),
                        }));
                    last_emit = Instant::now();
                }
            }
            if let Some(hasher) = hasher.as_ref() {
                write_file_trailer(
                    &mut send,
                    &FileStreamTrailer {
                        blake3: *hasher.finalize().as_bytes(),
                    },
                )
                .await?;
            }
            let _ = send.finish();
            let mut ack = [0u8; 2];
            let _ = recv.read_exact(&mut ack).await;
            conn.close(0u32.into(), b"done");
        }

        let first_saved = entry
            .local_paths
            .first()
            .map(|p| p.to_string_lossy().to_string());
        let _ = self
            .store
            .update_transfer_state(
                task_id,
                TransferStatus::Completed,
                Some(entry.total_bytes),
                first_saved.as_deref(),
                now_epoch_ms(),
            )
            .await;
        let _ = self
            .events
            .send(CoreEvent::TransferProgress(TransferProgress {
                task_id: task_id.to_string(),
                peer_id: entry.peer_id,
                file_name,
                direction: "send".to_string(),
                bytes_done: entry.total_bytes,
                total_bytes: entry.total_bytes,
                speed_bps: 0,
                status: TransferStatus::Completed,
                saved_path: first_saved,
            }));
        Ok(())
    }

    async fn receive_file_stream(
        &self,
        remote_id: &str,
        header: FileStreamHeader,
        recv: &mut iroh::endpoint::RecvStream,
    ) -> Result<()> {
        let entry = self
            .transfers
            .read()
            .await
            .get(&header.task_id)
            .cloned()
            .context("unknown incoming transfer task")?;
        if entry.peer_id != remote_id {
            anyhow::bail!("transfer sender mismatch");
        }
        let item = entry
            .items
            .get(header.file_index as usize)
            .cloned()
            .context("invalid file index")?;
        let target = entry
            .local_paths
            .get(header.file_index as usize)
            .cloned()
            .context("missing target path")?;
        let part_path = part_file_path(&target);
        if let Some(parent) = part_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // Network reads and disk writes overlap: chunks are handed to a blocking writer while the
        // next ones keep coming off the stream.
        let (write_tx, write_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(FILE_IO_QUEUE_DEPTH);
        let writer_path = part_path.clone();
        let writer =
            tokio::task::spawn_blocking(move || write_behind(writer_path, header.offset, write_rx));

        let file_name = transfer_label(&entry.items);
        let prev_bytes: u64 = entry.items[..header.file_index as usize]
            .iter()
            .map(|i| i.size)
            .sum();
        let mut buf = vec![0u8; DEFAULT_CHUNK_SIZE];
        let mut received = 0u64;
        let mut speed = SpeedMeter::new(header.offset);
        let mut last_emit = Instant::now() - PROGRESS_THROTTLE;

        let stream_read = async {
            while received < header.length {
                // Fill a whole chunk before handing it off so the writer sees few large writes
                // rather than one per QUIC packet.
                let want = ((header.length - received) as usize).min(buf.len());
                let mut fill = 0usize;
                while fill < want {
                    let n = recv.read(&mut buf[fill..want]).await?.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    fill += n;
                }
                if fill == 0 {
                    break;
                }
                if write_tx.send(buf[..fill].to_vec()).await.is_err() {
                    anyhow::bail!("disk writer stopped for {}", part_path.display());
                }
                received += fill as u64;

                if last_emit.elapsed() >= PROGRESS_THROTTLE {
                    let bytes_done = prev_bytes + header.offset + received;
                    let _ = self
                        .events
                        .send(CoreEvent::TransferProgress(TransferProgress {
                            task_id: header.task_id.clone(),
                            peer_id: remote_id.to_string(),
                            file_name: file_name.clone(),
                            direction: "receive".to_string(),
                            bytes_done,
                            total_bytes: entry.total_bytes,
                            speed_bps: speed.sample(bytes_done),
                            status: TransferStatus::Transferring,
                            saved_path: None,
                        }));
                    last_emit = Instant::now();
                }
            }
            // Senders on the current protocol append the digest when the offer carried none;
            // older senders finish the stream right after the file bytes.
            read_file_trailer(recv).await
        }
        .await;

        // Let the writer drain what was queued before anything verifies or resumes from the
        // `.part` file; a disk failure is reported like a broken stream.
        drop(write_tx);
        let writer_error = match writer.await {
            Ok(Ok(())) => None,
            Ok(Err(err)) => Some(anyhow::Error::new(err).context("cannot write incoming file")),
            Err(join) => Some(anyhow::anyhow!("disk writer panicked: {join}")),
        };

        // A stream that broke off early must never be finalized as a complete file.
        let trailer = match stream_read {
            Ok(trailer) if received >= header.length => match writer_error {
                Some(err) => return Err(err),
                None => trailer,
            },
            outcome => {
                self.fail_incoming_stream(
                    &header.task_id,
                    remote_id,
                    &file_name,
                    entry.total_bytes,
                    header.offset + received,
                )
                .await;
                return match outcome {
                    Err(err) => Err(err),
                    Ok(_) => Err(anyhow::anyhow!(
                        "file stream for {} ended early",
                        item.rel_path
                    )),
                };
            }
        };

        // Verify BLAKE3 checksum before atomic rename: the stream trailer when the offer had
        // no digest, otherwise the digest carried by the offer itself.
        let digest = trailer.map(|t| t.blake3).or(item.blake3);
        if let Some(expected) = digest {
            let verified = match hash_file_blake3(&part_path).await {
                Ok(actual) => actual == expected,
                Err(err) => {
                    self.fail_incoming_stream(
                        &header.task_id,
                        remote_id,
                        &file_name,
                        entry.total_bytes,
                        header.offset + received,
                    )
                    .await;
                    return Err(err);
                }
            };
            if !verified {
                self.fail_incoming_stream(
                    &header.task_id,
                    remote_id,
                    &file_name,
                    entry.total_bytes,
                    header.offset + received,
                )
                .await;
                anyhow::bail!("BLAKE3 verification failed for {}", item.rel_path);
            }
        }

        tokio::fs::rename(&part_path, &target).await?;

        // Index completed file by BLAKE3 for future instant-send deduplication.
        if let Some(digest) = digest {
            let hex = blake3::Hash::from(digest).to_hex().to_string();
            let _ = self
                .store
                .index_file(&hex, &target, item.size, now_epoch_ms())
                .await;
        }

        if header.file_index as usize + 1 == entry.items.len() {
            let saved_str = entry
                .local_paths
                .first()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| target.to_string_lossy().to_string());
            self.transfers.write().await.remove(&header.task_id);
            let _ = self
                .store
                .update_transfer_state(
                    &header.task_id,
                    TransferStatus::Completed,
                    Some(entry.total_bytes),
                    Some(&saved_str),
                    now_epoch_ms(),
                )
                .await;
            let _ = self
                .events
                .send(CoreEvent::TransferProgress(TransferProgress {
                    task_id: header.task_id,
                    peer_id: remote_id.to_string(),
                    file_name,
                    direction: "receive".to_string(),
                    bytes_done: entry.total_bytes,
                    total_bytes: entry.total_bytes,
                    speed_bps: 0,
                    status: TransferStatus::Completed,
                    saved_path: Some(saved_str),
                }));
        }
        Ok(())
    }

    async fn emit_terminal_progress(&self, task_id: &str, status: TransferStatus) {
        let _ = self
            .store
            .update_transfer_state(task_id, status, None, None, now_epoch_ms())
            .await;
        if let Some(entry) = self.transfers.write().await.remove(task_id) {
            let _ = self
                .events
                .send(CoreEvent::TransferProgress(TransferProgress {
                    task_id: task_id.to_string(),
                    peer_id: entry.peer_id,
                    file_name: transfer_label(&entry.items),
                    direction: entry.direction,
                    bytes_done: 0,
                    total_bytes: entry.total_bytes,
                    speed_bps: 0,
                    status,
                    saved_path: None,
                }));
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.events.subscribe()
    }

    pub fn events_sender(&self) -> broadcast::Sender<CoreEvent> {
        self.events.clone()
    }

    /// Gracefully close the underlying `iroh` QUIC endpoint before process exit.
    pub async fn shutdown(&self) {
        self.node.endpoint.close().await;
    }

    pub async fn get_profile(&self) -> LocalProfile {
        self.profile.read().await.clone()
    }

    pub async fn update_nickname(&self, nickname: String) -> LocalProfile {
        let trimmed = nickname.trim().to_string();
        let mut p = self.profile.write().await;
        if !trimmed.is_empty() {
            p.nickname = trimmed.clone();
            self.config.write().await.nickname = trimmed.clone();
            let _ = self.store.set_setting("nickname", &trimmed).await;
        }
        p.clone()
    }

    pub async fn update_presence(
        &self,
        presence: UserPresence,
        status_text: String,
    ) -> LocalProfile {
        let cleaned = status_text.trim().chars().take(60).collect::<String>();
        let snapshot = {
            let mut p = self.profile.write().await;
            p.presence = presence;
            p.status_text = cleaned.clone();
            p.clone()
        };
        {
            let mut cfg = self.config.write().await;
            cfg.presence = presence;
            cfg.status_text = cleaned.clone();
        }
        if let Ok(serialized) = serde_json::to_string(&presence) {
            let _ = self
                .store
                .set_setting("presence", serialized.trim_matches('"'))
                .await;
        }
        let _ = self.store.set_setting("status_text", &cleaned).await;

        // Immediately notify known reachable peers so presence flips instantly.
        let peer_ids: Vec<String> = self.peer_addrs.read().await.keys().cloned().collect();
        let frame = ControlFrame::PresenceUpdate {
            presence,
            status_text: cleaned,
            ts_ms: now_epoch_ms(),
        };
        for pid in peer_ids {
            let eng = self.clone();
            let f = frame.clone();
            tokio::spawn(async move {
                let _ = eng.send_ctrl_frame(&pid, &f).await;
            });
        }
        snapshot
    }

    pub async fn get_preferences(&self) -> UserPreferences {
        let cfg = self.config.read().await;
        UserPreferences {
            auto_accept_from_trusted: cfg.auto_accept_from_trusted,
            notify_enabled: cfg.notify_enabled,
            sound_enabled: cfg.sound_enabled,
            nudge_enabled: cfg.nudge_enabled,
            start_minimized: cfg.start_minimized,
            bandwidth_limit_mbps: cfg.bandwidth_limit_mbps,
            send_shortcut: cfg.send_shortcut.clone(),
            screenshot_shortcut: cfg.screenshot_shortcut.clone(),
            nudge_shortcut: cfg.nudge_shortcut.clone(),
        }
    }

    pub async fn set_preferences(&self, mut prefs: UserPreferences) -> Result<UserPreferences> {
        if prefs.send_shortcut != "ctrl_enter" {
            prefs.send_shortcut = "enter".to_string();
        }
        prefs.screenshot_shortcut = prefs.screenshot_shortcut.trim().to_string();
        prefs.nudge_shortcut = prefs.nudge_shortcut.trim().to_string();
        {
            let mut cfg = self.config.write().await;
            cfg.auto_accept_from_trusted = prefs.auto_accept_from_trusted;
            cfg.notify_enabled = prefs.notify_enabled;
            cfg.sound_enabled = prefs.sound_enabled;
            cfg.nudge_enabled = prefs.nudge_enabled;
            cfg.start_minimized = prefs.start_minimized;
            cfg.bandwidth_limit_mbps = prefs.bandwidth_limit_mbps;
            cfg.send_shortcut = prefs.send_shortcut.clone();
            cfg.screenshot_shortcut = prefs.screenshot_shortcut.clone();
            cfg.nudge_shortcut = prefs.nudge_shortcut.clone();
        }
        self.store
            .set_setting(
                "auto_accept_from_trusted",
                if prefs.auto_accept_from_trusted {
                    "true"
                } else {
                    "false"
                },
            )
            .await?;
        self.store
            .set_setting(
                "notify_enabled",
                if prefs.notify_enabled {
                    "true"
                } else {
                    "false"
                },
            )
            .await?;
        self.store
            .set_setting(
                "sound_enabled",
                if prefs.sound_enabled { "true" } else { "false" },
            )
            .await?;
        self.store
            .set_setting(
                "nudge_enabled",
                if prefs.nudge_enabled { "true" } else { "false" },
            )
            .await?;
        self.store
            .set_setting(
                "start_minimized",
                if prefs.start_minimized {
                    "true"
                } else {
                    "false"
                },
            )
            .await?;
        self.store
            .set_setting(
                "bandwidth_limit_mbps",
                &prefs.bandwidth_limit_mbps.to_string(),
            )
            .await?;
        self.store
            .set_setting("send_shortcut", &prefs.send_shortcut)
            .await?;
        self.store
            .set_setting("screenshot_shortcut", &prefs.screenshot_shortcut)
            .await?;
        self.store
            .set_setting("nudge_shortcut", &prefs.nudge_shortcut)
            .await?;
        Ok(prefs)
    }

    pub async fn pause_transfer(&self, task_id: &str) -> Result<()> {
        if let Some(entry) = self.transfers.write().await.get_mut(task_id) {
            entry.paused = true;
            let _ = self
                .store
                .update_transfer_state(task_id, TransferStatus::Paused, None, None, now_epoch_ms())
                .await;
            let _ = self
                .events
                .send(CoreEvent::TransferProgress(TransferProgress {
                    task_id: task_id.to_string(),
                    peer_id: entry.peer_id.clone(),
                    file_name: transfer_label(&entry.items),
                    direction: entry.direction.clone(),
                    bytes_done: 0,
                    total_bytes: entry.total_bytes,
                    speed_bps: 0,
                    status: TransferStatus::Paused,
                    saved_path: None,
                }));
        }
        Ok(())
    }

    pub async fn resume_transfer(&self, task_id: &str) -> Result<()> {
        if let Some(entry) = self.transfers.write().await.get_mut(task_id) {
            entry.paused = false;
            let _ = self
                .store
                .update_transfer_state(
                    task_id,
                    TransferStatus::Transferring,
                    None,
                    None,
                    now_epoch_ms(),
                )
                .await;
        }
        Ok(())
    }

    /// Broadcast a text message to multiple LAN peers at once.
    pub async fn broadcast_text(&self, peer_ids: Vec<String>, text: String) -> Vec<StoredMessage> {
        let mut results = Vec::new();
        for pid in peer_ids {
            if let Ok(msg) = self.send_text(&pid, text.clone()).await {
                results.push(msg);
            }
        }
        results
    }

    /// Broadcast files or folders to multiple LAN peers at once.
    pub async fn broadcast_files(
        &self,
        peer_ids: Vec<String>,
        paths: Vec<PathBuf>,
    ) -> Vec<TransferProgress> {
        let mut results = Vec::new();
        for pid in peer_ids {
            if let Ok(progress) = self.send_files(&pid, paths.clone()).await {
                results.push(progress);
            }
        }
        results
    }

    pub async fn notify_enabled(&self) -> bool {
        self.config.read().await.notify_enabled
    }

    pub async fn nudge_enabled(&self) -> bool {
        self.config.read().await.nudge_enabled
    }

    pub async fn peer_nickname(&self, peer_id: &str) -> String {
        self.peers
            .read()
            .await
            .get(peer_id)
            .map(|p| p.nickname.clone())
            .unwrap_or_else(|| "局域网设备".to_string())
    }

    pub async fn set_auto_accept_from_trusted(&self, enabled: bool) -> Result<()> {
        self.config.write().await.auto_accept_from_trusted = enabled;
        self.store
            .set_setting(
                "auto_accept_from_trusted",
                if enabled { "true" } else { "false" },
            )
            .await?;
        Ok(())
    }

    pub async fn change_download_dir(
        &self,
        new_dir: PathBuf,
        migrate_existing: bool,
    ) -> Result<DownloadDirChangeResult> {
        let old_dir = self.profile.read().await.download_dir.clone();
        if new_dir.as_os_str().is_empty() {
            anyhow::bail!("保存目录不能为空");
        }

        let result =
            if migrate_existing {
                let has_active_receive =
                    self.transfers.read().await.values().any(|t| {
                        t.direction == "receive" && !t.cancelled && !t.local_paths.is_empty()
                    });
                if has_active_receive {
                    anyhow::bail!("当前有正在接收的传输任务，请等待完成后再迁移目录");
                }
                migrate_download_dir(&old_dir, &new_dir).await?
            } else {
                tokio::fs::create_dir_all(&new_dir)
                    .await
                    .with_context(|| format!("无法创建保存目录: {}", new_dir.display()))?;
                DownloadDirChangeResult {
                    download_dir: new_dir.clone(),
                    migrated_files: 0,
                    migrated_bytes: 0,
                    skipped_files: 0,
                }
            };

        self.profile.write().await.download_dir = result.download_dir.clone();
        self.config.write().await.download_dir = result.download_dir.clone();
        self.store
            .set_setting("download_dir", &result.download_dir.to_string_lossy())
            .await?;
        Ok(result)
    }

    pub async fn list_peers(&self) -> Vec<PeerInfo> {
        self.peers.read().await.values().cloned().collect()
    }

    /// Actively broadcast a discovery beacon burst and unicast-probe known peer IPs
    /// so LAN devices appear or update immediately without waiting for the next timer tick.
    pub async fn refresh_discovery(&self) -> Result<Vec<PeerInfo>> {
        let profile = self.profile.read().await.clone();
        if profile.presence == UserPresence::Invisible {
            return Ok(self.list_peers().await);
        }
        let beacon = DiscoveryBeacon {
            magic: DISCOVERY_MAGIC.to_string(),
            endpoint_id: profile.endpoint_id,
            nickname: profile.nickname,
            os: profile.os,
            quic_port: self.node.quic_port,
            ts_ms: now_epoch_ms(),
            presence: profile.presence,
            status_text: profile.status_text,
        };

        let known_ips: Vec<std::net::IpAddr> = self
            .peer_addrs
            .read()
            .await
            .values()
            .map(|a| a.ip())
            .collect();

        if let Some(sock) = self.discovery_sock.read().await.clone() {
            self.report_lan_access(send_beacon(&sock, &beacon).await);
            for ip in known_ips {
                send_beacon_to(&sock, &beacon, ip).await;
            }
        } else if let Ok(tmp) = tokio::net::UdpSocket::bind("0.0.0.0:0").await {
            let _ = tmp.set_broadcast(true);
            self.report_lan_access(send_beacon(&tmp, &beacon).await);
            for ip in known_ips {
                send_beacon_to(&tmp, &beacon, ip).await;
            }
        }

        tokio::time::sleep(Duration::from_millis(450)).await;
        Ok(self.list_peers().await)
    }

    pub async fn request_pair(&self, peer_id: &str) -> Result<PairingChallenge> {
        let profile = self.profile.read().await.clone();
        let now_ms = now_epoch_ms();
        let sas_code = derive_sas_code(&profile.endpoint_id, peer_id);

        let nickname = {
            let mut peers = self.peers.write().await;
            peers
                .get_mut(peer_id)
                .map(|p| {
                    p.trust_state = TrustState::PendingOutgoing;
                    p.nickname.clone()
                })
                .unwrap_or_else(|| "局域网设备".to_string())
        };

        let _ = self
            .send_ctrl_frame(
                peer_id,
                &ControlFrame::PairRequest {
                    nickname: profile.nickname,
                    os: profile.os,
                    sas_code: sas_code.clone(),
                },
            )
            .await?;

        let _ = self.events.send(CoreEvent::PairUpdated {
            endpoint_id: peer_id.to_string(),
            trust_state: TrustState::PendingOutgoing,
        });

        Ok(PairingChallenge {
            peer_id: peer_id.to_string(),
            nickname,
            sas_code,
            incoming: false,
            created_at_ms: now_ms,
        })
    }

    pub async fn respond_pair(&self, peer_id: &str, accept: bool) -> Result<()> {
        let profile = self.profile.read().await.clone();
        let now_ms = now_epoch_ms();
        let new_state = if accept {
            TrustState::Trusted
        } else {
            TrustState::Discovered
        };

        let mut peer_snapshot = None;
        if let Some(peer) = self.peers.write().await.get_mut(peer_id) {
            peer.trust_state = new_state;
            peer_snapshot = Some(peer.clone());
        }

        if accept {
            if let Some(peer) = &peer_snapshot {
                self.store.upsert_trusted_peer(peer, now_ms).await?;
            }
            let _ = self
                .send_ctrl_frame(
                    peer_id,
                    &ControlFrame::PairAccept {
                        nickname: profile.nickname,
                        os: profile.os,
                    },
                )
                .await;
        } else {
            self.store.remove_trusted_peer(peer_id).await?;
            let _ = self
                .send_ctrl_frame(peer_id, &ControlFrame::PairReject { reason: None })
                .await;
        }

        let _ = self.events.send(CoreEvent::PairUpdated {
            endpoint_id: peer_id.to_string(),
            trust_state: new_state,
        });
        Ok(())
    }

    pub async fn list_messages(&self, peer_id: &str, limit: i64) -> Result<Vec<StoredMessage>> {
        self.store.list_messages(peer_id, limit).await
    }

    pub async fn send_text(&self, peer_id: &str, text: String) -> Result<StoredMessage> {
        self.send_text_with_reply(peer_id, text, None).await
    }

    pub async fn send_text_with_reply(
        &self,
        peer_id: &str,
        text: String,
        reply_to: Option<String>,
    ) -> Result<StoredMessage> {
        let msg_id = Uuid::new_v4().to_string();
        let ts_ms = now_epoch_ms();
        let mut msg = StoredMessage {
            msg_id: msg_id.clone(),
            peer_id: peer_id.to_string(),
            incoming: false,
            text: text.clone(),
            ts_ms,
            status: AckStatus::Sending,
            reply_to: reply_to.clone(),
        };
        self.store.save_message(&msg).await?;

        let send_res = self
            .send_ctrl_frame(
                peer_id,
                &ControlFrame::ChatText {
                    msg_id: msg_id.clone(),
                    ts_ms,
                    text,
                    reply_to,
                },
            )
            .await;

        msg.status = match send_res {
            Ok(Some(ControlFrame::ChatAck { status, .. })) => status,
            Ok(_) => AckStatus::Sent,
            Err(err) => {
                tracing::warn!(?err, "failed to send chat message over LAN");
                AckStatus::Failed
            }
        };
        self.store
            .update_message_status(&msg_id, msg.status)
            .await?;
        Ok(msg)
    }

    /// Send a classic window-shake nudge to a peer, respecting a per-peer cooldown.
    pub async fn send_nudge(&self, peer_id: &str) -> Result<StoredMessage> {
        let now_ms = now_epoch_ms();
        {
            let map = self.last_nudge_sent.read().await;
            if let Some(last) = map.get(peer_id) {
                if now_ms - *last < NUDGE_COOLDOWN_MS {
                    let wait_sec = ((NUDGE_COOLDOWN_MS - (now_ms - *last)) as f64 / 1000.0).ceil();
                    anyhow::bail!("发送太频繁，请 {wait_sec:.0} 秒后再抖动对方");
                }
            }
        }
        let nudge_id = Uuid::new_v4().to_string();
        self.send_ctrl_frame(
            peer_id,
            &ControlFrame::Nudge {
                nudge_id: nudge_id.clone(),
                ts_ms: now_ms,
            },
        )
        .await?;
        self.last_nudge_sent
            .write()
            .await
            .insert(peer_id.to_string(), now_ms);

        let msg = StoredMessage {
            msg_id: format!("nudge-{nudge_id}"),
            peer_id: peer_id.to_string(),
            incoming: false,
            text: encode_nudge_message(&nudge_id),
            ts_ms: now_ms,
            status: AckStatus::Delivered,
            reply_to: None,
        };
        let _ = self.store.save_message(&msg).await;
        Ok(msg)
    }

    /// Offer files or folders to a LAN peer and return once the offer is on the wire.
    ///
    /// Small payloads are hashed before the offer so BLAKE3 instant-send deduplication still
    /// works; large ones are offered immediately and hashed while streaming (digest sent as the
    /// stream trailer). Peers on an older protocol cannot read the trailer, so for them every
    /// file is hashed up front exactly as before.
    pub async fn send_files(&self, peer_id: &str, paths: Vec<PathBuf>) -> Result<TransferProgress> {
        let expanded = collect_transfer_paths(&paths).await?;
        if expanded.is_empty() {
            anyhow::bail!("no valid files selected");
        }
        let total_bytes: u64 = expanded.iter().map(|(_, _, size)| *size).sum();
        let task_id = Uuid::new_v4().to_string();
        let preliminary_items: Vec<FileOfferItem> = expanded
            .iter()
            .map(|(_, rel_path, size)| FileOfferItem {
                rel_path: rel_path.clone(),
                size: *size,
                blake3: None,
            })
            .collect();
        let file_name = transfer_label(&preliminary_items);
        let first_path = expanded
            .first()
            .map(|(p, _, _)| p.to_string_lossy().to_string());

        // Emit immediate progress so even multi-GB files appear in the UI right away.
        let initial_progress = TransferProgress {
            task_id: task_id.clone(),
            peer_id: peer_id.to_string(),
            file_name: file_name.clone(),
            direction: "send".to_string(),
            bytes_done: 0,
            total_bytes,
            speed_bps: 0,
            status: TransferStatus::Pending,
            saved_path: first_path.clone(),
        };
        let _ = self
            .events
            .send(CoreEvent::TransferProgress(initial_progress.clone()));

        let now_ms = now_epoch_ms();
        let outgoing_file_msg = StoredMessage {
            msg_id: format!("file-{task_id}"),
            peer_id: peer_id.to_string(),
            incoming: false,
            text: encode_file_message(&task_id, &file_name, total_bytes, preliminary_items.len()),
            ts_ms: now_ms,
            status: AckStatus::Delivered,
            reply_to: None,
        };
        let _ = self.store.save_message(&outgoing_file_msg).await;
        let _ = self
            .store
            .upsert_transfer(&StoredTransfer {
                task_id: task_id.clone(),
                peer_id: peer_id.to_string(),
                direction: "send".to_string(),
                file_name: file_name.clone(),
                item_count: preliminary_items.len(),
                bytes_done: 0,
                total_bytes,
                status: TransferStatus::Pending,
                saved_path: first_path.clone(),
                updated_at_ms: now_ms,
            })
            .await;
        let _ = self
            .events
            .send(CoreEvent::MessageReceived(outgoing_file_msg));

        // Peers on an older protocol need every digest inside the offer and cannot read the
        // stream trailer, so for them keep hashing everything before the offer.
        let modern_peer = match self
            .send_ctrl_frame(peer_id, &self.hello_frame().await)
            .await
        {
            Ok(Some(ControlFrame::Hello { proto_version, .. })) => proto_version >= PROTO_VERSION,
            Ok(_) => false,
            Err(err) => {
                self.mark_outgoing_failed(
                    &task_id,
                    peer_id,
                    &file_name,
                    total_bytes,
                    first_path.clone(),
                )
                .await;
                return Err(err);
            }
        };

        let hash_started = Instant::now();
        let mut hashed_bytes = 0u64;
        let mut items = Vec::with_capacity(expanded.len());
        let mut local_paths = Vec::with_capacity(expanded.len());
        for (path, rel_path, size) in expanded {
            let digest = if modern_peer
                && !within_upfront_hash_budget(hashed_bytes, size, hash_started.elapsed())
            {
                // Offered right away; hashed while streaming, digest sent as the stream trailer.
                None
            } else {
                hashed_bytes += size;
                match hash_file_blake3(&path).await {
                    Ok(digest) => Some(digest),
                    Err(err) => {
                        self.mark_outgoing_failed(
                            &task_id,
                            peer_id,
                            &file_name,
                            total_bytes,
                            first_path.clone(),
                        )
                        .await;
                        return Err(err);
                    }
                }
            };
            items.push(FileOfferItem {
                rel_path,
                size,
                blake3: digest,
            });
            local_paths.push(path);
        }

        self.transfers.write().await.insert(
            task_id.clone(),
            TransferEntry {
                task_id: task_id.clone(),
                peer_id: peer_id.to_string(),
                direction: "send".to_string(),
                items: items.clone(),
                local_paths,
                total_bytes,
                cancelled: false,
                paused: false,
            },
        );

        if let Err(err) = self
            .send_ctrl_frame(
                peer_id,
                &ControlFrame::FileOffer {
                    task_id: task_id.clone(),
                    items,
                    total_bytes,
                    ts_ms: now_epoch_ms(),
                },
            )
            .await
        {
            self.mark_outgoing_failed(&task_id, peer_id, &file_name, total_bytes, first_path)
                .await;
            return Err(err);
        }

        let _ = self
            .store
            .update_transfer_state(
                &task_id,
                TransferStatus::Offered,
                Some(0),
                first_path.as_deref(),
                now_epoch_ms(),
            )
            .await;

        let offered = TransferProgress {
            task_id,
            peer_id: peer_id.to_string(),
            file_name,
            direction: "send".to_string(),
            bytes_done: 0,
            total_bytes,
            speed_bps: 0,
            status: TransferStatus::Offered,
            saved_path: first_path,
        };
        let _ = self
            .events
            .send(CoreEvent::TransferProgress(offered.clone()));
        Ok(offered)
    }

    pub async fn accept_transfer(&self, task_id: &str) -> Result<()> {
        let download_dir = self.profile.read().await.download_dir.clone();
        let (peer_id, resume_offsets, all_instant, file_name, total_bytes, first_target) = {
            let mut transfers = self.transfers.write().await;
            let entry = transfers
                .get_mut(task_id)
                .context("transfer offer not found")?;
            let mut targets = Vec::new();
            let mut offsets = Vec::new();
            let mut instant_hits = 0usize;
            for item in &entry.items {
                let target = resolve_safe_target(&download_dir, &item.rel_path)?;
                // BLAKE3 instant-send deduplication: skip network transfer when an identical file exists locally.
                if let Some(digest) = item.blake3 {
                    let hex = blake3::Hash::from(digest).to_hex().to_string();
                    if let Ok(Some(existing)) =
                        self.store.lookup_indexed_file(&hex, item.size).await
                    {
                        if let Some(parent) = target.parent() {
                            let _ = tokio::fs::create_dir_all(parent).await;
                        }
                        if tokio::fs::copy(&existing, &target).await.is_ok() {
                            offsets.push(item.size);
                            targets.push(target);
                            instant_hits += 1;
                            continue;
                        }
                    }
                }
                let part = part_file_path(&target);
                let existing_len = tokio::fs::metadata(&part)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                offsets.push(existing_len.min(item.size));
                targets.push(target);
            }
            let all_instant = !entry.items.is_empty() && instant_hits == entry.items.len();
            let first_target = targets.first().map(|p| p.to_string_lossy().to_string());
            let file_name = transfer_label(&entry.items);
            let total_bytes = entry.total_bytes;
            entry.local_paths = targets;
            (
                entry.peer_id.clone(),
                offsets,
                all_instant,
                file_name,
                total_bytes,
                first_target,
            )
        };

        if !all_instant {
            let _ = self
                .store
                .update_transfer_state(
                    task_id,
                    TransferStatus::Transferring,
                    None,
                    first_target.as_deref(),
                    now_epoch_ms(),
                )
                .await;
        }

        self.send_ctrl_frame(
            &peer_id,
            &ControlFrame::FileAccept {
                task_id: task_id.to_string(),
                resume_offsets,
            },
        )
        .await?;

        if all_instant {
            self.transfers.write().await.remove(task_id);
            let _ = self
                .store
                .update_transfer_state(
                    task_id,
                    TransferStatus::Completed,
                    Some(total_bytes),
                    first_target.as_deref(),
                    now_epoch_ms(),
                )
                .await;
            let _ = self
                .events
                .send(CoreEvent::TransferProgress(TransferProgress {
                    task_id: task_id.to_string(),
                    peer_id,
                    file_name,
                    direction: "receive".to_string(),
                    bytes_done: total_bytes,
                    total_bytes,
                    speed_bps: 0,
                    status: TransferStatus::Completed,
                    saved_path: first_target,
                }));
        }
        Ok(())
    }

    pub async fn reject_transfer(&self, task_id: &str) -> Result<()> {
        let peer_id = self
            .transfers
            .read()
            .await
            .get(task_id)
            .map(|t| t.peer_id.clone());
        if let Some(pid) = peer_id {
            let _ = self
                .send_ctrl_frame(
                    &pid,
                    &ControlFrame::FileReject {
                        task_id: task_id.to_string(),
                        reason: None,
                    },
                )
                .await;
        }
        self.emit_terminal_progress(task_id, TransferStatus::Rejected)
            .await;
        Ok(())
    }

    pub async fn cancel_transfer(&self, task_id: &str) -> Result<()> {
        let peer_id = {
            let mut transfers = self.transfers.write().await;
            if let Some(t) = transfers.get_mut(task_id) {
                t.cancelled = true;
                Some(t.peer_id.clone())
            } else {
                None
            }
        };
        if let Some(pid) = peer_id {
            let _ = self
                .send_ctrl_frame(
                    &pid,
                    &ControlFrame::FileCancel {
                        task_id: task_id.to_string(),
                    },
                )
                .await;
        }
        self.emit_terminal_progress(task_id, TransferStatus::Cancelled)
            .await;
        Ok(())
    }
}

fn encode_file_message(task_id: &str, name: &str, size: u64, item_count: usize) -> String {
    let payload = serde_json::json!({
        "task_id": task_id,
        "name": name,
        "size": size,
        "item_count": item_count,
    });
    format!("[[PINEDROP_FILE]]{payload}")
}

fn encode_nudge_message(nudge_id: &str) -> String {
    let payload = serde_json::json!({
        "nudge_id": nudge_id,
    });
    format!("[[PINEDROP_NUDGE]]{payload}")
}

fn transfer_label(items: &[FileOfferItem]) -> String {
    if items.is_empty() {
        "文件".to_string()
    } else if items.len() == 1 {
        items[0].rel_path.clone()
    } else {
        format!("{} 等 {} 个文件", items[0].rel_path, items.len())
    }
}

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Whether the next file should still be hashed before the offer: only while that stays
/// instant. Past the budget the file is offered right away and hashed while streaming instead.
fn within_upfront_hash_budget(hashed_bytes: u64, next_size: u64, elapsed: Duration) -> bool {
    hashed_bytes.saturating_add(next_size) <= UPFRONT_HASH_MAX_BYTES
        && elapsed < UPFRONT_HASH_BUDGET
}

/// Next engine event for a bridge/CLI consumer of the broadcast channel. A consumer that fell
/// behind gets `Lagged` once but stays usable, so skip it instead of ending the stream.
pub async fn next_event(rx: &mut broadcast::Receiver<CoreEvent>) -> Option<CoreEvent> {
    loop {
        match rx.recv().await {
            Ok(event) => return Some(event),
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                tracing::warn!(
                    skipped,
                    "core event receiver lagged behind; missed events skipped"
                );
            }
            Err(broadcast::error::RecvError::Closed) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn offline_peer(rx: &mut broadcast::Receiver<CoreEvent>) -> Option<String> {
        match next_event(rx).await {
            Some(CoreEvent::PeerOffline { endpoint_id }) => Some(endpoint_id),
            _ => None,
        }
    }

    #[test]
    fn upfront_hash_budget_keeps_small_payloads_instant() {
        let mib: u64 = 1024 * 1024;
        assert!(within_upfront_hash_budget(0, 8 * mib, Duration::ZERO));
        assert!(within_upfront_hash_budget(
            UPFRONT_HASH_MAX_BYTES - 1,
            1,
            Duration::ZERO
        ));
        // A file past the cap, a running total past the cap, or a slow pass: offer it now.
        assert!(!within_upfront_hash_budget(
            0,
            UPFRONT_HASH_MAX_BYTES + 1,
            Duration::ZERO
        ));
        assert!(!within_upfront_hash_budget(
            UPFRONT_HASH_MAX_BYTES,
            1,
            Duration::ZERO
        ));
        assert!(!within_upfront_hash_budget(0, 1, UPFRONT_HASH_BUDGET));
    }

    #[tokio::test]
    async fn next_event_skips_lag_and_ends_only_when_closed() {
        let (tx, mut rx) = broadcast::channel(2);
        for name in ["a", "b", "c", "d", "e"] {
            let _ = tx.send(CoreEvent::PeerOffline {
                endpoint_id: name.to_string(),
            });
        }
        // The receiver only kept the newest two events; it must keep working rather than end.
        assert_eq!(offline_peer(&mut rx).await.as_deref(), Some("d"));
        assert_eq!(offline_peer(&mut rx).await.as_deref(), Some("e"));
        let _ = tx.send(CoreEvent::PeerOffline {
            endpoint_id: "fresh".into(),
        });
        assert_eq!(offline_peer(&mut rx).await.as_deref(), Some("fresh"));
        drop(tx);
        assert!(next_event(&mut rx).await.is_none());
    }
}
