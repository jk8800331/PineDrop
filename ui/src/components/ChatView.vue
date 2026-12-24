<script setup lang="ts">
import { getCurrentWebview } from '@tauri-apps/api/webview'
import {
  ArrowLeftRight,
  Check,
  CheckCheck,
  Download,
  FileUp,
  FolderOpen,
  Laptop,
  Monitor,
  Paperclip,
  Search,
  Send,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Unlink,
  X,
} from 'lucide-vue-next'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useI18n } from '@/lib/i18n'
import { cn, formatBytes, formatTime } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { t } = useI18n()
const draft = ref('')
const isDragging = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)
const messageListEl = ref<HTMLElement | null>(null)
const previewImageUrl = ref<string | null>(null)
const chatSearchOpen = ref(false)
const chatSearchText = ref('')
const displayedMessages = computed(() => {
  const q = chatSearchText.value.trim().toLowerCase()
  if (!q) return store.activeMessages
  return store.activeMessages.filter((m) => m.text.toLowerCase().includes(q))
})
let unlistenDrag: (() => void) | null = null

function exportChatMarkdown() {
  const peer = store.selectedPeer
  if (!peer) return
  const lines = [`# PineDrop Chat — ${peer.nickname} (${peer.fingerprint})`, '']
  for (const m of store.activeMessages) {
    const who = m.incoming ? peer.nickname : store.profile.nickname
    lines.push(`- **${who}** (${formatTime(m.ts_ms)}): ${m.text}`)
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

onMounted(async () => {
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
  unlistenDrag?.()
})

watch(
  () => store.activeMessages.length,
  async () => {
    await nextTick()
    if (messageListEl.value) {
      messageListEl.value.scrollTop = messageListEl.value.scrollHeight
    }
  },
  { immediate: true },
)

async function handleSend() {
  const text = draft.value.trim()
  if (!text) return
  draft.value = ''
  await store.sendText(text)
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey) {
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
    class="relative flex h-full min-w-0 flex-1 flex-col bg-canvas"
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
          <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-surface-muted text-foreground">
            <Laptop v-if="store.selectedPeer.os === 'macos'" class="h-4 w-4" />
            <Monitor v-else class="h-4 w-4" />
          </div>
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
              <span>{{ store.selectedPeer.online ? t('lanDirectOnline') : t('offline') }}</span>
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

      <!-- Messages Timeline -->
      <div ref="messageListEl" class="flex-1 overflow-y-auto px-5 py-4">
        <div class="mx-auto flex max-w-2xl flex-col gap-3">
          <div
            v-for="msg in displayedMessages"
            :key="msg.msg_id"
            :class="cn('flex flex-col', msg.incoming ? 'items-start' : 'items-end')"
          >
            <div
              :class="
                cn(
                  'max-w-[78%] rounded-2xl px-3.5 py-2.5 text-[13.5px] leading-relaxed',
                  msg.incoming
                    ? 'rounded-tl-sm border border-border bg-surface text-foreground'
                    : 'rounded-tr-sm bg-accent text-accent-foreground',
                )
              "
            >
              <div v-if="msg.attachment" class="flex flex-col gap-2">
                <button
                  v-if="msg.attachment.preview_url"
                  type="button"
                  class="overflow-hidden rounded-lg border border-black/10 cursor-zoom-in"
                  @click="previewImageUrl = msg.attachment.preview_url ?? null"
                >
                  <img
                    :src="msg.attachment.preview_url"
                    :alt="msg.attachment.name"
                    class="max-h-56 w-auto rounded-lg object-contain"
                  />
                </button>
                <div
                  class="flex items-center gap-2.5 cursor-pointer"
                  @click="
                    (() => {
                      const task = store.transfers.find((tr) => tr.task_id === msg.attachment?.task_id)
                      if (task?.saved_path && store.inTauri) void store.revealInFolder(task.saved_path)
                    })()
                  "
                >
                  <div
                    :class="
                      cn(
                        'flex h-9 w-9 shrink-0 items-center justify-center rounded-lg',
                        msg.incoming ? 'bg-accent-soft text-accent' : 'bg-white/15 text-accent-foreground',
                      )
                    "
                  >
                    <FolderOpen class="h-4 w-4" />
                  </div>
                  <div class="min-w-0">
                    <div class="truncate text-xs font-medium">{{ msg.attachment.name }}</div>
                    <div
                      :class="
                        cn(
                          'mt-0.5 font-mono text-[11px] tabular-nums',
                          msg.incoming ? 'text-muted' : 'text-accent-foreground/80',
                        )
                      "
                    >
                      {{ formatBytes(msg.attachment.size) }}
                      <span v-if="msg.attachment.item_count > 1">
                        · {{ t('itemsCount', { n: msg.attachment.item_count }) }}
                      </span>
                    </div>
                  </div>
                </div>
              </div>
              <p v-else class="whitespace-pre-wrap break-words">{{ msg.text }}</p>
            </div>

            <div class="mt-1 flex items-center gap-1 px-1 text-[10px] text-muted-foreground tabular-nums">
              <span>{{ formatTime(msg.ts_ms) }}</span>
              <template v-if="!msg.incoming">
                <CheckCheck v-if="msg.status === 'read' || msg.status === 'delivered'" class="h-3 w-3 text-accent" />
                <Check v-else class="h-3 w-3" />
              </template>
            </div>
          </div>
        </div>
      </div>

      <!-- Composer -->
      <div class="border-t border-border bg-surface px-4 py-3">
        <div class="mx-auto max-w-2xl rounded-xl border border-border bg-surface-elevated p-2 focus-within:border-accent">
          <textarea
            v-model="draft"
            rows="2"
            :placeholder="t('composerPlaceholder')"
            class="w-full resize-none bg-transparent px-1.5 py-0.5 text-[13.5px] text-foreground placeholder:text-muted-foreground focus:outline-none"
            @keydown="handleKeydown"
            @paste="handlePaste"
          />
          <div class="mt-1 flex items-center justify-between">
            <div class="flex items-center gap-1">
              <input ref="fileInput" type="file" multiple class="hidden" @change="onFileSelected" />
              <Button variant="ghost" size="sm" @click="triggerFilePicker">
                <Paperclip class="h-3.5 w-3.5" />
                {{ t('sendFile') }}
              </Button>
              <Button v-if="store.inTauri" variant="ghost" size="sm" @click="triggerFolderPicker">
                <FolderOpen class="h-3.5 w-3.5" />
                {{ t('sendFolder') }}
              </Button>
              <span class="hidden text-[11px] text-muted-foreground sm:inline">
                {{ t('directHint') }}
              </span>
            </div>
            <Button size="sm" :disabled="!draft.trim()" @click="handleSend">
              <Send class="h-3.5 w-3.5" />
              {{ t('send') }}
            </Button>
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
