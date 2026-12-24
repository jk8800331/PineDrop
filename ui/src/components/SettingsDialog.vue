<script setup lang="ts">
import { Server, X } from 'lucide-vue-next'
import { ref, watch } from 'vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const nicknameDraft = ref(store.profile.nickname)

watch(
  () => store.settingsOpen,
  (open) => {
    if (open) nicknameDraft.value = store.profile.nickname
  },
)

async function save() {
  await store.updateNickname(nicknameDraft.value)
  store.settingsOpen = false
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

      <div class="mt-4 space-y-4">
        <div>
          <label class="text-xs font-medium text-muted">设备显示昵称</label>
          <input
            v-model="nicknameDraft"
            type="text"
            class="mt-1.5 h-9 w-full rounded-lg border border-border bg-surface-elevated px-3 text-sm text-foreground focus:border-accent focus:outline-none"
          />
        </div>

        <div class="flex items-center justify-between rounded-xl border border-border bg-surface-elevated px-3.5 py-2.5">
          <div>
            <div class="text-xs font-medium">自动接收已配对设备文件</div>
            <div class="text-[11px] text-muted">关闭时每次传文件都会弹窗确认</div>
          </div>
          <input
            v-model="store.autoAcceptFromTrusted"
            type="checkbox"
            class="h-4 w-4 accent-[var(--accent)] cursor-pointer"
          />
        </div>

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
      </div>

      <div class="mt-5 flex justify-end gap-2">
        <Button variant="outline" @click="store.settingsOpen = false">取消</Button>
        <Button @click="save">保存</Button>
      </div>
    </div>
  </div>
</template>
