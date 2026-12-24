<script setup lang="ts">
import {
  Languages,
  Laptop,
  Monitor,
  Moon,
  QrCode,
  Radio,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  Sun,
  Wifi,
} from 'lucide-vue-next'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { useI18n } from '@/lib/i18n'
import { presenceMeta, presenceTooltip } from '@/lib/presence'
import type { PeerInfo } from '@/lib/types'
import { cn } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

const store = useAppStore()
const { t, toggleLocale } = useI18n()

function osIcon(peer: PeerInfo) {
  return peer.os === 'macos' ? Laptop : Monitor
}

function osLabel(os: PeerInfo['os']) {
  if (os === 'macos') return 'macOS'
  if (os === 'windows') return 'Windows'
  if (os === 'linux') return 'Linux'
  return 'LAN'
}
</script>

<template>
  <aside class="flex h-full w-[292px] shrink-0 flex-col border-r border-border bg-surface">
    <!-- Brand Header -->
    <div class="flex h-14 items-center justify-between gap-2 border-b border-border px-3">
      <div class="flex min-w-0 items-center gap-2">
        <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent-soft text-accent">
          <Radio class="h-4 w-4" />
        </div>
        <div class="min-w-0 leading-tight">
          <div class="text-sm font-semibold tracking-tight text-foreground">PineDrop</div>
          <div class="flex items-center gap-1 whitespace-nowrap text-[11px] text-muted">
            <Wifi class="h-3 w-3 shrink-0 text-accent" />
            <span>{{ t('lanOnly') }}</span>
          </div>
        </div>
      </div>

      <div class="flex shrink-0 items-center gap-0.5">
        <Button variant="ghost" size="icon-sm" :title="t('toolsTitle')" @click="store.openTools('qr')">
          <QrCode class="h-4 w-4" />
        </Button>
        <Button variant="ghost" size="icon-sm" :title="t('toggleLang')" @click="toggleLocale">
          <Languages class="h-4 w-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          :title="store.theme === 'dark' ? t('toggleThemeLight') : t('toggleThemeDark')"
          @click="store.toggleTheme"
        >
          <Sun v-if="store.theme === 'dark'" class="h-4 w-4" />
          <Moon v-else class="h-4 w-4" />
        </Button>
        <Button variant="ghost" size="icon-sm" :title="t('settings')" @click="store.settingsOpen = true">
          <Settings class="h-4 w-4" />
        </Button>
      </div>
    </div>

    <!-- Search -->
    <div class="px-3 pt-3 pb-2">
      <div class="relative">
        <Search class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
        <input
          v-model="store.searchQuery"
          type="text"
          :placeholder="t('searchPlaceholder')"
          class="h-8 w-full rounded-lg border border-border bg-surface-muted/60 pr-3 pl-8 text-xs text-foreground placeholder:text-muted-foreground focus:border-accent focus:bg-surface focus:outline-none"
        />
      </div>
    </div>

    <!-- Device Lists -->
    <div class="flex-1 overflow-y-auto px-2 pb-3">
      <!-- Trusted / Paired -->
      <div class="flex items-center justify-between px-2 pt-2 pb-1">
        <span class="text-[11px] font-medium tracking-wide text-muted-foreground">
          {{ t('pairedDevices') }} · {{ store.trustedPeers.length }}
        </span>
        <button
          type="button"
          class="flex h-5 w-5 items-center justify-center rounded text-muted transition-colors hover:bg-surface-muted hover:text-foreground cursor-pointer disabled:opacity-50"
          :title="t('refreshPeers')"
          :disabled="store.refreshingPeers"
          @click="store.refreshPeers"
        >
          <RefreshCw :class="cn('h-3 w-3', store.refreshingPeers && 'animate-spin text-accent')" />
        </button>
      </div>
      <div
        v-for="peer in store.trustedPeers"
        :key="peer.endpoint_id"
        :class="
          cn(
            'group mb-1 flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors',
            store.selectedPeerId === peer.endpoint_id
              ? 'bg-accent-soft/80 text-foreground'
              : 'hover:bg-surface-muted/70 text-foreground',
          )
        "
      >
        <button
          type="button"
          class="relative flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-border bg-surface-elevated text-muted transition-colors hover:border-accent hover:text-foreground cursor-pointer"
          :title="`${t('viewProfile')} · ${presenceTooltip(peer.presence, peer.status_text, peer.online)}`"
          @click.stop="store.openPeerProfile(peer.endpoint_id)"
        >
          <component :is="osIcon(peer)" class="h-4 w-4" />
          <span
            :class="
              cn(
                'absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface',
                presenceMeta(peer.presence, peer.online).dotClass,
              )
            "
          />
        </button>
        <button
          type="button"
          class="min-w-0 flex-1 text-left cursor-pointer"
          @click="store.selectPeer(peer.endpoint_id)"
        >
          <div class="flex items-center justify-between gap-1">
            <span class="truncate text-[13px] font-medium">{{ peer.nickname }}</span>
            <div class="flex items-center gap-1">
              <span
                v-if="(store.unreadByPeer[peer.endpoint_id] ?? 0) > 0"
                class="flex h-4 min-w-4 items-center justify-center rounded-full bg-danger px-1 text-[10px] font-semibold text-white tabular-nums"
              >
                {{ store.unreadByPeer[peer.endpoint_id] }}
              </span>
              <ShieldCheck class="h-3.5 w-3.5 shrink-0 text-accent" />
            </div>
          </div>
          <div
            class="mt-0.5 flex items-center gap-1.5 text-[11px] text-muted tabular-nums"
            :title="presenceTooltip(peer.presence, peer.status_text, peer.online)"
          >
            <span :class="cn('shrink-0 font-medium', presenceMeta(peer.presence, peer.online).textClass)">
              {{ presenceMeta(peer.presence, peer.online).label }}
            </span>
            <span class="text-border-strong">·</span>
            <span class="truncate">
              {{ peer.online && peer.status_text ? peer.status_text : (peer.ip_hint ?? osLabel(peer.os)) }}
            </span>
          </div>
        </button>
      </div>

      <!-- Discovered (Unpaired) -->
      <div class="mt-3 px-2 pt-2 pb-1 text-[11px] font-medium tracking-wide text-muted-foreground">
        {{ t('discoveredDevices') }} · {{ store.discoveredPeers.length }}
      </div>
      <div
        v-for="peer in store.discoveredPeers"
        :key="peer.endpoint_id"
        :class="
          cn(
            'mb-1 flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 transition-colors',
            store.selectedPeerId === peer.endpoint_id
              ? 'bg-accent-soft/60'
              : 'hover:bg-surface-muted/70',
          )
        "
      >
        <div class="flex min-w-0 flex-1 items-center gap-2.5">
          <button
            type="button"
            class="relative flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-dashed border-border-strong bg-surface-muted/50 text-muted transition-colors hover:border-accent hover:text-foreground cursor-pointer"
            :title="`${t('viewProfile')} · ${presenceTooltip(peer.presence, peer.status_text, peer.online)}`"
            @click.stop="store.openPeerProfile(peer.endpoint_id)"
          >
            <component :is="osIcon(peer)" class="h-4 w-4" />
            <span
              :class="
                cn(
                  'absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface',
                  presenceMeta(peer.presence, peer.online).dotClass,
                )
              "
            />
          </button>
          <button
            type="button"
            class="min-w-0 flex-1 text-left cursor-pointer"
            @click="store.selectPeer(peer.endpoint_id)"
          >
            <div class="truncate text-[13px] font-medium">{{ peer.nickname }}</div>
            <div
              class="mt-0.5 flex items-center gap-1.5 text-[11px] text-muted"
              :title="presenceTooltip(peer.presence, peer.status_text, peer.online)"
            >
              <span :class="cn('shrink-0', presenceMeta(peer.presence, peer.online).textClass)">
                {{ presenceMeta(peer.presence, peer.online).label }}
              </span>
              <span class="text-border-strong">·</span>
              <span class="truncate font-mono tabular-nums">{{ peer.ip_hint ?? 'mDNS' }}</span>
            </div>
          </button>
        </div>
        <Button
          v-if="peer.trust_state !== 'pendingoutgoing'"
          variant="outline"
          size="sm"
          @click="store.startPair(peer)"
        >
          {{ t('pair') }}
        </Button>
        <Badge v-else variant="warning">{{ t('pending') }}</Badge>
      </div>

      <div
        v-if="store.trustedPeers.length === 0 && store.discoveredPeers.length === 0"
        class="px-3 py-8 text-center text-xs text-muted-foreground"
      >
        {{ t('noDevicesMatch') }}
      </div>
    </div>

    <!-- Local Profile Footer -->
    <div class="border-t border-border bg-surface-elevated px-3 py-2.5">
      <div class="flex items-center justify-between gap-2">
        <button
          type="button"
          class="flex min-w-0 flex-1 items-center gap-2.5 rounded-lg p-1 -m-1 text-left transition-colors hover:bg-surface-muted/70 cursor-pointer"
          :title="`${t('editSelfProfile')} · ${presenceTooltip(store.profile.presence, store.profile.status_text, true, true)}`"
          @click="store.openSelfProfile"
        >
          <div class="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-border bg-accent-soft text-accent">
            <Laptop v-if="store.profile.os === 'macos'" class="h-4 w-4" />
            <Monitor v-else class="h-4 w-4" />
            <span
              :class="
                cn(
                  'absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface-elevated',
                  presenceMeta(store.profile.presence, true, true).dotClass,
                )
              "
            />
          </div>
          <div class="min-w-0 flex-1">
            <div class="truncate text-xs font-medium text-foreground">{{ store.profile.nickname }}</div>
            <div class="mt-0.5 flex items-center gap-1 text-[10px] text-muted">
              <span :class="cn('shrink-0 font-medium', presenceMeta(store.profile.presence, true, true).textClass)">
                {{ presenceMeta(store.profile.presence, true, true).label }}
              </span>
              <template v-if="store.profile.status_text">
                <span class="text-border-strong">·</span>
                <span class="truncate">{{ store.profile.status_text }}</span>
              </template>
              <template v-else>
                <span class="text-border-strong">·</span>
                <span class="font-mono tabular-nums">{{ store.profile.fingerprint }}</span>
              </template>
            </div>
          </div>
        </button>
        <Badge variant="accent" class="shrink-0">
          <span class="h-1.5 w-1.5 rounded-full bg-accent" />
          {{ store.inTauri ? t('runtimeNative') : t('runtimePreview') }}
        </Badge>
      </div>
    </div>
  </aside>
</template>
