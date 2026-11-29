export interface BatchLimits {
  maxBatchItems: number
  maxBatchTotalChars: number
  maxItemChars: number
}

export function countChars(text: string): number {
  let count = 0
  for (let i = 0; i < text.length;) {
    const codePoint = text.codePointAt(i)
    if (codePoint === undefined) break
    i += codePoint > 0xffff ? 2 : 1
    count += 1
  }
  return count
}

export function planBatchRanges(texts: string[], limits: BatchLimits): Array<[number, number]> {
  const ranges: Array<[number, number]> = []
  const maxItems = Math.max(1, limits.maxBatchItems)
  const maxChars = Math.max(1, limits.maxBatchTotalChars)
  const maxItemChars = Math.max(1, limits.maxItemChars)

  let start = 0
  let acc = 0

  for (let idx = 0; idx < texts.length; idx += 1) {
    const len = countChars(texts[idx])

    if (len > maxItemChars) {
      if (start < idx) ranges.push([start, idx])
      ranges.push([idx, idx + 1])
      start = idx + 1
      acc = 0
      continue
    }

    const count = idx - start

    if (count > 0 && (acc + len > maxChars || count >= maxItems)) {
      ranges.push([start, idx])
      start = idx
      acc = 0
    }
    acc += len
  }

  if (start < texts.length) {
    ranges.push([start, texts.length])
  }
  return ranges
}

export function splitByViewport<T extends { inViewport?: boolean }>(
  items: T[],
): {
  prioritized: T[]
  inViewportCount: number
  offscreenCount: number
} {
  const inViewport: T[] = []
  const offscreen: T[] = []

  for (const item of items) {
    if (item.inViewport) {
      inViewport.push(item)
    } else {
      offscreen.push(item)
    }
  }

  return {
    prioritized: [...inViewport, ...offscreen],
    inViewportCount: inViewport.length,
    offscreenCount: offscreen.length,
  }
}
