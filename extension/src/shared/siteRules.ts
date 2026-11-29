export interface SiteRuleConfig {
  auto?: boolean
  targetLang?: string
  engine?: string
  excludeSelectors?: string
  disableInputAssistant?: boolean
}

export type RawSiteRule = 'auto' | SiteRuleConfig | undefined | null

export const TRANSLATION_MODES = ['replace', 'bilingual'] as const
export type TranslationMode = (typeof TRANSLATION_MODES)[number]

export function normalizeTranslationMode(raw: unknown): TranslationMode {
  return raw === 'bilingual' ? 'bilingual' : 'replace'
}

export function normalizeSiteRule(raw: RawSiteRule): SiteRuleConfig {
  if (!raw) {
    return { auto: false, disableInputAssistant: false }
  }
  if (raw === 'auto') {
    return { auto: true, disableInputAssistant: false }
  }
  if (typeof raw === 'object') {
    return {
      auto: Boolean(raw.auto),
      targetLang:
        typeof raw.targetLang === 'string' && raw.targetLang.trim()
          ? raw.targetLang.trim()
          : undefined,
      engine: typeof raw.engine === 'string' && raw.engine.trim() ? raw.engine.trim() : undefined,
      excludeSelectors:
        typeof raw.excludeSelectors === 'string' && raw.excludeSelectors.trim()
          ? raw.excludeSelectors.trim()
          : undefined,
      disableInputAssistant: Boolean(raw.disableInputAssistant),
    }
  }
  return { auto: false, disableInputAssistant: false }
}

export function isElementExcludedBySelector(element: Element, selectors?: string): boolean {
  if (!selectors || !selectors.trim()) {
    return false
  }
  try {
    return Boolean(element.closest(selectors.trim()))
  } catch {
    return false
  }
}
