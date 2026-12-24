use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use lan_im_proto::{short_fingerprint, PeerInfo, TransferStatus, TrustState};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

use crate::config::{current_os, AppConfig, LocalProfile};
use crate::network::NetworkNode;
use crate::pairing::PairingChallenge;
use crate::store::{LocalStore, StoredMessage};

/// Throttled (~100 ms) progress snapshot pushed to the UI via Tauri Channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgress {
    pub task_id: String,
    pub peer_id: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub status: TransferStatus,
}

/// Discrete domain events emitted from the core engine to the UI shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum CoreEvent {
    PeerDiscovered(PeerInfo),
    PeerUpdated(PeerInfo),
    PeerOffline { endpoint_id: String },
    PairRequested(PairingChallenge),
    PairUpdated { endpoint_id: String, trust_state: TrustState },
    MessageReceived(StoredMessage),
    TransferProgress(TransferProgress),
}

/// Central headless engine coordinating discovery, pairing, chat, transfers, and SQLite.
#[derive(Clone)]
pub struct CoreEngine {
    profile: Arc<RwLock<LocalProfile>>,
    config: Arc<RwLock<AppConfig>>,
    peers: Arc<RwLock<HashMap<String, PeerInfo>>>,
    store: LocalStore,
    _network: Arc<NetworkNode>,
    events: broadcast::Sender<CoreEvent>,
}

impl CoreEngine {
    pub async fn init(config: AppConfig) -> Result<Self> {
        let data_dir = AppConfig::data_dir();
        let db_path = data_dir.join("pigeon_lan.db");
        let store = LocalStore::open(&db_path).await?;

        let endpoint_id = load_or_create_node_id(&data_dir).await?;
        let fingerprint = short_fingerprint(&endpoint_id);
        let profile = LocalProfile {
            endpoint_id: endpoint_id.clone(),
            nickname: config.nickname.clone(),
            os: current_os(),
            fingerprint,
            download_dir: config.download_dir.clone(),
        };

        let mut peer_map = HashMap::new();
        for peer in store.list_trusted_peers().await? {
            peer_map.insert(peer.endpoint_id.clone(), peer);
        }

        let (events, _) = broadcast::channel(256);
        let network = Arc::new(NetworkNode::new(endpoint_id, config.relay.clone()));

        Ok(Self {
            profile: Arc::new(RwLock::new(profile)),
            config: Arc::new(RwLock::new(config)),
            peers: Arc::new(RwLock::new(peer_map)),
            store,
            _network: network,
            events,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.events.subscribe()
    }

    pub async fn get_profile(&self) -> LocalProfile {
        self.profile.read().await.clone()
    }

    pub async fn update_nickname(&self, nickname: String) -> LocalProfile {
        let trimmed = nickname.trim().to_string();
        let mut p = self.profile.write().await;
        if !trimmed.is_empty() {
            p.nickname = trimmed.clone();
            self.config.write().await.nickname = trimmed;
        }
        p.clone()
    }

    pub async fn list_peers(&self) -> Vec<PeerInfo> {
        self.peers.read().await.values().cloned().collect()
    }

    pub async fn request_pair(&self, peer_id: &str) -> Result<PairingChallenge> {
        let local_id = self.profile.read().await.endpoint_id.clone();
        let now_ms = now_epoch_ms();
        let mut peers = self.peers.write().await;
        let nickname = peers
            .get_mut(peer_id)
            .map(|p| {
                p.trust_state = TrustState::PendingOutgoing;
                p.nickname.clone()
            })
            .unwrap_or_else(|| "局域网设备".to_string());
        let challenge = PairingChallenge::new(&local_id, peer_id.to_string(), nickname, false, now_ms);
        let _ = self.events.send(CoreEvent::PairUpdated {
            endpoint_id: peer_id.to_string(),
            trust_state: TrustState::PendingOutgoing,
        });
        Ok(challenge)
    }

    pub async fn respond_pair(&self, peer_id: &str, accept: bool) -> Result<()> {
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

    pub async fn save_outgoing_message(&self, peer_id: &str, text: String) -> Result<StoredMessage> {
        let msg = StoredMessage {
            msg_id: Uuid::new_v4().to_string(),
            peer_id: peer_id.to_string(),
            incoming: false,
            text,
            ts_ms: now_epoch_ms(),
            status: lan_im_proto::AckStatus::Sent,
            reply_to: None,
        };
        self.store.save_message(&msg).await?;
        Ok(msg)
    }
}

async fn load_or_create_node_id(data_dir: &std::path::Path) -> Result<String> {
    tokio::fs::create_dir_all(data_dir).await?;
    let id_file = data_dir.join("endpoint_id");
    if let Ok(existing) = tokio::fs::read_to_string(&id_file).await {
        let trimmed = existing.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    let generated = format!("lan-{}", Uuid::new_v4().simple());
    tokio::fs::write(&id_file, &generated).await?;
    Ok(generated)
}

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
