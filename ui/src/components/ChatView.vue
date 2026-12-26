<script setup lang="ts">
import { getCurrentWebview } from '@tauri-apps/api/webview'
import {
  ArrowDownLeft,
  ArrowLeftRight,
  ArrowUpRight,
  Check,
  CheckCheck,
  Copy,
  CornerUpLeft,
  Download,
  ExternalLink,
  EyeOff,
  FileText,
  FileUp,
  FolderOpen,
  Image as ImageIcon,
  Laptop,
  Monitor,
  Paperclip,
  Pause,
  Play,
  RotateCw,
  Scissors,
  Search,
  Send,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Unlink,
  Vibrate,
  X,
} from 'lucide-vue-next'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Progress from '@/components/ui/Progress.vue'
import { useI18n } from '@/lib/i18n'
import { presenceMeta, presenceTooltip } from '@/lib/presence'
import { formatShortcut, matchesSendShortcut, matchesShortcut } from '@/lib/shortcuts'
import type { ChatMessage, TransferStatus } from '@/lib/types'
import { cn, formatBytes, formatSpeed, formatTime } from '@/lib/utils'
import { isImageFileName, useAppStore } from '@/stores/app'

const store = useAppStore()
const { t } = useI18n()

type ChatFilter = 'all' | 'files' | 'images'

const draft = ref('')
const isDragging = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)
const messageListEl = ref<HTMLElement | null>(null)
const composerInputEl = ref<HTMLTextAreaElement | null>(null)
const previewImageUrl = ref<string | null>(null)
const chatSearchOpen = ref(false)
const chatSearchText = ref('')
const chatFilter = ref<ChatFilter>('all')
const highlightedMsgId = ref<string | null>(null)
const copiedMsgId = ref<string | null>(null)
const nowTick = ref(Date.now())

let unlistenDrag: (() => void) | null = null
let cooldownTimer: number | null = null

const messageById = computed(() => {
  const map = new Map<string, ChatMessage>()
  for (const m of store.activeMessages) {
    map.set(m.msg_id, m)
  }
  return map
})

const fileMessages = computed(() => store.activeMessages.filter((m) => !!m.attachment))

const imageMessages = computed(() =>
  store.activeMessages.filter((m) => !!m.attachment && isImageFileName(m.attachment.name)),
)

const totalFileBytes = computed(() =>
  fileMessages.value.reduce((sum, m) => sum + (m.attachment?.size ?? 0), 0),
)

const displayedMessages = computed(() => {
  let list = store.activeMessages
  if (chatFilter.value === 'files') {
    list = fileMessages.value
  } else if (chatFilter.value === 'images') {
    list = imageMessages.value
  }
  const q = chatSearchText.value.trim().toLowerCase()
  if (!q) return list
  return list.filter((m) => {
    const label = m.attachment ? m.attachment.name : m.text
    return label.toLowerCase().includes(q)
  })
})

const nudgeCooldownSeconds = computed(() => {
  const peer = store.selectedPeer
  if (!peer) return 0
  const until = store.nudgeCooldownByPeer[peer.endpoint_id] ?? 0
  const diff = until - nowTick.value
  return diff > 0 ? Math.ceil(diff / 1000) : 0
})

function resolveTransferMeta(taskId: string) {
  const live = store.transfers.find((tr) => tr.task_id === taskId)
  const rec = store.transferRecordsByTaskId[taskId]
  const status: TransferStatus | null = live?.status ?? rec?.status ?? null
  const bytesDone = live?.bytes_done ?? rec?.bytes_done ?? 0
  const totalBytes = live?.total_bytes ?? rec?.total_bytes ?? 0
  const speedBps = live?.speed_bps ?? 0
  const savedPath = live?.saved_path ?? rec?.saved_path ?? null
  const direction = live?.direction ?? rec?.direction ?? null
  return { status, bytesDone, totalBytes, speedBps, savedPath, direction }
}

function resolveAttachmentPreview(msg: ChatMessage): string | null {
  if (!msg.attachment) return null
  if (msg.attachment.preview_url) return msg.attachment.preview_url
  const meta = resolveTransferMeta(msg.attachment.task_id)
  if (meta.savedPath && store.imagePreviews[meta.savedPath]) {
    return store.imagePreviews[meta.savedPath]
  }
  return null
}

function transferPercent(bytesDone: number, totalBytes: number): number {
  if (totalBytes <= 0) return 0
  return Math.min(100, Math.round((bytesDone / totalBytes) * 100))
}

function statusBadge(status: TransferStatus | null) {
  switch (status) {
    case 'completed':
      return { label: t('statusCompleted'), variant: 'default' as const }
    case 'transferring':
      return { label: t('statusTransferring'), variant: 'accent' as const }
    case 'offered':
      return { label: t('statusOffered'), variant: 'warning' as const }
    case 'pending':
      return { label: t('statusPending'), variant: 'warning' as const }
    case 'paused':
      return { label: t('statusPaused'), variant: 'warning' as const }
    case 'rejected':
      return { label: t('statusRejected'), variant: 'default' as const }
    case 'cancelled':
      return { label: t('statusCancelled'), variant: 'default' as const }
    case 'failed':
      return { label: t('statusFailed'), variant: 'danger' as const }
    default:
      return null
  }
}

function quotePreviewText(msgId: string): string {
  const target = messageById.value.get(msgId)
  if (!target) return '…'
  if (target.attachment) return `[${t('filterFiles')}] ${target.attachment.name}`
  if (target.nudge) return t('nudgeBtn')
  return target.text.length > 64 ? `${target.text.slice(0, 64)}…` : target.text
}

function quoteAuthorName(msgId: string): string {
  const target = messageById.value.get(msgId)
  if (!target) return ''
  return target.incoming ? (store.selectedPeer?.nickname ?? t('defaultPeerName')) : store.profile.nickname
}

function scrollToMessage(msgId: string) {
  chatFilter.value = 'all'
  void nextTick(() => {
    const el = messageListEl.value?.querySelector(`[data-msg-id="${CSS.escape(msgId)}"]`)
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' })
      highlightedMsgId.value = msgId
      window.setTimeout(() => {
        if (highlightedMsgId.value === msgId) highlightedMsgId.value = null
      }, 1200)
    }
  })
}

async function copyMessageText(msg: ChatMessage) {
  const content = msg.attachment ? msg.attachment.name : msg.text
  try {
    await navigator.clipboard.writeText(content)
    copiedMsgId.value = msg.msg_id
    store.showToast(t('copiedMsg'), 'info', 1400)
    window.setTimeout(() => {
      if (copiedMsgId.value === msg.msg_id) copiedMsgId.value = null
    }, 1400)
  } catch {
    // ignore clipboard failures in restricted environments
  }
}

function startReply(msg: ChatMessage) {
  store.replyingTo = msg
  composerInputEl.value?.focus()
}

function exportChatMarkdown() {
  const peer = store.selectedPeer
  if (!peer) return
  const lines = [`# PineDrop Chat — ${peer.nickname} (${peer.fingerprint})`, '']
  for (const m of store.activeMessages) {
    const who = m.incoming ? peer.nickname : store.profile.nickname
    if (m.nudge) {
      const label = m.incoming ? t('nudgeReceivedLabel') : t('nudgeSentLabel')
      lines.push(`- *${label}* (${formatTime(m.ts_ms)})`)
    } else if (m.attachment) {
      const meta = resolveTransferMeta(m.attachment.task_id)
      const st = statusBadge(meta.status)?.label ?? ''
      lines.push(
        `- **${who}** (${formatTime(m.ts_ms)}): [${t('filterFiles')}] ${m.attachment.name} (${formatBytes(m.attachment.size)})${st ? ` — ${st}` : ''}`,
      )
    } else {
      lines.push(`- **${who}** (${formatTime(m.ts_ms)}): ${m.text}`)
    }
  }
  const blob = new Blob([lines.join('\n')], { type: 'text/markdown;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `pinedrop-${peer.nickname}-${Date.now()}.md`
  a.click()
  URL.revokeObjectURL(url)
}

async function handleClearChat() {
  if (!store.selectedPeer) return
  if (window.confirm(t('confirmClearChat'))) {
    await store.clearActiveMessages()
  }
}

function onGlobalKeydown(e: KeyboardEvent) {
  if (store.settingsOpen || !store.selectedPeer) return
  if (
    store.screenshotShortcut &&
    matchesShortcut(e, store.screenshotShortcut) &&
    !store.capturingScreenshot
  ) {
    e.preventDefault()
    void store.captureScreenshot()
    return
  }
  if (
    store.nudgeShortcut &&
    matchesShortcut(e, store.nudgeShortcut) &&
    nudgeCooldownSeconds.value === 0
  ) {
    e.preventDefault()
    void store.sendNudge()
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('paste', onWindowPaste)
  cooldownTimer = window.setInterval(() => {
    nowTick.value = Date.now()
  }, 300)
  if (store.inTauri) {
    unlistenDrag = await getCurrentWebview().onDragDropEvent((event) => {
      if (!store.selectedPeer) return
      if (event.payload.type === 'enter' || event.payload.type === 'over') {
        isDragging.value = true
      } else if (event.payload.type === 'drop') {
        isDragging.value = false
        void store.sendFilePathsNative(event.payload.paths)
      } else {
        isDragging.value = false
      }
    })
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('paste', onWindowPaste)
  if (cooldownTimer !== null) window.clearInterval(cooldownTimer)
  unlistenDrag?.()
})

watch(
  () => store.activeMessages.length,
  async () => {
    if (chatFilter.value === 'images') return
    await nextTick()
    if (messageListEl.value) {
      messageListEl.value.scrollTop = messageListEl.value.scrollHeight
    }
  },
  { immediate: true },
)

watch(
  () => store.selectedPeerId,
  () => {
    chatFilter.value = 'all'
    chatSearchText.value = ''
  },
)

watch(
  () => [chatFilter.value, store.selectedPeerId],
  async () => {
    if (chatFilter.value === 'images' || chatFilter.value === 'files') {
      for (const msg of imageMessages.value) {
        if (!msg.attachment) continue
        const meta = resolveTransferMeta(msg.attachment.task_id)
        if (meta.savedPath && !store.imagePreviews[meta.savedPath]) {
          void store.loadImagePreview(meta.savedPath)
        }
      }
    }
  },
)

async function handleSend() {
  if (store.stagedScreenshot && !draft.value.trim()) {
    await store.sendStagedScreenshot()
    return
  }
  const text = draft.value.trim()
  if (!text) return
  draft.value = ''
  await store.sendText(text)
}

function handleKeydown(e: KeyboardEvent) {
  if (matchesSendShortcut(e, store.sendShortcut)) {
    e.preventDefault()
    void handleSend()
  }
}

function handlePaste(e: ClipboardEvent) {
  if (!store.selectedPeer) return
  const items = e.clipboardData?.items
  if (!items) return
  for (const item of Array.from(items)) {
    if (item.type.startsWith('image/')) {
      const file = item.getAsFile()
      if (file) {
        e.preventDefault()
        void store.sendClipboardImage(file)
      }
      return
    }
  }
}

// Window-level fallback so Ctrl/⌘+V still sends a screenshot when the composer is not focused.
// The composer handles its own paste events; dialogs with text inputs keep theirs.
function onWindowPaste(e: ClipboardEvent) {
  if (e.target === composerInputEl.value) return
  if (store.settingsOpen || store.toolsOpen || store.profileDialogTarget || store.editingScreenshot) {
    return
  }
  handlePaste(e)
}

function triggerFilePicker() {
  if (store.inTauri) {
    void store.pickAndSendFilesNative()
  } else {
    fileInput.value?.click()
  }
}

function triggerFolderPicker() {
  if (store.inTauri) {
    void store.pickAndSendFolderNative()
  }
}

function onFileSelected(e: Event) {
  const input = e.target as HTMLInputElement
  if (!input.files || input.files.length === 0) return
  const list = Array.from(input.files).map((f) => ({ name: f.name, size: f.size }))
  store.queueFileTransfer(list)
  input.value = ''
}

function onDrop(e: DragEvent) {
  isDragging.value = false
  if (!store.selectedPeer) return
  const files = e.dataTransfer?.files
  if (!files || files.length === 0) return
  const list = Array.from(files).map((f) => ({ name: f.name, size: f.size }))
  store.queueFileTransfer(list)
}

function onDragOver(e: DragEvent) {
  e.preventDefault()
  if (store.selectedPeer) isDragging.value = true
}

function onDragLeave(e: DragEvent) {
  if (e.currentTarget === e.target) isDragging.value = false
}
</script>

<template>
  <main
    :class="
      cn(
        'relative flex h-full min-w-0 flex-1 flex-col bg-canvas',
        store.isShaking && 'pinedrop-shake',
      )
    "
    @dragover="onDragOver"
    @dragleave="onDragLeave"
    @drop.prevent="onDrop"
  >
    <!-- Empty state -->
    <div v-if="!store.selectedPeer" class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <div class="flex h-12 w-12 items-center justify-center rounded-xl border border-border bg-surface text-muted">
        <ArrowLeftRight class="h-5 w-5" />
      </div>
      <h2 class="mt-4 text-sm font-semibold">{{ t('emptyTitle') }}</h2>
      <p class="mt-1 max-w-xs text-xs text-muted">{{ t('emptyDesc') }}</p>
    </div>

    <template v-else>
      <!-- Peer Header -->
      <header class="flex h-14 shrink-0 items-center justify-between border-b border-border bg-surface px-4">
        <div class="flex min-w-0 items-center gap-3">
          <button
            type="button"
            class="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-surface-muted text-foreground hover:ring-2 hover:ring-accent/40 cursor-pointer"
            :title="`${t('viewProfile')} · ${presenceTooltip(store.selectedPeer.presence, store.selectedPeer.status_text, store.selectedPeer.online)}`"
            @click="store.openPeerProfile(store.selectedPeer.endpoint_id)"
          >
            <Laptop v-if="store.selectedPeer.os === 'macos'" class="h-4 w-4" />
            <Monitor v-else class="h-4 w-4" />
            <span
              :class="
                cn(
                  'absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface',
                  presenceMeta(store.selectedPeer.presence, store.selectedPeer.online).dotClass,
                )
              "
            />
          </button>
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <h1 class="truncate text-sm font-semibold">{{ store.selectedPeer.nickname }}</h1>
              <Badge v-if="store.selectedPeer.trust_state === 'trusted'" variant="accent">
                <ShieldCheck class="h-3 w-3" />
                {{ t('pairedTrusted') }}
              </Badge>
              <Badge v-else variant="warning">
                <ShieldAlert class="h-3 w-3" />
                {{ t('unpaired') }}
              </Badge>
            </div>
            <div class="flex items-center gap-1.5 font-mono text-[11px] text-muted tabular-nums">
              <span :class="cn('font-sans font-medium', presenceMeta(store.selectedPeer.presence, store.selectedPeer.online).textClass)">
                {{ presenceMeta(store.selectedPeer.presence, store.selectedPeer.online).label }}
              </span>
              <template v-if="store.selectedPeer.online && store.selectedPeer.status_text">
                <span>·</span>
                <span class="truncate font-sans max-w-[160px]" :title="store.selectedPeer.status_text">
                  {{ store.selectedPeer.status_text }}
                </span>
              </template>
              <span>·</span>
              <span>{{ store.selectedPeer.ip_hint ?? '—' }}</span>
              <span>·</span>
              <span>{{ store.selectedPeer.fingerprint }}</span>
            </div>
          </div>
        </div>

        <div class="flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="icon-sm"
            :title="t('searchChat')"
            @click="chatSearchOpen = !chatSearchOpen"
          >
            <Search class="h-3.5 w-3.5" />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            :title="t('exportChat')"
            @click="exportChatMarkdown"
          >
            <Download class="h-3.5 w-3.5" />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            :title="t('clearChat')"
            @click="handleClearChat"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </Button>
          <Button
            v-if="store.selectedPeer.trust_state !== 'trusted'"
            size="sm"
            @click="store.startPair(store.selectedPeer)"
          >
            <ShieldCheck class="h-3.5 w-3.5" />
            {{ t('initiatePair') }}
          </Button>
          <Button
            v-else
            variant="ghost"
            size="sm"
            class="text-muted hover:text-danger"
            @click="store.unpairPeer(store.selectedPeer.endpoint_id)"
          >
            <Unlink class="h-3.5 w-3.5" />
            {{ t('unpair') }}
          </Button>

          <Button
            variant="outline"
            size="sm"
            @click="store.transferDrawerOpen = !store.transferDrawerOpen"
          >
            <ArrowLeftRight class="h-3.5 w-3.5" />
            {{ t('transfersBtn') }}
            <span
              v-if="store.activeTransferCount > 0"
              class="ml-0.5 rounded-full bg-accent px-1.5 text-[10px] font-semibold text-accent-foreground tabular-nums"
            >
              {{ store.activeTransferCount }}
            </span>
          </Button>
        </div>
      </header>

      <!-- Unpaired Notice Banner -->
      <div
        v-if="store.selectedPeer.trust_state !== 'trusted'"
        class="flex items-center justify-between border-b border-warning/25 bg-warning-soft px-4 py-2 text-xs text-warning"
      >
        <span>{{ t('unpairedBanner') }}</span>
        <button
          type="button"
          class="font-medium underline underline-offset-2 cursor-pointer"
          @click="store.startPair(store.selectedPeer)"
        >
          {{ t('pairNow') }}
        </button>
      </div>

      <!-- Filter Tabs Bar (All / Files / Images) -->
      <div class="flex shrink-0 items-center justify-between border-b border-border bg-surface-elevated px-4 py-1.5">
        <div class="flex items-center gap-1 rounded-lg bg-surface-muted p-0.5">
          <button
            type="button"
            :class="
              cn(
                'rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer',
                chatFilter === 'all' ? 'bg-surface text-foreground shadow-2xs' : 'text-muted hover:text-foreground',
              )
            "
            @click="chatFilter = 'all'"
          >
            {{ t('filterAll') }}
          </button>
          <button
            type="button"
            :class="
              cn(
                'flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer',
                chatFilter === 'files' ? 'bg-surface text-foreground shadow-2xs' : 'text-muted hover:text-foreground',
              )
            "
            @click="chatFilter = 'files'"
          >
            <FileText class="h-3 w-3" />
            {{ t('filterFiles') }}
            <span v-if="fileMessages.length > 0" class="font-mono text-[10px] opacity-75 tabular-nums">
              {{ fileMessages.length }}
            </span>
          </button>
          <button
            type="button"
            :class="
              cn(
                'flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer',
                chatFilter === 'images' ? 'bg-surface text-foreground shadow-2xs' : 'text-muted hover:text-foreground',
              )
            "
            @click="chatFilter = 'images'"
          >
            <ImageIcon class="h-3 w-3" />
            {{ t('filterImages') }}
            <span v-if="imageMessages.length > 0" class="font-mono text-[10px] opacity-75 tabular-nums">
              {{ imageMessages.length }}
            </span>
          </button>
        </div>

        <div v-if="chatFilter === 'files'" class="flex items-center gap-2 text-[11px] text-muted tabular-nums">
          <span>{{ t('fileStatsSummary', { n: fileMessages.length, bytes: formatBytes(totalFileBytes) }) }}</span>
          <Button variant="ghost" size="icon-sm" :title="t('openDownloadDir')" @click="store.openDownloadDir">
            <FolderOpen class="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      <!-- In-chat search bar -->
      <div
        v-if="chatSearchOpen"
        class="flex items-center gap-2 border-b border-border bg-surface-elevated px-4 py-2"
      >
        <Search class="h-3.5 w-3.5 text-muted" />
        <input
          v-model="chatSearchText"
          type="text"
          :placeholder="t('searchChatPlaceholder')"
          class="min-w-0 flex-1 bg-transparent text-xs text-foreground placeholder:text-muted-foreground focus:outline-none"
        />
        <Button variant="ghost" size="icon-sm" @click="chatSearchText = ''; chatSearchOpen = false">
          <X class="h-3.5 w-3.5" />
        </Button>
      </div>

      <!-- Toast Notification Banner -->
      <div
        v-if="store.toastMessage"
        :class="
          cn(
            'pointer-events-none absolute top-28 left-1/2 z-30 -translate-x-1/2 rounded-full border px-3.5 py-1.5 text-xs font-medium shadow-sm backdrop-blur-xs',
            store.toastMessage.type === 'error'
              ? 'border-danger/30 bg-danger-soft text-danger'
              : 'border-accent/30 bg-surface/95 text-foreground',
          )
        "
      >
        {{ store.toastMessage.text }}
      </div>

      <!-- Messages / Files / Images Timeline -->
      <div ref="messageListEl" class="flex-1 overflow-y-auto px-5 py-4">
        <!-- Empty states for filtered tabs -->
        <div
          v-if="chatFilter === 'files' && displayedMessages.length === 0"
          class="flex h-full flex-col items-center justify-center py-16 text-center text-xs text-muted-foreground"
        >
          <FileText class="mb-2 h-8 w-8 opacity-40" />
          <p>{{ t('noFilesInChat') }}</p>
        </div>

        <div
          v-else-if="chatFilter === 'images' && displayedMessages.length === 0"
          class="flex h-full flex-col items-center justify-center py-16 text-center text-xs text-muted-foreground"
        >
          <ImageIcon class="mb-2 h-8 w-8 opacity-40" />
          <p>{{ t('noImagesInChat') }}</p>
        </div>

        <!-- Image Grid View -->
        <div
          v-else-if="chatFilter === 'images'"
          class="mx-auto grid max-w-3xl grid-cols-2 gap-3 sm:grid-cols-3"
        >
          <div
            v-for="msg in displayedMessages"
            :key="msg.msg_id"
            class="group relative overflow-hidden rounded-xl border border-border bg-surface"
          >
            <button
              v-if="resolveAttachmentPreview(msg)"
              type="button"
              class="block aspect-square w-full cursor-zoom-in overflow-hidden bg-surface-muted"
              @click="previewImageUrl = resolveAttachmentPreview(msg)"
            >
              <img
                :src="resolveAttachmentPreview(msg)!"
                :alt="msg.attachment?.name"
                class="h-full w-full object-cover transition-transform duration-200 group-hover:scale-105"
              />
            </button>
            <div
              v-else
              class="flex aspect-square w-full flex-col items-center justify-center bg-surface-muted p-3 text-center text-muted"
            >
              <ImageIcon class="h-6 w-6 opacity-50" />
              <span class="mt-1.5 line-clamp-2 text-[11px]">{{ msg.attachment?.name }}</span>
            </div>
            <div class="flex items-center justify-between gap-1.5 border-t border-border px-2.5 py-1.5 text-[10px] text-muted">
              <div class="min-w-0">
                <div class="truncate font-medium text-foreground">{{ msg.attachment?.name }}</div>
                <div class="tabular-nums">{{ formatTime(msg.ts_ms) }} · {{ formatBytes(msg.attachment?.size ?? 0) }}</div>
              </div>
              <button
                v-if="msg.attachment && resolveTransferMeta(msg.attachment.task_id).savedPath && store.inTauri"
                type="button"
                class="shrink-0 rounded p-1 text-muted hover:bg-surface-muted hover:text-foreground cursor-pointer"
                :title="t('revealFile')"
                @click="store.revealInFolder(resolveTransferMeta(msg.attachment.task_id).savedPath!)"
              >
                <FolderOpen class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>

        <!-- Standard Timeline (All / Files) -->
        <div v-else class="mx-auto flex max-w-2xl flex-col gap-3">
          <div
            v-for="msg in displayedMessages"
            :key="msg.msg_id"
            :data-msg-id="msg.msg_id"
            :class="
              cn(
                'group flex flex-col',
                msg.nudge ? 'items-center' : msg.incoming ? 'items-start' : 'items-end',
              )
            "
          >
            <!-- Nudge System Pill -->
            <div
              v-if="msg.nudge"
              class="my-1 inline-flex items-center gap-1.5 rounded-full border border-border bg-surface px-3 py-1 text-[11px] text-muted"
            >
              <Vibrate class="h-3.5 w-3.5 text-accent" />
              <span>{{ msg.incoming ? t('nudgeReceivedLabel') : t('nudgeSentLabel') }}</span>
              <span class="opacity-65 tabular-nums">· {{ formatTime(msg.ts_ms) }}</span>
            </div>

            <!-- Message / File Bubble Row -->
            <template v-else>
              <div
                :class="
                  cn(
                    'flex max-w-[82%] items-end gap-1.5',
                    msg.incoming ? 'flex-row' : 'flex-row-reverse',
                  )
                "
              >
                <div
                  :class="
                    cn(
                      'min-w-0 rounded-2xl px-3.5 py-2.5 text-[13.5px] leading-relaxed',
                      msg.incoming
                        ? 'rounded-tl-sm border border-border bg-surface text-foreground'
                        : 'rounded-tr-sm bg-accent text-accent-foreground',
                      highlightedMsgId === msg.msg_id && 'pinedrop-highlight',
                    )
                  "
                >
                  <!-- Quoted / Reply Snippet -->
                  <button
                    v-if="msg.reply_to"
                    type="button"
                    :class="
                      cn(
                        'mb-1.5 block w-full rounded-lg border-l-2 px-2.5 py-1 text-left text-[11px] leading-snug cursor-pointer',
                        msg.incoming
                          ? 'border-accent bg-surface-muted/80 text-muted'
                          : 'border-white/50 bg-black/15 text-accent-foreground/90',
                      )
                    "
                    @click="scrollToMessage(msg.reply_to)"
                  >
                    <span class="font-semibold">{{ quoteAuthorName(msg.reply_to) }}：</span>
                    <span>{{ quotePreviewText(msg.reply_to) }}</span>
                  </button>

                  <!-- Rich Interactive File Card -->
                  <div v-if="msg.attachment" class="flex min-w-[230px] flex-col gap-2">
                    <button
                      v-if="resolveAttachmentPreview(msg)"
                      type="button"
                      class="overflow-hidden rounded-lg border border-black/10 cursor-zoom-in"
                      @click="previewImageUrl = resolveAttachmentPreview(msg)"
                    >
                      <img
                        :src="resolveAttachmentPreview(msg)!"
                        :alt="msg.attachment.name"
                        class="max-h-56 w-auto rounded-lg object-contain"
                      />
                    </button>

                    <div class="flex items-start gap-2.5">
                      <div
                        :class="
                          cn(
                            'flex h-9 w-9 shrink-0 items-center justify-center rounded-lg',
                            msg.incoming ? 'bg-accent-soft text-accent' : 'bg-white/15 text-accent-foreground',
                          )
                        "
                      >
                        <ImageIcon v-if="isImageFileName(msg.attachment.name)" class="h-4 w-4" />
                        <ArrowDownLeft v-else-if="msg.incoming" class="h-4 w-4" />
                        <ArrowUpRight v-else class="h-4 w-4" />
                      </div>
                      <div class="min-w-0 flex-1">
                        <div class="truncate text-xs font-medium">{{ msg.attachment.name }}</div>
                        <div
                          :class="
                            cn(
                              'mt-0.5 flex flex-wrap items-center gap-1.5 font-mono text-[11px] tabular-nums',
                              msg.incoming ? 'text-muted' : 'text-accent-foreground/80',
                            )
                          "
                        >
                          <span>{{ msg.incoming ? t('directionReceived') : t('directionSent') }}</span>
                          <span>·</span>
                          <span>{{ formatBytes(msg.attachment.size) }}</span>
                          <span v-if="msg.attachment.item_count > 1">
                            · {{ t('itemsCount', { n: msg.attachment.item_count }) }}
                          </span>
                          <template v-if="statusBadge(resolveTransferMeta(msg.attachment.task_id).status)">
                            <span>·</span>
                            <span
                              :class="
                                cn(
                                  'rounded px-1 py-0.5 text-[10px] font-sans font-medium leading-none',
                                  msg.incoming
                                    ? 'bg-surface-muted text-foreground/80'
                                    : 'bg-black/15 text-accent-foreground',
                                )
                              "
                            >
                              {{
                                resolveTransferMeta(msg.attachment.task_id).status === 'transferring'
                                  ? formatSpeed(resolveTransferMeta(msg.attachment.task_id).speedBps)
                                  : statusBadge(resolveTransferMeta(msg.attachment.task_id).status)?.label
                              }}
                            </span>
                          </template>
                        </div>
                      </div>
                    </div>

                    <!-- Inline Progress Bar when active -->
                    <Progress
                      v-if="
                        resolveTransferMeta(msg.attachment.task_id).status === 'transferring' ||
                        resolveTransferMeta(msg.attachment.task_id).status === 'paused'
                      "
                      :value="
                        transferPercent(
                          resolveTransferMeta(msg.attachment.task_id).bytesDone,
                          resolveTransferMeta(msg.attachment.task_id).totalBytes || msg.attachment.size,
                        )
                      "
                    />

                    <!-- Inline Action Row -->
                    <div
                      v-if="
                        (msg.incoming && resolveTransferMeta(msg.attachment.task_id).status === 'offered') ||
                        resolveTransferMeta(msg.attachment.task_id).status === 'transferring' ||
                        resolveTransferMeta(msg.attachment.task_id).status === 'paused' ||
                        (resolveTransferMeta(msg.attachment.task_id).savedPath && store.inTauri)
                      "
                      :class="
                        cn(
                          'flex flex-wrap items-center justify-end gap-1 border-t pt-1.5',
                          msg.incoming ? 'border-border/70' : 'border-white/20',
                        )
                      "
                    >
                      <template
                        v-if="msg.incoming && resolveTransferMeta(msg.attachment.task_id).status === 'offered'"
                      >
                        <Button
                          variant="outline"
                          size="sm"
                          class="h-6 px-2 text-[11px]"
                          @click="store.rejectTransfer(msg.attachment.task_id)"
                        >
                          {{ t('reject') }}
                        </Button>
                        <Button
                          size="sm"
                          class="h-6 px-2 text-[11px]"
                          @click="store.acceptTransfer(msg.attachment.task_id)"
                        >
                          {{ t('accept') }}
                        </Button>
                      </template>

                      <template
                        v-else-if="
                          resolveTransferMeta(msg.attachment.task_id).status === 'transferring' ||
                          resolveTransferMeta(msg.attachment.task_id).status === 'paused'
                        "
                      >
                        <button
                          v-if="
                            !msg.incoming &&
                            resolveTransferMeta(msg.attachment.task_id).status === 'transferring'
                          "
                          type="button"
                          class="inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] opacity-85 hover:opacity-100 cursor-pointer"
                          @click="store.pauseTransfer(msg.attachment.task_id)"
                        >
                          <Pause class="h-3 w-3" />
                          {{ t('pause') }}
                        </button>
                        <button
                          v-if="
                            !msg.incoming &&
                            resolveTransferMeta(msg.attachment.task_id).status === 'paused'
                          "
                          type="button"
                          class="inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] opacity-85 hover:opacity-100 cursor-pointer"
                          @click="store.resumeTransfer(msg.attachment.task_id)"
                        >
                          <Play class="h-3 w-3" />
                          {{ t('resume') }}
                        </button>
                        <button
                          type="button"
                          class="inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] opacity-85 hover:opacity-100 cursor-pointer"
                          @click="store.cancelTransfer(msg.attachment.task_id)"
                        >
                          <X class="h-3 w-3" />
                          {{ t('cancel') }}
                        </button>
                      </template>

                      <template
                        v-if="resolveTransferMeta(msg.attachment.task_id).savedPath && store.inTauri"
                      >
                        <button
                          type="button"
                          :class="
                            cn(
                              'inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] cursor-pointer',
                              msg.incoming
                                ? 'text-muted hover:bg-surface-muted hover:text-foreground'
                                : 'text-accent-foreground/90 hover:bg-black/15',
                            )
                          "
                          @click="store.openFile(resolveTransferMeta(msg.attachment.task_id).savedPath!)"
                        >
                          <ExternalLink class="h-3 w-3" />
                          {{ t('openFile') }}
                        </button>
                        <button
                          type="button"
                          :class="
                            cn(
                              'inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] cursor-pointer',
                              msg.incoming
                                ? 'text-muted hover:bg-surface-muted hover:text-foreground'
                                : 'text-accent-foreground/90 hover:bg-black/15',
                            )
                          "
                          @click="store.revealInFolder(resolveTransferMeta(msg.attachment.task_id).savedPath!)"
                        >
                          <FolderOpen class="h-3 w-3" />
                          {{ t('revealFile') }}
                        </button>
                      </template>
                    </div>
                  </div>

                  <!-- Plain Text Message -->
                  <p v-else class="whitespace-pre-wrap break-words">{{ msg.text }}</p>
                </div>

                <!-- Hover Actions (Reply / Copy / Resend) -->
                <div class="mb-1 flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100">
                  <button
                    type="button"
                    class="flex h-6 w-6 items-center justify-center rounded-md text-muted hover:bg-surface-muted hover:text-foreground cursor-pointer"
                    :title="t('replyBtn')"
                    @click="startReply(msg)"
                  >
                    <CornerUpLeft class="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    class="flex h-6 w-6 items-center justify-center rounded-md text-muted hover:bg-surface-muted hover:text-foreground cursor-pointer"
                    :title="copiedMsgId === msg.msg_id ? t('copiedMsg') : t('copyMsg')"
                    @click="copyMessageText(msg)"
                  >
                    <Check v-if="copiedMsgId === msg.msg_id" class="h-3.5 w-3.5 text-accent" />
                    <Copy v-else class="h-3.5 w-3.5" />
                  </button>
                  <button
                    v-if="!msg.incoming && !msg.attachment && msg.status === 'failed'"
                    type="button"
                    class="flex h-6 w-6 items-center justify-center rounded-md text-danger hover:bg-danger-soft cursor-pointer"
                    :title="t('resendMsg')"
                    @click="store.resendMessage(msg)"
                  >
                    <RotateCw class="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>

              <div class="mt-1 flex items-center gap-1 px-1 text-[10px] text-muted-foreground tabular-nums">
                <span>{{ formatTime(msg.ts_ms) }}</span>
                <template v-if="!msg.incoming">
                  <span v-if="msg.status === 'failed'" class="text-danger">{{ t('sendFailed') }}</span>
                  <CheckCheck v-else-if="msg.status === 'read' || msg.status === 'delivered'" class="h-3 w-3 text-accent" />
                  <Check v-else class="h-3 w-3" />
                </template>
              </div>
            </template>
          </div>
        </div>
      </div>

      <!-- Composer -->
      <div class="border-t border-border bg-surface px-4 py-3">
        <div class="mx-auto max-w-2xl space-y-2">
          <!-- Staged Screenshot Preview -->
          <div
            v-if="store.stagedScreenshot"
            class="flex items-center justify-between gap-3 rounded-xl border border-accent/40 bg-accent-soft/40 p-2.5"
          >
            <div class="flex min-w-0 items-center gap-2.5">
              <button
                type="button"
                class="h-12 w-16 shrink-0 cursor-zoom-in overflow-hidden rounded-lg border border-border bg-surface"
                @click="previewImageUrl = store.stagedScreenshot?.preview_data_url ?? null"
              >
                <img
                  :src="store.stagedScreenshot.preview_data_url"
                  :alt="store.stagedScreenshot.file_name"
                  class="h-full w-full object-cover"
                />
              </button>
              <div class="min-w-0">
                <div class="truncate text-xs font-medium text-foreground">
                  {{ store.stagedScreenshot.file_name }}
                </div>
                <div class="text-[11px] text-muted tabular-nums">
                  {{ formatBytes(store.stagedScreenshot.size) }} · {{ t('screenshotReadyHint') }}
                </div>
              </div>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <Button variant="outline" size="sm" @click="store.openScreenshotEditor()">
                {{ t('editorEditBtn') }}
              </Button>
              <Button variant="ghost" size="icon-sm" :title="t('cancel')" @click="store.discardStagedScreenshot">
                <X class="h-4 w-4" />
              </Button>
              <Button size="sm" @click="store.sendStagedScreenshot">
                <Send class="h-3.5 w-3.5" />
                {{ t('screenshotSendNow') }}
              </Button>
            </div>
          </div>

          <!-- Active Reply Bar -->
          <div
            v-if="store.replyingTo"
            class="flex items-center justify-between gap-2 rounded-lg border border-border bg-surface-elevated px-3 py-1.5 text-xs text-muted"
          >
            <div class="flex min-w-0 items-center gap-1.5">
              <CornerUpLeft class="h-3.5 w-3.5 shrink-0 text-accent" />
              <span class="shrink-0 font-medium text-foreground">
                {{ t('replyingTo', { name: quoteAuthorName(store.replyingTo.msg_id) }) }}:
              </span>
              <span class="truncate">{{ quotePreviewText(store.replyingTo.msg_id) }}</span>
            </div>
            <Button variant="ghost" size="icon-sm" @click="store.replyingTo = null">
              <X class="h-3.5 w-3.5" />
            </Button>
          </div>

          <!-- Input Box -->
          <div class="rounded-xl border border-border bg-surface-elevated p-2 focus-within:border-accent">
            <textarea
              ref="composerInputEl"
              v-model="draft"
              rows="2"
              :placeholder="
                store.sendShortcut === 'ctrl_enter'
                  ? t('composerPlaceholderCtrlEnter')
                  : t('composerPlaceholder')
              "
              class="w-full resize-none bg-transparent px-1.5 py-0.5 text-[13.5px] text-foreground placeholder:text-muted-foreground focus:outline-none"
              @keydown="handleKeydown"
              @paste="handlePaste"
            />
            <div class="mt-1 flex items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-0.5">
                <input ref="fileInput" type="file" multiple class="hidden" @change="onFileSelected" />
                <Button variant="ghost" size="sm" @click="triggerFilePicker">
                  <Paperclip class="h-3.5 w-3.5" />
                  {{ t('sendFile') }}
                </Button>
                <Button v-if="store.inTauri" variant="ghost" size="sm" @click="triggerFolderPicker">
                  <FolderOpen class="h-3.5 w-3.5" />
                  {{ t('sendFolder') }}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  :disabled="store.capturingScreenshot"
                  :title="
                    store.screenshotShortcut
                      ? `${t('screenshotBtn')} (${formatShortcut(store.screenshotShortcut)})`
                      : t('screenshotBtn')
                  "
                  @click="store.captureScreenshot"
                >
                  <Scissors class="h-3.5 w-3.5" />
                  {{ store.capturingScreenshot ? t('screenshotCapturing') : t('screenshotBtn') }}
                </Button>
                <Button
                  v-if="store.inTauri"
                  variant="ghost"
                  size="icon-sm"
                  :class="store.screenshotHideWindow ? 'text-accent' : 'text-muted'"
                  :title="t('screenshotHideWindow')"
                  @click="store.screenshotHideWindow = !store.screenshotHideWindow"
                >
                  <EyeOff class="h-3.5 w-3.5" />
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  :disabled="nudgeCooldownSeconds > 0"
                  :title="
                    store.nudgeShortcut
                      ? `${t('nudgeBtn')} (${formatShortcut(store.nudgeShortcut)})`
                      : t('nudgeBtn')
                  "
                  @click="store.sendNudge"
                >
                  <Vibrate class="h-3.5 w-3.5" />
                  {{
                    nudgeCooldownSeconds > 0
                      ? t('nudgeCooldown', { s: nudgeCooldownSeconds })
                      : t('nudgeBtn')
                  }}
                </Button>
              </div>
              <Button size="sm" :disabled="!draft.trim() && !store.stagedScreenshot" @click="handleSend">
                <Send class="h-3.5 w-3.5" />
                {{ t('send') }}
              </Button>
            </div>
          </div>
        </div>
      </div>

      <!-- Full-pane Drop Overlay -->
      <div
        v-if="isDragging"
        class="pointer-events-none absolute inset-3 z-20 flex flex-col items-center justify-center rounded-2xl border-2 border-dashed border-accent bg-surface/90 backdrop-blur-xs"
      >
        <div class="flex h-14 w-14 items-center justify-center rounded-2xl bg-accent-soft text-accent">
          <FileUp class="h-7 w-7" />
        </div>
        <p class="mt-3 text-sm font-semibold text-foreground">
          {{ t('dropTitle', { name: store.selectedPeer.nickname }) }}
        </p>
        <p class="mt-1 text-xs text-muted">{{ t('dropDesc') }}</p>
      </div>

      <!-- Image Lightbox Preview -->
      <div
        v-if="previewImageUrl"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-6 backdrop-blur-xs"
        @click.self="previewImageUrl = null"
      >
        <button
          type="button"
          class="absolute top-4 right-4 flex h-9 w-9 items-center justify-center rounded-full bg-white/15 text-white hover:bg-white/25 cursor-pointer"
          @click="previewImageUrl = null"
        >
          <X class="h-5 w-5" />
        </button>
        <img
          :src="previewImageUrl"
          :alt="t('imagePreviewAlt')"
          class="max-h-[88vh] max-w-[90vw] rounded-xl object-contain"
        />
      </div>
    </template>
  </main>
</template>
