import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { locale, setLocale, t } from '@/lib/i18n'
import {
  ipcAcceptTransfer,
  ipcBroadcastText,
  ipcCancelTransfer,
  ipcCaptureScreenshot,
  ipcChangeDownloadDir,
  ipcClearMessages,
  ipcClearTransfersFromQueue,
  ipcGetAppVersion,
  ipcGetAutostartEnabled,
  ipcGetDirectConnectUri,
  ipcGetMcpPolicy,
  ipcGetPreferences,
  ipcGetProfile,
  ipcGetRelayConfig,
  ipcListLocalIps,
  ipcListMessages,
  ipcListPeers,
  ipcListTransfers,
  ipcManualConnect,
  ipcOpenDownloadDir,
  ipcOpenFile,
  ipcPauseTransfer,
  ipcPickDownloadDir,
  ipcPickFiles,
  ipcPickFolderToSend,
  ipcReadImagePreview,
  ipcRefreshPeers,
  ipcRejectTransfer,
  ipcRequestPair,
  ipcRespondPair,
  ipcResumeTransfer,
  ipcRevealInFolder,
  ipcSearchMessages,
  ipcSendClipboardImage,
  ipcSendFiles,
  ipcSendNudge,
  ipcSendTestNotification,
  ipcSendText,
  ipcSetAutoAcceptFromTrusted,
  ipcSetAutostartEnabled,
  ipcSetMcpPolicy,
  ipcSetPreferences,
  ipcSetRelayConfig,
  ipcSetTrayUnreadCount,
  ipcSetWebDropIp,
  ipcStartWebDrop,
  ipcStopWebDrop,
  ipcSubscribeCoreEvents,
  ipcSubscribeTransferProgress,
  ipcTriggerWindowShake,
  ipcUpdateNickname,
  ipcUpdatePresence,
  ipcWebDropStatus,
  isTauriRuntime,
  type CoreEvent,
  type DownloadDirChangeResult,
  type LocalIpOption,
  type TransferProgressPayload,
  type UserPreferences,
  type WebDropStatus,
} from '@/lib/ipc'
import {
  DEFAULT_NUDGE_SHORTCUT,
  DEFAULT_SCREENSHOT_SHORTCUT,
  DEFAULT_SEND_SHORTCUT,
  type SendShortcutMode,
} from '@/lib/shortcuts'
import {
  playMessageSound,
  playNudgeSound,
  playPairSound,
  playTransferCompleteSound,
  playTransferOfferSound,
} from '@/lib/sound'
import type {
  ChatMessage,
  LocalProfile,
  McpPolicy,
  McpPolicyStatus,
  PairingChallenge,
  PeerInfo,
  RelayConfig,
  ScreenshotCaptureResult,
  StoredTransfer,
  TransferTask,
  UserPresence,
} from '@/lib/types'

const FILE_MSG_PREFIX = '[[PINEDROP_FILE]]'
const NUDGE_MSG_PREFIX = '[[PINEDROP_NUDGE]]'
const THEME_STORAGE_KEY = 'pinedrop-theme'

// The saved choice wins; until the user picks one the app follows the system preference.
function detectInitialTheme(): 'light' | 'dark' {
  if (typeof window === 'undefined') return 'light'
  const saved = window.localStorage.getItem(THEME_STORAGE_KEY)
  if (saved === 'light' || saved === 'dark') return saved
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
}

export function isImageFileName(name: string): boolean {
  return /\.(png|jpe?g|gif|webp|bmp)$/i.test(name)
}

function hydrateMessage(msg: ChatMessage): ChatMessage {
  if (!msg.attachment && msg.text.startsWith(FILE_MSG_PREFIX)) {
    try {
      const parsed = JSON.parse(msg.text.slice(FILE_MSG_PREFIX.length)) as {
        task_id: string
        name: string
        size: number
        item_count: number
      }
      return {
        ...msg,
        text: parsed.name,
        attachment: {
          task_id: parsed.task_id,
          name: parsed.name,
          size: parsed.size,
          item_count: parsed.item_count || 1,
        },
      }
    } catch {
      return msg
    }
  }
  if (!msg.nudge && msg.text.startsWith(NUDGE_MSG_PREFIX)) {
    try {
      const parsed = JSON.parse(msg.text.slice(NUDGE_MSG_PREFIX.length)) as {
        nudge_id: string
      }
      return {
        ...msg,
        nudge: {
          nudge_id: parsed.nudge_id,
        },
      }
    } catch {
      return msg
    }
  }
  return msg
}

export const useAppStore = defineStore('app', () => {
  const ready = ref(false)
  const inTauri = ref(isTauriRuntime())
  const appVersion = ref<string | null>(null)
  const theme = ref<'light' | 'dark'>(detectInitialTheme())

  const profile = ref<LocalProfile>({
    endpoint_id: '',
    nickname: '…',
    os: 'windows',
    fingerprint: '----',
    download_dir: '',
    presence: 'online',
    status_text: '',
  })

  const autoAcceptFromTrusted = ref(false)
  const notifyEnabled = ref(true)
  const soundEnabled = ref(true)
  const nudgeEnabled = ref(true)
  const startMinimized = ref(false)
  const bandwidthLimitMbps = ref(0)
  const sendShortcut = ref<SendShortcutMode>(DEFAULT_SEND_SHORTCUT)
  const screenshotShortcut = ref(DEFAULT_SCREENSHOT_SHORTCUT)
  const nudgeShortcut = ref(DEFAULT_NUDGE_SHORTCUT)
  const autostartEnabled = ref(false)
  const relayConfig = ref<RelayConfig>({
    mode: 'lan_only',
    relay_urls: [],
    auth_token: null,
  })
  const mcpPolicy = ref<McpPolicyStatus>({
    policy: {
      enabled: true,
      allow_read: true,
      allow_send_text: true,
      allow_send_files: true,
      allow_receive_files: true,
      allow_manage: true,
    },
    server_binary: null,
  })

  const peers = ref<PeerInfo[]>([])
  const refreshingPeers = ref(false)
  const searchQuery = ref('')
  const selectedPeerId = ref<string | null>(null)
  const messagesByPeer = ref<Record<string, ChatMessage[]>>({})
  const unreadByPeer = ref<Record<string, number>>({})
  const transfers = ref<TransferTask[]>([])
  const transferRecordsByTaskId = ref<Record<string, StoredTransfer>>({})
  const imagePreviews = ref<Record<string, string>>({})
  const previewPending = new Set<string>()
  const isShaking = ref(false)
  const nudgeCooldownByPeer = ref<Record<string, number>>({})
  const toastMessage = ref<{ type: 'info' | 'error'; text: string } | null>(null)
  let toastTimer: number | null = null
  const stagedScreenshot = ref<ScreenshotCaptureResult | null>(null)
  const editingScreenshot = ref<ScreenshotCaptureResult | null>(null)
  const capturingScreenshot = ref(false)
  const screenshotHideWindow = ref(true)
  const replyingTo = ref<ChatMessage | null>(null)
  const profileDialogTarget = ref<'self' | string | null>(null)
  const webdropStatus = ref<WebDropStatus>({
    running: false,
    url: null,
    port: null,
    token: null,
    selected_ip: null,
  })
  const localIps = ref<LocalIpOption[]>([])
  const LOCAL_IP_STORAGE_KEY = 'pinedrop-local-ip'
  const selectedLocalIp = ref(
    typeof window !== 'undefined' ? (window.localStorage.getItem(LOCAL_IP_STORAGE_KEY) ?? '') : '',
  )

  const transferDrawerOpen = ref(true)
  const settingsOpen = ref(false)
  const toolsOpen = ref(false)
  const toolsTab = ref<'qr' | 'broadcast' | 'manual'>('qr')
  const activeChallenge = ref<PairingChallenge | null>(null)

  const filteredPeers = computed(() => {
    const q = searchQuery.value.trim().toLowerCase()
    if (!q) return peers.value
    return peers.value.filter(
      (p) =>
        p.nickname.toLowerCase().includes(q) ||
        (p.ip_hint ?? '').toLowerCase().includes(q) ||
        p.fingerprint.toLowerCase().includes(q),
    )
  })

  const trustedPeers = computed(() =>
    filteredPeers.value.filter((p) => p.trust_state === 'trusted'),
  )

  const discoveredPeers = computed(() =>
    filteredPeers.value.filter((p) => p.trust_state !== 'trusted'),
  )

  const selectedPeer = computed(
    () => peers.value.find((p) => p.endpoint_id === selectedPeerId.value) ?? null,
  )

  const activeMessages = computed(() =>
    selectedPeerId.value ? messagesByPeer.value[selectedPeerId.value] ?? [] : [],
  )

  const activeTransferCount = computed(
    () =>
      transfers.value.filter(
        (t) =>
          t.status === 'transferring' ||
          t.status === 'offered' ||
          t.status === 'pending' ||
          t.status === 'paused',
      ).length,
  )

  const totalUnread = computed(() =>
    Object.values(unreadByPeer.value).reduce((sum, n) => sum + n, 0),
  )

  function syncTrayUnread() {
    void ipcSetTrayUnreadCount(totalUnread.value)
  }

  function applyTheme(next: 'light' | 'dark') {
    theme.value = next
    document.documentElement.classList.toggle('dark', next === 'dark')
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(THEME_STORAGE_KEY, next)
    }
  }

  function toggleTheme() {
    applyTheme(theme.value === 'dark' ? 'light' : 'dark')
  }

  function openTools(tab: 'qr' | 'broadcast' | 'manual' = 'qr') {
    toolsTab.value = tab
    toolsOpen.value = true
  }

  function upsertPeer(incoming: PeerInfo) {
    const idx = peers.value.findIndex((p) => p.endpoint_id === incoming.endpoint_id)
    if (idx >= 0) {
      peers.value[idx] = incoming
    } else {
      peers.value.push(incoming)
      if (!selectedPeerId.value) {
        void selectPeer(incoming.endpoint_id)
      }
    }
  }

  function showToast(text: string, type: 'info' | 'error' = 'info', durationMs = 3000) {
    toastMessage.value = { type, text }
    if (toastTimer !== null) {
      window.clearTimeout(toastTimer)
    }
    toastTimer = window.setTimeout(() => {
      toastMessage.value = null
      toastTimer = null
    }, durationMs)
  }

  function triggerShakeVisual() {
    isShaking.value = false
    window.requestAnimationFrame(() => {
      isShaking.value = true
      window.setTimeout(() => {
        isShaking.value = false
      }, 520)
    })
  }

  function handleCoreEvent(event: CoreEvent) {
    switch (event.type) {
      case 'peer_discovered':
      case 'peer_updated':
        upsertPeer(event.payload)
        break
      case 'peer_offline': {
        const peer = peers.value.find((p) => p.endpoint_id === event.payload.endpoint_id)
        if (peer) peer.online = false
        break
      }
      case 'lan_access_blocked':
        showToast(t('lanAccessBlocked', { reason: event.payload.reason }), 'error', 12000)
        break
      case 'lan_access_restored':
        showToast(t('lanAccessRestored'), 'info', 4000)
        break
      case 'pair_requested':
        activeChallenge.value = event.payload
        if (soundEnabled.value) playPairSound()
        break
      case 'pair_updated': {
        const peer = peers.value.find((p) => p.endpoint_id === event.payload.endpoint_id)
        if (peer) peer.trust_state = event.payload.trust_state
        break
      }
      case 'message_received': {
        const msg = hydrateMessage(event.payload)
        const isFileMarker = event.payload.text.startsWith(FILE_MSG_PREFIX)
        const isNudgeMarker = event.payload.text.startsWith(NUDGE_MSG_PREFIX)
        if (!messagesByPeer.value[msg.peer_id]) {
          messagesByPeer.value[msg.peer_id] = []
        }
        if (!messagesByPeer.value[msg.peer_id].some((m) => m.msg_id === msg.msg_id)) {
          messagesByPeer.value[msg.peer_id].push(msg)
          if (msg.incoming && msg.peer_id !== selectedPeerId.value && !isFileMarker) {
            unreadByPeer.value[msg.peer_id] = (unreadByPeer.value[msg.peer_id] ?? 0) + 1
            syncTrayUnread()
          }
          if (msg.incoming && !isFileMarker && !isNudgeMarker && soundEnabled.value) {
            playMessageSound()
          }
        }
        break
      }
      case 'message_ack': {
        const list = messagesByPeer.value[event.payload.peer_id]
        const found = list?.find((m) => m.msg_id === event.payload.msg_id)
        if (found) found.status = event.payload.status
        break
      }
      case 'transfer_offered': {
        const p = event.payload
        transferRecordsByTaskId.value[p.task_id] = {
          task_id: p.task_id,
          peer_id: p.peer_id,
          direction: p.direction,
          file_name: p.file_name,
          item_count: p.item_count,
          bytes_done: 0,
          total_bytes: p.total_bytes,
          status: 'offered',
          saved_path: null,
          updated_at_ms: Date.now(),
        }
        if (!transfers.value.some((tr) => tr.task_id === p.task_id)) {
          transfers.value.unshift({
            task_id: p.task_id,
            peer_id: p.peer_id,
            peer_name: p.peer_name,
            direction: p.direction,
            file_name: p.file_name,
            item_count: p.item_count,
            bytes_done: 0,
            total_bytes: p.total_bytes,
            speed_bps: 0,
            status: 'offered',
            created_at_ms: Date.now(),
          })
          transferDrawerOpen.value = true
          if (soundEnabled.value) playTransferOfferSound()
        }
        break
      }
      case 'nudge_received': {
        const p = event.payload
        if (nudgeEnabled.value) {
          triggerShakeVisual()
        }
        if (soundEnabled.value) {
          playNudgeSound()
        }
        showToast(t('nudgeToast', { name: p.peer_name }), 'info', 3500)
        break
      }
    }
  }

  function handleTransferProgress(p: TransferProgressPayload) {
    const prevRec = transferRecordsByTaskId.value[p.task_id]
    transferRecordsByTaskId.value[p.task_id] = {
      task_id: p.task_id,
      peer_id: p.peer_id,
      direction: p.direction,
      file_name: p.file_name,
      item_count: prevRec?.item_count ?? 1,
      bytes_done: p.bytes_done > 0 || p.status !== 'paused' ? p.bytes_done : (prevRec?.bytes_done ?? 0),
      total_bytes: p.total_bytes,
      status: p.status,
      saved_path: p.saved_path ?? prevRec?.saved_path ?? null,
      updated_at_ms: Date.now(),
    }
    if (p.saved_path && isImageFileName(p.file_name) && p.status === 'completed') {
      void loadImagePreview(p.saved_path)
    }

    const existing = transfers.value.find((tr) => tr.task_id === p.task_id)
    if (existing) {
      const justFinished = existing.status !== 'completed' && p.status === 'completed'
      if (p.bytes_done > 0 || p.status !== 'paused') {
        existing.bytes_done = p.bytes_done
      }
      existing.total_bytes = p.total_bytes
      existing.speed_bps = p.speed_bps
      existing.status = p.status
      if (p.saved_path) existing.saved_path = p.saved_path
      if (justFinished && soundEnabled.value) {
        playTransferCompleteSound()
      }
    } else {
      const peerName =
        p.peer_id === 'webdrop-mobile'
          ? 'Mobile QR'
          : (peers.value.find((peer) => peer.endpoint_id === p.peer_id)?.nickname ??
            t('defaultPeerName'))
      transfers.value.unshift({
        task_id: p.task_id,
        peer_id: p.peer_id,
        peer_name: peerName,
        direction: p.direction,
        file_name: p.file_name,
        item_count: 1,
        bytes_done: p.bytes_done,
        total_bytes: p.total_bytes,
        speed_bps: p.speed_bps,
        status: p.status,
        created_at_ms: Date.now(),
        saved_path: p.saved_path ?? null,
      })
      transferDrawerOpen.value = true
      if (p.status === 'completed' && soundEnabled.value) {
        playTransferCompleteSound()
      }
    }
  }

  async function init() {
    setLocale(locale.value)
    applyTheme(theme.value)
    profile.value = await ipcGetProfile()
    appVersion.value = await ipcGetAppVersion()
    const prefs = await ipcGetPreferences()
    autoAcceptFromTrusted.value = prefs.auto_accept_from_trusted
    notifyEnabled.value = prefs.notify_enabled
    soundEnabled.value = prefs.sound_enabled
    nudgeEnabled.value = prefs.nudge_enabled
    startMinimized.value = prefs.start_minimized
    bandwidthLimitMbps.value = prefs.bandwidth_limit_mbps
    sendShortcut.value = prefs.send_shortcut === 'ctrl_enter' ? 'ctrl_enter' : 'enter'
    screenshotShortcut.value = prefs.screenshot_shortcut ?? DEFAULT_SCREENSHOT_SHORTCUT
    nudgeShortcut.value = prefs.nudge_shortcut ?? DEFAULT_NUDGE_SHORTCUT
    autostartEnabled.value = await ipcGetAutostartEnabled()
    relayConfig.value = await ipcGetRelayConfig()
    mcpPolicy.value = await ipcGetMcpPolicy()
    webdropStatus.value = await ipcWebDropStatus()
    peers.value = await ipcListPeers()

    const savedTransfers = await ipcListTransfers(null, 300)
    for (const rec of savedTransfers) {
      transferRecordsByTaskId.value[rec.task_id] = rec
    }

    if (!inTauri.value) {
      transfers.value = [
        {
          task_id: 'task-demo-1',
          peer_id: 'peer-mac-studio',
          peer_name: '林工的 MacBook Pro',
          direction: 'receive',
          file_name: 'design-tokens-v3.zip',
          item_count: 1,
          bytes_done: 48 * 1024 * 1024,
          total_bytes: 48 * 1024 * 1024,
          speed_bps: 0,
          status: 'completed',
          created_at_ms: Date.now() - 580_000,
          saved_path: 'D:\\Downloads\\PineDrop\\design-tokens-v3.zip',
        },
      ]
    } else {
      for (const rec of savedTransfers.slice(0, 40)) {
        const peerName =
          peers.value.find((p) => p.endpoint_id === rec.peer_id)?.nickname ?? t('defaultPeerName')
        transfers.value.push({
          task_id: rec.task_id,
          peer_id: rec.peer_id,
          peer_name: peerName,
          direction: rec.direction,
          file_name: rec.file_name,
          item_count: rec.item_count,
          bytes_done: rec.bytes_done,
          total_bytes: rec.total_bytes,
          speed_bps: 0,
          status: rec.status,
          created_at_ms: rec.updated_at_ms,
          saved_path: rec.saved_path,
        })
      }
      await ipcSubscribeCoreEvents(handleCoreEvent)
      await ipcSubscribeTransferProgress(handleTransferProgress)
    }

    if (peers.value.length > 0 && !selectedPeerId.value) {
      await selectPeer(peers.value[0].endpoint_id)
    }
    ready.value = true
  }

  async function refreshPeers() {
    if (refreshingPeers.value) return
    refreshingPeers.value = true
    try {
      const fresh = await ipcRefreshPeers()
      for (const peer of fresh) {
        upsertPeer(peer)
      }
      if (!inTauri.value) {
        await new Promise((r) => window.setTimeout(r, 450))
      }
    } finally {
      refreshingPeers.value = false
    }
  }

  async function selectPeer(peerId: string) {
    selectedPeerId.value = peerId
    replyingTo.value = null
    if (unreadByPeer.value[peerId]) {
      unreadByPeer.value[peerId] = 0
      syncTrayUnread()
    }
    if (!messagesByPeer.value[peerId]) {
      const [rows, peerTransfers] = await Promise.all([
        ipcListMessages(peerId),
        ipcListTransfers(peerId, 300, true),
      ])
      for (const rec of peerTransfers) {
        transferRecordsByTaskId.value[rec.task_id] = rec
      }
      messagesByPeer.value[peerId] = rows.map(hydrateMessage)
    }
    // Lazily load image previews for any image transfer records belonging to this peer.
    for (const msg of messagesByPeer.value[peerId] ?? []) {
      if (msg.attachment && isImageFileName(msg.attachment.name)) {
        const rec = transferRecordsByTaskId.value[msg.attachment.task_id]
        if (rec?.saved_path && !imagePreviews.value[rec.saved_path]) {
          void loadImagePreview(rec.saved_path)
        }
      }
    }
  }

  async function loadImagePreview(path: string): Promise<string | null> {
    if (!path || !inTauri.value) return null
    if (imagePreviews.value[path]) return imagePreviews.value[path]
    if (previewPending.has(path)) return null
    previewPending.add(path)
    try {
      const dataUrl = await ipcReadImagePreview(path)
      if (dataUrl) {
        imagePreviews.value[path] = dataUrl
      }
      return dataUrl
    } finally {
      previewPending.delete(path)
    }
  }

  async function updateNickname(nickname: string) {
    if (!nickname.trim()) return
    profile.value = await ipcUpdateNickname(nickname.trim())
  }

  async function updatePresence(presence: UserPresence, statusText: string) {
    profile.value = await ipcUpdatePresence(presence, statusText.trim())
  }

  function openSelfProfile() {
    profileDialogTarget.value = 'self'
  }

  function openPeerProfile(peerId: string) {
    profileDialogTarget.value = peerId
  }

  function closeProfileDialog() {
    profileDialogTarget.value = null
  }

  async function startPair(peer: PeerInfo) {
    try {
      const challenge = await ipcRequestPair(peer)
      peer.trust_state = 'pendingoutgoing'
      activeChallenge.value = challenge
    } catch (err) {
      console.error('pair request failed', err)
    }
  }

  async function confirmPair(accept: boolean) {
    const ch = activeChallenge.value
    if (!ch) return
    await ipcRespondPair(ch.peer_id, accept)
    const target = peers.value.find((p) => p.endpoint_id === ch.peer_id)
    if (target) {
      target.trust_state = accept ? 'trusted' : 'discovered'
    }
    activeChallenge.value = null
  }

  async function unpairPeer(peerId: string) {
    await ipcRespondPair(peerId, false)
    const target = peers.value.find((p) => p.endpoint_id === peerId)
    if (target) {
      target.trust_state = 'discovered'
    }
  }

  async function sendText(text: string, replyToOverride?: string | null) {
    const peerId = selectedPeerId.value
    const cleaned = text.trim()
    if (!peerId || !cleaned) return
    const replyTo = replyToOverride !== undefined ? replyToOverride : (replyingTo.value?.msg_id ?? null)
    replyingTo.value = null
    const msg = await ipcSendText(peerId, cleaned, replyTo)
    if (!messagesByPeer.value[peerId]) {
      messagesByPeer.value[peerId] = []
    }
    messagesByPeer.value[peerId].push(msg)
  }

  async function resendMessage(msg: ChatMessage) {
    const peerId = selectedPeerId.value
    if (!peerId || msg.incoming || !msg.text.trim()) return
    const list = messagesByPeer.value[peerId]
    if (list) {
      messagesByPeer.value[peerId] = list.filter((m) => m.msg_id !== msg.msg_id)
    }
    await sendText(msg.text, msg.reply_to ?? null)
  }

  async function sendNudge() {
    const peer = selectedPeer.value
    if (!peer) return
    const until = nudgeCooldownByPeer.value[peer.endpoint_id] ?? 0
    if (Date.now() < until) return
    try {
      const msg = hydrateMessage(await ipcSendNudge(peer.endpoint_id))
      nudgeCooldownByPeer.value[peer.endpoint_id] = Date.now() + 3_000
      if (!messagesByPeer.value[peer.endpoint_id]) {
        messagesByPeer.value[peer.endpoint_id] = []
      }
      if (!messagesByPeer.value[peer.endpoint_id].some((m) => m.msg_id === msg.msg_id)) {
        messagesByPeer.value[peer.endpoint_id].push(msg)
      }
      triggerShakeVisual()
      if (soundEnabled.value) playNudgeSound()
    } catch (err) {
      showToast(
        t('nudgeFailed', { err: err instanceof Error ? err.message : String(err) }),
        'error',
      )
    }
  }

  async function testWindowShake() {
    triggerShakeVisual()
    if (soundEnabled.value) playNudgeSound()
    await ipcTriggerWindowShake()
  }

  async function captureScreenshot() {
    if (!selectedPeer.value || capturingScreenshot.value) return
    if (!inTauri.value) {
      showToast(t('screenshotCancelled'), 'info', 2200)
      return
    }
    capturingScreenshot.value = true
    try {
      const result = await ipcCaptureScreenshot(screenshotHideWindow.value)
      if (!result) {
        showToast(t('screenshotCancelled'), 'info', 2000)
        return
      }
      stagedScreenshot.value = result
      editingScreenshot.value = result
      imagePreviews.value[result.path] = result.preview_data_url
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), 'error')
    } finally {
      capturingScreenshot.value = false
    }
  }

  function openScreenshotEditor(shot?: ScreenshotCaptureResult) {
    const target = shot ?? stagedScreenshot.value
    if (target) {
      editingScreenshot.value = target
    }
  }

  function closeScreenshotEditor() {
    editingScreenshot.value = null
  }

  async function sendEditedScreenshot(blob: Blob, fileName: string, previewDataUrl: string) {
    const peer = selectedPeer.value
    if (!peer) return
    editingScreenshot.value = null
    stagedScreenshot.value = null
    const file = new File([blob], fileName, { type: 'image/png' })
    await sendClipboardImage(file)
    // Cache preview data URL so it shows cleanly without object URL flicker
    const list = messagesByPeer.value[peer.endpoint_id]
    if (list && list.length > 0) {
      const last = list[list.length - 1]
      if (last?.attachment) {
        last.attachment.preview_url = previewDataUrl
      }
    }
  }

  async function sendStagedScreenshot() {
    const shot = stagedScreenshot.value
    const peer = selectedPeer.value
    if (!shot || !peer) return
    stagedScreenshot.value = null
    const initial = await ipcSendFiles(peer.endpoint_id, [shot.path])
    handleTransferProgress(initial)
    transferDrawerOpen.value = true
    if (!messagesByPeer.value[peer.endpoint_id]) {
      messagesByPeer.value[peer.endpoint_id] = []
    }
    const existing = messagesByPeer.value[peer.endpoint_id].find(
      (m) => m.attachment?.task_id === initial.task_id,
    )
    if (existing?.attachment) {
      existing.attachment.preview_url = shot.preview_data_url
    } else {
      messagesByPeer.value[peer.endpoint_id].push({
        msg_id: `file-${initial.task_id}`,
        peer_id: peer.endpoint_id,
        incoming: false,
        text: shot.file_name,
        ts_ms: Date.now(),
        status: 'delivered',
        attachment: {
          task_id: initial.task_id,
          name: shot.file_name,
          size: shot.size,
          item_count: 1,
          preview_url: shot.preview_data_url,
        },
      })
    }
  }

  function discardStagedScreenshot() {
    stagedScreenshot.value = null
  }

  async function searchActiveMessages(query: string): Promise<ChatMessage[]> {
    if (!selectedPeerId.value) return []
    if (!query.trim()) return activeMessages.value
    return ipcSearchMessages(selectedPeerId.value, query)
  }

  async function clearActiveMessages() {
    const pid = selectedPeerId.value
    if (!pid) return
    await ipcClearMessages(pid)
    messagesByPeer.value[pid] = []
    for (const [tid, rec] of Object.entries(transferRecordsByTaskId.value)) {
      if (rec.peer_id === pid) {
        delete transferRecordsByTaskId.value[tid]
      }
    }
  }

  async function broadcastText(peerIds: string[], text: string): Promise<number> {
    const cleaned = text.trim()
    if (!cleaned || peerIds.length === 0) return 0
    const sent = await ipcBroadcastText(peerIds, cleaned)
    for (const msg of sent) {
      if (!messagesByPeer.value[msg.peer_id]) {
        messagesByPeer.value[msg.peer_id] = []
      }
      messagesByPeer.value[msg.peer_id].push(msg)
    }
    return sent.length
  }

  async function loadLocalIps(): Promise<LocalIpOption[]> {
    const list = await ipcListLocalIps()
    localIps.value = list
    const runningIp = webdropStatus.value.running ? webdropStatus.value.selected_ip : null
    if (runningIp && list.some((item) => item.ip === runningIp)) {
      selectedLocalIp.value = runningIp
    } else if (!selectedLocalIp.value || !list.some((item) => item.ip === selectedLocalIp.value)) {
      const preferred = list.find((item) => item.is_recommended) ?? list[0]
      selectedLocalIp.value = preferred?.ip ?? ''
    }
    return list
  }

  async function selectLocalIp(ip: string) {
    selectedLocalIp.value = ip
    if (typeof window !== 'undefined') {
      if (ip) {
        window.localStorage.setItem(LOCAL_IP_STORAGE_KEY, ip)
      } else {
        window.localStorage.removeItem(LOCAL_IP_STORAGE_KEY)
      }
    }
    if (webdropStatus.value.running && ip) {
      webdropStatus.value = await ipcSetWebDropIp(ip)
    }
  }

  async function getDirectConnectUri(ip?: string): Promise<string> {
    return ipcGetDirectConnectUri(ip ?? (selectedLocalIp.value || undefined))
  }

  async function manualConnect(target: string, nicknameHint?: string): Promise<string> {
    return ipcManualConnect(target, nicknameHint)
  }

  async function pickAndSendFilesNative() {
    const peer = selectedPeer.value
    if (!peer || !inTauri.value) return
    const paths = await ipcPickFiles()
    if (paths.length === 0) return
    await sendFilePathsNative(paths)
  }

  async function pickAndSendFolderNative() {
    const peer = selectedPeer.value
    if (!peer || !inTauri.value) return
    const folder = await ipcPickFolderToSend()
    if (!folder) return
    await sendFilePathsNative([folder])
  }

  async function sendFilePathsNative(paths: string[]) {
    const peer = selectedPeer.value
    if (!peer || paths.length === 0 || !inTauri.value) return
    const initial = await ipcSendFiles(peer.endpoint_id, paths)
    handleTransferProgress(initial)
    transferDrawerOpen.value = true
  }

  async function sendClipboardImage(file: File) {
    const peer = selectedPeer.value
    if (!peer) return
    const ext = file.type.split('/')[1]?.replace('jpeg', 'jpg') || 'png'
    const ts = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19)
    const fileName = file.name && file.name !== 'image.png' ? file.name : `screenshot-${ts}.${ext}`
    const previewUrl = URL.createObjectURL(file)

    if (inTauri.value) {
      const buf = new Uint8Array(await file.arrayBuffer())
      const initial = await ipcSendClipboardImage(peer.endpoint_id, fileName, buf)
      handleTransferProgress(initial)
      transferDrawerOpen.value = true
    if (!messagesByPeer.value[peer.endpoint_id]) {
      messagesByPeer.value[peer.endpoint_id] = []
    }
    const existing = messagesByPeer.value[peer.endpoint_id].find(
      (m) => m.attachment?.task_id === initial.task_id,
    )
    if (existing?.attachment) {
      existing.attachment.preview_url = previewUrl
    } else {
      messagesByPeer.value[peer.endpoint_id].push({
        msg_id: `file-${initial.task_id}`,
        peer_id: peer.endpoint_id,
        incoming: false,
        text: t('sentScreenshot', { name: fileName }),
        ts_ms: Date.now(),
        status: 'delivered',
        attachment: {
          task_id: initial.task_id,
          name: fileName,
          size: file.size,
          item_count: 1,
          preview_url: previewUrl,
        },
      })
    }
    } else {
      queueFileTransfer([{ name: fileName, size: file.size }], previewUrl)
    }
  }

  function queueFileTransfer(
    files: Array<{ name: string; size: number }>,
    previewUrl?: string,
  ) {
    const peer = selectedPeer.value
    if (!peer || files.length === 0) return
    const total = files.reduce((sum, f) => sum + Math.max(f.size, 1), 0)
    const taskId = `task-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`
    const label =
      files.length === 1
        ? files[0].name
        : t('multiFileLabel', { name: files[0].name, n: files.length })

    const task: TransferTask = {
      task_id: taskId,
      peer_id: peer.endpoint_id,
      peer_name: peer.nickname,
      direction: 'send',
      file_name: label,
      item_count: files.length,
      bytes_done: 0,
      total_bytes: total,
      speed_bps: 0,
      status: 'transferring',
      created_at_ms: Date.now(),
    }
    transfers.value.unshift(task)
    transferDrawerOpen.value = true

    if (!messagesByPeer.value[peer.endpoint_id]) {
      messagesByPeer.value[peer.endpoint_id] = []
    }
    messagesByPeer.value[peer.endpoint_id].push({
      msg_id: `file-msg-${taskId}`,
      peer_id: peer.endpoint_id,
      incoming: false,
      text: t('startDirectTransfer', { name: label }),
      ts_ms: Date.now(),
      status: 'delivered',
      attachment: {
        task_id: taskId,
        name: label,
        size: total,
        item_count: files.length,
        preview_url: previewUrl,
      },
    })

    if (!inTauri.value) {
      const target = transfers.value.find((tr) => tr.task_id === taskId)
      if (!target) return
      const chunkPerTick = Math.max(Math.ceil(total / 26), 128 * 1024)
      const timer = window.setInterval(() => {
        if (target.status === 'paused') return
        if (target.status !== 'transferring') {
          window.clearInterval(timer)
          return
        }
        target.bytes_done = Math.min(target.bytes_done + chunkPerTick, target.total_bytes)
        target.speed_bps = Math.round((86 + Math.random() * 24) * 1024 * 1024)
        if (target.bytes_done >= target.total_bytes) {
          target.status = 'completed'
          target.speed_bps = 0
          if (soundEnabled.value) playTransferCompleteSound()
          window.clearInterval(timer)
        }
      }, 100)
    }
  }

  function updateTransferRecordStatus(taskId: string, status: TransferTask['status']) {
    const rec = transferRecordsByTaskId.value[taskId]
    if (rec) {
      rec.status = status
      rec.updated_at_ms = Date.now()
    }
  }

  async function acceptTransfer(taskId: string) {
    await ipcAcceptTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr) tr.status = 'transferring'
    updateTransferRecordStatus(taskId, 'transferring')
  }

  async function rejectTransfer(taskId: string) {
    await ipcRejectTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr) {
      tr.status = 'rejected'
      tr.speed_bps = 0
    }
    updateTransferRecordStatus(taskId, 'rejected')
  }

  async function pauseTransfer(taskId: string) {
    await ipcPauseTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr && tr.status === 'transferring') {
      tr.status = 'paused'
      tr.speed_bps = 0
    }
    updateTransferRecordStatus(taskId, 'paused')
  }

  async function resumeTransfer(taskId: string) {
    await ipcResumeTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr && tr.status === 'paused') {
      tr.status = 'transferring'
    }
    updateTransferRecordStatus(taskId, 'transferring')
  }

  async function cancelTransfer(taskId: string) {
    await ipcCancelTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (
      tr &&
      (tr.status === 'transferring' ||
        tr.status === 'offered' ||
        tr.status === 'pending' ||
        tr.status === 'paused')
    ) {
      tr.status = 'cancelled'
      tr.speed_bps = 0
    }
    updateTransferRecordStatus(taskId, 'cancelled')
  }

  async function openFile(path: string) {
    await ipcOpenFile(path)
  }

  async function revealInFolder(path: string) {
    await ipcRevealInFolder(path)
  }

  async function pickDownloadDir(): Promise<string | null> {
    return ipcPickDownloadDir()
  }

  async function changeDownloadDir(
    newDir: string,
    migrateExisting: boolean,
  ): Promise<DownloadDirChangeResult> {
    const res = await ipcChangeDownloadDir(newDir.trim(), migrateExisting)
    profile.value = { ...profile.value, download_dir: res.download_dir }
    return res
  }

  async function setAutoAccept(enabled: boolean) {
    autoAcceptFromTrusted.value = enabled
    await ipcSetAutoAcceptFromTrusted(enabled)
  }

  async function savePreferences(prefs: UserPreferences) {
    autoAcceptFromTrusted.value = prefs.auto_accept_from_trusted
    notifyEnabled.value = prefs.notify_enabled
    soundEnabled.value = prefs.sound_enabled
    nudgeEnabled.value = prefs.nudge_enabled
    startMinimized.value = prefs.start_minimized
    bandwidthLimitMbps.value = prefs.bandwidth_limit_mbps
    sendShortcut.value = prefs.send_shortcut === 'ctrl_enter' ? 'ctrl_enter' : 'enter'
    screenshotShortcut.value = prefs.screenshot_shortcut
    nudgeShortcut.value = prefs.nudge_shortcut
    await ipcSetPreferences(prefs)
  }

  async function saveAutostart(enabled: boolean) {
    autostartEnabled.value = await ipcSetAutostartEnabled(enabled)
  }

  async function saveRelayConfig(cfg: RelayConfig) {
    relayConfig.value = await ipcSetRelayConfig(cfg)
  }

  async function saveMcpPolicy(policy: McpPolicy) {
    mcpPolicy.value = await ipcSetMcpPolicy(policy)
  }

  async function toggleWebDrop() {
    if (webdropStatus.value.running) {
      webdropStatus.value = await ipcStopWebDrop()
    } else {
      webdropStatus.value = await ipcStartWebDrop(selectedLocalIp.value || undefined)
    }
  }

  async function testNotificationAndSound() {
    if (soundEnabled.value) {
      playMessageSound()
    }
    await ipcSendTestNotification()
  }

  async function openDownloadDir() {
    await ipcOpenDownloadDir()
  }

  async function clearCompletedTransfers() {
    const isFinished = (tr: TransferTask) =>
      tr.status === 'completed' || tr.status === 'cancelled' || tr.status === 'rejected'
    const finishedIds = transfers.value.filter(isFinished).map((tr) => tr.task_id)
    // Persist first: otherwise the records come back on the next launch.
    await ipcClearTransfersFromQueue(finishedIds)
    transfers.value = transfers.value.filter((tr) => !isFinished(tr))
  }

  return {
    ready,
    inTauri,
    appVersion,
    theme,
    profile,
    autoAcceptFromTrusted,
    notifyEnabled,
    soundEnabled,
    nudgeEnabled,
    startMinimized,
    bandwidthLimitMbps,
    sendShortcut,
    screenshotShortcut,
    nudgeShortcut,
    autostartEnabled,
    relayConfig,
    mcpPolicy,
    peers,
    refreshingPeers,
    searchQuery,
    selectedPeerId,
    selectedPeer,
    trustedPeers,
    discoveredPeers,
    activeMessages,
    unreadByPeer,
    totalUnread,
    transfers,
    transferRecordsByTaskId,
    imagePreviews,
    isShaking,
    nudgeCooldownByPeer,
    toastMessage,
    stagedScreenshot,
    editingScreenshot,
    capturingScreenshot,
    screenshotHideWindow,
    replyingTo,
    profileDialogTarget,
    activeTransferCount,
    webdropStatus,
    localIps,
    selectedLocalIp,
    transferDrawerOpen,
    settingsOpen,
    toolsOpen,
    toolsTab,
    activeChallenge,
    init,
    toggleTheme,
    applyTheme,
    openTools,
    refreshPeers,
    selectPeer,
    updateNickname,
    updatePresence,
    openSelfProfile,
    openPeerProfile,
    closeProfileDialog,
    startPair,
    confirmPair,
    unpairPeer,
    sendText,
    resendMessage,
    sendNudge,
    testWindowShake,
    captureScreenshot,
    openScreenshotEditor,
    closeScreenshotEditor,
    sendEditedScreenshot,
    sendStagedScreenshot,
    discardStagedScreenshot,
    loadImagePreview,
    showToast,
    searchActiveMessages,
    clearActiveMessages,
    broadcastText,
    loadLocalIps,
    selectLocalIp,
    getDirectConnectUri,
    manualConnect,
    pickAndSendFilesNative,
    pickAndSendFolderNative,
    sendFilePathsNative,
    sendClipboardImage,
    queueFileTransfer,
    acceptTransfer,
    rejectTransfer,
    pauseTransfer,
    resumeTransfer,
    cancelTransfer,
    openFile,
    revealInFolder,
    pickDownloadDir,
    changeDownloadDir,
    setAutoAccept,
    savePreferences,
    saveAutostart,
    saveRelayConfig,
    saveMcpPolicy,
    toggleWebDrop,
    testNotificationAndSound,
    openDownloadDir,
    clearCompletedTransfers,
  }
})
