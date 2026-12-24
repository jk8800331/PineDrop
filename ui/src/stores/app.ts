import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import {
  ipcGetProfile,
  ipcListMessages,
  ipcListPeers,
  ipcRequestPair,
  ipcRespondPair,
  ipcSendText,
  ipcUpdateNickname,
  isTauriRuntime,
} from '@/lib/ipc'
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
  const relayConfig = ref<RelayConfig>({
    mode: 'lan_only',
    relay_urls: [],
    auth_token: null,
  })

  const peers = ref<PeerInfo[]>([])
  const searchQuery = ref('')
  const selectedPeerId = ref<string | null>(null)
  const messagesByPeer = ref<Record<string, ChatMessage[]>>({})
  const transfers = ref<TransferTask[]>([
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
  ])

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

  async function init() {
    applyTheme(theme.value)
    profile.value = await ipcGetProfile()
    peers.value = await ipcListPeers()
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
    const challenge = await ipcRequestPair(peer)
    peer.trust_state = 'pendingoutgoing'
    activeChallenge.value = challenge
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

  function queueFileTransfer(files: Array<{ name: string; size: number }>) {
    const peer = selectedPeer.value
    if (!peer || files.length === 0) return
    const total = files.reduce((sum, f) => sum + Math.max(f.size, 1), 0)
    const taskId = `task-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`
    const label =
      files.length === 1 ? files[0].name : `${files[0].name} 等 ${files.length} 个文件`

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
      text: `发起局域网直传：${label}`,
      ts_ms: Date.now(),
      status: 'delivered',
      attachment: {
        task_id: taskId,
        name: label,
        size: total,
        item_count: files.length,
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
          window.clearInterval(timer)
        }
      }, 100)
    }
  }

  function cancelTransfer(taskId: string) {
    const t = transfers.value.find((item) => item.task_id === taskId)
    if (t && (t.status === 'transferring' || t.status === 'offered' || t.status === 'pending')) {
      t.status = 'cancelled'
      t.speed_bps = 0
    }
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
    queueFileTransfer,
    cancelTransfer,
    clearCompletedTransfers,
  }
})
