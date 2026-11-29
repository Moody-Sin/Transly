export function t(key: string, substitutions?: string[]): string {
  const message = chrome.i18n.getMessage(key, substitutions)
  return message || key
}

export function applyStaticTranslations(root: ParentNode = document): void {
  document.documentElement.lang = chrome.i18n.getUILanguage()

  root.querySelectorAll<HTMLElement>('[data-i18n]').forEach((el) => {
    const key = el.getAttribute('data-i18n')
    if (key) el.textContent = t(key)
  })
  root.querySelectorAll<HTMLElement>('[data-i18n-placeholder]').forEach((el) => {
    const key = el.getAttribute('data-i18n-placeholder')
    if (key) el.setAttribute('placeholder', t(key))
  })
  root.querySelectorAll<HTMLElement>('[data-i18n-title]').forEach((el) => {
    const key = el.getAttribute('data-i18n-title')
    if (key) el.setAttribute('title', t(key))
  })
}
