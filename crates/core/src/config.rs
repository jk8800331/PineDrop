use std::path::PathBuf;

use directories::ProjectDirs;
use lan_im_proto::{DeviceOs, RelayConfig, RelayModeConfig};
use serde::{Deserialize, Serialize};

/// Local user profile persisted on disk (zero login, no server required).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalProfile {
    pub endpoint_id: String,
    pub nickname: String,
    pub os: DeviceOs,
    pub fingerprint: String,
    pub download_dir: PathBuf,
}

/// Top-level application configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub nickname: String,
    pub download_dir: PathBuf,
    pub auto_accept_from_trusted: bool,
    pub notify_enabled: bool,
    pub sound_enabled: bool,
    pub start_minimized: bool,
    /// Bandwidth cap in MiB/s for outgoing transfers (0 = unlimited).
    pub bandwidth_limit_mbps: u32,
    /// Reserved for future self-hosted `iroh-relay` integration.
    /// Defaults to `RelayModeConfig::LanOnly` (no relay traffic).
    pub relay: RelayConfig,
}

/// UI-facing user preferences persisted in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    pub auto_accept_from_trusted: bool,
    pub notify_enabled: bool,
    pub sound_enabled: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default)]
    pub bandwidth_limit_mbps: u32,
}

impl AppConfig {
    pub fn default_download_dir() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("com", "huisongyun", "PineDrop") {
            return dirs
                .data_local_dir()
                .parent()
                .map(|p| p.join("Downloads"))
                .unwrap_or_else(|| PathBuf::from("Downloads"));
        }
        PathBuf::from("Downloads")
    }

    pub fn data_dir() -> PathBuf {
        let base = ProjectDirs::from("com", "huisongyun", "PineDrop")
            .map(|d| d.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".lan-im-data"));
        // Allow running multiple isolated local profiles on one machine for testing.
        if let Ok(profile) = std::env::var("PINEDROP_PROFILE") {
            let clean = profile.trim();
            if !clean.is_empty() {
                return base.join("profiles").join(clean);
            }
        }
        base
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            nickname: current_device_name(),
            download_dir: Self::default_download_dir(),
            auto_accept_from_trusted: false,
            notify_enabled: true,
            sound_enabled: true,
            start_minimized: false,
            bandwidth_limit_mbps: 0,
            relay: RelayConfig {
                mode: RelayModeConfig::LanOnly,
                relay_urls: Vec::new(),
                auth_token: None,
            },
        }
    }
}

pub fn current_os() -> DeviceOs {
    if cfg!(target_os = "windows") {
        DeviceOs::Windows
    } else if cfg!(target_os = "macos") {
        DeviceOs::MacOs
    } else if cfg!(target_os = "linux") {
        DeviceOs::Linux
    } else {
        DeviceOs::Unknown
    }
}

fn current_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "我的设备".to_string())
}
