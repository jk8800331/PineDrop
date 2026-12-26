import { Channel, invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  AckStatus,
  ChatMessage,
  LocalProfile,
  PairingChallenge,
  PeerInfo,
  ScreenshotCaptureResult,
  StoredTransfer,
  TransferStatus,
  TrustState,
  UserPresence,
} from './types'
import {
  DEFAULT_NUDGE_SHORTCUT,
  DEFAULT_SCREENSHOT_SHORTCUT,
  DEFAULT_SEND_SHORTCUT,
  type SendShortcutMode,
} from './shortcuts'

export const isTauriRuntime = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export interface TransferProgressPayload {
  task_id: string
  peer_id: string
  file_name: string
  direction: 'send' | 'receive'
  bytes_done: number
  total_bytes: number
  speed_bps: number
  status: TransferStatus
  saved_path?: string | null
}

export interface WebDropStatus {
  running: boolean
  url: string | null
  port: number | null
  token: string | null
  selected_ip: string | null
}

export interface LocalIpOption {
  ip: string
  interface_name: string
  is_virtual: boolean
  has_gateway: boolean
  is_recommended: boolean
}

export type CoreEvent =
  | { type: 'peer_discovered'; payload: PeerInfo }
  | { type: 'peer_updated'; payload: PeerInfo }
  | { type: 'peer_offline'; payload: { endpoint_id: string } }
  | { type: 'lan_access_blocked'; payload: { reason: string } }
  | { type: 'lan_access_restored'; payload: null }
  | { type: 'pair_requested'; payload: PairingChallenge }
  | { type: 'pair_updated'; payload: { endpoint_id: string; trust_state: TrustState } }
  | { type: 'message_received'; payload: ChatMessage }
  | { type: 'message_ack'; payload: { msg_id: string; peer_id: string; status: AckStatus } }
  | {
      type: 'transfer_offered'
      payload: {
        task_id: string
        peer_id: string
        peer_name: string
        file_name: string
        item_count: number
        total_bytes: number
        direction: 'send' | 'receive'
      }
    }
  | {
      type: 'nudge_received'
      payload: {
        nudge_id: string
        peer_id: string
        peer_name: string
        ts_ms: number
      }
    }

export async function ipcGetProfile(): Promise<LocalProfile> {
  if (isTauriRuntime()) {
    return invoke<LocalProfile>('get_profile')
  }
  return {
    endpoint_id: 'lan-local-demo-8f31',
    nickname: '设计部-Win工作站',
    os: 'windows',
    fingerprint: 'A84F-21C9',
    download_dir: 'D:\\Downloads\\PineDrop',
    presence: 'online',
    status_text: '在线，随时接收文件',
  }
}

export async function ipcGetAppVersion(): Promise<string | null> {
  if (!isTauriRuntime()) return null
  try {
    return await invoke<string>('get_app_version')
  } catch {
    return null
  }
}

export async function ipcUpdateNickname(nickname: string): Promise<LocalProfile> {
  if (isTauriRuntime()) {
    return invoke<LocalProfile>('update_nickname', { nickname })
  }
  const base = await ipcGetProfile()
  return { ...base, nickname }
}

export async function ipcUpdatePresence(
  presence: UserPresence,
  statusText: string,
): Promise<LocalProfile> {
  if (isTauriRuntime()) {
    return invoke<LocalProfile>('update_presence', { presence, statusText })
  }
  const base = await ipcGetProfile()
  return { ...base, presence, status_text: statusText }
}

export async function ipcListPeers(): Promise<PeerInfo[]> {
  if (isTauriRuntime()) {
    return invoke<PeerInfo[]>('list_peers')
  }
  const now = Date.now()
  return [
    {
      endpoint_id: 'peer-mac-studio',
      nickname: '林工的 MacBook Pro',
      os: 'macos',
      ip_hint: '192.168.1.24',
      online: true,
      trust_state: 'trusted',
      auto_accept_files: true,
      last_seen_ms: now - 4_000,
      fingerprint: '4C91-E7B2',
      presence: 'online',
      status_text: '改版评审中，欢迎发文件',
    },
    {
      endpoint_id: 'peer-win-laptop',
      nickname: '产品组-ThinkPad',
      os: 'windows',
      ip_hint: '192.168.1.38',
      online: true,
      trust_state: 'trusted',
      auto_accept_files: false,
      last_seen_ms: now - 15_000,
      fingerprint: '9F02-64D1',
      presence: 'busy',
      status_text: '开会中，稍后回复',
    },
    {
      endpoint_id: 'peer-mac-mini',
      nickname: 'Mac mini 剪辑机',
      os: 'macos',
      ip_hint: '192.168.1.51',
      online: true,
      trust_state: 'discovered',
      auto_accept_files: false,
      last_seen_ms: now - 2_000,
      fingerprint: '7B3A-118E',
      presence: 'away',
      status_text: '渲染视频中',
    },
    {
      endpoint_id: 'peer-win-test',
      nickname: '测试机-Win11',
      os: 'windows',
      ip_hint: '192.168.1.72',
      online: false,
      trust_state: 'trusted',
      auto_accept_files: false,
      last_seen_ms: now - 3600_000,
      fingerprint: '2D66-C095',
      presence: 'online',
      status_text: '',
    },
  ]
}

export async function ipcRefreshPeers(): Promise<PeerInfo[]> {
  if (isTauriRuntime()) {
    return invoke<PeerInfo[]>('refresh_peers')
  }
  return ipcListPeers()
}

export async function ipcRequestPair(peer: PeerInfo): Promise<PairingChallenge> {
  if (isTauriRuntime()) {
    return invoke<PairingChallenge>('request_pair', { peerId: peer.endpoint_id })
  }
  const digits = Array.from(peer.endpoint_id)
    .reduce((acc, ch) => (acc * 31 + ch.charCodeAt(0)) % 1_000_000, 123456)
    .toString()
    .padStart(6, '0')
  return {
    peer_id: peer.endpoint_id,
    nickname: peer.nickname,
    sas_code: digits,
    incoming: false,
    created_at_ms: Date.now(),
  }
}

export async function ipcRespondPair(peerId: string, accept: boolean): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('respond_pair', { peerId, accept })
  }
}

export async function ipcListMessages(peerId: string): Promise<ChatMessage[]> {
  if (isTauriRuntime()) {
    return invoke<ChatMessage[]>('list_messages', { peerId })
  }
  const now = Date.now()
  if (peerId === 'peer-mac-studio') {
    return [
      {
        msg_id: 'm1',
        peer_id: peerId,
        incoming: true,
        text: '刚导出了最新版 UI 规范和图标包，局域网直连发你。',
        ts_ms: now - 600_000,
        status: 'read',
      },
      {
        msg_id: 'm2',
        peer_id: peerId,
        incoming: true,
        text: 'design-tokens-v3.zip',
        ts_ms: now - 580_000,
        status: 'read',
        attachment: {
          task_id: 'task-demo-1',
          name: 'design-tokens-v3.zip',
          size: 48 * 1024 * 1024,
          item_count: 1,
        },
      },
      {
        msg_id: 'm3',
        peer_id: peerId,
        incoming: false,
        text: '收到，速度跑满千兆了，比网盘快太多',
        ts_ms: now - 520_000,
        status: 'read',
        reply_to: 'm1',
      },
      {
        msg_id: 'nudge-demo-1',
        peer_id: peerId,
        incoming: true,
        text: '[[PINEDROP_NUDGE]]{"nudge_id":"demo-1"}',
        ts_ms: now - 300_000,
        status: 'delivered',
        nudge: { nudge_id: 'demo-1' },
      },
    ]
  }
  return [
    {
      msg_id: `intro-${peerId}`,
      peer_id: peerId,
      incoming: true,
      text: '已处于同一局域网，点击发送消息或直接把文件拖进窗口即可直连传输。',
      ts_ms: now - 120_000,
      status: 'delivered',
    },
  ]
}

export async function ipcSendText(
  peerId: string,
  text: string,
  replyTo?: string | null,
): Promise<ChatMessage> {
  if (isTauriRuntime()) {
    return invoke<ChatMessage>('send_text', { peerId, text, replyTo: replyTo ?? null })
  }
  return {
    msg_id: `msg-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`,
    peer_id: peerId,
    incoming: false,
    text,
    ts_ms: Date.now(),
    status: 'delivered',
    reply_to: replyTo ?? null,
  }
}

export async function ipcSendNudge(peerId: string): Promise<ChatMessage> {
  if (isTauriRuntime()) {
    return invoke<ChatMessage>('send_nudge', { peerId })
  }
  const nudgeId = `demo-${Date.now()}`
  return {
    msg_id: `nudge-${nudgeId}`,
    peer_id: peerId,
    incoming: false,
    text: `[[PINEDROP_NUDGE]]{"nudge_id":"${nudgeId}"}`,
    ts_ms: Date.now(),
    status: 'delivered',
    nudge: { nudge_id: nudgeId },
  }
}

export async function ipcListTransfers(
  peerId?: string | null,
  limit = 200,
  includeCleared = false,
): Promise<StoredTransfer[]> {
  if (isTauriRuntime()) {
    return invoke<StoredTransfer[]>('list_transfers', {
      peerId: peerId ?? null,
      limit,
      includeCleared,
    })
  }
  return [
    {
      task_id: 'task-demo-1',
      peer_id: 'peer-mac-studio',
      direction: 'receive',
      file_name: 'design-tokens-v3.zip',
      item_count: 1,
      bytes_done: 48 * 1024 * 1024,
      total_bytes: 48 * 1024 * 1024,
      status: 'completed',
      saved_path: 'D:\\Downloads\\PineDrop\\design-tokens-v3.zip',
      updated_at_ms: Date.now() - 580_000,
    },
  ]
}

/** Hide finished transfers from the queue for good; the records stay for chat attachments. */
export async function ipcClearTransfersFromQueue(taskIds: string[]): Promise<number> {
  if (isTauriRuntime()) {
    return invoke<number>('clear_transfers_from_queue', { taskIds })
  }
  return taskIds.length
}

export async function ipcTriggerWindowShake(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('trigger_window_shake')
  }
}

export async function ipcReadImagePreview(path: string): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>('read_image_preview', { path })
  }
  return null
}

export async function ipcCaptureScreenshot(
  hideWindow = true,
): Promise<ScreenshotCaptureResult | null> {
  if (isTauriRuntime()) {
    return invoke<ScreenshotCaptureResult | null>('capture_screenshot', { hideWindow })
  }
  return null
}

export async function ipcPickFiles(): Promise<string[]> {
  if (isTauriRuntime()) {
    return invoke<string[]>('pick_files')
  }
  return []
}

export async function ipcPickFolderToSend(): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>('pick_folder_to_send')
  }
  return null
}

export async function ipcSendFiles(
  peerId: string,
  paths: string[],
): Promise<TransferProgressPayload> {
  return invoke<TransferProgressPayload>('send_files', { peerId, paths })
}

export async function ipcSendClipboardImage(
  peerId: string,
  fileName: string,
  bytes: Uint8Array,
): Promise<TransferProgressPayload> {
  return invoke<TransferProgressPayload>('send_clipboard_image', {
    peerId,
    fileName,
    bytes: Array.from(bytes),
  })
}

export async function ipcAcceptTransfer(taskId: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('accept_transfer', { taskId })
  }
}

export async function ipcRejectTransfer(taskId: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('reject_transfer', { taskId })
  }
}

export async function ipcCancelTransfer(taskId: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('cancel_transfer', { taskId })
  }
}

export interface DownloadDirChangeResult {
  download_dir: string
  migrated_files: number
  migrated_bytes: number
  skipped_files: number
}

export async function ipcPickDownloadDir(): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>('pick_download_dir')
  }
  return null
}

export async function ipcChangeDownloadDir(
  newDir: string,
  migrateExisting: boolean,
): Promise<DownloadDirChangeResult> {
  if (isTauriRuntime()) {
    return invoke<DownloadDirChangeResult>('change_download_dir', {
      newDir,
      migrateExisting,
    })
  }
  return {
    download_dir: newDir,
    migrated_files: migrateExisting ? 1 : 0,
    migrated_bytes: migrateExisting ? 48 * 1024 * 1024 : 0,
    skipped_files: 0,
  }
}

export interface UserPreferences {
  auto_accept_from_trusted: boolean
  notify_enabled: boolean
  sound_enabled: boolean
  nudge_enabled: boolean
  start_minimized: boolean
  bandwidth_limit_mbps: number
  send_shortcut: SendShortcutMode
  screenshot_shortcut: string
  nudge_shortcut: string
}

const PREFS_STORAGE_KEY = 'pinedrop-preview-prefs'

export async function ipcGetPreferences(): Promise<UserPreferences> {
  if (isTauriRuntime()) {
    return invoke<UserPreferences>('get_preferences')
  }
  const defaults: UserPreferences = {
    auto_accept_from_trusted: false,
    notify_enabled: true,
    sound_enabled: true,
    nudge_enabled: true,
    start_minimized: false,
    bandwidth_limit_mbps: 0,
    send_shortcut: DEFAULT_SEND_SHORTCUT,
    screenshot_shortcut: DEFAULT_SCREENSHOT_SHORTCUT,
    nudge_shortcut: DEFAULT_NUDGE_SHORTCUT,
  }
  if (typeof window !== 'undefined') {
    try {
      const raw = window.localStorage.getItem(PREFS_STORAGE_KEY)
      if (raw) {
        return { ...defaults, ...(JSON.parse(raw) as Partial<UserPreferences>) }
      }
    } catch {
      // ignore invalid cached prefs
    }
  }
  return defaults
}

export async function ipcListLocalIps(): Promise<LocalIpOption[]> {
  if (isTauriRuntime()) {
    return invoke<LocalIpOption[]>('list_local_ips')
  }
  return [
    {
      ip: '192.168.1.143',
      interface_name: '以太网',
      is_virtual: false,
      has_gateway: true,
      is_recommended: true,
    },
    {
      ip: '192.168.1.121',
      interface_name: 'WLAN',
      is_virtual: false,
      has_gateway: false,
      is_recommended: false,
    },
    {
      ip: '192.168.56.1',
      interface_name: 'VirtualBox Host-Only Network',
      is_virtual: true,
      has_gateway: false,
      is_recommended: false,
    },
    {
      ip: '198.18.0.1',
      interface_name: 'Mihomo',
      is_virtual: true,
      has_gateway: true,
      is_recommended: false,
    },
  ]
}

export async function ipcGetDirectConnectUri(ip?: string): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>('get_direct_connect_uri', { ip: ip ?? null })
  }
  const host = ip || '192.168.1.143'
  return `lan-local-demo-8f31@${host}:50066`
}

export async function ipcManualConnect(target: string, nicknameHint?: string): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>('manual_connect', { target, nicknameHint: nicknameHint ?? null })
  }
  return `probe:${target}`
}

export async function ipcSearchMessages(peerId: string, query: string): Promise<ChatMessage[]> {
  if (isTauriRuntime()) {
    return invoke<ChatMessage[]>('search_messages', { peerId, query })
  }
  const q = query.trim().toLowerCase()
  const list = await ipcListMessages(peerId)
  return list.filter((m) => m.text.toLowerCase().includes(q))
}

export async function ipcClearMessages(peerId: string): Promise<number> {
  if (isTauriRuntime()) {
    return invoke<number>('clear_messages', { peerId })
  }
  return 0
}

export async function ipcBroadcastText(peerIds: string[], text: string): Promise<ChatMessage[]> {
  if (isTauriRuntime()) {
    return invoke<ChatMessage[]>('broadcast_text', { peerIds, text })
  }
  return peerIds.map((pid) => ({
    msg_id: `bc-${Date.now()}-${pid}`,
    peer_id: pid,
    incoming: false,
    text,
    ts_ms: Date.now(),
    status: 'delivered',
  }))
}

export async function ipcPauseTransfer(taskId: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('pause_transfer', { taskId })
  }
}

export async function ipcResumeTransfer(taskId: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('resume_transfer', { taskId })
  }
}

export async function ipcOpenFile(path: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('open_file', { path })
  }
}

export async function ipcRevealInFolder(path: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('reveal_in_folder', { path })
  }
}

export async function ipcGetRelayConfig(): Promise<import('./types').RelayConfig> {
  if (isTauriRuntime()) {
    return invoke('get_relay_config')
  }
  return { mode: 'lan_only', relay_urls: [], auth_token: null }
}

export async function ipcSetRelayConfig(
  relay: import('./types').RelayConfig,
): Promise<import('./types').RelayConfig> {
  if (isTauriRuntime()) {
    return invoke('set_relay_config', { relay })
  }
  return relay
}

const MCP_POLICY_STORAGE_KEY = 'pinedrop-preview-mcp-policy'

const DEFAULT_MCP_POLICY: import('./types').McpPolicy = {
  enabled: true,
  allow_read: true,
  allow_send_text: true,
  allow_send_files: true,
  allow_receive_files: true,
  allow_manage: true,
}

export async function ipcGetMcpPolicy(): Promise<import('./types').McpPolicyStatus> {
  if (isTauriRuntime()) {
    return invoke('get_mcp_policy')
  }
  let policy = DEFAULT_MCP_POLICY
  if (typeof window !== 'undefined') {
    try {
      const raw = window.localStorage.getItem(MCP_POLICY_STORAGE_KEY)
      if (raw) policy = { ...DEFAULT_MCP_POLICY, ...(JSON.parse(raw) as Partial<typeof policy>) }
    } catch {
      // ignore invalid cached policy
    }
  }
  return { policy, server_binary: null }
}

export async function ipcSetMcpPolicy(
  policy: import('./types').McpPolicy,
): Promise<import('./types').McpPolicyStatus> {
  if (isTauriRuntime()) {
    return invoke('set_mcp_policy', { policy })
  }
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(MCP_POLICY_STORAGE_KEY, JSON.stringify(policy))
    } catch {
      // ignore storage quota errors
    }
  }
  return { policy, server_binary: null }
}

export async function ipcGetAutostartEnabled(): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>('get_autostart_enabled')
  }
  return false
}

export async function ipcSetAutostartEnabled(enabled: boolean): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>('set_autostart_enabled', { enabled })
  }
  return enabled
}

export async function ipcSetTrayUnreadCount(count: number): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('set_tray_unread_count', { count })
  }
}

export async function ipcWebDropStatus(): Promise<WebDropStatus> {
  if (isTauriRuntime()) {
    return invoke<WebDropStatus>('webdrop_status')
  }
  return { running: false, url: null, port: null, token: null, selected_ip: null }
}

export async function ipcStartWebDrop(ip?: string): Promise<WebDropStatus> {
  if (isTauriRuntime()) {
    return invoke<WebDropStatus>('start_webdrop', { ip: ip ?? null })
  }
  const host = ip || '192.168.1.143'
  return {
    running: true,
    url: `http://${host}:48291/?t=demo1234`,
    port: 48291,
    token: 'demo1234',
    selected_ip: host,
  }
}

export async function ipcSetWebDropIp(ip: string): Promise<WebDropStatus> {
  if (isTauriRuntime()) {
    return invoke<WebDropStatus>('set_webdrop_ip', { ip })
  }
  return {
    running: true,
    url: `http://${ip}:48291/?t=demo1234`,
    port: 48291,
    token: 'demo1234',
    selected_ip: ip,
  }
}

export async function ipcStopWebDrop(): Promise<WebDropStatus> {
  if (isTauriRuntime()) {
    return invoke<WebDropStatus>('stop_webdrop')
  }
  return { running: false, url: null, port: null, token: null, selected_ip: null }
}

export async function ipcSetPreferences(prefs: UserPreferences): Promise<UserPreferences> {
  if (isTauriRuntime()) {
    return invoke<UserPreferences>('set_preferences', { prefs })
  }
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs))
    } catch {
      // ignore storage quota errors
    }
  }
  return prefs
}

export async function ipcSendTestNotification(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('send_test_notification')
  }
}

export async function ipcSetAutoAcceptFromTrusted(enabled: boolean): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('set_auto_accept_from_trusted', { enabled })
  }
}

export async function ipcOpenDownloadDir(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke('open_download_dir')
  }
}

export async function ipcSubscribeCoreEvents(
  handler: (event: CoreEvent) => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null
  return listen<CoreEvent>('core-event', (e) => {
    handler(e.payload)
  })
}

export async function ipcSubscribeTransferProgress(
  handler: (payload: TransferProgressPayload) => void,
): Promise<void> {
  if (!isTauriRuntime()) return
  const channel = new Channel<TransferProgressPayload>()
  channel.onmessage = handler
  await invoke('subscribe_transfer_progress', { onProgress: channel })
}
