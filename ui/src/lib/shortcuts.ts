export type SendShortcutMode = 'enter' | 'ctrl_enter'

export const DEFAULT_SEND_SHORTCUT: SendShortcutMode = 'enter'
export const DEFAULT_SCREENSHOT_SHORTCUT = 'Ctrl+Shift+S'
export const DEFAULT_NUDGE_SHORTCUT = ''

export function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return false
  return /mac/i.test(navigator.platform || navigator.userAgent)
}

function normalizeEventKey(e: KeyboardEvent): string | null {
  const code = e.code || ''
  if (/^Key[A-Z]$/.test(code)) return code.slice(3)
  if (/^Digit[0-9]$/.test(code)) return code.slice(5)
  if (/^F([1-9]|1[0-2])$/.test(code)) return code
  if (code === 'Space') return 'Space'
  if (code === 'Minus') return '-'
  if (code === 'Equal') return '='
  if (code === 'BracketLeft') return '['
  if (code === 'BracketRight') return ']'
  if (code === 'Backslash') return '\\'
  if (code === 'Semicolon') return ';'
  if (code === 'Quote') return "'"
  if (code === 'Comma') return ','
  if (code === 'Period') return '.'
  if (code === 'Slash') return '/'
  if (code === 'Backquote') return '`'
  if (code.startsWith('Arrow')) return code.slice(5)

  const key = e.key
  if (key === 'Control' || key === 'Shift' || key === 'Alt' || key === 'Meta') {
    return null
  }
  if (key.length === 1) return key.toUpperCase()
  return key
}

/**
 * Convert a KeyboardEvent into a normalized shortcut string such as `Ctrl+Shift+S` or `F8`.
 * Returns `null` if only modifier keys are pressed or if a plain non-function key lacks modifiers.
 */
export function recordShortcutFromEvent(e: KeyboardEvent): string | null {
  const key = normalizeEventKey(e)
  if (!key) return null

  const useCtrl = e.ctrlKey || e.metaKey
  const useAlt = e.altKey
  const useShift = e.shiftKey
  const isFunctionKey = /^F([1-9]|1[0-2])$/.test(key)

  if (!useCtrl && !useAlt && !isFunctionKey) {
    return null
  }

  const parts: string[] = []
  if (useCtrl) parts.push('Ctrl')
  if (useAlt) parts.push('Alt')
  if (useShift) parts.push('Shift')
  parts.push(key)
  return parts.join('+')
}

/** Check whether a KeyboardEvent matches a normalized shortcut string. */
export function matchesShortcut(e: KeyboardEvent, shortcut: string): boolean {
  const trimmed = shortcut.trim()
  if (!trimmed) return false

  const parts = trimmed.split('+').map((p) => p.trim()).filter(Boolean)
  if (parts.length === 0) return false

  let needCtrl = false
  let needAlt = false
  let needShift = false
  let targetKey = ''

  for (const p of parts) {
    const lower = p.toLowerCase()
    if (lower === 'ctrl' || lower === 'cmd' || lower === 'commandorcontrol') {
      needCtrl = true
    } else if (lower === 'alt' || lower === 'option') {
      needAlt = true
    } else if (lower === 'shift') {
      needShift = true
    } else {
      targetKey = p.toUpperCase()
    }
  }
  if (!targetKey) return false

  const eventKey = normalizeEventKey(e)?.toUpperCase() ?? ''
  const hasCtrl = e.ctrlKey || e.metaKey
  return (
    hasCtrl === needCtrl &&
    e.altKey === needAlt &&
    e.shiftKey === needShift &&
    eventKey === targetKey
  )
}

/** Format a normalized shortcut for friendly display on Windows/Linux or macOS. */
export function formatShortcut(shortcut: string): string {
  const trimmed = shortcut.trim()
  if (!trimmed) return ''
  const mac = isMacPlatform()
  return trimmed
    .split('+')
    .map((p) => {
      const lower = p.trim().toLowerCase()
      if (lower === 'ctrl' || lower === 'commandorcontrol') return mac ? '⌘' : 'Ctrl'
      if (lower === 'alt') return mac ? '⌥' : 'Alt'
      if (lower === 'shift') return mac ? '⇧' : 'Shift'
      return p.trim()
    })
    .join(mac ? ' ' : '+')
}

/** Return true if a keydown event should send the message under the active mode. */
export function matchesSendShortcut(e: KeyboardEvent, mode: SendShortcutMode): boolean {
  if (e.isComposing || e.key !== 'Enter') return false
  if (mode === 'ctrl_enter') {
    return e.ctrlKey || e.metaKey
  }
  return !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey
}
