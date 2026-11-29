import { t } from '../i18n'
import { countChars } from '../shared/batchPlan'
import {
  getInputSelectionInfo,
  replaceInputValue,
  resolveInputTargetLang,
} from '../shared/inputReplace'
import { normalizeSiteRule } from '../shared/siteRules'

const HOST_ID = 'transly-selection-bubble-host'

const FALLBACK_MAX_ITEM_CHARS = 10_000

interface BatchItemResult {
  status: 'success' | 'failed'
  id: string
  text?: string
  error_kind?: string
  message?: string
}

interface BatchResponsePayload {
  items?: BatchItemResult[]
  translations?: string[]
}

interface AnchorSnapshot {
  top: number
  left: number
  width: number
  height: number
  scrollY: number
}

let activeHost: HTMLElement | null = null
let activeShadow: ShadowRoot | null = null
let anchor: AnchorSnapshot | null = null
let teardownFns: Array<() => void> = []

let bubbleGeneration = 0

const BUBBLE_CSS = `
  :host {
    all: initial;
  }
  .bubble {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: 320px;
    font-family: system-ui, -apple-system, "Segoe UI", "Microsoft YaHei", sans-serif;
    font-size: 13px;
    line-height: 1.6;
    color: #1e293b;
    background: #ffffff;
    border: 1px solid #cbd5e1;
    border-radius: 10px;
    box-shadow: 0 8px 28px rgba(15, 23, 42, 0.18);
    overflow: hidden;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px 6px 10px;
    background: #f1f5f9;
    border-bottom: 1px solid #e2e8f0;
  }
  .brand {
    font-size: 11px;
    font-weight: 600;
    color: #4f46e5;
    letter-spacing: 0.02em;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .btn {
    padding: 3px 8px;
    font: inherit;
    font-size: 11px;
    color: #334155;
    background: #ffffff;
    border: 1px solid #cbd5e1;
    border-radius: 5px;
    cursor: pointer;
  }
  .btn:hover {
    background: #e2e8f0;
  }
  .btn-close {
    padding: 3px 7px;
    color: #64748b;
  }
  .body {
    padding: 10px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .body.muted {
    color: #64748b;
  }
  .body.error {
    color: #dc2626;
  }
`

function disposeBubble() {
  bubbleGeneration += 1
  for (const fn of teardownFns) fn()
  teardownFns = []
  if (activeHost) activeHost.remove()
  activeHost = null
  activeShadow = null
  anchor = null
}

function createBubble(): {
  body: HTMLElement
  copyBtn: HTMLButtonElement
  generation: number
} {
  disposeBubble()

  // 重复注入（Service Worker 探测失败后重注入）可能留下旧宿主，
  // 封闭式 shadow root 无法从新模块作用域取回，只能整体移除重建。
  document.getElementById(HOST_ID)?.remove()

  const host = document.createElement('div')
  host.id = HOST_ID
  host.setAttribute('data-no-translate', '')
  host.style.cssText =
    'all: initial; position: fixed; z-index: 2147483647; top: 0; left: 0; width: 360px;'

  const shadow = host.attachShadow({ mode: 'closed' })
  const sheet = new CSSStyleSheet()
  sheet.replaceSync(BUBBLE_CSS)
  shadow.adoptedStyleSheets = [sheet]

  const bubble = document.createElement('div')
  bubble.className = 'bubble'

  const head = document.createElement('div')
  head.className = 'head'

  const brand = document.createElement('span')
  brand.className = 'brand'
  brand.textContent = 'Transly'

  const actions = document.createElement('div')
  actions.className = 'actions'

  const copyBtn = document.createElement('button')
  copyBtn.className = 'btn'
  copyBtn.type = 'button'
  copyBtn.textContent = t('bubbleCopy')
  copyBtn.style.display = 'none'

  const closeBtn = document.createElement('button')
  closeBtn.className = 'btn btn-close'
  closeBtn.type = 'button'
  closeBtn.textContent = '✕'
  closeBtn.title = t('bubbleClose')

  actions.append(copyBtn, closeBtn)
  head.append(brand, actions)

  const body = document.createElement('div')
  body.className = 'body'

  bubble.append(head, body)
  shadow.append(bubble)

  document.documentElement.appendChild(host)

  activeHost = host
  activeShadow = shadow

  closeBtn.addEventListener('click', disposeBubble)

  // 使用捕获阶段以防宿主页面调用 stopPropagation 拦截
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') disposeBubble()
  }
  const onPointerDown = (e: MouseEvent) => {
    if (activeHost && !e.composedPath().includes(activeHost)) disposeBubble()
  }
  const onViewportChange = () => reposition()

  window.addEventListener('keydown', onKeyDown, true)
  document.addEventListener('mousedown', onPointerDown, true)
  window.addEventListener('scroll', onViewportChange, true)
  window.addEventListener('resize', onViewportChange)
  teardownFns.push(
    () => window.removeEventListener('keydown', onKeyDown, true),
    () => document.removeEventListener('mousedown', onPointerDown, true),
    () => window.removeEventListener('scroll', onViewportChange, true),
    () => window.removeEventListener('resize', onViewportChange),
  )

  return { body, copyBtn, generation: bubbleGeneration }
}

function reposition() {
  if (!activeHost || !anchor || !activeShadow) return

  const bubble = activeShadow.querySelector('.bubble') as HTMLElement | null
  if (!bubble) return

  const margin = 8
  const vw = document.documentElement.clientWidth
  const vh = document.documentElement.clientHeight
  const width = Math.min(360, Math.max(200, vw - margin * 2))
  const height = bubble.offsetHeight || 0

  const left = Math.min(Math.max(anchor.left, margin), Math.max(margin, vw - margin - width))
  const topInViewport = anchor.top - (window.scrollY - anchor.scrollY)
  const anchorHeight = anchor.height || 0

  let top = topInViewport + anchorHeight + margin
  if (top + height > vh - margin) {
    const above = topInViewport - margin - height
    top = above >= margin ? above : Math.max(margin, vh - margin - height)
  }

  activeHost.style.width = `${width}px`
  activeHost.style.left = `${left}px`
  activeHost.style.top = `${Math.max(margin, top)}px`
}

function setBody(body: HTMLElement, text: string, variant?: 'muted' | 'error') {
  body.textContent = text
  body.className = variant ? `body ${variant}` : 'body'
  reposition()
}

async function getMaxItemChars(): Promise<number> {
  try {
    const res = await chrome.runtime.sendMessage({ type: 'GET_BATCH_LIMITS' })
    if (res?.ok && typeof res.limits?.maxItemChars === 'number') {
      return res.limits.maxItemChars
    }
  } catch {
    // 后台未响应，使用 FALLBACK_MAX_ITEM_CHARS
  }
  return FALLBACK_MAX_ITEM_CHARS
}

async function requestTranslation(
  text: string,
  targetLang: string,
  engine: string,
): Promise<{ ok: boolean; data?: BatchResponsePayload; error?: string; status?: number }> {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage(
      {
        type: 'TRANSLATE_BATCH',
        items: [{ id: 'selection', text }],
        source_lang: 'auto',
        target_lang: targetLang,
        engine,
      },
      (res) => {
        // Chrome MV3 Service Worker 被回收或扩展重载时 res 为 undefined，须显式结束 Promise
        if (chrome.runtime.lastError || !res) {
          resolve({ ok: false, error: chrome.runtime.lastError?.message || 'no response' })
          return
        }
        resolve(res)
      },
    )
  })
}

// 右键菜单注入后用户手势可能已失效，navigator.clipboard.writeText 会因 NotAllowedError 拒绝，故回落到 execCommand('copy')
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    // 无用户手势或权限受限
  }

  const textarea = document.createElement('textarea')
  textarea.value = text
  textarea.setAttribute('readonly', '')
  textarea.style.cssText = 'position: fixed; top: -1000px; left: -1000px; opacity: 0;'
  document.documentElement.appendChild(textarea)
  textarea.select()
  let ok: boolean
  try {
    ok = document.execCommand('copy')
  } catch {
    ok = false
  }
  textarea.remove()
  return ok
}

function captureSelectionAnchor(): AnchorSnapshot | null {
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0) return null
  const rect = selection.getRangeAt(0).getBoundingClientRect()
  if (rect.width === 0 && rect.height === 0) return null
  return {
    top: rect.top,
    left: rect.left,
    width: rect.width,
    height: rect.height,
    scrollY: window.scrollY,
  }
}

async function showSelectionTranslation(payload: {
  text?: string
  target_lang?: string
  engine?: string
}) {
  // 优先用页面自身选区：右键菜单回调里 selectionText 可能被浏览器截断
  const liveSelection = window.getSelection()?.toString().trim() || ''
  const text = liveSelection || (payload.text || '').trim()

  const { body, copyBtn, generation } = createBubble()
  anchor = captureSelectionAnchor() ?? {
    top: 0,
    left: document.documentElement.clientWidth - 380,
    width: 0,
    height: 0,
    scrollY: window.scrollY,
  }

  if (!text) {
    setBody(body, t('bubbleEmptySelection'), 'muted')
    return
  }

  const maxItemChars = await getMaxItemChars()
  if (countChars(text) > maxItemChars) {
    setBody(body, t('bubbleTextTooLong'), 'error')
    return
  }

  setBody(body, t('bubbleTranslating'), 'muted')

  const res = await requestTranslation(
    text,
    payload.target_lang || 'zh-CN',
    payload.engine || 'google',
  )

  if (generation !== bubbleGeneration || !body.isConnected) return

  if (!res.ok) {
    const isGoogle =
      !payload.engine || payload.engine === 'google' || payload.engine === 'google_web'
    const errorText = isGoogle ? t('bubbleFailedGoogleNetwork') : t('bubbleFailed')
    setBody(body, errorText, 'error')
    return
  }

  const item = res.data?.items?.[0]
  if (item?.status === 'failed') {
    const isGoogle =
      !payload.engine || payload.engine === 'google' || payload.engine === 'google_web'
    const isNetwork = item.error_kind === 'network'
    const errorText =
      isGoogle && isNetwork ? t('bubbleFailedGoogleNetwork') : item.message || t('bubbleFailed')
    setBody(body, errorText, 'error')
    return
  }

  const translated =
    item?.status === 'success' && item.text
      ? item.text
      : (res.data?.translations?.[0] as string | undefined)

  if (!translated) {
    const isGoogle =
      !payload.engine || payload.engine === 'google' || payload.engine === 'google_web'
    const errorText = isGoogle ? t('bubbleFailedGoogleNetwork') : t('bubbleFailed')
    setBody(body, errorText, 'error')
    return
  }

  setBody(body, translated)
  copyBtn.style.display = 'block'
  copyBtn.addEventListener('click', async () => {
    const ok = await copyText(translated)
    copyBtn.textContent = ok ? t('bubbleCopied') : t('bubbleFailed')
    setTimeout(() => {
      copyBtn.textContent = t('bubbleCopy')
    }, 1500)
  })
}

function showInputToast(
  targetEl: HTMLElement,
  message: string,
  type: 'info' | 'success' | 'error' = 'info',
) {
  const oldToast = document.getElementById('transly-input-toast-host')
  if (oldToast) oldToast.remove()

  const toastHost = document.createElement('div')
  toastHost.id = 'transly-input-toast-host'
  toastHost.setAttribute('data-no-translate', 'true')
  toastHost.style.position = 'absolute'
  toastHost.style.zIndex = '2147483647'

  const rect = targetEl.getBoundingClientRect()
  const top = window.scrollY + rect.bottom + 4
  const left = window.scrollX + rect.left + 4

  toastHost.style.top = `${top}px`
  toastHost.style.left = `${left}px`

  const shadow = toastHost.attachShadow({ mode: 'closed' })
  const box = document.createElement('div')
  box.style.padding = '4px 8px'
  box.style.fontSize = '11px'
  box.style.borderRadius = '4px'
  box.style.boxShadow = '0 2px 8px rgba(0,0,0,0.2)'
  box.style.fontWeight = '500'
  box.style.pointerEvents = 'none'

  if (type === 'success') {
    box.style.background = '#10b981'
    box.style.color = '#ffffff'
  } else if (type === 'error') {
    box.style.background = '#ef4444'
    box.style.color = '#ffffff'
  } else {
    box.style.background = '#4f46e5'
    box.style.color = '#ffffff'
  }
  box.textContent = message

  shadow.appendChild(box)
  document.documentElement.appendChild(toastHost)

  setTimeout(
    () => {
      toastHost.remove()
    },
    type === 'info' ? 1200 : 2000,
  )
}

let lastFocusedEditable: HTMLInputElement | HTMLTextAreaElement | null = null

document.addEventListener(
  'focusin',
  (e) => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) {
      lastFocusedEditable = e.target
    }
  },
  true,
)

async function handleInputReplacement(): Promise<void> {
  let activeEl: Element | null = document.activeElement
  if (!(activeEl instanceof HTMLInputElement) && !(activeEl instanceof HTMLTextAreaElement)) {
    if (lastFocusedEditable && document.contains(lastFocusedEditable)) {
      activeEl = lastFocusedEditable
    } else {
      activeEl =
        document.querySelector('textarea:focus, input:focus') ||
        document.querySelector('textarea, input[type="text"], input:not([type])')
    }
  }

  try {
    const res = await chrome.storage.local.get(['transly_site_rules'])
    const rules = res.transly_site_rules || {}
    const siteRule = normalizeSiteRule(rules[window.location.hostname])
    if (siteRule.disableInputAssistant) {
      return
    }
  } catch {
    // 读取失败时不应用站点规则
  }

  if (activeEl instanceof HTMLInputElement || activeEl instanceof HTMLTextAreaElement) {
    const selInfo = getInputSelectionInfo(activeEl)
    if (!selInfo || !selInfo.text.trim()) {
      showInputToast(activeEl, t('inputReplaceEmpty'))
      return
    }

    showInputToast(activeEl, t('bubbleTranslating'))

    try {
      const stored = await chrome.storage.local.get([
        'transly_engine',
        'transly_target_lang',
        'transly_site_rules',
      ])
      const siteRule = normalizeSiteRule(
        (stored.transly_site_rules || {})[window.location.hostname],
      )
      const targetLang = resolveInputTargetLang(
        selInfo.text,
        siteRule.targetLang || stored.transly_target_lang,
      )
      const engine = siteRule.engine || stored.transly_engine || 'google'

      const snapshotValue = activeEl.value
      const resp = await requestTranslation(selInfo.text, targetLang, engine)

      if (!activeEl.isConnected || activeEl.value !== snapshotValue) {
        return
      }

      if (resp && resp.ok && resp.data) {
        const item = resp.data.items?.[0]
        const translatedText =
          item && item.status === 'success' && item.text ? item.text : resp.data.translations?.[0]
        if (translatedText) {
          replaceInputValue(activeEl, translatedText, selInfo)
          showInputToast(activeEl, t('inputReplaceSuccess'), 'success')
        } else {
          showInputToast(activeEl, t('bubbleFailed'), 'error')
        }
      } else {
        showInputToast(activeEl, t('bubbleFailed'), 'error')
      }
    } catch (err) {
      console.warn('[Transly] 原地替换翻译请求失败:', err)
      showInputToast(activeEl, t('bubbleFailed'), 'error')
    }
  }
}

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message.type === 'PING_SELECTION_SCRIPT') {
    sendResponse({ ok: true })
    return
  }

  if (message.type === 'SHOW_SELECTION_TRANSLATION') {
    showSelectionTranslation(message)
      .then(() => sendResponse({ ok: true }))
      .catch((err) => {
        console.warn('[Transly] 划词翻译气泡渲染失败:', err)
        sendResponse({ ok: false, error: String(err) })
      })
    return true
  }

  if (message.type === 'TRIGGER_INPUT_REPLACEMENT') {
    handleInputReplacement()
      .then(() => sendResponse({ ok: true }))
      .catch((err) => {
        console.warn('[Transly] 原地替换输入框异常:', err)
        sendResponse({ ok: false, error: String(err) })
      })
    return true
  }
})

let iconHost: HTMLElement | null = null

function removeHoverIcon() {
  if (iconHost) {
    iconHost.remove()
    iconHost = null
  }
}

document.addEventListener('mouseup', (e) => {
  if (activeHost && activeHost.contains(e.target as Node)) return
  if (iconHost && iconHost.contains(e.target as Node)) return

  const sel = window.getSelection()
  if (!sel || sel.isCollapsed) {
    removeHoverIcon()
    return
  }

  const text = sel.toString().trim()
  if (text.length < 2) {
    removeHoverIcon()
    return
  }

  const anchorNode = sel.anchorNode
  if (anchorNode) {
    const parent = anchorNode instanceof Element ? anchorNode : anchorNode.parentElement
    if (parent?.closest('input, textarea, [contenteditable]:not([contenteditable="false"])')) {
      removeHoverIcon()
      return
    }
  }

  const range = sel.getRangeAt(0)
  const rect = range.getBoundingClientRect()
  if (rect.width === 0 && rect.height === 0) {
    removeHoverIcon()
    return
  }

  removeHoverIcon()

  const maxLeft = window.scrollX + (window.innerWidth || document.documentElement.clientWidth) - 28
  const left = Math.min(window.scrollX + rect.right + 4, maxLeft)
  const top = Math.max(window.scrollY + 4, window.scrollY + rect.top - 20)

  iconHost = document.createElement('div')
  iconHost.id = 'transly-selection-hover-icon'
  iconHost.setAttribute('data-no-translate', 'true')
  iconHost.style.position = 'absolute'
  iconHost.style.zIndex = '2147483646'
  iconHost.style.left = `${left}px`
  iconHost.style.top = `${top}px`

  const iconShadow = iconHost.attachShadow({ mode: 'closed' })
  const btn = document.createElement('div')
  btn.style.width = '22px'
  btn.style.height = '22px'
  btn.style.borderRadius = '50%'
  btn.style.background = '#4f46e5'
  btn.style.color = '#ffffff'
  btn.style.display = 'flex'
  btn.style.alignItems = 'center'
  btn.style.justifyContent = 'center'
  btn.style.cursor = 'pointer'
  btn.style.boxShadow = '0 2px 8px rgba(79, 70, 229, 0.4)'
  btn.style.fontSize = '12px'
  btn.style.fontWeight = 'bold'
  btn.style.userSelect = 'none'
  btn.textContent = t('selectionHoverIcon')

  btn.addEventListener('mousedown', (ev) => {
    ev.preventDefault()
    ev.stopPropagation()
  })

  btn.addEventListener('click', (ev) => {
    ev.preventDefault()
    ev.stopPropagation()
    removeHoverIcon()

    chrome.storage.local.get(['transly_target_lang', 'transly_engine'], (cfg) => {
      showSelectionTranslation({
        text,
        target_lang: cfg.transly_target_lang || 'zh-CN',
        engine: cfg.transly_engine || 'google',
      }).catch((err) => {
        console.warn('[Transly] 点击悬浮图标呼出气泡失败:', err)
      })
    })
  })

  iconShadow.appendChild(btn)
  document.documentElement.appendChild(iconHost)
})

document.addEventListener('selectionchange', () => {
  const sel = window.getSelection()
  if (!sel || sel.isCollapsed) {
    removeHoverIcon()
  }
})
