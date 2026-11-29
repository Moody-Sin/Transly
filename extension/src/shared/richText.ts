export interface TextPart {
  id: string
  text: string
  isInline?: boolean
  noTranslate?: boolean
}

export interface RichTextComposite {
  compositeText: string
  placeholders: Map<string, string>
  idToPlaceholder: Map<string, string>
  baseSlots?: (string | null)[]
}

export function extractPlaceholderTokens(text: string): string[] {
  const matches = text.match(/⟦\s*T_\d+\s*⟧/g)
  if (!matches) return []
  return matches.map((m) => m.replace(/⟦\s*T_(\d+)\s*⟧/, '⟦T_$1⟧'))
}

export function buildRichTextComposite(
  parts: TextPart[],
  enclosed: boolean = false,
): RichTextComposite {
  const placeholders = new Map<string, string>()
  const idToPlaceholder = new Map<string, string>()
  const baseSlots: (string | null)[] = []

  if (parts.length <= 1) {
    return {
      compositeText: parts.length === 1 ? parts[0].text : '',
      placeholders,
      idToPlaceholder,
      baseSlots: parts.length === 1 && !parts[0].isInline ? [parts[0].id] : [null],
    }
  }

  let compositeText = ''
  let currentBaseId: string | null = null

  for (let i = 0; i < parts.length; i += 1) {
    const part = parts[i]
    const isInline = part.isInline !== undefined ? part.isInline : i % 2 === 1

    if (isInline) {
      baseSlots.push(currentBaseId)
      currentBaseId = null

      const ph = `⟦T_${i}⟧`
      placeholders.set(ph, part.text)
      idToPlaceholder.set(part.id, ph)
      if (enclosed && !part.noTranslate) {
        compositeText += `⟦T_${i}⟧${part.text}⟦/T_${i}⟧`
      } else {
        compositeText += ph
      }
    } else {
      currentBaseId = part.id
      compositeText += part.text
    }
  }

  baseSlots.push(currentBaseId)

  return {
    compositeText,
    placeholders,
    idToPlaceholder,
    baseSlots,
  }
}

export function restoreRichTextComposite(
  translatedComposite: string,
  baseIds: (string | null)[],
  placeholderToId: Map<string, string>,
): Map<string, string> | null {
  // 归一化大模型偶发在占位符内插入的空格
  const normalized = translatedComposite
    .replace(/⟦\s*T_(\d+)\s*⟧/g, '⟦T_$1⟧')
    .replace(/⟦\s*\/T_(\d+)\s*⟧/g, '⟦/T_$1⟧')

  const tokens = extractPlaceholderTokens(normalized)
  if (tokens.length !== placeholderToId.size || new Set(tokens).size !== placeholderToId.size) {
    return null
  }

  const expectedOrder = [...tokens].sort((a, b) => {
    const na = Number(a.replace(/⟦T_(\d+)⟧/, '$1'))
    const nb = Number(b.replace(/⟦T_(\d+)⟧/, '$1'))
    return na - nb
  })
  for (let i = 0; i < tokens.length; i += 1) {
    if (tokens[i] !== expectedOrder[i]) {
      return null
    }
  }

  const result = new Map<string, string>()
  let remaining = normalized
  let slotIndex = 0

  for (const ph of tokens) {
    const targetId = placeholderToId.get(ph)
    if (!targetId) return null

    const idx = remaining.indexOf(ph)
    if (idx === -1) return null

    const before = remaining.slice(0, idx)
    if (slotIndex < baseIds.length) {
      const baseId = baseIds[slotIndex]
      if (baseId) {
        result.set(baseId, before)
      }
      slotIndex += 1
    }

    remaining = remaining.slice(idx + ph.length)

    const idMatch = ph.match(/⟦T_(\d+)⟧/)
    const closeToken = idMatch ? `⟦/T_${idMatch[1]}⟧` : null

    if (closeToken && remaining.includes(closeToken)) {
      const closeIdx = remaining.indexOf(closeToken)
      const innerTranslated = remaining.slice(0, closeIdx)
      result.set(targetId, innerTranslated)
      remaining = remaining.slice(closeIdx + closeToken.length)
    } else {
      result.set(targetId, '')
    }
  }

  if (slotIndex < baseIds.length) {
    const baseId = baseIds[slotIndex]
    if (baseId) {
      result.set(baseId, remaining)
    }
  }

  return result
}

export function cleanCompositeText(text: string): string {
  if (!text) return ''
  return text
    .replace(/⟦\s*T_\d+\s*⟧(.*?)⟦\s*\/T_\d+\s*⟧/gs, '$1')
    .replace(/⟦\s*\/?[Tt]_\d+\s*⟧/g, '')
    .trim()
}
