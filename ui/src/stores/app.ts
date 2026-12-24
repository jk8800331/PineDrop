import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import {
  ipcAcceptTransfer,
  ipcCancelTransfer,
  ipcChangeDownloadDir,
  ipcGetPreferences,
  ipcGetProfile,
  ipcListMessages,
  ipcListPeers,
  ipcOpenDownloadDir,
  ipcPickDownloadDir,
  ipcPickFiles,
  ipcPickFolderToSend,
  ipcRejectTransfer,
  ipcRequestPair,
  ipcRespondPair,
  ipcSendClipboardImage,
  ipcSendFiles,
  ipcSendTestNotification,
  ipcSendText,
  ipcSetAutoAcceptFromTrusted,
  ipcSetPreferences,
  ipcSubscribeCoreEvents,
  ipcSubscribeTransferProgress,
  ipcUpdateNickname,
  isTauriRuntime,
  type CoreEvent,
  type DownloadDirChangeResult,
  type TransferProgressPayload,
  type UserPreferences,
} from '@/lib/ipc'
import { locale, setLocale, t } from '@/lib/i18n'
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
    nickname: '加载中…',
    os: 'windows',
    fingerprint: '----',
    download_dir: '',
  })

  const autoAcceptFromTrusted = ref(false)
  const notifyEnabled = ref(true)
  const soundEnabled = ref(true)
  const relayConfig = ref<RelayConfig>({
    mode: 'lan_only',
    relay_urls: [],
    auth_token: null,
  })

  const peers = ref<PeerInfo[]>([])
  const searchQuery = ref('')
  const selectedPeerId = ref<string | null>(null)
  const messagesByPeer = ref<Record<string, ChatMessage[]>>({})
  const transfers = ref<TransferTask[]>([])

  const transferDrawerOpen = ref(true)
  const settingsOpen = ref(false)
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
        (t) => t.status === 'transferring' || t.status === 'offered' || t.status === 'pending',
      ).length,
  )

  function applyTheme(next: 'light' | 'dark') {
    theme.value = next
    document.documentElement.classList.toggle('dark', next === 'dark')
  }

  function toggleTheme() {
    applyTheme(theme.value === 'dark' ? 'light' : 'dark')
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
        const msg = event.payload
        if (!messagesByPeer.value[msg.peer_id]) {
          messagesByPeer.value[msg.peer_id] = []
        }
        if (!messagesByPeer.value[msg.peer_id].some((m) => m.msg_id === msg.msg_id)) {
          messagesByPeer.value[msg.peer_id].push(msg)
          if (soundEnabled.value) playMessageSound()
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
        if (!transfers.value.some((t) => t.task_id === p.task_id)) {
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
    const existing = transfers.value.find((t) => t.task_id === p.task_id)
    if (existing) {
      const justFinished = existing.status !== 'completed' && p.status === 'completed'
      existing.bytes_done = p.bytes_done
      existing.total_bytes = p.total_bytes
      existing.speed_bps = p.speed_bps
      existing.status = p.status
      if (justFinished && soundEnabled.value) {
        playTransferCompleteSound()
      }
    } else {
      const peerName =
        peers.value.find((peer) => peer.endpoint_id === p.peer_id)?.nickname ?? '局域网设备'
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
      })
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

  async function selectPeer(peerId: string) {
    selectedPeerId.value = peerId
    if (!messagesByPeer.value[peerId]) {
      messagesByPeer.value[peerId] = await ipcListMessages(peerId)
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
      messagesByPeer.value[peer.endpoint_id].push({
        msg_id: `img-msg-${initial.task_id}`,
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

    // In browser preview mode, simulate throttled 100ms progress ticks like Tauri Channel.
    if (!inTauri.value) {
      const target = transfers.value.find((t) => t.task_id === taskId)
      if (!target) return
      const chunkPerTick = Math.max(Math.ceil(total / 26), 128 * 1024)
      const timer = window.setInterval(() => {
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
    const t = transfers.value.find((item) => item.task_id === taskId)
    if (t) t.status = 'transferring'
  }

  async function rejectTransfer(taskId: string) {
    await ipcRejectTransfer(taskId)
    const t = transfers.value.find((item) => item.task_id === taskId)
    if (t) {
      t.status = 'rejected'
      t.speed_bps = 0
    }
  }

  async function cancelTransfer(taskId: string) {
    await ipcCancelTransfer(taskId)
    const t = transfers.value.find((item) => item.task_id === taskId)
    if (t && (t.status === 'transferring' || t.status === 'offered' || t.status === 'pending')) {
      t.status = 'cancelled'
      t.speed_bps = 0
    }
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
    await ipcSetPreferences(prefs)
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
      (t) => t.status !== 'completed' && t.status !== 'cancelled' && t.status !== 'rejected',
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
    relayConfig,
    peers,
    searchQuery,
    selectedPeerId,
    selectedPeer,
    trustedPeers,
    discoveredPeers,
    activeMessages,
    transfers,
    activeTransferCount,
    transferDrawerOpen,
    settingsOpen,
    activeChallenge,
    init,
    toggleTheme,
    applyTheme,
    selectPeer,
    updateNickname,
    startPair,
    confirmPair,
    unpairPeer,
    sendText,
    pickAndSendFilesNative,
    pickAndSendFolderNative,
    sendFilePathsNative,
    sendClipboardImage,
    queueFileTransfer,
    acceptTransfer,
    rejectTransfer,
    cancelTransfer,
    pickDownloadDir,
    changeDownloadDir,
    setAutoAccept,
    savePreferences,
    testNotificationAndSound,
    openDownloadDir,
    clearCompletedTransfers,
  }
})
