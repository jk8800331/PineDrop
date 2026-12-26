<script setup lang="ts">
import {
  ArrowDownLeft,
  ArrowUpRight,
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  Pause,
  Play,
  Trash2,
  X,
} from 'lucide-vue-next'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Progress from '@/components/ui/Progress.vue'
import { useI18n } from '@/lib/i18n'
import type { TransferTask } from '@/lib/types'
import { formatBytes, formatSpeed } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { t } = useI18n()

function percent(task: TransferTask): number {
  if (task.total_bytes <= 0) return 0
  return Math.round((task.bytes_done / task.total_bytes) * 100)
}

function statusMeta(status: TransferTask['status']) {
  switch (status) {
    case 'transferring':
      return { label: t('statusTransferring'), variant: 'accent' as const }
    case 'paused':
      return { label: t('statusPaused'), variant: 'warning' as const }
    case 'completed':
      return { label: t('statusCompleted'), variant: 'default' as const }
    case 'offered':
      return { label: t('statusOffered'), variant: 'warning' as const }
    case 'pending':
      return { label: t('statusPending'), variant: 'warning' as const }
    case 'cancelled':
    case 'rejected':
      return { label: t('statusCancelled'), variant: 'default' as const }
    case 'failed':
      return { label: t('statusFailed'), variant: 'danger' as const }
    default:
      return { label: status, variant: 'default' as const }
  }
}
</script>

<template>
  <aside
    v-if="store.transferDrawerOpen"
    class="flex h-full w-[276px] shrink-0 flex-col border-l border-border bg-surface"
  >
    <div class="flex h-14 items-center justify-between border-b border-border px-4">
      <div class="flex items-center gap-2">
        <span class="text-sm font-semibold">{{ t('transferQueue') }}</span>
        <span class="font-mono text-xs text-muted tabular-nums">{{ store.transfers.length }}</span>
      </div>
      <div class="flex items-center gap-0.5">
        <Button variant="ghost" size="icon-sm" :title="t('clearCompleted')" @click="store.clearCompletedTransfers">
          <Trash2 class="h-3.5 w-3.5" />
        </Button>
        <Button variant="ghost" size="icon-sm" :title="t('collapsePanel')" @click="store.transferDrawerOpen = false">
          <X class="h-4 w-4" />
        </Button>
      </div>
    </div>

    <div class="flex-1 overflow-y-auto p-3">
      <div v-if="store.transfers.length === 0" class="py-12 text-center text-xs text-muted-foreground">
        {{ t('noTransfers') }}
      </div>

      <div
        v-for="task in store.transfers"
        :key="task.task_id"
        class="mb-2.5 rounded-xl border border-border bg-surface-elevated p-3"
      >
        <div class="flex items-start justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-surface-muted text-muted">
              <ArrowUpRight v-if="task.direction === 'send'" class="h-3.5 w-3.5 text-accent" />
              <ArrowDownLeft v-else class="h-3.5 w-3.5 text-accent" />
            </div>
            <div class="min-w-0">
              <div class="truncate text-xs font-medium text-foreground">{{ task.file_name }}</div>
              <div class="truncate text-[11px] text-muted">{{ task.peer_name }}</div>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-0.5">
            <Button
              v-if="task.status === 'transferring' && task.direction === 'send'"
              variant="ghost"
              size="icon-sm"
              :title="t('pause')"
              @click="store.pauseTransfer(task.task_id)"
            >
              <Pause class="h-3.5 w-3.5" />
            </Button>
            <Button
              v-if="task.status === 'paused' && task.direction === 'send'"
              variant="ghost"
              size="icon-sm"
              :title="t('resume')"
              @click="store.resumeTransfer(task.task_id)"
            >
              <Play class="h-3.5 w-3.5 text-accent" />
            </Button>
            <Button
              v-if="task.status === 'transferring' || task.status === 'paused'"
              variant="ghost"
              size="icon-sm"
              :title="t('cancel')"
              @click="store.cancelTransfer(task.task_id)"
            >
              <X class="h-3.5 w-3.5" />
            </Button>
            <template v-else-if="task.status === 'completed'">
              <Button
                v-if="task.saved_path && store.inTauri"
                variant="ghost"
                size="icon-sm"
                :title="t('openFile')"
                @click="store.openFile(task.saved_path)"
              >
                <ExternalLink class="h-3.5 w-3.5" />
              </Button>
              <Button
                v-if="task.saved_path && store.inTauri"
                variant="ghost"
                size="icon-sm"
                :title="t('revealFile')"
                @click="store.revealInFolder(task.saved_path)"
              >
                <FolderOpen class="h-3.5 w-3.5" />
              </Button>
              <CheckCircle2 v-else class="h-4 w-4 shrink-0 text-accent" />
            </template>
          </div>
        </div>

        <Progress
          class="mt-2.5"
          :value="percent(task)"
          :muted="task.status === 'cancelled' || task.status === 'failed' || task.status === 'rejected'"
        />

        <!-- Incoming file offer confirmation -->
        <div
          v-if="task.direction === 'receive' && task.status === 'offered'"
          class="mt-2.5 flex items-center justify-end gap-1.5"
        >
          <Button variant="outline" size="sm" @click="store.rejectTransfer(task.task_id)">
            {{ t('reject') }}
          </Button>
          <Button size="sm" @click="store.acceptTransfer(task.task_id)">
            {{ t('accept') }}
          </Button>
        </div>

        <div class="mt-2 flex items-center justify-between text-[11px] text-muted">
          <span class="font-mono tabular-nums">
            {{ formatBytes(task.bytes_done) }} / {{ formatBytes(task.total_bytes) }}
          </span>
          <Badge :variant="statusMeta(task.status).variant">
            {{
              task.status === 'transferring'
                ? formatSpeed(task.speed_bps)
                : statusMeta(task.status).label
            }}
          </Badge>
        </div>
      </div>
    </div>

    <div class="flex items-center justify-between gap-2 border-t border-border px-4 py-2.5 text-[11px] text-muted">
      <div class="min-w-0 truncate">
        {{ t('saveDirLabel') }}<span class="font-mono text-foreground/80">{{ store.profile.download_dir || t('defaultSaveDir') }}</span>
      </div>
      <Button variant="ghost" size="icon-sm" :title="t('openDownloadDir')" @click="store.openDownloadDir">
        <FolderOpen class="h-3.5 w-3.5" />
      </Button>
    </div>
  </aside>
</template>
