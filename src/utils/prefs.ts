// localStorage 与后端返回值均视为不可信输入，统一在此做白名单校验并回退默认值。

export const THEME_VALUES = ['light', 'dark', 'system'] as const
export type ThemePreference = (typeof THEME_VALUES)[number]
export const DEFAULT_THEME: ThemePreference = 'system'

export const LLM_STYLE_VALUES = ['general', 'academic', 'literary', 'business'] as const
export type LlmStylePreference = (typeof LLM_STYLE_VALUES)[number]
export const DEFAULT_LLM_STYLE: LlmStylePreference = 'general'

export const LOCALE_VALUES = ['zh-CN', 'en'] as const
export type LocalePreference = (typeof LOCALE_VALUES)[number]
export const DEFAULT_LOCALE: LocalePreference = 'zh-CN'

export const LOCALE_STORAGE_KEY = 'transly_locale'

export const ENGINE_VALUES = ['google', 'offline', 'deepl', 'deepseek', 'openai'] as const
export type EnginePreference = (typeof ENGINE_VALUES)[number]
export const DEFAULT_ENGINE: EnginePreference = 'google'

export const TARGET_LANGUAGE_VALUES = ['zh-CN', 'en', 'ja', 'ko', 'fr', 'de'] as const
export type TargetLanguagePreference = (typeof TARGET_LANGUAGE_VALUES)[number]
export const DEFAULT_TARGET_LANGUAGE: TargetLanguagePreference = 'zh-CN'

export function parseThemePreference(raw: string | null | undefined): ThemePreference {
  return THEME_VALUES.find((value) => value === raw) ?? DEFAULT_THEME
}

export function parseLlmStylePreference(raw: string | null | undefined): LlmStylePreference {
  return LLM_STYLE_VALUES.find((value) => value === raw) ?? DEFAULT_LLM_STYLE
}

export function parseLocalePreference(raw: string | null | undefined): LocalePreference {
  return LOCALE_VALUES.find((value) => value === raw) ?? DEFAULT_LOCALE
}

export function parseEnginePreference(raw: string | null | undefined): EnginePreference {
  return ENGINE_VALUES.find((value) => value === raw) ?? DEFAULT_ENGINE
}

export function parseTargetLanguagePreference(
  raw: string | null | undefined,
): TargetLanguagePreference {
  return TARGET_LANGUAGE_VALUES.find((value) => value === raw) ?? DEFAULT_TARGET_LANGUAGE
}
