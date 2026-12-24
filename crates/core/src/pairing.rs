use lan_im_proto::derive_sas_code;
use serde::{Deserialize, Serialize};

/// Pending or confirmed pairing session presented to the UI for SAS verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingChallenge {
    pub peer_id: String,
    pub nickname: String,
    pub sas_code: String,
    pub incoming: bool,
    pub created_at_ms: i64,
}

impl PairingChallenge {
    pub fn new(
        local_id: &str,
        peer_id: String,
        nickname: String,
        incoming: bool,
        now_ms: i64,
    ) -> Self {
        let sas_code = derive_sas_code(local_id, &peer_id);
        Self {
            peer_id,
            nickname,
            sas_code,
            incoming,
            created_at_ms: now_ms,
        }
    }
}
