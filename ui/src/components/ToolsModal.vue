<script setup lang="ts">
import { Check, Copy, Link2, Megaphone, QrCode, X } from 'lucide-vue-next'
import QRCode from 'qrcode'
import { computed, ref, watch } from 'vue'
import Button from '@/components/ui/Button.vue'
import { useI18n } from '@/lib/i18n'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { t } = useI18n()

const qrDataUrl = ref('')
const myUri = ref('')
const copiedKey = ref<string | null>(null)

const broadcastText = ref('')
const selectedBroadcastIds = ref<string[]>([])
const broadcastMsg = ref('')

const manualTarget = ref('')
const manualNick = ref('')
const manualMsg = ref('')
const manualErr = ref('')

const onlineTrusted = computed(() =>
  store.peers.filter((p) => p.trust_state === 'trusted' && p.online),
)

watch(
  () => store.toolsOpen,
  async (open) => {
    if (open) {
      broadcastMsg.value = ''
      manualMsg.value = ''
      manualErr.value = ''
      selectedBroadcastIds.value = onlineTrusted.value.map((p) => p.endpoint_id)
      myUri.value = await store.getDirectConnectUri()
      if (store.webdropStatus.url) {
        qrDataUrl.value = await QRCode.toDataURL(store.webdropStatus.url, { width: 200, margin: 1 })
      }
    }
  },
)

watch(
  () => store.webdropStatus.url,
  async (url) => {
    qrDataUrl.value = url ? await QRCode.toDataURL(url, { width: 200, margin: 1 }) : ''
  },
)

async function copyText(text: string, key: string) {
  await navigator.clipboard.writeText(text)
  copiedKey.value = key
  window.setTimeout(() => {
    if (copiedKey.value === key) copiedKey.value = null
  }, 1600)
}

async function handleToggleWebDrop() {
  await store.toggleWebDrop()
}

function togglePeerId(id: string) {
  if (selectedBroadcastIds.value.includes(id)) {
    selectedBroadcastIds.value = selectedBroadcastIds.value.filter((x) => x !== id)
  } else {
    selectedBroadcastIds.value.push(id)
  }
}

async function handleBroadcast() {
  const n = await store.broadcastText(selectedBroadcastIds.value, broadcastText.value)
  if (n > 0) {
    broadcastMsg.value = t('broadcastSentOk', { n })
    broadcastText.value = ''
  }
}

async function handleManualConnect() {
  manualMsg.value = ''
  manualErr.value = ''
  try {
    const res = await store.manualConnect(manualTarget.value, manualNick.value || undefined)
    manualMsg.value = t('manualSentOk', { res })
    manualTarget.value = ''
    manualNick.value = ''
  } catch (err) {
    manualErr.value = err instanceof Error ? err.message : String(err)
  }
}
</script>

<template>
  <div
    v-if="store.toolsOpen"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-xs"
    @click.self="store.toolsOpen = false"
  >
    <div class="w-full max-w-md rounded-2xl border border-border bg-surface p-5">
      <div class="flex items-center justify-between border-b border-border pb-3">
        <h2 class="text-sm font-semibold">{{ t('toolsTitle') }}</h2>
        <Button variant="ghost" size="icon-sm" @click="store.toolsOpen = false">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <!-- Tabs -->
      <div class="mt-3 grid grid-cols-3 gap-1 rounded-xl border border-border bg-surface-muted p-1">
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-medium transition-colors cursor-pointer',
            store.toolsTab === 'qr' ? 'bg-surface text-foreground' : 'text-muted hover:text-foreground',
          ]"
          @click="store.toolsTab = 'qr'"
        >
          <QrCode class="h-3.5 w-3.5" />
          {{ t('tabQrDrop') }}
        </button>
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-medium transition-colors cursor-pointer',
            store.toolsTab === 'broadcast' ? 'bg-surface text-foreground' : 'text-muted hover:text-foreground',
          ]"
          @click="store.toolsTab = 'broadcast'"
        >
          <Megaphone class="h-3.5 w-3.5" />
          {{ t('tabBroadcast') }}
        </button>
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-medium transition-colors cursor-pointer',
            store.toolsTab === 'manual' ? 'bg-surface text-foreground' : 'text-muted hover:text-foreground',
          ]"
          @click="store.toolsTab = 'manual'"
        >
          <Link2 class="h-3.5 w-3.5" />
          {{ t('tabManualConnect') }}
        </button>
      </div>

      <!-- Phone QR WebDrop -->
      <div v-if="store.toolsTab === 'qr'" class="mt-4 flex flex-col items-center text-center">
        <p class="text-xs leading-relaxed text-muted">{{ t('qrDesc') }}</p>

        <div
          v-if="store.webdropStatus.running && qrDataUrl"
          class="my-4 flex flex-col items-center gap-2 rounded-2xl border border-border bg-white p-3"
        >
          <img :src="qrDataUrl" alt="QR Code" class="h-44 w-44" />
        </div>

        <div
          v-if="store.webdropStatus.url"
          class="mb-4 flex w-full items-center gap-2 rounded-lg border border-border bg-surface-elevated px-3 py-2"
        >
          <span class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {{ store.webdropStatus.url }}
          </span>
          <Button
            variant="ghost"
            size="sm"
            @click="copyText(store.webdropStatus.url, 'qr')"
          >
            <Check v-if="copiedKey === 'qr'" class="h-3.5 w-3.5 text-accent" />
            <Copy v-else class="h-3.5 w-3.5" />
            {{ copiedKey === 'qr' ? t('copied') : t('copyBtn') }}
          </Button>
        </div>

        <Button
          :variant="store.webdropStatus.running ? 'danger' : 'default'"
          class="w-full"
          @click="handleToggleWebDrop"
        >
          {{ store.webdropStatus.running ? t('qrStopBtn') : t('qrStartBtn') }}
        </Button>
      </div>

      <!-- Broadcast -->
      <div v-else-if="store.toolsTab === 'broadcast'" class="mt-4 space-y-3">
        <div class="text-xs font-medium text-muted">{{ t('broadcastSelectPeers') }}</div>
        <div v-if="onlineTrusted.length === 0" class="rounded-lg border border-border bg-surface-muted/40 py-6 text-center text-xs text-muted">
          {{ t('broadcastEmpty') }}
        </div>
        <div v-else class="max-h-32 space-y-1.5 overflow-y-auto">
          <label
            v-for="p in onlineTrusted"
            :key="p.endpoint_id"
            class="flex cursor-pointer items-center justify-between rounded-lg border border-border bg-surface-elevated px-3 py-2 text-xs"
          >
            <span>{{ p.nickname }}</span>
            <input
              type="checkbox"
              :checked="selectedBroadcastIds.includes(p.endpoint_id)"
              class="h-4 w-4 accent-[var(--accent)]"
              @change="togglePeerId(p.endpoint_id)"
            />
          </label>
        </div>

        <textarea
          v-model="broadcastText"
          rows="3"
          :placeholder="t('broadcastPlaceholder')"
          class="w-full resize-none rounded-lg border border-border bg-surface-elevated p-2.5 text-xs focus:border-accent focus:outline-none"
        />

        <div v-if="broadcastMsg" class="rounded-lg bg-accent-soft px-3 py-2 text-[11px] text-accent">
          {{ broadcastMsg }}
        </div>

        <Button
          class="w-full"
          :disabled="!broadcastText.trim() || selectedBroadcastIds.length === 0"
          @click="handleBroadcast"
        >
          <Megaphone class="h-3.5 w-3.5" />
          {{ t('broadcastSendBtn') }} ({{ selectedBroadcastIds.length }})
        </Button>
      </div>

      <!-- Manual Connect -->
      <div v-else class="mt-4 space-y-3">
        <div>
          <label class="text-xs font-medium text-muted">{{ t('manualMyUri') }}</label>
          <div class="mt-1.5 flex items-center gap-2 rounded-lg border border-border bg-surface-muted/60 px-2.5 py-2">
            <span class="min-w-0 flex-1 truncate font-mono text-[10.5px] text-foreground">{{ myUri }}</span>
            <Button variant="ghost" size="sm" @click="copyText(myUri, 'uri')">
              <Check v-if="copiedKey === 'uri'" class="h-3.5 w-3.5 text-accent" />
              <Copy v-else class="h-3.5 w-3.5" />
            </Button>
          </div>
        </div>

        <div>
          <label class="text-xs font-medium text-muted">{{ t('manualTargetLabel') }}</label>
          <input
            v-model="manualTarget"
            type="text"
            :placeholder="t('manualTargetPlaceholder')"
            class="mt-1.5 h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 font-mono text-xs focus:border-accent focus:outline-none"
          />
        </div>

        <input
          v-model="manualNick"
          type="text"
          :placeholder="t('manualNickPlaceholder')"
          class="h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 text-xs focus:border-accent focus:outline-none"
        />

        <div v-if="manualMsg" class="rounded-lg bg-accent-soft px-3 py-2 text-[11px] text-accent">
          {{ manualMsg }}
        </div>
        <div v-if="manualErr" class="rounded-lg bg-danger-soft px-3 py-2 text-[11px] text-danger">
          {{ manualErr }}
        </div>

        <Button class="w-full" :disabled="!manualTarget.trim()" @click="handleManualConnect">
          {{ t('manualConnectBtn') }}
        </Button>
      </div>
    </div>
  </div>
</template>
