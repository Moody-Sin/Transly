export interface NormRectLike {
  x: number
  y: number
  w: number
  h: number
}

export interface Box {
  w: number
  h: number
}

// 先取整到 4 位小数再乘 100，避免 IEEE754 浮点噪声（如 0.1 * 100）导致不同浏览器亚像素错位
export function pct(value: number): string {
  return `${Number((value * 100).toFixed(4))}%`
}

export function toPercentStyle(rect: NormRectLike): {
  left: string
  top: string
  width: string
  height: string
} {
  return {
    left: pct(rect.x),
    top: pct(rect.y),
    width: pct(rect.w),
    height: pct(rect.h),
  }
}

export interface FitFontSizeOptions {
  maxPx?: number
  minPx?: number
  lineHeight?: number
}

function charWidthRatio(ch: string): number {
  const code = ch.codePointAt(0) ?? 0
  const isWide =
    (code >= 0x1100 && code <= 0x115f) ||
    (code >= 0x2e80 && code <= 0xa4cf) ||
    (code >= 0xac00 && code <= 0xd7a3) ||
    (code >= 0xf900 && code <= 0xfaff) ||
    (code >= 0xfe30 && code <= 0xfe6f) ||
    (code >= 0xff00 && code <= 0xff60) ||
    (code >= 0xffe0 && code <= 0xffe6)
  if (isWide) return 1.0
  if (ch === ' ') return 0.3
  return 0.55
}

export function fitFontSize(text: string, box: Box, opts: FitFontSizeOptions = {}): number | null {
  const { maxPx = 22, minPx = 9, lineHeight = 1.25 } = opts

  const content = text.trim()
  if (!content) return maxPx
  if (box.w <= 0 || box.h <= 0) return null

  for (let size = maxPx; size >= minPx; size--) {
    const lineHeightPx = size * lineHeight
    const maxLines = Math.floor(box.h / lineHeightPx)
    if (maxLines < 1) continue

    const perLineCapacityPx = box.w
    const linesNeeded = countLines(content, size, perLineCapacityPx)
    if (linesNeeded <= maxLines) return size
  }

  return null
}

function countLines(text: string, fontSizePx: number, maxWidthPx: number): number {
  if (maxWidthPx <= 0) return Number.POSITIVE_INFINITY
  let lines = 1
  let lineWidth = 0
  for (const ch of text) {
    const w = charWidthRatio(ch) * fontSizePx
    if (lineWidth + w > maxWidthPx && lineWidth > 0) {
      lines++
      lineWidth = w
    } else {
      lineWidth += w
    }
  }
  return lines
}

export function clampRenderedBox(box: NormRectLike, container: Box): NormRectLike {
  const cw = container.w
  const ch = container.h
  if (cw <= 0 || ch <= 0) return { x: 0, y: 0, w: 0, h: 0 }

  const w = Math.max(0, box.w)
  const h = Math.max(0, box.h)
  const x = Math.min(Math.max(0, box.x), Math.max(0, cw - w))
  const y = Math.min(Math.max(0, box.y), Math.max(0, ch - h))

  return { x, y, w, h }
}

export interface ViewportBox {
  width: number
  height: number
}

export interface SelectionRectPx {
  x: number
  y: number
  w: number
  h: number
}

export interface ToolbarPositionResult {
  left: number
  top: number
  placement: 'bottom' | 'top' | 'inside-bottom'
}

export function computeFloatingToolbarPosition(
  selection: SelectionRectPx,
  viewport: ViewportBox,
  toolbar: { width: number; height: number },
  margin = 8,
  padding = 8,
): ToolbarPositionResult {
  const { width: vw, height: vh } = viewport
  const tw = toolbar.width
  const th = toolbar.height

  let left = selection.x + selection.w - tw

  if (left + tw > vw - padding) {
    left = vw - padding - tw
  }
  if (left < padding) {
    left = padding
  }

  const spaceBelow = vh - (selection.y + selection.h)
  const spaceAbove = selection.y

  let top: number
  let placement: 'bottom' | 'top' | 'inside-bottom'

  if (spaceBelow >= th + margin + padding) {
    top = selection.y + selection.h + margin
    placement = 'bottom'
  } else if (spaceAbove >= th + margin + padding) {
    top = selection.y - th - margin
    placement = 'top'
  } else {
    top = vh - padding - th
    placement = 'inside-bottom'
  }

  top = Math.max(padding, Math.min(top, Math.max(padding, vh - padding - th)))

  return {
    left: Math.round(left),
    top: Math.round(top),
    placement,
  }
}
