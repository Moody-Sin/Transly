export interface ShortcutKeyEvent {
  code: string
  key: string
  ctrlKey: boolean
  altKey: boolean
  shiftKey: boolean
  metaKey: boolean
}

const MODIFIER_CODES: readonly string[] = [
  'ControlLeft',
  'ControlRight',
  'AltLeft',
  'AltRight',
  'ShiftLeft',
  'ShiftRight',
  'MetaLeft',
  'MetaRight',
]

export function formatModifiers(e: ShortcutKeyEvent): string {
  return modifierParts(e).join('+')
}

function modifierParts(e: ShortcutKeyEvent): string[] {
  const parts: string[] = []
  if (e.ctrlKey) parts.push('Ctrl')
  if (e.altKey) parts.push('Alt')
  if (e.shiftKey) parts.push('Shift')
  if (e.metaKey) parts.push('Super')
  return parts
}

export function normalizeKey(e: ShortcutKeyEvent): string | null {
  if (MODIFIER_CODES.includes(e.code)) return null

  const parts = modifierParts(e)
  if (parts.length === 0) return null

  if (e.code.startsWith('Key')) {
    parts.push(e.code.slice(3).toUpperCase())
  } else if (e.code.startsWith('Digit')) {
    parts.push(e.code.slice(5))
  } else if (e.code.startsWith('F') && /^F\d+$/.test(e.code)) {
    parts.push(e.code)
  } else if (e.code === 'Space') {
    parts.push('Space')
  } else {
    const key = e.key.toUpperCase()
    if (key.length === 1) {
      parts.push(key)
    } else {
      return null
    }
  }

  return parts.join('+')
}
