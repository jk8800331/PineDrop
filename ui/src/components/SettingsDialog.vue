<script setup lang="ts">
import { Bell, FolderOpen, Server, Volume2, X } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useI18n, type Locale } from '@/lib/i18n'
import { formatBytes } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { locale, setLocale, t } = useI18n()

const nicknameDraft = ref(store.profile.nickname)
const dirDraft = ref(store.profile.download_dir)
const autoAcceptDraft = ref(store.autoAcceptFromTrusted)
const notifyDraft = ref(store.notifyEnabled)
const soundDraft = ref(store.soundEnabled)
const migrateExisting = ref(true)
const saving = ref(false)
const testing = ref(false)
const feedback = ref<{ type: 'ok' | 'err'; text: string } | null>(null)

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

async function handleTestNotify() {
  testing.value = true
  try {
    await store.savePreferences({
      auto_accept_from_trusted: autoAcceptDraft.value,
      notify_enabled: notifyDraft.value,
      sound_enabled: soundDraft.value,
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

async function save() {
  saving.value = true
  feedback.value = null
  try {
    await store.updateNickname(nicknameDraft.value)
    await store.savePreferences({
      auto_accept_from_trusted: autoAcceptDraft.value,
      notify_enabled: notifyDraft.value,
      sound_enabled: soundDraft.value,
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

        <!-- Reserved Relay Server Section -->
        <div class="rounded-xl border border-dashed border-border-strong bg-surface-muted/40 p-3.5">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-xs font-medium">
              <Server class="h-4 w-4 text-muted" />
              <span>{{ t('relayTitle') }}</span>
            </div>
            <Badge>{{ t('relayReservedBadge') }}</Badge>
          </div>
          <p class="mt-1.5 text-[11px] leading-relaxed text-muted">
            {{ t('relayDescBefore') }}<code class="font-mono text-foreground">LanOnly</code>{{ t('relayDescMid') }}<code class="font-mono text-foreground">RelayConfig</code>{{ t('relayDescAfter') }}
          </p>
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

      <div class="mt-5 flex justify-end gap-2">
        <Button variant="outline" @click="store.settingsOpen = false">
          {{ feedback?.type === 'ok' ? t('close') : t('cancel') }}
        </Button>
        <Button :disabled="saving" @click="save">
          {{ saving ? t('saving') : dirChanged && migrateExisting ? t('saveAndMigrate') : t('save') }}
        </Button>
      </div>
    </div>
  </div>
</template>
