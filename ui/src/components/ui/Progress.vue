<script setup lang="ts">
import { computed } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  value: number
  class?: string
  muted?: boolean
}>()

const pct = computed(() => Math.max(0, Math.min(100, props.value)))
</script>

<template>
  <div :class="cn('h-1.5 w-full overflow-hidden rounded-full bg-surface-muted', props.class)">
    <div
      :class="cn('h-full rounded-full transition-[width] duration-150 ease-out', muted ? 'bg-muted-foreground/50' : 'bg-accent')"
      :style="{ width: `${pct}%` }"
    />
  </div>
</template>
