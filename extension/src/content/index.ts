// 广播类消息在 Popup 关闭或 Service Worker 休眠时无接收方，reject 属正常情况
// 生产环境必须为 false，避免向宿主页面控制台暴露扩展状态
const DEBUG = false
const debugLog: (...args: unknown[]) => void = DEBUG ? console.log.bind(console) : () => {}

debugLog('[Transly Content Script] 沉浸式翻译引擎已就绪')

import {
  iterateElementsDeep,
  iterateTextNodesDeep,
  ELEMENT_NODE,
  DOCUMENT_FRAGMENT_NODE,
} from '../shared/domTraversal'
import { isElementExcludedBySelector, normalizeSiteRule } from '../shared/siteRules'

const originalTextMap = new WeakMap<Text, string>()
const translatedTextSet = new WeakSet<Text>()

const IGNORED_TAGS = new Set([
  'SCRIPT',
  'STYLE',
  'NOSCRIPT',
  'TEXTAREA',
  'INPUT',
  'CODE',
  'PRE',
  'KBD',
  'SAMP',
  'SVG',
])

const LEAF_RICH_TEXT_SELECTOR = 'p, h1, h2, h3, h4, h5, h6, li, blockquote, td, th'

let activeSiteExcludeSelectors: string | undefined

export function setActiveSiteExcludeSelectors(selectors?: string) {
  activeSiteExcludeSelectors = selectors
}

export function shouldTranslateElement(element: Element): boolean {
  if (
    activeSiteExcludeSelectors &&
    isElementExcludedBySelector(element, activeSiteExcludeSelectors)
  ) {
    return false
  }

  // DOM 的 tagName 在 HTML 命名空间为大写、在 SVG 等 XML 命名空间为小写，需归一化比较
  if (IGNORED_TAGS.has(element.tagName.toUpperCase())) return false
  if (element.hasAttribute('data-no-translate')) return false
  if (element.classList.contains('notranslate')) return false

  if (
    element.closest(
      '[data-no-translate], .notranslate, pre, code, textarea, input, script, style, svg, [contenteditable]:not([contenteditable="false"]), .monaco-editor, .cm-editor',
    )
  ) {
    return false
  }

  return true
}

export function replaceTextNode(node: Text, translatedText: string, mode: string = 'replace') {
  if (!originalTextMap.has(node)) {
    originalTextMap.set(node, node.nodeValue || '')
  }
  translatedTextSet.add(node)

  if (mode === 'bilingual') {
    const parent = node.parentElement
    if (parent) {
      const next = node.nextSibling
      if (
        next &&
        next.nodeType === ELEMENT_NODE &&
        (next as Element).classList.contains('transly-bilingual-trans')
      ) {
        next.textContent = ` (${translatedText})`
      } else {
        const transEl = document.createElement('span')
        transEl.className = 'transly-bilingual-trans'
        transEl.setAttribute('data-no-translate', 'true')
        transEl.style.display = 'inline-block'
        transEl.style.marginLeft = '4px'
        transEl.style.color = '#4f46e5'
        transEl.style.opacity = '0.9'
        transEl.textContent = ` (${translatedText})`

        if (next) {
          parent.insertBefore(transEl, next)
        } else {
          parent.appendChild(transEl)
        }
      }
    }
  } else {
    node.nodeValue = translatedText
  }

  const parent = node.parentElement
  if (parent && !parent.hasAttribute('data-transly-has-translation')) {
    parent.setAttribute('data-transly-has-translation', 'true')
  }
}

export function restoreOriginalText(container: Node = document.body) {
  for (const el of iterateElementsDeep(container)) {
    if (el.classList.contains('transly-bilingual-trans')) {
      el.remove()
    }
    if (el.hasAttribute('data-transly-has-translation')) {
      el.removeAttribute('data-transly-has-translation')
    }
  }

  for (const textNode of iterateTextNodesDeep(container)) {
    const orig = originalTextMap.get(textNode)
    if (orig !== undefined) {
      textNode.nodeValue = orig
      originalTextMap.delete(textNode)
      translatedTextSet.delete(textNode)
    }
  }

  hideOriginalTooltip()
}

const TOOLTIP_HOST_ID = 'transly-original-tooltip-host'
let tooltipHost: HTMLElement | null = null
let tooltipShadow: ShadowRoot | null = null
let tooltipContainer: HTMLElement | null = null

function ensureTooltipHost(): HTMLElement {
  if (tooltipHost && tooltipHost.isConnected) return tooltipHost
  tooltipHost = document.createElement('div')
  tooltipHost.id = TOOLTIP_HOST_ID
  tooltipHost.setAttribute('data-no-translate', 'true')
  tooltipHost.style.cssText =
    'position: fixed; z-index: 2147483647; top: 0; left: 0; width: 0; height: 0; pointer-events: none;'
  tooltipShadow = tooltipHost.attachShadow({ mode: 'closed' })

  const style = document.createElement('style')
  style.textContent = `
    :host { all: initial; }
    .tooltip {
      position: fixed;
      display: none;
      max-width: 480px;
      max-height: 280px;
      overflow-y: auto;
      padding: 8px 12px;
      background: #1e293b;
      color: #f8fafc;
      font-family: system-ui, -apple-system, sans-serif;
      font-size: 13px;
      line-height: 1.5;
      border-radius: 8px;
      box-shadow: 0 10px 25px -5px rgba(0, 0, 0, 0.3);
      pointer-events: none;
      white-space: pre-wrap;
      word-break: break-word;
      transition: opacity 0.15s ease;
      opacity: 0;
      border: 1px solid #334155;
    }
    .tooltip.visible {
      display: block;
      opacity: 1;
    }
    .badge {
      display: inline-block;
      margin-bottom: 4px;
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      color: #94a3b8;
    }
  `
  tooltipContainer = document.createElement('div')
  tooltipContainer.className = 'tooltip'
  tooltipShadow.appendChild(style)
  tooltipShadow.appendChild(tooltipContainer)

  document.documentElement.appendChild(tooltipHost)
  return tooltipHost
}

export function hideOriginalTooltip() {
  if (tooltipContainer) {
    tooltipContainer.classList.remove('visible')
  }
}

function showOriginalTooltip(originalText: string, clientX: number, clientY: number) {
  if (!originalText.trim()) return
  ensureTooltipHost()
  if (!tooltipContainer) return

  // 安全不变性：译文/原文属不可信输入，必须通过 textContent 构建 DOM，禁止 innerHTML
  tooltipContainer.textContent = ''
  const badge = document.createElement('div')
  badge.className = 'badge'
  badge.textContent = t('tooltipOriginalBadge')
  const body = document.createElement('div')
  body.textContent = originalText
  tooltipContainer.appendChild(badge)
  tooltipContainer.appendChild(body)
  tooltipContainer.classList.add('visible')

  const pad = 12
  const rect = tooltipContainer.getBoundingClientRect()
  let left = clientX + 16
  let top = clientY + 16

  if (left + rect.width > window.innerWidth - pad) {
    left = Math.max(pad, clientX - rect.width - 16)
  }
  if (top + rect.height > window.innerHeight - pad) {
    top = Math.max(pad, clientY - rect.height - 16)
  }

  tooltipContainer.style.left = `${left}px`
  tooltipContainer.style.top = `${top}px`
}

document.addEventListener('mouseover', (e) => {
  const target = e.target
  if (!(target instanceof Element)) return
  const translatedEl = target.closest('[data-transly-has-translation]')
  if (!translatedEl) return
  const container =
    translatedEl.parentElement?.closest('[data-transly-has-translation]') || translatedEl

  let origText = ''
  let hasTranslatedNode = false
  for (const textNode of iterateTextNodesDeep(container)) {
    if (textNode.parentElement?.classList.contains('transly-bilingual-trans')) continue
    if (originalTextMap.has(textNode)) {
      hasTranslatedNode = true
      origText += originalTextMap.get(textNode) || ''
    } else {
      origText += textNode.nodeValue || ''
    }
  }

  if (hasTranslatedNode && origText.trim()) {
    showOriginalTooltip(origText.trim(), e.clientX, e.clientY)
  }
})

document.addEventListener('mouseout', (e) => {
  const target = e.target
  if (!(target instanceof Element)) return
  const container = target.closest('[data-transly-has-translation]')
  if (!container) return
  const related = e.relatedTarget
  if (related instanceof Node && container.contains(related)) return
  hideOriginalTooltip()
})

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    hideOriginalTooltip()
  }
})

export interface TextNodeEntry {
  id: string
  node: Text
  text: string
  inViewport?: boolean
  compositeInfo?: {
    parts: Array<{ id: string; node: Text; noTranslate?: boolean }>
    baseIds: (string | null)[]
    placeholderToId: Map<string, string>
  }
}

export function isElementInViewport(el: Element, cache?: WeakMap<Element, boolean>): boolean {
  if (cache && cache.has(el)) {
    return cache.get(el)!
  }
  try {
    const rect = el.getBoundingClientRect()
    const inVp =
      rect.bottom > 0 &&
      rect.top < (window.innerHeight || document.documentElement.clientHeight) &&
      rect.right > 0 &&
      rect.left < (window.innerWidth || document.documentElement.clientWidth) &&
      rect.width > 0 &&
      rect.height > 0
    if (cache) {
      cache.set(el, inVp)
    }
    return inVp
  } catch {
    return false
  }
}

export function isNodeInViewport(node: Text, cache?: WeakMap<Element, boolean>): boolean {
  const parent = node.parentElement
  if (!parent) return false
  return isElementInViewport(parent, cache)
}

const failedItemsMap = new Map<string, TextNodeEntry & { errorKind?: string }>()
const MAX_FAILED_ITEMS = 2_000
let nodeSequenceId = 0

const INLINE_TAGS = new Set([
  'A',
  'SPAN',
  'STRONG',
  'EM',
  'B',
  'I',
  'CODE',
  'MARK',
  'SMALL',
  'SUB',
  'SUP',
  'U',
  'S',
  'ABBR',
  'CITE',
  'TIME',
])

export function getLeafRichTextDescendants(el: Element): Element[] | null {
  const tag = el.tagName.toUpperCase()
  if (!['P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'LI', 'BLOCKQUOTE', 'TD', 'TH'].includes(tag)) {
    return null
  }
  if (el.children.length === 0) return null

  const descendants = Array.from(el.querySelectorAll('*'))
  for (const descendant of descendants) {
    if (!INLINE_TAGS.has(descendant.tagName.toUpperCase())) return null
    if (descendant.hasAttribute('data-no-translate')) return null
    if (descendant.classList.contains('notranslate')) return null
    if ((descendant as HTMLElement).isContentEditable) return null
  }
  return descendants
}

export function isLeafRichTextContainer(el: Element): boolean {
  return getLeafRichTextDescendants(el) !== null
}

function rememberFailed(entry: TextNodeEntry & { errorKind?: string }) {
  failedItemsMap.delete(entry.id)
  failedItemsMap.set(entry.id, entry)
  while (failedItemsMap.size > MAX_FAILED_ITEMS) {
    const oldest = failedItemsMap.keys().next().value
    if (oldest === undefined) break
    failedItemsMap.delete(oldest)
  }
}

export function collectTextNodes(
  root: Node = document.body,
  viewportCache?: WeakMap<Element, boolean>,
): TextNodeEntry[] {
  const vpCache = viewportCache || new WeakMap<Element, boolean>()
  const entries: TextNodeEntry[] = []

  if (root.nodeType === Node.TEXT_NODE) {
    const textNode = root as Text
    const parent = textNode.parentElement
    if (parent && shouldTranslateElement(parent) && !translatedTextSet.has(textNode)) {
      const text = textNode.nodeValue?.trim()
      if (text && text.length >= 2 && !/^[\d\s.,/#!$%^&*;:{}=\-_`~()]+$/.test(text)) {
        nodeSequenceId += 1
        return [
          {
            id: `node_${nodeSequenceId}`,
            node: textNode,
            text: textNode.nodeValue || '',
            inViewport: isNodeInViewport(textNode, vpCache),
          },
        ]
      }
    }
    return []
  }

  const processedContainers = new WeakSet<Element>()
  const processedNodes = new WeakSet<Text>()

  if (root.nodeType === ELEMENT_NODE || root.nodeType === DOCUMENT_FRAGMENT_NODE) {
    const rootEl = root as Element | DocumentFragment
    // DOM 的 querySelectorAll 仅匹配子孙而不包含自身，需显式检查 root（如增量插入的孤立 <p>/<li>）
    const leafCandidates: Element[] = []
    if (root.nodeType === ELEMENT_NODE && (root as Element).matches(LEAF_RICH_TEXT_SELECTOR)) {
      leafCandidates.push(root as Element)
    }
    leafCandidates.push(...Array.from(rootEl.querySelectorAll(LEAF_RICH_TEXT_SELECTOR)))
    leafCandidates.forEach((candidate) => {
      if (!shouldTranslateElement(candidate)) return
      const descendants = getLeafRichTextDescendants(candidate)
      if (!descendants || descendants.length === 0) return

      const rawParts: Array<{
        node: Text
        text: string
        isInline: boolean
        noTranslate?: boolean
      }> = []
      let validTextLen = 0

      for (const child of Array.from(candidate.childNodes)) {
        if (child.nodeType === Node.TEXT_NODE) {
          const tNode = child as Text
          if (!translatedTextSet.has(tNode)) {
            const val = tNode.nodeValue || ''
            rawParts.push({ node: tNode, text: val, isInline: false })
            validTextLen += val.trim().length
          }
        } else if (child.nodeType === Node.ELEMENT_NODE) {
          const el = child as Element
          const elIgnored = IGNORED_TAGS.has(el.tagName.toUpperCase())
          const inlineWalker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, null)
          let inlineNode = inlineWalker.nextNode()
          while (inlineNode) {
            const tNode = inlineNode as Text
            if (!translatedTextSet.has(tNode)) {
              const val = tNode.nodeValue || ''
              const parentIgnored =
                elIgnored ||
                Boolean(
                  tNode.parentElement &&
                  IGNORED_TAGS.has(tNode.parentElement.tagName.toUpperCase()),
                )
              rawParts.push({ node: tNode, text: val, isInline: true, noTranslate: parentIgnored })
              validTextLen += val.trim().length
            }
            inlineNode = inlineWalker.nextNode()
          }
        }
      }

      const hasInline = rawParts.some((p) => p.isInline)
      if (hasInline && rawParts.length >= 2 && validTextLen >= 2) {
        processedContainers.add(candidate)
        for (const descendant of descendants) {
          processedContainers.add(descendant)
        }
        for (const p of rawParts) {
          processedNodes.add(p.node)
        }

        nodeSequenceId += 1
        const compId = `node_${nodeSequenceId}`
        const textParts: TextPart[] = rawParts.map((p, idx) => ({
          id: `${compId}_p${idx}`,
          text: p.text,
          isInline: p.isInline,
          noTranslate: p.noTranslate,
        }))

        const composite = buildRichTextComposite(textParts, true)
        const baseIds = composite.baseSlots || []
        const placeholderToId = new Map<string, string>()
        for (const [id, ph] of composite.idToPlaceholder) {
          placeholderToId.set(ph, id)
        }

        entries.push({
          id: compId,
          node: rawParts[0].node,
          text: composite.compositeText,
          inViewport: isElementInViewport(candidate, vpCache),
          compositeInfo: {
            parts: rawParts.map((p, idx) => ({
              id: `${compId}_p${idx}`,
              node: p.node,
              noTranslate: p.noTranslate,
            })),
            baseIds,
            placeholderToId,
          },
        })
      }
    })
  }

  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      const parent = node.parentElement
      if (!parent) return NodeFilter.FILTER_REJECT
      if (!shouldTranslateElement(parent)) return NodeFilter.FILTER_REJECT
      if (translatedTextSet.has(node as Text)) return NodeFilter.FILTER_REJECT
      if (processedNodes.has(node as Text) || processedContainers.has(parent)) {
        return NodeFilter.FILTER_REJECT
      }

      const text = node.nodeValue?.trim()
      if (!text || text.length < 2) return NodeFilter.FILTER_SKIP
      if (/^[\d\s.,/#!$%^&*;:{}=\-_`~()]+$/.test(text)) return NodeFilter.FILTER_SKIP

      return NodeFilter.FILTER_ACCEPT
    },
  })

  let currentNode = walker.nextNode()
  while (currentNode) {
    nodeSequenceId += 1
    const textNode = currentNode as Text
    entries.push({
      id: `node_${nodeSequenceId}`,
      node: textNode,
      text: textNode.nodeValue || '',
      inViewport: isNodeInViewport(textNode, vpCache),
    })
    currentNode = walker.nextNode()
  }

  // TreeWalker 不跨 Shadow DOM 边界，需显式递归 open shadowRoot
  if (root.nodeType === ELEMENT_NODE || root.nodeType === DOCUMENT_FRAGMENT_NODE) {
    const elWalker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT, {
      acceptNode(elNode) {
        const elem = elNode as Element
        if (!shouldTranslateElement(elem)) {
          return NodeFilter.FILTER_REJECT
        }
        if (elem.shadowRoot && elem.shadowRoot.mode === 'open') {
          return NodeFilter.FILTER_ACCEPT
        }
        return NodeFilter.FILTER_SKIP
      },
    })

    let shadowHost = elWalker.nextNode()
    while (shadowHost) {
      const subEl = shadowHost as Element
      if (subEl.shadowRoot) {
        entries.push(...collectTextNodes(subEl.shadowRoot, vpCache))
      }
      shadowHost = elWalker.nextNode()
    }
  }

  return entries
}

let isObserving = false
let currentObserver: MutationObserver | null = null
let observerDebounceTimer: number | null = null
let observerFirstPendingAt = 0
const observerPendingNodes = new Set<Node>()

const OBSERVER_DEBOUNCE_MS = 500
const OBSERVER_MAX_WAIT_MS = 2000

// document.body.contains 对 Shadow DOM 内节点恒返回 false，需沿 shadowRoot.host 向上追溯
export function isNodeAttached(node: Node): boolean {
  if (node.isConnected) return true
  const el = node.nodeType === ELEMENT_NODE ? (node as Element) : node.parentElement
  if (!el) return false
  let current: Element | null = el
  while (current) {
    const root = current.getRootNode()
    if (root instanceof ShadowRoot) {
      if (root.host.isConnected) return true
      current = root.host.parentElement
    } else {
      return root === document
    }
  }
  return false
}

let currentTargetLang = 'zh-CN'
let currentEngine = 'google'

let currentGeneration = 0
let currentTaskEntries: TextNodeEntry[] = []
let currentTaskTotal = 0
let currentTaskCompleted = 0
let isIncrementalTranslating = false

export function startDynamicObserver(targetLang: string = 'zh-CN', engine: string = 'google') {
  currentTargetLang = targetLang
  currentEngine = engine

  if (isObserving && currentObserver) return
  isObserving = true

  observerPendingNodes.clear()
  observerFirstPendingAt = 0
  if (observerDebounceTimer) {
    clearTimeout(observerDebounceTimer)
    observerDebounceTimer = null
  }

  currentObserver = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === 'childList') {
        mutation.addedNodes.forEach((node) => {
          if (node instanceof Element && node.classList.contains('transly-bilingual-trans')) {
            return
          }
          if (node.nodeType === Node.ELEMENT_NODE || node.nodeType === Node.TEXT_NODE) {
            observerPendingNodes.add(node)
          }
        })
      } else if (mutation.type === 'characterData') {
        if (mutation.target.nodeType === Node.TEXT_NODE) {
          const textNode = mutation.target as Text
          if (!translatedTextSet.has(textNode)) {
            observerPendingNodes.add(textNode)
          }
        }
      }
    }

    if (observerPendingNodes.size > 0) {
      const now = Date.now()
      if (observerFirstPendingAt === 0) {
        observerFirstPendingAt = now
      }
      const elapsed = now - observerFirstPendingAt
      const delay = elapsed >= OBSERVER_MAX_WAIT_MS ? 0 : OBSERVER_DEBOUNCE_MS

      if (observerDebounceTimer) clearTimeout(observerDebounceTimer)
      const scheduleFlush = (waitMs: number) => {
        observerDebounceTimer = window.setTimeout(async () => {
          if (isIncrementalTranslating) {
            scheduleFlush(300)
            return
          }
          const generation = currentGeneration
          const nodesToProcess = Array.from(observerPendingNodes)
          observerPendingNodes.clear()
          observerDebounceTimer = null
          observerFirstPendingAt = 0

          const batchEntries: TextNodeEntry[] = []
          for (const root of nodesToProcess) {
            if (generation !== currentGeneration) break
            if (isNodeAttached(root)) {
              batchEntries.push(...collectTextNodes(root))
            }
          }
          if (batchEntries.length === 0 || generation !== currentGeneration) return

          isIncrementalTranslating = true
          try {
            currentTaskEntries = batchEntries
            currentTaskTotal = batchEntries.length
            currentTaskCompleted = 0

            const failedBatches = await translateEntries(
              batchEntries,
              currentTargetLang,
              currentEngine,
              generation,
            )
            if (generation === currentGeneration) {
              broadcastTerminalState(generation, failedBatches)
            }
          } finally {
            isIncrementalTranslating = false
          }
        }, waitMs)
      }
      scheduleFlush(delay)
    }
  })

  currentObserver.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
  })
}

export function stopDynamicObserver() {
  if (currentObserver) {
    currentObserver.disconnect()
    currentObserver = null
  }
  if (observerDebounceTimer) {
    clearTimeout(observerDebounceTimer)
    observerDebounceTimer = null
  }
  observerPendingNodes.clear()
  observerFirstPendingAt = 0
  isObserving = false
}

interface BatchResponsePayload {
  translations?: string[]
  items?: Array<{
    status: 'success' | 'failed'
    id: string
    text?: string
    error_kind?: string
    message?: string
  }>
}

import { planBatchRanges, splitByViewport, type BatchLimits } from '../shared/batchPlan'
import {
  buildRichTextComposite,
  restoreRichTextComposite,
  cleanCompositeText,
  type TextPart,
} from '../shared/richText'
import { t } from '../i18n'

let currentLimits: BatchLimits = {
  maxBatchItems: 30,
  maxBatchTotalChars: 50_000,
  maxItemChars: 10_000,
}

async function refreshBatchLimits(): Promise<void> {
  try {
    const res = await chrome.runtime.sendMessage({ type: 'GET_BATCH_LIMITS' })
    if (res?.ok && res.limits) {
      currentLimits = res.limits as BatchLimits
    }
  } catch {
    // 后台未响应，沿用缓存上限
  }
}

async function sendBatch(
  items: Array<{ id: string; text: string }>,
  targetLang: string,
  engine: string,
): Promise<{ ok: boolean; data?: BatchResponsePayload; error?: string; status?: number }> {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendMessage(
        {
          type: 'TRANSLATE_BATCH',
          items,
          source_lang: 'auto',
          target_lang: targetLang,
          engine,
        },
        (res) => {
          if (chrome.runtime.lastError || !res) {
            resolve({
              ok: false,
              error: chrome.runtime.lastError?.message || '扩展后台通信中断或未响应',
              status: 503,
            })
          } else {
            resolve(res)
          }
        },
      )
    } catch (err) {
      resolve({
        ok: false,
        error: err instanceof Error ? err.message : String(err),
        status: 503,
      })
    }
  })
}

function splitEntries(entries: TextNodeEntry[]): [TextNodeEntry[], TextNodeEntry[]] | null {
  if (entries.length < 2) return null
  const mid = Math.ceil(entries.length / 2)
  return [entries.slice(0, mid), entries.slice(mid)]
}

const TRANSIENT_RETRY_STATUSES = new Set([429, 500, 502, 503])
const RETRY_BACKOFF_MS = [300, 900]
const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms))

async function sendBatchWithSplit(
  batch: TextNodeEntry[],
  targetLang: string,
  engine: string,
  expectedGen: number,
): Promise<{ failedBatches: number }> {
  if (batch.length === 0) return { failedBatches: 0 }

  let response = await sendBatch(
    batch.map((item) => ({ id: item.id, text: item.text })),
    targetLang,
    engine,
  )

  for (let attempt = 0; attempt < RETRY_BACKOFF_MS.length; attempt += 1) {
    const status = response.status
    if (status === undefined || !TRANSIENT_RETRY_STATUSES.has(status)) break
    if (expectedGen !== currentGeneration) return { failedBatches: 0 }
    await sleep(RETRY_BACKOFF_MS[attempt])
    if (expectedGen !== currentGeneration) return { failedBatches: 0 }
    response = await sendBatch(
      batch.map((item) => ({ id: item.id, text: item.text })),
      targetLang,
      engine,
    )
  }

  if (response.ok && response.data) {
    const { succeeded } = applyBatchResponse(response.data, batch, expectedGen)
    return { failedBatches: succeeded === 0 && batch.length > 0 ? 1 : 0 }
  }

  if (response.status === 413) {
    const halves = splitEntries(batch)
    if (halves) {
      let failed = 0
      for (const half of halves) {
        const sub = await sendBatchWithSplit(half, targetLang, engine, expectedGen)
        failed += sub.failedBatches
      }
      return { failedBatches: failed }
    }
    if (expectedGen === currentGeneration) markBatchFailed(batch, 'payload_too_large')
    return { failedBatches: 1 }
  }

  if (expectedGen === currentGeneration) {
    markBatchFailed(batch, classifyFailure(response.status))
  }
  return { failedBatches: 1 }
}

export function classifyFailure(status: number | undefined): string {
  if (status === undefined) return 'network'
  if (TRANSIENT_RETRY_STATUSES.has(status)) return 'network'
  switch (status) {
    case 401:
    case 403:
      return 'unauthorized'
    case 413:
      return 'payload_too_large'
    case 400:
      return 'bad_request'
    default:
      return 'internal'
  }
}

async function translateEntries(
  entries: TextNodeEntry[],
  targetLang: string,
  engine: string = 'google',
  expectedGen: number = currentGeneration,
): Promise<number> {
  const texts = entries.map((e) => e.text)
  const ranges = planBatchRanges(texts, currentLimits)
  if (ranges.length === 0) return 0

  let failedBatches = 0
  let isAborted = false

  const processBatch = async (batch: TextNodeEntry[]): Promise<boolean> => {
    if (isAborted || expectedGen !== currentGeneration) {
      return false
    }

    try {
      const response = await sendBatchWithSplit(batch, targetLang, engine, expectedGen)
      failedBatches += response.failedBatches

      if (expectedGen !== currentGeneration) {
        return false
      }
    } catch (err) {
      failedBatches += 1
      if (expectedGen === currentGeneration) markBatchFailed(batch, 'network')
      console.warn('[Transly] 批量翻译出错:', err)
    }

    if (expectedGen === currentGeneration) {
      chrome.runtime
        .sendMessage({
          type: 'TRANSLATION_PROGRESS',
          generation: expectedGen,
          completed: currentTaskCompleted,
          total: currentTaskTotal,
          failedBatches,
          failedCount: failedItemsMap.size,
        })
        .catch(() => {})
    }

    if (failedBatches >= 2 && currentTaskCompleted === 0) {
      console.warn(`[Transly] 连续 ${failedBatches} 批全部失败且成功数为 0，触发快速熔断保护`)
      isAborted = true
      return false
    }

    return true
  }

  const firstBatch = entries.slice(ranges[0][0], ranges[0][1])
  const firstOk = await processBatch(firstBatch)
  if (!firstOk || isAborted || expectedGen !== currentGeneration || ranges.length === 1) {
    return failedBatches
  }

  const CONCURRENCY = 3
  const remainingRanges = ranges.slice(1)
  let nextBatchIdx = 0

  const worker = async () => {
    while (
      nextBatchIdx < remainingRanges.length &&
      !isAborted &&
      expectedGen === currentGeneration
    ) {
      const [start, end] = remainingRanges[nextBatchIdx++]
      const batch = entries.slice(start, end)
      const ok = await processBatch(batch)
      if (!ok) break
    }
  }

  const workerCount = Math.min(CONCURRENCY, remainingRanges.length)
  await Promise.all(Array.from({ length: workerCount }, () => worker()))

  return failedBatches
}

function markBatchFailed(batch: TextNodeEntry[], errorKind: string) {
  for (const entry of batch) {
    rememberFailed({ ...entry, errorKind })
  }
}

let currentTranslateMode = 'replace'

function applyBatchResponse(
  resData: BatchResponsePayload | undefined,
  batch: TextNodeEntry[],
  expectedGen: number,
): { succeeded: number; failed: number } {
  if (!resData || expectedGen !== currentGeneration) {
    return { succeeded: 0, failed: batch.length }
  }

  let succeeded = 0
  let failed = 0

  const applyTranslatedEntry = (
    entry: TextNodeEntry,
    translatedText: string | undefined,
    errorKind?: string,
  ) => {
    if (!translatedText) {
      rememberFailed({
        ...entry,
        ...(errorKind ? { errorKind } : {}),
      })
      failed += 1
      return
    }

    if (entry.compositeInfo) {
      const restored = restoreRichTextComposite(
        translatedText,
        entry.compositeInfo.baseIds,
        entry.compositeInfo.placeholderToId,
      )
      if (restored) {
        for (const part of entry.compositeInfo.parts) {
          if (part.noTranslate) continue
          const partText = restored.get(part.id)
          if (partText !== undefined) {
            replaceTextNode(part.node, partText, currentTranslateMode)
          }
        }
        failedItemsMap.delete(entry.id)
        currentTaskCompleted += 1
        succeeded += 1
        return
      }
      if (currentTranslateMode === 'bilingual') {
        const cleanedText = cleanCompositeText(translatedText)
        if (cleanedText && entry.compositeInfo.parts.length > 0) {
          const lastNode = entry.compositeInfo.parts[entry.compositeInfo.parts.length - 1].node
          replaceTextNode(lastNode, cleanedText, 'bilingual')
          failedItemsMap.delete(entry.id)
          currentTaskCompleted += 1
          succeeded += 1
          return
        }
      }
      rememberFailed({
        ...entry,
        errorKind: 'rich_text_mismatch',
      })
      failed += 1
      return
    }

    replaceTextNode(entry.node, translatedText, currentTranslateMode)
    failedItemsMap.delete(entry.id)
    currentTaskCompleted += 1
    succeeded += 1
  }

  if (resData.items && resData.items.length > 0) {
    const itemMap = new Map(resData.items.map((it) => [it.id, it]))
    for (const entry of batch) {
      const itemRes = itemMap.get(entry.id)
      const translatedText =
        itemRes && itemRes.status === 'success' && itemRes.text ? itemRes.text : undefined
      applyTranslatedEntry(entry, translatedText, itemRes?.error_kind || 'internal')
    }
  } else if (resData.translations) {
    batch.forEach((entry, idx) => {
      applyTranslatedEntry(entry, resData.translations?.[idx])
    })
  }

  return { succeeded, failed }
}

function broadcastTerminalState(expectedGen: number, failedBatches: number) {
  const isTotalFailed = currentTaskCompleted === 0 && currentTaskTotal > 0
  const isPartialFailed = failedItemsMap.size > 0 && currentTaskCompleted > 0
  chrome.runtime
    .sendMessage({
      type: isTotalFailed
        ? 'TRANSLATION_FAILED'
        : isPartialFailed
          ? 'TRANSLATION_PARTIAL_FAILED'
          : 'TRANSLATION_FINISHED',
      generation: expectedGen,
      completed: currentTaskCompleted,
      total: currentTaskTotal,
      failedBatches,
      failedCount: failedItemsMap.size,
    })
    .catch(() => {})
}

async function retryFailedTranslations() {
  const entries = Array.from(failedItemsMap.values()).map((entry) => ({
    ...entry,
    errorKind: undefined,
  }))
  if (entries.length === 0) return

  stopDynamicObserver()
  currentGeneration += 1
  const retryGeneration = currentGeneration

  currentTaskTotal = entries.length
  currentTaskCompleted = 0
  failedItemsMap.clear()

  const failedBatches = await translateEntries(
    entries,
    currentTargetLang,
    currentEngine,
    retryGeneration,
  )
  if (retryGeneration === currentGeneration) {
    broadcastTerminalState(retryGeneration, failedBatches)
    startDynamicObserver(currentTargetLang, currentEngine)
  }
}

function cancelTranslation() {
  for (const entry of currentTaskEntries) {
    if (!translatedTextSet.has(entry.node) && isNodeAttached(entry.node)) {
      rememberFailed({ ...entry, errorKind: 'cancelled' })
    }
  }
  const cancelledGeneration = currentGeneration
  currentGeneration += 1
  stopDynamicObserver()
  chrome.runtime
    .sendMessage({
      type: 'TRANSLATION_CANCELLED',
      generation: cancelledGeneration,
      completed: currentTaskCompleted,
      total: currentTaskTotal,
      failedCount: failedItemsMap.size,
    })
    .catch(() => {})
}

export async function translateFullPage(
  targetLang: string = 'zh-CN',
  engine: string = 'google',
  mode: string = 'replace',
) {
  currentTranslateMode = mode
  currentGeneration += 1
  const taskGeneration = currentGeneration
  failedItemsMap.clear()

  try {
    const res = await chrome.storage.local.get(['transly_site_rules'])
    const rules = res.transly_site_rules || {}
    const siteRule = normalizeSiteRule(rules[window.location.hostname])
    setActiveSiteExcludeSelectors(siteRule.excludeSelectors)
  } catch {
    // 读取失败即不应用站点规则
  }

  currentTaskEntries = collectTextNodes(document.body)
  stopDynamicObserver()

  await refreshBatchLimits()
  if (taskGeneration !== currentGeneration) return

  const { prioritized } = splitByViewport(currentTaskEntries)
  currentTaskEntries = prioritized
  const entries = prioritized
  currentTaskTotal = entries.length
  currentTaskCompleted = 0

  if (entries.length === 0) {
    debugLog('[Transly] 未检测到可翻译的文本节点')
    broadcastTerminalState(taskGeneration, 0)
    startDynamicObserver(targetLang, engine)
    return
  }

  chrome.runtime
    .sendMessage({
      type: 'TRANSLATION_STARTED',
      generation: taskGeneration,
      total: entries.length,
    })
    .catch(() => {})

  debugLog(
    `[Transly] 收集到 ${entries.length} 个文本节点，任务版本=${taskGeneration}，开始批量翻译...`,
  )
  const failedBatches = await translateEntries(entries, targetLang, engine, taskGeneration)

  if (taskGeneration === currentGeneration) {
    broadcastTerminalState(taskGeneration, failedBatches)
    debugLog('[Transly] 首屏整页翻译完成，已开启动态增量监听')
    startDynamicObserver(targetLang, engine)
  }
}

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message.type === 'PING_CONTENT_SCRIPT') {
    // 同步响应且不返回 true，避免 Chrome 消息端口悬挂
    sendResponse({ ok: true })
    return
  }

  if (message.type === 'START_PAGE_TRANSLATION') {
    translateFullPage(
      message.target_lang || 'zh-CN',
      message.engine || 'google',
      message.mode || 'replace',
    )
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: String(err) }))
    return true
  }

  if (message.type === 'CANCEL_PAGE_TRANSLATION') {
    cancelTranslation()
    sendResponse({ ok: true })
    return true
  }

  if (message.type === 'RETRY_FAILED_TRANSLATION') {
    retryFailedTranslations()
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: String(err) }))
    return true
  }

  if (message.type === 'RESTORE_PAGE_TRANSLATION') {
    currentGeneration += 1
    failedItemsMap.clear()
    currentTaskEntries = []
    currentTaskTotal = 0
    currentTaskCompleted = 0
    stopDynamicObserver()
    restoreOriginalText()
    chrome.runtime
      .sendMessage({
        type: 'TRANSLATION_RESTORED',
        generation: currentGeneration,
      })
      .catch(() => {})
    sendResponse({ ok: true })
    return true
  }
})
