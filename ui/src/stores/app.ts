import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { locale, setLocale, t } from '@/lib/i18n'
import {
  ipcAcceptTransfer,
  ipcBroadcastText,
  ipcCancelTransfer,
  ipcChangeDownloadDir,
  ipcClearMessages,
  ipcGetAutostartEnabled,
  ipcGetDirectConnectUri,
  ipcGetPreferences,
  ipcGetProfile,
  ipcGetRelayConfig,
  ipcListLocalIps,
  ipcListMessages,
  ipcListPeers,
  ipcManualConnect,
  ipcOpenDownloadDir,
  ipcOpenFile,
  ipcPauseTransfer,
  ipcPickDownloadDir,
  ipcPickFiles,
  ipcPickFolderToSend,
  ipcRefreshPeers,
  ipcRejectTransfer,
  ipcRequestPair,
  ipcRespondPair,
  ipcResumeTransfer,
  ipcRevealInFolder,
  ipcSearchMessages,
  ipcSendClipboardImage,
  ipcSendFiles,
  ipcSendTestNotification,
  ipcSendText,
  ipcSetAutoAcceptFromTrusted,
  ipcSetAutostartEnabled,
  ipcSetPreferences,
  ipcSetRelayConfig,
  ipcSetTrayUnreadCount,
  ipcSetWebDropIp,
  ipcStartWebDrop,
  ipcStopWebDrop,
  ipcSubscribeCoreEvents,
  ipcSubscribeTransferProgress,
  ipcUpdateNickname,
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
  playMessageSound,
  playPairSound,
  playTransferCompleteSound,
  playTransferOfferSound,
} from '@/lib/sound'
import type {
  ChatMessage,
  LocalProfile,
  PairingChallenge,
  PeerInfo,
  RelayConfig,
  TransferTask,
} from '@/lib/types'

const FILE_MSG_PREFIX = '[[PINEDROP_FILE]]'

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
  return msg
}

export const useAppStore = defineStore('app', () => {
  const ready = ref(false)
  const inTauri = ref(isTauriRuntime())
  const theme = ref<'light' | 'dark'>(
    typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches
      ? 'dark'
      : 'light',
  )

  const profile = ref<LocalProfile>({
    endpoint_id: '',
    nickname: '…',
    os: 'windows',
    fingerprint: '----',
    download_dir: '',
  })

  const autoAcceptFromTrusted = ref(false)
  const notifyEnabled = ref(true)
  const soundEnabled = ref(true)
  const startMinimized = ref(false)
  const bandwidthLimitMbps = ref(0)
  const autostartEnabled = ref(false)
  const relayConfig = ref<RelayConfig>({
    mode: 'lan_only',
    relay_urls: [],
    auth_token: null,
  })

  const peers = ref<PeerInfo[]>([])
  const refreshingPeers = ref(false)
  const searchQuery = ref('')
  const selectedPeerId = ref<string | null>(null)
  const messagesByPeer = ref<Record<string, ChatMessage[]>>({})
  const unreadByPeer = ref<Record<string, number>>({})
  const transfers = ref<TransferTask[]>([])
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
        if (!messagesByPeer.value[msg.peer_id]) {
          messagesByPeer.value[msg.peer_id] = []
        }
        if (!messagesByPeer.value[msg.peer_id].some((m) => m.msg_id === msg.msg_id)) {
          messagesByPeer.value[msg.peer_id].push(msg)
          if (msg.incoming && msg.peer_id !== selectedPeerId.value) {
            unreadByPeer.value[msg.peer_id] = (unreadByPeer.value[msg.peer_id] ?? 0) + 1
            syncTrayUnread()
          }
          if (msg.incoming && !isFileMarker && soundEnabled.value) {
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
    }
  }

  function handleTransferProgress(p: TransferProgressPayload) {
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
    const prefs = await ipcGetPreferences()
    autoAcceptFromTrusted.value = prefs.auto_accept_from_trusted
    notifyEnabled.value = prefs.notify_enabled
    soundEnabled.value = prefs.sound_enabled
    startMinimized.value = prefs.start_minimized
    bandwidthLimitMbps.value = prefs.bandwidth_limit_mbps
    autostartEnabled.value = await ipcGetAutostartEnabled()
    relayConfig.value = await ipcGetRelayConfig()
    webdropStatus.value = await ipcWebDropStatus()
    peers.value = await ipcListPeers()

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
        },
      ]
    } else {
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
    if (unreadByPeer.value[peerId]) {
      unreadByPeer.value[peerId] = 0
      syncTrayUnread()
    }
    if (!messagesByPeer.value[peerId]) {
      const rows = await ipcListMessages(peerId)
      messagesByPeer.value[peerId] = rows.map(hydrateMessage)
    }
  }

  async function updateNickname(nickname: string) {
    if (!nickname.trim()) return
    profile.value = await ipcUpdateNickname(nickname.trim())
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

  async function sendText(text: string) {
    const peerId = selectedPeerId.value
    const cleaned = text.trim()
    if (!peerId || !cleaned) return
    const msg = await ipcSendText(peerId, cleaned)
    if (!messagesByPeer.value[peerId]) {
      messagesByPeer.value[peerId] = []
    }
    messagesByPeer.value[peerId].push(msg)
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

  async function acceptTransfer(taskId: string) {
    await ipcAcceptTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr) tr.status = 'transferring'
  }

  async function rejectTransfer(taskId: string) {
    await ipcRejectTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr) {
      tr.status = 'rejected'
      tr.speed_bps = 0
    }
  }

  async function pauseTransfer(taskId: string) {
    await ipcPauseTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr && tr.status === 'transferring') {
      tr.status = 'paused'
      tr.speed_bps = 0
    }
  }

  async function resumeTransfer(taskId: string) {
    await ipcResumeTransfer(taskId)
    const tr = transfers.value.find((item) => item.task_id === taskId)
    if (tr && tr.status === 'paused') {
      tr.status = 'transferring'
    }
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
    startMinimized.value = prefs.start_minimized
    bandwidthLimitMbps.value = prefs.bandwidth_limit_mbps
    await ipcSetPreferences(prefs)
  }

  async function saveAutostart(enabled: boolean) {
    autostartEnabled.value = await ipcSetAutostartEnabled(enabled)
  }

  async function saveRelayConfig(cfg: RelayConfig) {
    relayConfig.value = await ipcSetRelayConfig(cfg)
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

  function clearCompletedTransfers() {
    transfers.value = transfers.value.filter(
      (tr) => tr.status !== 'completed' && tr.status !== 'cancelled' && tr.status !== 'rejected',
    )
  }

  return {
    ready,
    inTauri,
    theme,
    profile,
    autoAcceptFromTrusted,
    notifyEnabled,
    soundEnabled,
    startMinimized,
    bandwidthLimitMbps,
    autostartEnabled,
    relayConfig,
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
    startPair,
    confirmPair,
    unpairPeer,
    sendText,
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
    toggleWebDrop,
    testNotificationAndSound,
    openDownloadDir,
    clearCompletedTransfers,
  }
})
