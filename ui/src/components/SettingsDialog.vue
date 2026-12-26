<script setup lang="ts">
import {
  Bell,
  Bot,
  FolderOpen,
  Keyboard,
  RotateCcw,
  Server,
  Vibrate,
  Volume2,
  X,
} from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useI18n, type Locale, type MessageKey } from '@/lib/i18n'
import {
  DEFAULT_NUDGE_SHORTCUT,
  DEFAULT_SCREENSHOT_SHORTCUT,
  formatShortcut,
  recordShortcutFromEvent,
  type SendShortcutMode,
} from '@/lib/shortcuts'
import type { McpPolicy, RelayModeConfig } from '@/lib/types'
import { formatBytes } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { locale, setLocale, t } = useI18n()

const nicknameDraft = ref(store.profile.nickname)
const dirDraft = ref(store.profile.download_dir)
const autoAcceptDraft = ref(store.autoAcceptFromTrusted)
const notifyDraft = ref(store.notifyEnabled)
const soundDraft = ref(store.soundEnabled)
const nudgeDraft = ref(store.nudgeEnabled)
const startMinDraft = ref(store.startMinimized)
const bwLimitDraft = ref(store.bandwidthLimitMbps)
const sendShortcutDraft = ref<SendShortcutMode>(store.sendShortcut)
const screenshotShortcutDraft = ref(store.screenshotShortcut)
const nudgeShortcutDraft = ref(store.nudgeShortcut)
const recordingTarget = ref<'screenshot' | 'nudge' | null>(null)
const autostartDraft = ref(store.autostartEnabled)
const relayModeDraft = ref<RelayModeConfig>(store.relayConfig.mode)
const relayUrlDraft = ref(store.relayConfig.relay_urls[0] ?? '')
const migrateExisting = ref(true)
const saving = ref(false)
const testing = ref(false)
const feedback = ref<{ type: 'ok' | 'err'; text: string } | null>(null)

type McpCapabilityKey =
  | 'allow_read'
  | 'allow_send_text'
  | 'allow_send_files'
  | 'allow_receive_files'
  | 'allow_manage'

const mcpCapabilities: { key: McpCapabilityKey; label: MessageKey }[] = [
  { key: 'allow_read', label: 'mcpCapRead' },
  { key: 'allow_send_text', label: 'mcpCapSendText' },
  { key: 'allow_send_files', label: 'mcpCapSendFiles' },
  { key: 'allow_receive_files', label: 'mcpCapReceiveFiles' },
  { key: 'allow_manage', label: 'mcpCapManage' },
]

function capabilityDrafts(policy: McpPolicy): Record<McpCapabilityKey, boolean> {
  return {
    allow_read: policy.allow_read,
    allow_send_text: policy.allow_send_text,
    allow_send_files: policy.allow_send_files,
    allow_receive_files: policy.allow_receive_files,
    allow_manage: policy.allow_manage,
  }
}

const mcpEnabledDraft = ref(store.mcpPolicy.policy.enabled)
const mcpCapDraft = ref<Record<McpCapabilityKey, boolean>>(capabilityDrafts(store.mcpPolicy.policy))
const configCopied = ref(false)
let configCopiedTimer: number | null = null

// What an MCP client such as Claude Desktop or Cursor needs. Agents get their own profile so
// they never share the identity of the running desktop app.
const mcpClientConfig = computed(() =>
  JSON.stringify(
    {
      mcpServers: {
        pinedrop: {
          command: store.mcpPolicy.server_binary || 'pinedrop',
          args: ['mcp'],
          env: { PINEDROP_PROFILE: 'agent' },
        },
      },
    },
    null,
    2,
  ),
)

const dirChanged = computed(
  () => dirDraft.value.trim() !== '' && dirDraft.value.trim() !== store.profile.download_dir,
)

watch(
  () => store.settingsOpen,
  (open) => {
    if (open) {
      nicknameDraft.value = store.profile.nickname
      dirDraft.value = store.profile.download_dir
      autoAcceptDraft.value = store.autoAcceptFromTrusted
      notifyDraft.value = store.notifyEnabled
      soundDraft.value = store.soundEnabled
      nudgeDraft.value = store.nudgeEnabled
      startMinDraft.value = store.startMinimized
      bwLimitDraft.value = store.bandwidthLimitMbps
      sendShortcutDraft.value = store.sendShortcut
      screenshotShortcutDraft.value = store.screenshotShortcut
      nudgeShortcutDraft.value = store.nudgeShortcut
      recordingTarget.value = null
      autostartDraft.value = store.autostartEnabled
      relayModeDraft.value = store.relayConfig.mode
      relayUrlDraft.value = store.relayConfig.relay_urls[0] ?? ''
      mcpEnabledDraft.value = store.mcpPolicy.policy.enabled
      mcpCapDraft.value = capabilityDrafts(store.mcpPolicy.policy)
      migrateExisting.value = true
      feedback.value = null
    }
  },
)

function chooseLang(next: Locale) {
  setLocale(next)
}

async function handlePickDir() {
  const picked = await store.pickDownloadDir()
  if (picked) {
    dirDraft.value = picked
    feedback.value = null
  }
}

function startRecording(target: 'screenshot' | 'nudge') {
  recordingTarget.value = recordingTarget.value === target ? null : target
  feedback.value = null
}

function handleShortcutKeydown(e: KeyboardEvent, target: 'screenshot' | 'nudge') {
  if (recordingTarget.value !== target) return
  e.preventDefault()
  e.stopPropagation()
  if (e.key === 'Escape') {
    recordingTarget.value = null
    return
  }
  const recorded = recordShortcutFromEvent(e)
  if (!recorded) return
  if (target === 'screenshot') {
    screenshotShortcutDraft.value = recorded
  } else {
    nudgeShortcutDraft.value = recorded
  }
  recordingTarget.value = null
  feedback.value = null
}

const shortcutConflict = computed(() => {
  const s = screenshotShortcutDraft.value.trim().toLowerCase()
  const n = nudgeShortcutDraft.value.trim().toLowerCase()
  return s !== '' && n !== '' && s === n
})

async function handleTestNotify() {
  testing.value = true
  try {
    await store.savePreferences({
      auto_accept_from_trusted: autoAcceptDraft.value,
      notify_enabled: notifyDraft.value,
      sound_enabled: soundDraft.value,
      nudge_enabled: nudgeDraft.value,
      start_minimized: startMinDraft.value,
      bandwidth_limit_mbps: Math.max(0, Number(bwLimitDraft.value) || 0),
      send_shortcut: sendShortcutDraft.value,
      screenshot_shortcut: screenshotShortcutDraft.value,
      nudge_shortcut: nudgeShortcutDraft.value,
    })
    await store.testNotificationAndSound()
    feedback.value = {
      type: 'ok',
      text: store.inTauri ? t('testSentNative') : t('testSentPreview'),
    }
  } catch (err) {
    feedback.value = {
      type: 'err',
      text: err instanceof Error ? err.message : String(err),
    }
  } finally {
    testing.value = false
  }
}

async function copyMcpConfig() {
  try {
    await navigator.clipboard.writeText(mcpClientConfig.value)
    configCopied.value = true
    if (configCopiedTimer !== null) window.clearTimeout(configCopiedTimer)
    configCopiedTimer = window.setTimeout(() => {
      configCopied.value = false
    }, 1600)
  } catch (err) {
    feedback.value = {
      type: 'err',
      text: err instanceof Error ? err.message : String(err),
    }
  }
}

async function save() {
  if (shortcutConflict.value) {
    feedback.value = { type: 'err', text: t('shortcutConflictError') }
    return
  }
  saving.value = true
  feedback.value = null
  try {
    await store.updateNickname(nicknameDraft.value)
    await store.savePreferences({
      auto_accept_from_trusted: autoAcceptDraft.value,
      notify_enabled: notifyDraft.value,
      sound_enabled: soundDraft.value,
      nudge_enabled: nudgeDraft.value,
      start_minimized: startMinDraft.value,
      bandwidth_limit_mbps: Math.max(0, Number(bwLimitDraft.value) || 0),
      send_shortcut: sendShortcutDraft.value,
      screenshot_shortcut: screenshotShortcutDraft.value,
      nudge_shortcut: nudgeShortcutDraft.value,
    })
    if (store.inTauri) {
      await store.saveAutostart(autostartDraft.value)
    }
    await store.saveRelayConfig({
      mode: relayModeDraft.value,
      relay_urls: relayUrlDraft.value.trim() ? [relayUrlDraft.value.trim()] : [],
      auth_token: null,
    })
    await store.saveMcpPolicy({
      enabled: mcpEnabledDraft.value,
      ...mcpCapDraft.value,
    })

    if (dirChanged.value) {
      const res = await store.changeDownloadDir(dirDraft.value, migrateExisting.value)
      if (migrateExisting.value) {
        const skipped =
          res.skipped_files > 0 ? t('migratedSkipped', { n: res.skipped_files }) : ''
        feedback.value = {
          type: 'ok',
          text: t('migratedSummary', {
            files: res.migrated_files,
            bytes: formatBytes(res.migrated_bytes),
            skipped,
          }),
        }
        return
      }
    }
    store.settingsOpen = false
  } catch (err) {
    feedback.value = {
      type: 'err',
      text: err instanceof Error ? err.message : String(err),
    }
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div
    v-if="store.settingsOpen"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-xs"
    @click.self="store.settingsOpen = false"
  >
    <div class="w-full max-w-md rounded-2xl border border-border bg-surface p-5">
      <div class="flex items-center justify-between border-b border-border pb-3">
        <h2 class="text-sm font-semibold">{{ t('settingsTitle') }}</h2>
        <Button variant="ghost" size="icon-sm" @click="store.settingsOpen = false">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <div class="mt-4 max-h-[68vh] space-y-3.5 overflow-y-auto pr-1">
        <!-- Language Switcher -->
        <div class="flex items-center justify-between">
          <label class="text-xs font-medium text-muted">{{ t('languageLabel') }}</label>
          <div class="flex items-center gap-1 rounded-lg border border-border bg-surface-muted p-0.5">
            <button
              type="button"
              :class="[
                'rounded-md px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer',
                locale === 'zh-CN' ? 'bg-surface text-foreground' : 'text-muted hover:text-foreground',
              ]"
              @click="chooseLang('zh-CN')"
            >
              中文
            </button>
            <button
              type="button"
              :class="[
                'rounded-md px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer',
                locale === 'en' ? 'bg-surface text-foreground' : 'text-muted hover:text-foreground',
              ]"
              @click="chooseLang('en')"
            >
              English
            </button>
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

        <!-- Download Directory & Migration -->
        <div>
          <label class="text-xs font-medium text-muted">{{ t('downloadDirLabel') }}</label>
          <div class="mt-1.5 flex items-center gap-2">
            <input
              v-model="dirDraft"
              type="text"
              :placeholder="t('downloadDirPlaceholder')"
              class="h-9 min-w-0 flex-1 rounded-lg border border-border bg-surface-elevated px-3 font-mono text-xs text-foreground focus:border-accent focus:outline-none"
            />
            <Button variant="outline" size="sm" class="h-9 shrink-0" @click="handlePickDir">
              <FolderOpen class="h-3.5 w-3.5" />
              {{ t('browse') }}
            </Button>
          </div>

          <label
            v-if="dirChanged"
            class="mt-2 flex cursor-pointer items-start gap-2 rounded-lg border border-border bg-surface-muted/50 px-3 py-2 text-[11px] text-muted"
          >
            <input
              v-model="migrateExisting"
              type="checkbox"
              class="mt-0.5 h-3.5 w-3.5 accent-[var(--accent)] cursor-pointer"
            />
            <span>
              <span class="font-medium text-foreground">{{ t('migrateCheckboxTitle') }}</span><br />
              {{ t('migrateCheckboxDesc') }}
            </span>
          </label>
        </div>

        <!-- Notifications & Sound -->
        <div class="space-y-2 rounded-xl border border-border bg-surface-elevated p-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-xs font-medium">
              <Bell class="h-3.5 w-3.5 text-accent" />
              <span>{{ t('notifySectionTitle') }}</span>
            </div>
            <Button variant="outline" size="sm" :disabled="testing" @click="handleTestNotify">
              {{ testing ? t('testingNotifyBtn') : t('testNotifyBtn') }}
            </Button>
          </div>

          <label class="flex cursor-pointer items-center justify-between pt-1 text-xs">
            <div>
              <div class="font-medium">{{ t('notifyToggleTitle') }}</div>
              <div class="text-[11px] text-muted">{{ t('notifyToggleDesc') }}</div>
            </div>
            <input
              v-model="notifyDraft"
              type="checkbox"
              class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
            />
          </label>

          <label class="flex cursor-pointer items-center justify-between border-t border-border pt-2 text-xs">
            <div class="flex items-center gap-1.5">
              <Volume2 class="h-3.5 w-3.5 text-muted" />
              <div>
                <div class="font-medium">{{ t('soundToggleTitle') }}</div>
                <div class="text-[11px] text-muted">{{ t('soundToggleDesc') }}</div>
              </div>
            </div>
            <input
              v-model="soundDraft"
              type="checkbox"
              class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
            />
          </label>

          <div class="flex items-center justify-between gap-2 border-t border-border pt-2 text-xs">
            <label class="flex flex-1 cursor-pointer items-center gap-1.5">
              <Vibrate class="h-3.5 w-3.5 text-muted" />
              <div>
                <div class="font-medium">{{ t('nudgeToggleTitle') }}</div>
                <div class="text-[11px] text-muted">{{ t('nudgeToggleDesc') }}</div>
              </div>
            </label>
            <div class="flex items-center gap-2">
              <Button variant="outline" size="sm" @click="store.testWindowShake">
                {{ t('testNudgeBtn') }}
              </Button>
              <input
                v-model="nudgeDraft"
                type="checkbox"
                class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
              />
            </div>
          </div>
        </div>

        <!-- Startup & Speed Limit -->
        <div class="space-y-2 rounded-xl border border-border bg-surface-elevated p-3">
          <label class="flex cursor-pointer items-center justify-between text-xs">
            <div>
              <div class="font-medium">{{ t('autostartTitle') }}</div>
              <div class="text-[11px] text-muted">{{ t('autostartDesc') }}</div>
            </div>
            <input
              v-model="autostartDraft"
              type="checkbox"
              class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
            />
          </label>
          <label class="flex cursor-pointer items-center justify-between border-t border-border pt-2 text-xs">
            <div>
              <div class="font-medium">{{ t('startMinimizedTitle') }}</div>
              <div class="text-[11px] text-muted">{{ t('startMinimizedDesc') }}</div>
            </div>
            <input
              v-model="startMinDraft"
              type="checkbox"
              class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
            />
          </label>
          <div class="flex items-center justify-between gap-3 border-t border-border pt-2 text-xs">
            <span class="font-medium">{{ t('bwLimitLabel') }}</span>
            <input
              v-model.number="bwLimitDraft"
              type="number"
              min="0"
              class="h-7 w-20 rounded-md border border-border bg-surface px-2 text-right font-mono text-xs focus:border-accent focus:outline-none"
            />
          </div>
        </div>

        <!-- Keyboard Shortcuts -->
        <div class="space-y-2.5 rounded-xl border border-border bg-surface-elevated p-3">
          <div class="flex items-center gap-2 text-xs font-medium">
            <Keyboard class="h-3.5 w-3.5 text-accent" />
            <span>{{ t('shortcutsSectionTitle') }}</span>
          </div>

          <div class="flex items-center justify-between gap-2 text-xs">
            <span class="text-muted">{{ t('shortcutSendLabel') }}</span>
            <select
              v-model="sendShortcutDraft"
              class="h-8 rounded-md border border-border bg-surface px-2 text-xs text-foreground focus:border-accent focus:outline-none"
            >
              <option value="enter">{{ t('shortcutSendEnter') }}</option>
              <option value="ctrl_enter">{{ t('shortcutSendCtrlEnter') }}</option>
            </select>
          </div>

          <div class="flex items-center justify-between gap-2 border-t border-border pt-2 text-xs">
            <span class="text-muted">{{ t('shortcutScreenshotLabel') }}</span>
            <div class="flex items-center gap-1">
              <button
                type="button"
                :class="[
                  'h-7 min-w-[116px] rounded-md border px-2.5 font-mono text-[11px] transition-colors cursor-pointer focus:outline-none',
                  recordingTarget === 'screenshot'
                    ? 'border-accent bg-accent-soft text-accent'
                    : 'border-border bg-surface text-foreground hover:border-border-strong',
                ]"
                @click="startRecording('screenshot')"
                @keydown="handleShortcutKeydown($event, 'screenshot')"
                @blur="recordingTarget === 'screenshot' && (recordingTarget = null)"
              >
                {{
                  recordingTarget === 'screenshot'
                    ? t('shortcutRecordPlaceholder')
                    : screenshotShortcutDraft
                      ? formatShortcut(screenshotShortcutDraft)
                      : t('shortcutUnset')
                }}
              </button>
              <Button
                variant="ghost"
                size="icon-sm"
                :title="t('shortcutClear')"
                @click="screenshotShortcutDraft = ''"
              >
                <X class="h-3 w-3" />
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                :title="t('shortcutReset')"
                @click="screenshotShortcutDraft = DEFAULT_SCREENSHOT_SHORTCUT"
              >
                <RotateCcw class="h-3 w-3" />
              </Button>
            </div>
          </div>

          <div class="flex items-center justify-between gap-2 border-t border-border pt-2 text-xs">
            <span class="text-muted">{{ t('shortcutNudgeLabel') }}</span>
            <div class="flex items-center gap-1">
              <button
                type="button"
                :class="[
                  'h-7 min-w-[116px] rounded-md border px-2.5 font-mono text-[11px] transition-colors cursor-pointer focus:outline-none',
                  recordingTarget === 'nudge'
                    ? 'border-accent bg-accent-soft text-accent'
                    : 'border-border bg-surface text-foreground hover:border-border-strong',
                ]"
                @click="startRecording('nudge')"
                @keydown="handleShortcutKeydown($event, 'nudge')"
                @blur="recordingTarget === 'nudge' && (recordingTarget = null)"
              >
                {{
                  recordingTarget === 'nudge'
                    ? t('shortcutRecordPlaceholder')
                    : nudgeShortcutDraft
                      ? formatShortcut(nudgeShortcutDraft)
                      : t('shortcutUnset')
                }}
              </button>
              <Button
                variant="ghost"
                size="icon-sm"
                :title="t('shortcutClear')"
                @click="nudgeShortcutDraft = ''"
              >
                <X class="h-3 w-3" />
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                :title="t('shortcutReset')"
                @click="nudgeShortcutDraft = DEFAULT_NUDGE_SHORTCUT"
              >
                <RotateCcw class="h-3 w-3" />
              </Button>
            </div>
          </div>

          <p v-if="shortcutConflict" class="text-[11px] text-danger">
            {{ t('shortcutConflictError') }}
          </p>
          <p v-else class="text-[11px] leading-relaxed text-muted">
            {{ t('shortcutHint') }}
          </p>
        </div>

        <label class="flex cursor-pointer items-center justify-between rounded-xl border border-border bg-surface-elevated px-3.5 py-2.5">
          <div>
            <div class="text-xs font-medium">{{ t('autoAcceptTitle') }}</div>
            <div class="text-[11px] text-muted">{{ t('autoAcceptDesc') }}</div>
          </div>
          <input
            v-model="autoAcceptDraft"
            type="checkbox"
            class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <!-- AI Agent access through `pinedrop mcp` -->
        <div class="space-y-2 rounded-xl border border-border bg-surface-elevated p-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-xs font-medium">
              <Bot class="h-3.5 w-3.5 text-accent" />
              <span>{{ t('mcpTitle') }}</span>
            </div>
            <Badge variant="default">pinedrop mcp</Badge>
          </div>

          <label class="flex cursor-pointer items-center justify-between gap-3 pt-1 text-xs">
            <div>
              <div class="font-medium">{{ t('mcpEnableTitle') }}</div>
              <div class="text-[11px] text-muted">{{ t('mcpEnableDesc') }}</div>
            </div>
            <input
              v-model="mcpEnabledDraft"
              type="checkbox"
              class="h-4 w-4 shrink-0 accent-[var(--accent)] cursor-pointer"
            />
          </label>

          <div
            class="space-y-1 border-t border-border pt-2 text-xs"
            :class="mcpEnabledDraft ? '' : 'opacity-50'"
          >
            <div class="text-[11px] text-muted">{{ t('mcpAllowLabel') }}</div>
            <label
              v-for="cap in mcpCapabilities"
              :key="cap.key"
              class="flex cursor-pointer items-center justify-between gap-3 py-0.5"
            >
              <span>{{ t(cap.label) }}</span>
              <input
                v-model="mcpCapDraft[cap.key]"
                type="checkbox"
                :disabled="!mcpEnabledDraft"
                class="h-4 w-4 shrink-0 accent-[var(--accent)] cursor-pointer disabled:cursor-not-allowed"
              />
            </label>
          </div>

          <p class="text-[11px] leading-relaxed text-muted">{{ t('mcpScopeHint') }}</p>

          <div class="border-t border-border pt-2">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[11px] text-muted">{{ t('mcpConfigLabel') }}</span>
              <Button variant="outline" size="sm" @click="copyMcpConfig">
                {{ configCopied ? t('copiedMsg') : t('mcpCopyConfig') }}
              </Button>
            </div>
            <pre
              class="mt-1.5 max-h-28 overflow-auto rounded-md border border-border bg-surface px-2.5 py-2 font-mono text-[10px] leading-relaxed text-muted">{{ mcpClientConfig }}</pre>
            <p v-if="!store.mcpPolicy.server_binary" class="mt-1 text-[11px] text-muted">
              {{ t('mcpCliMissingHint') }}
            </p>
          </div>
        </div>

        <!-- Configurable Self-hosted Relay Server Section -->
        <div class="space-y-2.5 rounded-xl border border-border bg-surface-elevated p-3.5">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-xs font-medium">
              <Server class="h-4 w-4 text-accent" />
              <span>{{ t('relayTitle') }}</span>
            </div>
            <Badge variant="default">iroh-relay</Badge>
          </div>
          <div class="flex items-center justify-between gap-2 text-xs">
            <span class="text-muted">{{ t('relayModeLabel') }}</span>
            <select
              v-model="relayModeDraft"
              class="h-8 rounded-md border border-border bg-surface px-2 text-xs text-foreground focus:border-accent focus:outline-none"
            >
              <option value="lan_only">{{ t('relayModeLanOnly') }}</option>
              <option value="hybrid">{{ t('relayModeHybrid') }}</option>
              <option value="relay_only">{{ t('relayModeRelayOnly') }}</option>
            </select>
          </div>
          <div v-if="relayModeDraft !== 'lan_only'">
            <label class="text-[11px] text-muted">{{ t('relayUrlLabel') }}</label>
            <input
              v-model="relayUrlDraft"
              type="text"
              placeholder="https://relay.example.com"
              class="mt-1 h-8 w-full rounded-md border border-border bg-surface px-2.5 font-mono text-xs focus:border-accent focus:outline-none"
            />
          </div>
          <p class="text-[11px] leading-relaxed text-muted">{{ t('relayRestartHint') }}</p>
        </div>

        <div
          v-if="feedback"
          :class="[
            'rounded-lg px-3 py-2 text-[11px]',
            feedback.type === 'ok'
              ? 'bg-accent-soft text-accent'
              : 'bg-danger-soft text-danger',
          ]"
        >
          {{ feedback.text }}
        </div>
      </div>

      <div class="mt-5 flex items-center justify-between gap-2">
        <span
          v-if="store.appVersion"
          class="min-w-0 truncate font-mono text-[11px] text-muted tabular-nums"
          :title="t('appTitle')"
        >
          PineDrop v{{ store.appVersion }}
        </span>
        <span v-else />
        <div class="flex shrink-0 justify-end gap-2">
          <Button variant="outline" @click="store.settingsOpen = false">
            {{ feedback?.type === 'ok' ? t('close') : t('cancel') }}
          </Button>
          <Button :disabled="saving" @click="save">
            {{ saving ? t('saving') : dirChanged && migrateExisting ? t('saveAndMigrate') : t('save') }}
          </Button>
        </div>
      </div>
    </div>
  </div>
</template>
