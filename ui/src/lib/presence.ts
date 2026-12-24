import { t } from '@/lib/i18n'
import type { UserPresence } from '@/lib/types'

export interface PresenceMeta {
  label: string
  dotClass: string
  textClass: string
  badgeClass: string
}

export function presenceMeta(presence: UserPresence, online = true, isSelf = false): PresenceMeta {
  if (!online && !isSelf) {
    return {
      label: t('offline'),
      dotClass: 'bg-muted-foreground/50',
      textClass: 'text-muted',
      badgeClass: 'bg-surface-muted text-muted',
    }
  }
  switch (presence) {
    case 'busy':
      return {
        label: t('presenceBusy'),
        dotClass: 'bg-rose-500',
        textClass: 'text-rose-600 dark:text-rose-400',
        badgeClass: 'bg-rose-500/12 text-rose-600 dark:text-rose-400',
      }
    case 'away':
      return {
        label: t('presenceAway'),
        dotClass: 'bg-amber-500',
        textClass: 'text-amber-600 dark:text-amber-400',
        badgeClass: 'bg-amber-500/12 text-amber-600 dark:text-amber-400',
      }
    case 'invisible':
      return {
        label: isSelf ? t('presenceInvisibleHint') : t('offline'),
        dotClass: 'bg-surface border-2 border-muted-foreground/70',
        textClass: 'text-muted',
        badgeClass: 'bg-surface-muted text-muted',
      }
    default:
      return {
        label: t('presenceOnline'),
        dotClass: 'bg-emerald-500',
        textClass: 'text-emerald-600 dark:text-emerald-400',
        badgeClass: 'bg-emerald-500/12 text-emerald-600 dark:text-emerald-400',
      }
  }
}

export function presenceTooltip(
  presence: UserPresence,
  statusText: string,
  online = true,
  isSelf = false,
): string {
  const meta = presenceMeta(presence, online, isSelf)
  const note = statusText.trim()
  return note ? `${meta.label} · ${note}` : meta.label
}
