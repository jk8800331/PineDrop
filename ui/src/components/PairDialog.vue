<script setup lang="ts">
import { ShieldCheck, X } from 'lucide-vue-next'
import Button from '@/components/ui/Button.vue'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
</script>

<template>
  <div
    v-if="store.activeChallenge"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-xs"
  >
    <div class="w-full max-w-sm rounded-2xl border border-border bg-surface p-5">
      <div class="flex items-start justify-between">
        <div class="flex items-center gap-2.5">
          <div class="flex h-9 w-9 items-center justify-center rounded-lg bg-accent-soft text-accent">
            <ShieldCheck class="h-5 w-5" />
          </div>
          <div>
            <h2 class="text-sm font-semibold">局域网配对校验</h2>
            <p class="text-xs text-muted">与 {{ store.activeChallenge.nickname }} 建立信任</p>
          </div>
        </div>
        <Button variant="ghost" size="icon-sm" @click="store.confirmPair(false)">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <p class="mt-4 text-xs leading-relaxed text-muted">
        请确认双方屏幕显示的 6 位安全校验码完全一致，以防局域网中间人伪造身份：
      </p>

      <div class="my-4 flex items-center justify-center rounded-xl border border-border bg-surface-muted py-4">
        <span class="font-mono text-3xl font-semibold tracking-[0.28em] text-foreground tabular-nums">
          {{ store.activeChallenge.sas_code.slice(0, 3) }} {{ store.activeChallenge.sas_code.slice(3) }}
        </span>
      </div>

      <p class="text-[11px] text-muted-foreground">
        信任后将保存到本地 SQLite，后续聊天与传文件免重复验证，可随时解除配对。
      </p>

      <div class="mt-5 flex items-center justify-end gap-2">
        <Button variant="outline" @click="store.confirmPair(false)">拒绝</Button>
        <Button @click="store.confirmPair(true)">核对一致并信任</Button>
      </div>
    </div>
  </div>
</template>
