//! Network transport abstraction.
//!
//! Default mode (`RelayModeConfig::LanOnly`) uses direct LAN QUIC + mDNS discovery
//! via `iroh`. When the `iroh-net` feature is enabled, `IrohTransport` binds an
//! `iroh::Endpoint` with `RelayMode::Disabled` (or `RelayMode::Custom` once a
//! self-hosted `iroh-relay` URL is configured in the reserved `RelayConfig`).

use lan_im_proto::RelayConfig;
#[cfg(feature = "iroh-net")]
use lan_im_proto::RelayModeConfig;

/// Configuration handed to the P2P transport layer.
#[derive(Debug, Clone)]
pub struct TransportConfig {
    pub nickname: String,
    pub relay: RelayConfig,
}

/// Placeholder handle for the active LAN transport endpoint.
/// Keeps `engine.rs` decoupled so swapping in a future relay server or
/// mock transport for tests requires zero UI or protocol changes.
pub struct NetworkNode {
    pub endpoint_id: String,
    pub relay: RelayConfig,
}

impl NetworkNode {
    pub fn new(endpoint_id: String, relay: RelayConfig) -> Self {
        Self { endpoint_id, relay }
    }

    #[cfg(feature = "iroh-net")]
    pub async fn bind_iroh(relay: RelayConfig) -> anyhow::Result<iroh::Endpoint> {
        use iroh::endpoint::{RelayMode, RelayUrl};

        let relay_mode = match relay.mode {
            RelayModeConfig::LanOnly => RelayMode::Disabled,
            RelayModeConfig::Hybrid | RelayModeConfig::RelayOnly => {
                if relay.relay_urls.is_empty() {
                    RelayMode::Disabled
                } else {
                    let parsed: Vec<RelayUrl> = relay
                        .relay_urls
                        .iter()
                        .filter_map(|u| u.parse().ok())
                        .collect();
                    RelayMode::Custom(parsed)
                }
            }
        };

        let endpoint = iroh::Endpoint::builder()
            .relay_mode(relay_mode)
            .bind()
            .await?;
        Ok(endpoint)
    }
}
