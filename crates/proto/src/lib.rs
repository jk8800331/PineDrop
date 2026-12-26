//! Shared wire protocol and domain types for LAN IM & file transfer.
//!
//! Designed so both direct LAN (`iroh` + mDNS) and future server relay modes
//! reuse the exact same frames and payloads.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// ALPN for control / pairing / chat frames (high priority, never blocked by large files).
pub const ALPN_CTRL: &[u8] = b"lan-im/ctrl/1";

/// ALPN for raw chunked file transfer streams (one stream per active transfer).
pub const ALPN_FILE: &[u8] = b"lan-im/file/1";

/// Default chunk size for streaming file transfers (1 MiB).
pub const DEFAULT_CHUNK_SIZE: usize = 1024 * 1024;

/// Maximum serialized size of a single `ControlFrame` (4 MiB).
pub const MAX_CTRL_FRAME_SIZE: usize = 4 * 1024 * 1024;

/// Maximum serialized size of a `FileStreamHeader` (64 KiB).
pub const MAX_FILE_HEADER_SIZE: usize = 64 * 1024;

/// Maximum serialized size of a `FileStreamTrailer` (64 bytes).
pub const MAX_FILE_TRAILER_SIZE: usize = 64;

/// Wire protocol revision advertised in `ControlFrame::Hello`.
///
/// * `1` — every digest must travel inside the `FileOffer` (peers built before stream trailers).
/// * `2` — current: an item offered without a digest is verified via `FileStreamTrailer` instead,
///   so large files can be offered before they are hashed.
pub const PROTO_VERSION: u32 = 2;

/// UDP multicast group & port used for zero-config LAN peer discovery.
pub const DISCOVERY_MULTICAST_ADDR: &str = "224.0.0.167";
pub const DISCOVERY_PORT: u16 = 45123;
pub const DISCOVERY_MAGIC: &str = "PINEDROP1";

/// User-selected presence state shown next to device avatars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UserPresence {
    #[default]
    Online,
    Busy,
    Away,
    Invisible,
}

/// Compact UDP beacon broadcast on the LAN so peers discover each other's
/// `EndpointId` and direct QUIC port with zero servers required.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryBeacon {
    pub magic: String,
    pub endpoint_id: String,
    pub nickname: String,
    pub os: DeviceOs,
    pub quic_port: u16,
    pub ts_ms: i64,
    #[serde(default)]
    pub presence: UserPresence,
    #[serde(default)]
    pub status_text: String,
}

#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("postcard serialization failed: {0}")]
    Encode(#[from] postcard::Error),
    #[error("frame length {0} exceeds maximum allowed {1}")]
    FrameTooLarge(usize, usize),
    #[error("invalid relative path in file offer: {0}")]
    UnsafePath(String),
}

/// Operating system label displayed next to peer devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceOs {
    Windows,
    MacOs,
    Linux,
    Unknown,
}

/// Trust / pairing status between the local device and a remote peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrustState {
    Discovered,
    PendingOutgoing,
    PendingIncoming,
    Trusted,
    Blocked,
}

/// Relay connection mode reserved for future self-hosted `iroh-relay` integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RelayModeConfig {
    /// Default MVP mode: local subnet P2P only, no external relay servers.
    #[default]
    LanOnly,
    /// Reserved: prefer direct LAN P2P, fall back to configured relay server.
    Hybrid,
    /// Reserved: force all traffic through configured relay server.
    RelayOnly,
}

/// Reserved configuration for optional self-hosted relay server.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RelayConfig {
    pub mode: RelayModeConfig,
    pub relay_urls: Vec<String>,
    pub auth_token: Option<String>,
}

/// High-level profile for a peer on the LAN.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub endpoint_id: String,
    pub nickname: String,
    pub os: DeviceOs,
    pub ip_hint: Option<String>,
    pub online: bool,
    pub trust_state: TrustState,
    pub auto_accept_files: bool,
    pub last_seen_ms: i64,
    /// Short fingerprint derived from EndpointId for visual verification.
    pub fingerprint: String,
    #[serde(default)]
    pub presence: UserPresence,
    #[serde(default)]
    pub status_text: String,
}

/// Metadata for a single file inside a file/folder transfer offer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileOfferItem {
    /// Normalized relative path using `/` separators (must pass `sanitize_rel_path`).
    pub rel_path: String,
    pub size: u64,
    pub blake3: Option<[u8; 32]>,
}

/// Delivery status of a chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AckStatus {
    Sending,
    Sent,
    Delivered,
    Read,
    Failed,
}

/// Transfer task lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferStatus {
    Offered,
    Pending,
    Transferring,
    Paused,
    Verifying,
    Completed,
    Rejected,
    Cancelled,
    Failed,
}

/// Frames sent over the `ALPN_CTRL` control & chat stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlFrame {
    /// Capability handshake: the responder answers with its own `Hello`, so the sender learns
    /// which optional protocol features the peer understands before offering a file.
    Hello {
        endpoint_id: String,
        nickname: String,
        os: DeviceOs,
        ts_ms: i64,
        proto_version: u32,
    },
    PairRequest {
        nickname: String,
        os: DeviceOs,
        /// 6-digit Short Authentication String (SAS) derived from both public keys.
        sas_code: String,
    },
    PairAccept {
        nickname: String,
        os: DeviceOs,
    },
    PairReject {
        reason: Option<String>,
    },
    Unpair,
    ChatText {
        msg_id: String,
        ts_ms: i64,
        text: String,
        reply_to: Option<String>,
    },
    ChatAck {
        msg_id: String,
        status: AckStatus,
    },
    FileOffer {
        task_id: String,
        items: Vec<FileOfferItem>,
        total_bytes: u64,
        ts_ms: i64,
    },
    FileAccept {
        task_id: String,
        /// Per-file byte offsets already present on disk for resume support.
        resume_offsets: Vec<u64>,
    },
    FileReject {
        task_id: String,
        reason: Option<String>,
    },
    FileCancel {
        task_id: String,
    },
    Nudge {
        nudge_id: String,
        ts_ms: i64,
    },
    PresenceUpdate {
        presence: UserPresence,
        status_text: String,
        ts_ms: i64,
    },
}

/// Header sent at the beginning of each `ALPN_FILE` transfer stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileStreamHeader {
    pub task_id: String,
    pub file_index: u32,
    pub offset: u64,
    pub length: u64,
}

/// Trailer written after a file's bytes in an `ALPN_FILE` stream when the `FileOffer` item
/// carried no digest: the BLAKE3 of the *complete* file, so the receiver can still verify it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStreamTrailer {
    pub blake3: [u8; 32],
}

/// Derive a deterministic 6-digit SAS pairing code from two EndpointIds.
/// Both peers sort the IDs identically so both screens show the exact same code.
pub fn derive_sas_code(id_a: &str, id_b: &str) -> String {
    let (first, second) = if id_a <= id_b {
        (id_a, id_b)
    } else {
        (id_b, id_a)
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"lan-im-sas-v1:");
    hasher.update(first.as_bytes());
    hasher.update(b":");
    hasher.update(second.as_bytes());
    let hash = hasher.finalize();
    let bytes = hash.as_bytes();
    let n = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{n:06}")
}

/// Derive a short human-friendly fingerprint from an EndpointId.
pub fn short_fingerprint(endpoint_id: &str) -> String {
    let hash = blake3::hash(endpoint_id.as_bytes());
    let hex = hash.to_hex();
    format!("{}-{}", &hex[..4], &hex[4..8]).to_uppercase()
}

/// Encode a `ControlFrame` with a 4-byte big-endian length prefix.
pub fn encode_frame(frame: &ControlFrame, max_size: usize) -> Result<Vec<u8>, ProtoError> {
    let body = postcard::to_allocvec(frame)?;
    if body.len() > max_size {
        return Err(ProtoError::FrameTooLarge(body.len(), max_size));
    }
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&(body.len() as u32).to_be_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

/// Decode a `ControlFrame` payload (without the 4-byte length prefix).
pub fn decode_frame(bytes: &[u8]) -> Result<ControlFrame, ProtoError> {
    Ok(postcard::from_bytes(bytes)?)
}

/// Encode a `FileStreamHeader` with a 4-byte big-endian length prefix.
pub fn encode_file_header(header: &FileStreamHeader) -> Result<Vec<u8>, ProtoError> {
    let body = postcard::to_allocvec(header)?;
    if body.len() > MAX_FILE_HEADER_SIZE {
        return Err(ProtoError::FrameTooLarge(body.len(), MAX_FILE_HEADER_SIZE));
    }
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&(body.len() as u32).to_be_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

/// Decode a `FileStreamHeader` payload (without the 4-byte length prefix).
pub fn decode_file_header(bytes: &[u8]) -> Result<FileStreamHeader, ProtoError> {
    Ok(postcard::from_bytes(bytes)?)
}

/// Encode a `FileStreamTrailer` with a 4-byte big-endian length prefix.
pub fn encode_file_trailer(trailer: &FileStreamTrailer) -> Result<Vec<u8>, ProtoError> {
    let body = postcard::to_allocvec(trailer)?;
    if body.len() > MAX_FILE_TRAILER_SIZE {
        return Err(ProtoError::FrameTooLarge(body.len(), MAX_FILE_TRAILER_SIZE));
    }
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&(body.len() as u32).to_be_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

/// Decode a `FileStreamTrailer` payload (without the 4-byte length prefix).
pub fn decode_file_trailer(bytes: &[u8]) -> Result<FileStreamTrailer, ProtoError> {
    Ok(postcard::from_bytes(bytes)?)
}

/// Ensure a file offer relative path cannot escape the download directory.
pub fn sanitize_rel_path(raw: &str) -> Result<String, ProtoError> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains('\0')
        || (normalized.len() >= 2 && normalized.as_bytes()[1] == b':')
    {
        return Err(ProtoError::UnsafePath(raw.to_string()));
    }
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(ProtoError::UnsafePath(raw.to_string()));
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(ProtoError::UnsafePath(raw.to_string()));
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sas_code_is_symmetric_and_six_digits() {
        let a = derive_sas_code("peer-alpha", "peer-beta");
        let b = derive_sas_code("peer-beta", "peer-alpha");
        assert_eq!(a, b);
        assert_eq!(a.len(), 6);
        assert!(a.chars().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn sanitize_rel_path_blocks_traversal() {
        assert!(sanitize_rel_path("../secret").is_err());
        assert!(sanitize_rel_path("a/../../b").is_err());
        assert!(sanitize_rel_path("/etc/passwd").is_err());
        assert!(sanitize_rel_path("C:\\Windows\\system32").is_err());
        assert_eq!(
            sanitize_rel_path("docs\\2026\\plan.pdf").unwrap(),
            "docs/2026/plan.pdf"
        );
    }

    #[test]
    fn control_frame_roundtrip() {
        let frame = ControlFrame::ChatText {
            msg_id: "m1".into(),
            ts_ms: 1_700_000_000_000,
            text: "你好 PineDrop".into(),
            reply_to: None,
        };
        let encoded = encode_frame(&frame, MAX_CTRL_FRAME_SIZE).unwrap();
        let len = u32::from_be_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]) as usize;
        assert_eq!(len, encoded.len() - 4);
        match decode_frame(&encoded[4..]).unwrap() {
            ControlFrame::ChatText { text, .. } => assert_eq!(text, "你好 PineDrop"),
            _ => panic!("unexpected frame variant"),
        }
    }

    #[test]
    fn hello_frame_roundtrip_carries_proto_version() {
        let frame = ControlFrame::Hello {
            endpoint_id: "peer-alpha".into(),
            nickname: "Alice-Win".into(),
            os: DeviceOs::Windows,
            ts_ms: 1_700_000_000_000,
            proto_version: PROTO_VERSION,
        };
        let encoded = encode_frame(&frame, MAX_CTRL_FRAME_SIZE).unwrap();
        match decode_frame(&encoded[4..]).unwrap() {
            ControlFrame::Hello {
                proto_version,
                nickname,
                ..
            } => {
                assert_eq!(proto_version, PROTO_VERSION);
                assert_eq!(nickname, "Alice-Win");
            }
            _ => panic!("unexpected frame variant"),
        }
    }

    #[test]
    fn file_stream_trailer_roundtrip() {
        let trailer = FileStreamTrailer { blake3: [7u8; 32] };
        let encoded = encode_file_trailer(&trailer).unwrap();
        let len = u32::from_be_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]) as usize;
        // The digest is a fixed-size array, so the body is exactly 32 bytes.
        assert_eq!(len, 32);
        assert_eq!(decode_file_trailer(&encoded[4..]).unwrap(), trailer);
        // A truncated or oversized body must be rejected rather than read as a digest.
        assert!(decode_file_trailer(&encoded[5..]).is_err());
        assert!(decode_file_trailer(&[0u8; 31]).is_err());
    }

    #[test]
    fn nudge_frame_roundtrip() {
        let frame = ControlFrame::Nudge {
            nudge_id: "n1".into(),
            ts_ms: 1_700_000_000_123,
        };
        let encoded = encode_frame(&frame, MAX_CTRL_FRAME_SIZE).unwrap();
        match decode_frame(&encoded[4..]).unwrap() {
            ControlFrame::Nudge { nudge_id, ts_ms } => {
                assert_eq!(nudge_id, "n1");
                assert_eq!(ts_ms, 1_700_000_000_123);
            }
            _ => panic!("unexpected frame variant"),
        }
    }

    #[test]
    fn presence_frame_roundtrip() {
        let frame = ControlFrame::PresenceUpdate {
            presence: UserPresence::Busy,
            status_text: "开会中".into(),
            ts_ms: 1_700_000_000_456,
        };
        let encoded = encode_frame(&frame, MAX_CTRL_FRAME_SIZE).unwrap();
        match decode_frame(&encoded[4..]).unwrap() {
            ControlFrame::PresenceUpdate {
                presence,
                status_text,
                ts_ms,
            } => {
                assert_eq!(presence, UserPresence::Busy);
                assert_eq!(status_text, "开会中");
                assert_eq!(ts_ms, 1_700_000_000_456);
            }
            _ => panic!("unexpected frame variant"),
        }
    }
}
