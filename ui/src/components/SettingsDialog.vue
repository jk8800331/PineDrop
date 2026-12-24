<script setup lang="ts">
import { Bell, FolderOpen, Server, Volume2, X } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { formatBytes } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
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
    // Play sound & send system toast using current draft choices.
    await store.savePreferences({
      auto_accept_from_trusted: autoAcceptDraft.value,
      notify_enabled: notifyDraft.value,
      sound_enabled: soundDraft.value,
    })
    await store.testNotificationAndSound()
    feedback.value = {
      type: 'ok',
      text: store.inTauri
        ? '已触发系统通知与提示音，请查看系统通知中心。'
        : '已播放提示音（浏览器预览模式不弹出系统通知）。',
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
        const skipped = res.skipped_files > 0 ? `，跳过 ${res.skipped_files} 项` : ''
        feedback.value = {
          type: 'ok',
          text: `保存目录已更新，已迁移 ${res.migrated_files} 个文件（${formatBytes(res.migrated_bytes)}）${skipped}`,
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
        <h2 class="text-sm font-semibold">本机设置</h2>
        <Button variant="ghost" size="icon-sm" @click="store.settingsOpen = false">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <div class="mt-4 space-y-3.5 max-h-[68vh] overflow-y-auto pr-1">
        <div>
          <label class="text-xs font-medium text-muted">设备显示昵称</label>
          <input
            v-model="nicknameDraft"
            type="text"
            class="mt-1.5 h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 text-sm text-foreground focus:border-accent focus:outline-none"
          />
        </div>

        <!-- Download Directory & Migration -->
        <div>
          <label class="text-xs font-medium text-muted">文件保存目录</label>
          <div class="mt-1.5 flex items-center gap-2">
            <input
              v-model="dirDraft"
              type="text"
              placeholder="选择或输入保存目录…"
              class="h-9 min-w-0 flex-1 rounded-lg border border-border bg-surface-elevated px-3 font-mono text-xs text-foreground focus:border-accent focus:outline-none"
            />
            <Button variant="outline" size="sm" class="h-9 shrink-0" @click="handlePickDir">
              <FolderOpen class="h-3.5 w-3.5" />
              浏览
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
              <span class="font-medium text-foreground">同时迁移旧目录中的已接收文件</span><br />
              同盘瞬间移动，跨盘复制后删除原文件；同名文件自动编号避免覆盖。
            </span>
          </label>
        </div>

        <!-- Notifications & Sound -->
        <div class="space-y-2 rounded-xl border border-border bg-surface-elevated p-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-xs font-medium">
              <Bell class="h-3.5 w-3.5 text-accent" />
              <span>系统通知与提示音</span>
            </div>
            <Button variant="outline" size="sm" :disabled="testing" @click="handleTestNotify">
              {{ testing ? '测试中…' : '试听/测试' }}
            </Button>
          </div>

          <label class="flex cursor-pointer items-center justify-between pt-1 text-xs">
            <div>
              <div class="font-medium">系统消息通知</div>
              <div class="text-[11px] text-muted">窗口未聚焦或收到配对/文件时弹窗提醒</div>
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
                <div class="font-medium">消息与传输提示音</div>
                <div class="text-[11px] text-muted">新消息、配对请求与文件传输完成提示</div>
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
            <div class="text-xs font-medium">自动接收已配对设备文件</div>
            <div class="text-[11px] text-muted">关闭时每次传文件都会弹窗确认</div>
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
              <span>服务器中转（跨网段）</span>
            </div>
            <Badge>已预留 · 暂未启用</Badge>
          </div>
          <p class="mt-1.5 text-[11px] leading-relaxed text-muted">
            当前版本固定为 <code class="font-mono text-foreground">LanOnly</code> 模式，所有聊天与文件仅在本地局域网直连传输。底层
            <code class="font-mono text-foreground">RelayConfig</code> 接口已预留，后续填入自建
            <code class="font-mono text-foreground">iroh-relay</code> 地址即可启用跨网段中转。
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
          {{ feedback?.type === 'ok' ? '关闭' : '取消' }}
        </Button>
        <Button :disabled="saving" @click="save">
          {{ saving ? '正在保存/迁移…' : dirChanged && migrateExisting ? '保存并迁移' : '保存' }}
        </Button>
      </div>
    </div>
  </div>
</template>
