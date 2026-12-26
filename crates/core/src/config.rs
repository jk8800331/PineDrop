use std::path::PathBuf;

use directories::ProjectDirs;
use lan_im_proto::{DeviceOs, RelayConfig, RelayModeConfig, UserPresence};
use serde::{Deserialize, Serialize};

/// Local user profile persisted on disk (zero login, no server required).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalProfile {
    pub endpoint_id: String,
    pub nickname: String,
    pub os: DeviceOs,
    pub fingerprint: String,
    pub download_dir: PathBuf,
    #[serde(default)]
    pub presence: UserPresence,
    #[serde(default)]
    pub status_text: String,
}

/// Top-level application configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub nickname: String,
    pub download_dir: PathBuf,
    pub auto_accept_from_trusted: bool,
    pub notify_enabled: bool,
    pub sound_enabled: bool,
    pub nudge_enabled: bool,
    pub start_minimized: bool,
    pub presence: UserPresence,
    pub status_text: String,
    /// Bandwidth cap in MiB/s for outgoing transfers (0 = unlimited).
    pub bandwidth_limit_mbps: u32,
    /// Send message shortcut mode: `"enter"` or `"ctrl_enter"`.
    pub send_shortcut: String,
    /// In-app screenshot shortcut (e.g. `"Ctrl+Shift+S"`, empty = disabled).
    pub screenshot_shortcut: String,
    /// In-app window nudge shortcut (e.g. `"Ctrl+Shift+D"`, empty = disabled).
    pub nudge_shortcut: String,
    /// Reserved for future self-hosted `iroh-relay` integration.
    /// Defaults to `RelayModeConfig::LanOnly` (no relay traffic).
    pub relay: RelayConfig,
}

fn default_true() -> bool {
    true
}

fn default_send_shortcut() -> String {
    "enter".to_string()
}

fn default_screenshot_shortcut() -> String {
    "Ctrl+Shift+S".to_string()
}

/// UI-facing user preferences persisted in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    pub auto_accept_from_trusted: bool,
    pub notify_enabled: bool,
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub nudge_enabled: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default)]
    pub bandwidth_limit_mbps: u32,
    #[serde(default = "default_send_shortcut")]
    pub send_shortcut: String,
    #[serde(default = "default_screenshot_shortcut")]
    pub screenshot_shortcut: String,
    #[serde(default)]
    pub nudge_shortcut: String,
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

    /// Per-user data root shared by every `PINEDROP_PROFILE`. Machine-wide state that must not
    /// depend on the active profile, such as the MCP policy, lives here.
    pub fn base_data_dir() -> PathBuf {
        ProjectDirs::from("com", "huisongyun", "PineDrop")
            .map(|d| d.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".lan-im-data"))
    }

    pub fn data_dir() -> PathBuf {
        Self::data_dir_for(
            Self::base_data_dir(),
            std::env::var("PINEDROP_PROFILE").ok().as_deref(),
        )
    }

    /// `PINEDROP_PROFILE` selects an isolated sub-directory, which allows running several
    /// local identities on one machine (for testing or for AI agents).
    fn data_dir_for(base: PathBuf, profile: Option<&str>) -> PathBuf {
        if let Some(profile) = profile.map(str::trim).filter(|name| !name.is_empty()) {
            return base.join("profiles").join(profile);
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
            nudge_enabled: true,
            start_minimized: false,
            presence: UserPresence::Online,
            status_text: String::new(),
            bandwidth_limit_mbps: 0,
            send_shortcut: default_send_shortcut(),
            screenshot_shortcut: default_screenshot_shortcut(),
            nudge_shortcut: String::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_selects_an_isolated_subdirectory_only_when_set() {
        let base = PathBuf::from("/base");
        assert_eq!(AppConfig::data_dir_for(base.clone(), None), base);
        assert_eq!(AppConfig::data_dir_for(base.clone(), Some("  ")), base);
        assert_eq!(
            AppConfig::data_dir_for(base.clone(), Some(" agent ")),
            base.join("profiles").join("agent")
        );
    }
}
