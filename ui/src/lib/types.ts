export type DeviceOs = 'windows' | 'macos' | 'linux' | 'unknown'

export type UserPresence = 'online' | 'busy' | 'away' | 'invisible'

export type TrustState =
  | 'discovered'
  | 'pendingoutgoing'
  | 'pendingincoming'
  | 'trusted'
  | 'blocked'

export type RelayModeConfig = 'lan_only' | 'hybrid' | 'relay_only'

export interface RelayConfig {
  mode: RelayModeConfig
  relay_urls: string[]
  auth_token: string | null
}

/** What local AI agents may do through `pinedrop mcp`. Shared by every profile on this machine. */
export interface McpPolicy {
  enabled: boolean
  allow_read: boolean
  allow_send_text: boolean
  allow_send_files: boolean
  allow_receive_files: boolean
  allow_manage: boolean
}

export interface McpPolicyStatus {
  policy: McpPolicy
  /** Best guess at the `pinedrop` CLI, or null when none was found on this machine. */
  server_binary: string | null
}

export interface LocalProfile {
  endpoint_id: string
  nickname: string
  os: DeviceOs
  fingerprint: string
  download_dir: string
  presence: UserPresence
  status_text: string
}

export interface PeerInfo {
  endpoint_id: string
  nickname: string
  os: DeviceOs
  ip_hint: string | null
  online: boolean
  trust_state: TrustState
  auto_accept_files: boolean
  last_seen_ms: number
  fingerprint: string
  presence: UserPresence
  status_text: string
}

export interface PairingChallenge {
  peer_id: string
  nickname: string
  sas_code: string
  incoming: boolean
  created_at_ms: number
}

export type AckStatus = 'sending' | 'sent' | 'delivered' | 'read' | 'failed'

export interface ChatMessage {
  msg_id: string
  peer_id: string
  incoming: boolean
  text: string
  ts_ms: number
  status: AckStatus
  reply_to?: string | null
  attachment?: {
    task_id: string
    name: string
    size: number
    item_count: number
    preview_url?: string
  }
  nudge?: {
    nudge_id: string
  }
}

export interface StoredTransfer {
  task_id: string
  peer_id: string
  direction: 'send' | 'receive'
  file_name: string
  item_count: number
  bytes_done: number
  total_bytes: number
  status: TransferStatus
  saved_path: string | null
  updated_at_ms: number
}

export interface ScreenshotCaptureResult {
  file_name: string
  path: string
  size: number
  preview_data_url: string
}

export type TransferStatus =
  | 'offered'
  | 'pending'
  | 'transferring'
  | 'paused'
  | 'verifying'
  | 'completed'
  | 'rejected'
  | 'cancelled'
  | 'failed'

export interface TransferTask {
  task_id: string
  peer_id: string
  peer_name: string
  direction: 'send' | 'receive'
  file_name: string
  item_count: number
  bytes_done: number
  total_bytes: number
  speed_bps: number
  status: TransferStatus
  created_at_ms: number
  saved_path?: string | null
}
