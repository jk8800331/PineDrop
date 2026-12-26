//! Machine-wide policy for the `pinedrop mcp` stdio server. The desktop settings page edits
//! it and the CLI enforces it. It is stored outside every `PINEDROP_PROFILE` so that a single
//! switch governs all AI agents using PineDrop on this machine.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

/// Groups of MCP tools that can be allowed or denied separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpCapability {
    /// `pinedrop_status`, `pinedrop_list_peers`, `pinedrop_list_messages`.
    Read,
    /// `pinedrop_send_text`.
    SendText,
    /// `pinedrop_send_files`.
    SendFiles,
    /// `pinedrop_accept_transfer`, `pinedrop_reject_transfer`.
    ReceiveFiles,
    /// `pinedrop_request_pair`, `pinedrop_set_download_dir`.
    Manage,
}

/// What local AI agents may do through `pinedrop mcp`.
///
/// Every field defaults to `true`, so upgrading never cuts off an MCP client that worked
/// before, and a policy written by a newer build loads with defaults for unknown fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct McpPolicy {
    /// Master switch. When off, `pinedrop mcp` answers every request with an error.
    pub enabled: bool,
    pub allow_read: bool,
    pub allow_send_text: bool,
    pub allow_send_files: bool,
    pub allow_receive_files: bool,
    pub allow_manage: bool,
}

impl Default for McpPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_read: true,
            allow_send_text: true,
            allow_send_files: true,
            allow_receive_files: true,
            allow_manage: true,
        }
    }
}

impl McpPolicy {
    /// Error text returned to agents while the master switch is off.
    pub fn disabled_message() -> &'static str {
        "PineDrop MCP service is disabled. Turn it on in PineDrop under Settings > AI Agent (MCP)."
    }

    /// The capability an MCP tool belongs to, or `None` for a tool this build does not know.
    pub fn capability_of(tool: &str) -> Option<McpCapability> {
        match tool {
            "pinedrop_status" | "pinedrop_list_peers" | "pinedrop_list_messages" => {
                Some(McpCapability::Read)
            }
            "pinedrop_send_text" => Some(McpCapability::SendText),
            "pinedrop_send_files" => Some(McpCapability::SendFiles),
            "pinedrop_accept_transfer" | "pinedrop_reject_transfer" => {
                Some(McpCapability::ReceiveFiles)
            }
            "pinedrop_request_pair" | "pinedrop_set_download_dir" => Some(McpCapability::Manage),
            _ => None,
        }
    }

    pub fn allows(&self, capability: McpCapability) -> bool {
        self.enabled
            && match capability {
                McpCapability::Read => self.allow_read,
                McpCapability::SendText => self.allow_send_text,
                McpCapability::SendFiles => self.allow_send_files,
                McpCapability::ReceiveFiles => self.allow_receive_files,
                McpCapability::Manage => self.allow_manage,
            }
    }

    /// Whether `tool` may run. Otherwise returns the message shown to the agent.
    pub fn check(&self, tool: &str) -> Result<(), String> {
        if !self.enabled {
            return Err(Self::disabled_message().to_string());
        }
        match Self::capability_of(tool) {
            Some(capability) if self.allows(capability) => Ok(()),
            Some(_) => Err(format!(
                "Tool `{tool}` is not allowed for AI agents. Change it in PineDrop under Settings > AI Agent (MCP)."
            )),
            None => Err(format!("Unknown MCP tool: {tool}")),
        }
    }
}

/// The policy plus what the settings page needs to write an MCP client configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPolicyStatus {
    pub policy: McpPolicy,
    /// Best guess at the `pinedrop` CLI binary, when one can be found on this machine.
    pub server_binary: Option<PathBuf>,
}

impl McpPolicyStatus {
    pub fn load() -> Self {
        Self {
            policy: load_mcp_policy(&mcp_policy_path()),
            server_binary: locate_mcp_server_binary(),
        }
    }
}

/// Location of the machine-wide policy file, next to (never inside) any profile directory.
pub fn mcp_policy_path() -> PathBuf {
    AppConfig::base_data_dir().join("mcp-policy.json")
}

/// Load the policy. A file that is missing, unreadable or malformed yields the defaults rather
/// than an error, so a broken policy can never stop `pinedrop mcp` from answering.
pub fn load_mcp_policy(path: &Path) -> McpPolicy {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return McpPolicy::default(),
        Err(err) => {
            tracing::warn!(?err, path = %path.display(), "cannot read MCP policy; using defaults");
            return McpPolicy::default();
        }
    };
    serde_json::from_str(&text).unwrap_or_else(|err| {
        tracing::warn!(%err, path = %path.display(), "malformed MCP policy; using defaults");
        McpPolicy::default()
    })
}

/// Persist the policy. The write goes through a sibling temporary file so a concurrent
/// `pinedrop mcp` process never reads a half-written policy.
pub fn save_mcp_policy(path: &Path, policy: &McpPolicy) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .with_context(|| format!("cannot create data directory {}", parent.display()))?;
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, serde_json::to_string_pretty(policy)?)
        .with_context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

/// Find the `pinedrop` CLI for MCP client configurations: next to the running executable
/// (how the desktop app ships it), then on `PATH`.
pub fn locate_mcp_server_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "pinedrop.exe"
    } else {
        "pinedrop"
    };
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.parent()?.join(name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pinedrop-mcp-{tag}-{}.json", uuid::Uuid::new_v4()))
    }

    #[test]
    fn defaults_allow_everything_so_upgrades_keep_working() {
        let policy = McpPolicy::default();
        assert!(policy.enabled);
        for tool in [
            "pinedrop_status",
            "pinedrop_list_peers",
            "pinedrop_list_messages",
            "pinedrop_send_text",
            "pinedrop_send_files",
            "pinedrop_accept_transfer",
            "pinedrop_reject_transfer",
            "pinedrop_request_pair",
            "pinedrop_set_download_dir",
        ] {
            assert!(
                policy.check(tool).is_ok(),
                "{tool} should be allowed by default"
            );
        }
    }

    #[test]
    fn missing_file_means_defaults_and_policy_round_trips() {
        let path = temp_path("roundtrip");
        assert_eq!(load_mcp_policy(&path), McpPolicy::default());

        let policy = McpPolicy {
            enabled: true,
            allow_read: false,
            allow_send_files: false,
            ..McpPolicy::default()
        };
        save_mcp_policy(&path, &policy).unwrap();
        assert_eq!(load_mcp_policy(&path), policy);
        // The temporary file must not linger next to the policy.
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn malformed_or_partial_files_fall_back_to_defaults() {
        let path = temp_path("malformed");
        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(load_mcp_policy(&path), McpPolicy::default());

        // Fields a newer build might add are simply defaulted when absent.
        std::fs::write(&path, br#"{"enabled": false, "allow_read": false}"#).unwrap();
        let partial = load_mcp_policy(&path);
        assert!(!partial.enabled);
        assert!(!partial.allow_read);
        assert!(partial.allow_send_text && partial.allow_send_files);

        std::fs::write(&path, br#"{"enabled": "yes", "future_field": 1}"#).unwrap();
        assert_eq!(load_mcp_policy(&path), McpPolicy::default());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn master_switch_overrides_and_capabilities_are_independent() {
        let mut policy = McpPolicy {
            allow_read: false,
            allow_manage: false,
            ..McpPolicy::default()
        };
        assert!(policy.check("pinedrop_list_messages").is_err());
        assert!(policy.check("pinedrop_request_pair").is_err());
        assert!(policy.check("pinedrop_send_files").is_ok());
        assert!(policy.check("pinedrop_send_text").is_ok());

        policy.enabled = false;
        assert!(policy.check("pinedrop_send_files").is_err());
        assert!(!policy.allows(McpCapability::SendFiles));

        // Tools this build does not know are refused rather than silently allowed.
        assert!(McpPolicy::capability_of("pinedrop_format_disk").is_none());
        assert!(McpPolicy::default().check("pinedrop_format_disk").is_err());
    }
}
