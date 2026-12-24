<script setup lang="ts">
import {
  Check,
  Copy,
  Laptop,
  MessageSquare,
  Monitor,
  ShieldAlert,
  ShieldCheck,
  Unlink,
  Vibrate,
  X,
} from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useI18n } from '@/lib/i18n'
import { presenceMeta, presenceTooltip } from '@/lib/presence'
import type { UserPresence } from '@/lib/types'
import { cn, formatTime } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { t } = useI18n()

const isSelf = computed(() => store.profileDialogTarget === 'self')
const targetPeer = computed(() => {
  const id = store.profileDialogTarget
  if (!id || id === 'self') return null
  return store.peers.find((p) => p.endpoint_id === id) ?? null
})
const visible = computed(() => isSelf.value || targetPeer.value !== null)

const nicknameDraft = ref('')
const presenceDraft = ref<UserPresence>('online')
const statusTextDraft = ref('')
const saving = ref(false)
const copiedId = ref(false)

const presenceOptions: Array<{ value: UserPresence; labelKey: 'presenceOnline' | 'presenceBusy' | 'presenceAway' | 'presenceInvisible' }> = [
  { value: 'online', labelKey: 'presenceOnline' },
  { value: 'busy', labelKey: 'presenceBusy' },
  { value: 'away', labelKey: 'presenceAway' },
  { value: 'invisible', labelKey: 'presenceInvisible' },
]

watch(
  () => store.profileDialogTarget,
  (target) => {
    copiedId.value = false
    if (target === 'self') {
      nicknameDraft.value = store.profile.nickname
      presenceDraft.value = store.profile.presence
      statusTextDraft.value = store.profile.status_text
    }
  },
)

function osLabel(os: string) {
  if (os === 'macos') return 'macOS'
  if (os === 'windows') return 'Windows'
  if (os === 'linux') return 'Linux'
  return 'LAN'
}

async function copyEndpointId(id: string) {
  try {
    await navigator.clipboard.writeText(id)
    copiedId.value = true
    window.setTimeout(() => {
      copiedId.value = false
    }, 1500)
  } catch {
    // ignore clipboard errors
  }
}

async function saveSelf() {
  saving.value = true
  try {
    if (nicknameDraft.value.trim()) {
      await store.updateNickname(nicknameDraft.value.trim())
    }
    await store.updatePresence(presenceDraft.value, statusTextDraft.value)
    store.showToast(
      t('presenceUpdated', { status: presenceMeta(presenceDraft.value, true, true).label }),
      'info',
      2200,
    )
    store.closeProfileDialog()
  } finally {
    saving.value = false
  }
}

function messagePeer() {
  if (!targetPeer.value) return
  void store.selectPeer(targetPeer.value.endpoint_id)
  store.closeProfileDialog()
}

async function nudgePeer() {
  if (!targetPeer.value) return
  await store.selectPeer(targetPeer.value.endpoint_id)
  await store.sendNudge()
  store.closeProfileDialog()
}
</script>

<template>
  <div
    v-if="visible"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-xs"
    @click.self="store.closeProfileDialog"
  >
    <div class="w-full max-w-sm rounded-2xl border border-border bg-surface p-5 shadow-xl">
      <div class="flex items-center justify-between border-b border-border pb-3">
        <h2 class="text-sm font-semibold">
          {{ isSelf ? t('profileTitleSelf') : t('profileTitlePeer') }}
        </h2>
        <Button variant="ghost" size="icon-sm" @click="store.closeProfileDialog">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <!-- Self Profile Editor -->
      <div v-if="isSelf" class="mt-4 space-y-4">
        <div class="flex items-center gap-3">
          <div class="relative flex h-14 w-14 shrink-0 items-center justify-center rounded-2xl border border-border bg-accent-soft text-accent">
            <Laptop v-if="store.profile.os === 'macos'" class="h-7 w-7" />
            <Monitor v-else class="h-7 w-7" />
            <span
              :class="
                cn(
                  'absolute -right-0.5 -bottom-0.5 h-3.5 w-3.5 rounded-full ring-2 ring-surface',
                  presenceMeta(presenceDraft, true, true).dotClass,
                )
              "
              :title="presenceTooltip(presenceDraft, statusTextDraft, true, true)"
            />
          </div>
          <div class="min-w-0 flex-1">
            <div class="truncate text-sm font-semibold">{{ store.profile.nickname }}</div>
            <div class="mt-0.5 flex items-center gap-1.5 text-xs text-muted">
              <span :class="cn('rounded-full px-2 py-0.5 text-[11px] font-medium', presenceMeta(presenceDraft, true, true).badgeClass)">
                {{ presenceMeta(presenceDraft, true, true).label }}
              </span>
            </div>
          </div>
        </div>

        <div>
          <label class="text-xs font-medium text-muted">{{ t('nicknameLabel') }}</label>
          <input
            v-model="nicknameDraft"
            type="text"
            class="mt-1.5 h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 text-sm text-foreground focus:border-accent focus:outline-none"
          />
        </div>

        <div>
          <label class="text-xs font-medium text-muted">{{ t('profileStatusLabel') }}</label>
          <div class="mt-1.5 grid grid-cols-2 gap-1.5">
            <button
              v-for="opt in presenceOptions"
              :key="opt.value"
              type="button"
              :class="
                cn(
                  'flex items-center gap-2 rounded-lg border px-2.5 py-2 text-xs font-medium transition-colors cursor-pointer',
                  presenceDraft === opt.value
                    ? 'border-accent bg-accent-soft/60 text-foreground'
                    : 'border-border bg-surface-elevated text-muted hover:text-foreground',
                )
              "
              @click="presenceDraft = opt.value"
            >
              <span :class="cn('h-2.5 w-2.5 shrink-0 rounded-full', presenceMeta(opt.value, true, true).dotClass)" />
              <span>{{ t(opt.labelKey) }}</span>
            </button>
          </div>
          <p v-if="presenceDraft === 'invisible'" class="mt-1.5 text-[11px] text-muted">
            {{ t('presenceInvisibleHint') }}
          </p>
        </div>

        <div>
          <label class="text-xs font-medium text-muted">{{ t('profileStatusTextLabel') }}</label>
          <input
            v-model="statusTextDraft"
            type="text"
            maxlength="60"
            :placeholder="t('statusTextPlaceholder')"
            class="mt-1.5 h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 text-xs text-foreground placeholder:text-muted-foreground focus:border-accent focus:outline-none"
          />
        </div>

        <div class="rounded-xl border border-border bg-surface-elevated px-3 py-2.5 text-[11px] text-muted space-y-1">
          <div class="flex items-center justify-between">
            <span>{{ t('fingerprint') }}</span>
            <span class="font-mono text-foreground">{{ store.profile.fingerprint }}</span>
          </div>
          <div class="flex items-center justify-between gap-2">
            <span>{{ t('profileEndpointIdLabel') }}</span>
            <button
              type="button"
              class="inline-flex max-w-[190px] items-center gap-1 truncate font-mono text-foreground hover:text-accent cursor-pointer"
              @click="copyEndpointId(store.profile.endpoint_id)"
            >
              <span class="truncate">{{ store.profile.endpoint_id }}</span>
              <Check v-if="copiedId" class="h-3 w-3 shrink-0 text-accent" />
              <Copy v-else class="h-3 w-3 shrink-0 opacity-70" />
            </button>
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-1">
          <Button variant="outline" @click="store.closeProfileDialog">{{ t('cancel') }}</Button>
          <Button :disabled="saving" @click="saveSelf">{{ t('save') }}</Button>
        </div>
      </div>

      <!-- Peer Profile Card -->
      <div v-else-if="targetPeer" class="mt-4 space-y-4">
        <div class="flex items-center gap-3.5">
          <div class="relative flex h-14 w-14 shrink-0 items-center justify-center rounded-2xl border border-border bg-surface-elevated text-foreground">
            <Laptop v-if="targetPeer.os === 'macos'" class="h-7 w-7" />
            <Monitor v-else class="h-7 w-7" />
            <span
              :class="
                cn(
                  'absolute -right-0.5 -bottom-0.5 h-3.5 w-3.5 rounded-full ring-2 ring-surface',
                  presenceMeta(targetPeer.presence, targetPeer.online).dotClass,
                )
              "
              :title="presenceTooltip(targetPeer.presence, targetPeer.status_text, targetPeer.online)"
            />
          </div>
          <div class="min-w-0 flex-1">
            <div class="truncate text-base font-semibold text-foreground">{{ targetPeer.nickname }}</div>
            <div class="mt-1 flex flex-wrap items-center gap-1.5">
              <span
                :class="
                  cn(
                    'inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium',
                    presenceMeta(targetPeer.presence, targetPeer.online).badgeClass,
                  )
                "
              >
                <span :class="cn('h-1.5 w-1.5 rounded-full', presenceMeta(targetPeer.presence, targetPeer.online).dotClass)" />
                {{ presenceMeta(targetPeer.presence, targetPeer.online).label }}
              </span>
              <Badge v-if="targetPeer.trust_state === 'trusted'" variant="accent">
                <ShieldCheck class="h-3 w-3" />
                {{ t('pairedTrusted') }}
              </Badge>
              <Badge v-else variant="warning">
                <ShieldAlert class="h-3 w-3" />
                {{ t('unpaired') }}
              </Badge>
            </div>
          </div>
        </div>

        <div
          v-if="targetPeer.online && targetPeer.status_text"
          class="rounded-xl border border-border bg-surface-elevated px-3 py-2 text-xs text-foreground"
        >
          “{{ targetPeer.status_text }}”
        </div>

        <div class="space-y-2 rounded-xl border border-border bg-surface-elevated p-3 text-xs">
          <div class="flex items-center justify-between">
            <span class="text-muted">{{ t('profileOsLabel') }}</span>
            <span class="font-medium text-foreground">{{ osLabel(targetPeer.os) }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-muted">{{ t('profileIpLabel') }}</span>
            <span class="font-mono text-foreground">{{ targetPeer.ip_hint ?? '—' }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-muted">{{ t('fingerprint') }}</span>
            <span class="font-mono text-foreground">{{ targetPeer.fingerprint }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-muted">{{ t('profileLastSeenLabel') }}</span>
            <span class="font-mono text-foreground tabular-nums">{{ formatTime(targetPeer.last_seen_ms) }}</span>
          </div>
          <div class="flex items-center justify-between gap-2 border-t border-border pt-2">
            <span class="text-muted">{{ t('profileEndpointIdLabel') }}</span>
            <button
              type="button"
              class="inline-flex max-w-[185px] items-center gap-1 truncate font-mono text-[11px] text-foreground hover:text-accent cursor-pointer"
              @click="copyEndpointId(targetPeer.endpoint_id)"
            >
              <span class="truncate">{{ targetPeer.endpoint_id }}</span>
              <Check v-if="copiedId" class="h-3 w-3 shrink-0 text-accent" />
              <Copy v-else class="h-3 w-3 shrink-0 opacity-70" />
            </button>
          </div>
        </div>

        <div class="flex items-center justify-end gap-2">
          <Button
            v-if="targetPeer.trust_state !== 'trusted'"
            variant="outline"
            size="sm"
            @click="store.startPair(targetPeer); store.closeProfileDialog()"
          >
            <ShieldCheck class="h-3.5 w-3.5" />
            {{ t('pair') }}
          </Button>
          <Button
            v-else
            variant="ghost"
            size="sm"
            class="text-muted hover:text-danger"
            @click="store.unpairPeer(targetPeer.endpoint_id); store.closeProfileDialog()"
          >
            <Unlink class="h-3.5 w-3.5" />
            {{ t('unpair') }}
          </Button>
          <Button variant="outline" size="sm" @click="nudgePeer">
            <Vibrate class="h-3.5 w-3.5" />
            {{ t('nudgeBtn') }}
          </Button>
          <Button size="sm" @click="messagePeer">
            <MessageSquare class="h-3.5 w-3.5" />
            {{ t('profileSendMessage') }}
          </Button>
        </div>
      </div>
    </div>
  </div>
</template>
