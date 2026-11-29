import {
  DEFAULT_LOCAL_SERVER_URL,
  normalizeLoopbackServerUrl,
  normalizeServerPort,
} from '../shared/serverUrl'
import { normalizeSiteRule, normalizeTranslationMode } from '../shared/siteRules'

async function getServerUrl(): Promise<string> {
  const result = await chrome.storage.local.get(['transly_server_url', 'transly_server_port'])
  if (result.transly_server_url) {
    const validated = normalizeLoopbackServerUrl(result.transly_server_url)
    if (validated) {
      return validated
    }
  }
  if (result.transly_server_port) {
    const validPort = normalizeServerPort(result.transly_server_port)
    if (validPort !== null) {
      return `http://127.0.0.1:${validPort}`
    }
  }
  return DEFAULT_LOCAL_SERVER_URL
}

const CONTEXT_MENU_ID_TRANSLATE_SELECTION = 'transly-translate-selection'
const CONTEXT_MENU_ID_REPLACE_INPUT = 'transly-replace-input'

export interface BatchLimits {
  maxBatchItems: number
  maxBatchTotalChars: number
  maxItemChars: number
}

const FALLBACK_LIMITS: BatchLimits = {
  maxBatchItems: 30,
  maxBatchTotalChars: 50_000,
  maxItemChars: 10_000,
}

let cachedLimits: BatchLimits | null = null

chrome.storage.onChanged.addListener((changes, areaName) => {
  if (
    areaName === 'local' &&
    (changes.transly_server_url || changes.transly_server_port || changes.transly_server_token)
  ) {
    cachedLimits = null
  }
})

async function getBatchLimits(): Promise<BatchLimits> {
  if (cachedLimits) return cachedLimits
  try {
    const serverUrl = await getServerUrl()
    const res = await fetch(`${serverUrl}/health`)
    const data = (await res.json()) as Partial<{
      max_batch_items: number
      max_batch_total_chars: number
      max_item_chars: number
    }>
    cachedLimits = {
      maxBatchItems: data.max_batch_items ?? FALLBACK_LIMITS.maxBatchItems,
      maxBatchTotalChars: data.max_batch_total_chars ?? FALLBACK_LIMITS.maxBatchTotalChars,
      maxItemChars: data.max_item_chars ?? FALLBACK_LIMITS.maxItemChars,
    }
  } catch {
    return FALLBACK_LIMITS
  }
  return cachedLimits
}

async function ensureContentScriptInjected(tabId: number): Promise<void> {
  try {
    // 探测是否已注入，避免 chrome.scripting.executeScript 重复注入重置脚本状态
    await chrome.tabs.sendMessage(tabId, { type: 'PING_CONTENT_SCRIPT' })
    return
  } catch {
    // 探测失败即未注入
  }
  await chrome.scripting.executeScript({
    target: { tabId },
    files: ['content.js'],
  })
}

async function ensureSelectionScriptInjected(tabId: number): Promise<void> {
  try {
    await chrome.tabs.sendMessage(tabId, { type: 'PING_SELECTION_SCRIPT' })
    return
  } catch {
    // 探测失败即未注入
  }
  await chrome.scripting.executeScript({
    target: { tabId },
    files: ['selection.js'],
  })
}

async function getServerToken(): Promise<string | null> {
  const result = await chrome.storage.local.get(['transly_server_token'])
  return result.transly_server_token || null
}

chrome.runtime.onInstalled.addListener(() => {
  console.log('[Transly Extension] 插件已安装并就绪')

  // 先 removeAll 再 create：菜单跨浏览器会话持久化，扩展更新时重复 create 同一 id 会写入 runtime.lastError
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create(
      {
        id: CONTEXT_MENU_ID_TRANSLATE_SELECTION,
        title: chrome.i18n.getMessage('ctxMenuTranslateSelection'),
        contexts: ['selection'],
      },
      () => void chrome.runtime.lastError,
    )
    chrome.contextMenus.create(
      {
        id: CONTEXT_MENU_ID_REPLACE_INPUT,
        title: chrome.i18n.getMessage('ctxMenuReplaceInput'),
        contexts: ['editable'],
      },
      () => void chrome.runtime.lastError,
    )
  })
})

chrome.contextMenus.onClicked.addListener((info, tab) => {
  const tabId = tab?.id
  if (typeof tabId !== 'number') return

  if (info.menuItemId === CONTEXT_MENU_ID_TRANSLATE_SELECTION) {
    void (async () => {
      try {
        await ensureSelectionScriptInjected(tabId)
        const stored = await chrome.storage.local.get(['transly_engine', 'transly_target_lang'])
        await chrome.tabs.sendMessage(tabId, {
          type: 'SHOW_SELECTION_TRANSLATION',
          text: info.selectionText || '',
          target_lang: stored.transly_target_lang || 'zh-CN',
          engine: stored.transly_engine || 'google',
        })
      } catch (err) {
        console.warn('[Transly Extension] 划词翻译气泡注入失败:', err)
      }
    })()
    return
  }

  if (info.menuItemId === CONTEXT_MENU_ID_REPLACE_INPUT) {
    void (async () => {
      try {
        await ensureSelectionScriptInjected(tabId)
        await chrome.tabs.sendMessage(tabId, {
          type: 'TRIGGER_INPUT_REPLACEMENT',
        })
      } catch (err) {
        console.warn('[Transly Extension] 输入框原地替换注入失败:', err)
      }
    })()
  }
})

chrome.commands?.onCommand?.addListener((command, tab) => {
  if (command === 'replace-input-text') {
    const tabId = tab?.id
    if (typeof tabId !== 'number') return
    void (async () => {
      try {
        await ensureSelectionScriptInjected(tabId)
        await chrome.tabs.sendMessage(tabId, {
          type: 'TRIGGER_INPUT_REPLACEMENT',
        })
      } catch (err) {
        console.warn('[Transly Extension] 快捷键触发输入框替换失败:', err)
      }
    })()
  }
})

interface TaskProgressState {
  generation: number
  status:
    'idle' | 'translating' | 'finished' | 'partially_failed' | 'cancelled' | 'restored' | 'failed'
  completed: number
  total: number
  failedBatches: number
  failedCount?: number
}

// 写入 storage.local 防止 MV3 Service Worker 休眠后内存状态丢失
const tabProgressMap = new Map<number, TaskProgressState>()
const progressStorageKey = (tabId: number) => `transly_progress_${tabId}`
async function saveProgress(tabId: number, state: TaskProgressState) {
  await chrome.storage.local.set({ [progressStorageKey(tabId)]: state })
}
async function clearProgress(tabId: number) {
  tabProgressMap.delete(tabId)
  await chrome.storage.local.remove(progressStorageKey(tabId))
}
function setProgress(tabId: number, state: TaskProgressState) {
  tabProgressMap.set(tabId, state)
  void saveProgress(tabId, state)
}

chrome.tabs.onRemoved.addListener((tabId) => {
  void clearProgress(tabId)
})

chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === 'loading') {
    void clearProgress(tabId)
  }
})

// 必须传入 tabId：chrome.action.setBadgeText 缺省 tabId 时会修改全局徽标
const badgeClearTimers = new Map<number | 'global', ReturnType<typeof setTimeout>>()

function setBadge(tabId: number | undefined, text: string, color?: string) {
  const timerKey = tabId ?? 'global'
  const existingTimer = badgeClearTimers.get(timerKey)
  if (existingTimer !== undefined) {
    clearTimeout(existingTimer)
    badgeClearTimers.delete(timerKey)
  }
  const target = tabId === undefined ? {} : { tabId }
  chrome.action.setBadgeText({ text, ...target })
  if (color) {
    chrome.action.setBadgeBackgroundColor({ color, ...target })
  }
}

function scheduleClearBadge(tabId: number | undefined, delayMs: number) {
  const timerKey = tabId ?? 'global'
  const existingTimer = badgeClearTimers.get(timerKey)
  if (existingTimer !== undefined) {
    clearTimeout(existingTimer)
  }
  badgeClearTimers.set(
    timerKey,
    setTimeout(() => {
      badgeClearTimers.delete(timerKey)
      setBadge(tabId, '')
    }, delayMs),
  )
}

chrome.runtime.onMessage.addListener((message, sender) => {
  const tabId = sender.tab?.id

  if (message.type === 'TRANSLATION_STARTED') {
    setBadge(tabId, '0%', '#4f46e5')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: 'translating',
        completed: 0,
        total: message.total,
        failedBatches: 0,
      })
    }
  } else if (message.type === 'TRANSLATION_PROGRESS') {
    const pct = message.total > 0 ? Math.round((message.completed / message.total) * 100) : 0
    setBadge(tabId, `${pct}%`, message.failedBatches > 0 ? '#f59e0b' : '#4f46e5')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: 'translating',
        completed: message.completed,
        total: message.total,
        failedBatches: message.failedBatches,
      })
    }
  } else if (
    message.type === 'TRANSLATION_FINISHED' ||
    message.type === 'TRANSLATION_PARTIAL_FAILED'
  ) {
    const partial = message.type === 'TRANSLATION_PARTIAL_FAILED'
    setBadge(tabId, partial ? 'WARN' : 'DONE', partial ? '#f59e0b' : '#10b981')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: partial ? 'partially_failed' : 'finished',
        completed: message.completed,
        total: message.total,
        failedBatches: message.failedBatches,
        failedCount: message.failedCount || 0,
      })
    }
    scheduleClearBadge(tabId, 3000)
  } else if (message.type === 'TRANSLATION_CANCELLED') {
    setBadge(tabId, '')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: 'cancelled',
        completed: message.completed || 0,
        total: message.total || 0,
        failedBatches: message.failedBatches || 0,
        failedCount: message.failedCount || 0,
      })
    }
  } else if (message.type === 'TRANSLATION_RESTORED') {
    setBadge(tabId, '')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: 'restored',
        completed: 0,
        total: 0,
        failedBatches: 0,
        failedCount: 0,
      })
    }
  } else if (message.type === 'TRANSLATION_FAILED') {
    setBadge(tabId, 'ERR', '#ef4444')
    if (tabId) {
      setProgress(tabId, {
        generation: message.generation,
        status: 'failed',
        completed: message.completed || 0,
        total: message.total || 0,
        failedBatches: message.failedBatches || 1,
      })
    }
    scheduleClearBadge(tabId, 4000)
  }
})

async function getOrCreateClientId(): Promise<string> {
  const stored = await chrome.storage.local.get(['transly_client_id'])
  if (stored.transly_client_id) {
    return stored.transly_client_id
  }
  const clientId =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? `ext-${crypto.randomUUID()}`
      : `ext-${Math.random().toString(36).substring(2, 15)}${Date.now().toString(36)}`
  await chrome.storage.local.set({ transly_client_id: clientId })
  return clientId
}

async function performAutoPairing(): Promise<{ ok: boolean; error?: string }> {
  try {
    const clientId = await getOrCreateClientId()
    const serverUrl = await getServerUrl()
    const reqRes = await fetch(`${serverUrl}/pair/request`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        client_id: clientId,
        browser_hint: 'Chrome Extension',
      }),
    })

    if (!reqRes.ok) {
      return { ok: false, error: `发起配对失败 (HTTP ${reqRes.status})` }
    }

    const { session_id, expires_in } = (await reqRes.json()) as {
      session_id: string
      expires_in: number
    }
    const maxPolls = Math.min(expires_in || 60, 60)

    for (let i = 0; i < maxPolls; i++) {
      await new Promise((r) => setTimeout(r, 1000))
      const pollRes = await fetch(`${serverUrl}/pair/poll`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
        },
        body: JSON.stringify({
          session_id,
          client_id: clientId,
        }),
      })

      if (!pollRes.ok) {
        continue
      }

      const pollData = (await pollRes.json()) as {
        status: 'pending' | 'approved' | 'rejected' | 'expired'
        token?: string
      }

      if (pollData.status === 'approved' && pollData.token) {
        await chrome.storage.local.set({ transly_server_token: pollData.token })
        return { ok: true }
      }

      if (pollData.status === 'rejected') {
        return { ok: false, error: 'rejected' }
      }

      if (pollData.status === 'expired') {
        return { ok: false, error: 'expired' }
      }
    }

    return { ok: false, error: 'timeout' }
  } catch (err) {
    return { ok: false, error: (err as Error).message }
  }
}

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message.type === 'REQUEST_AUTO_PAIR') {
    performAutoPairing()
      .then((res) => sendResponse(res))
      .catch((err) => sendResponse({ ok: false, error: err.message }))
    return true
  }

  if (message.type === 'GET_TASK_PROGRESS') {
    const queryTabId = message.tabId
    if (!queryTabId) {
      sendResponse({ ok: true, state: null })
      return true
    }
    chrome.storage.local
      .get(progressStorageKey(queryTabId))
      .then((stored) => {
        const state =
          tabProgressMap.get(queryTabId) || stored[progressStorageKey(queryTabId)] || null
        sendResponse({ ok: true, state })
      })
      .catch((err) => sendResponse({ ok: false, state: null, error: (err as Error).message }))
    return true
  }

  if (message.type === 'CHECK_DESKTOP_SERVER') {
    getServerUrl()
      .then((serverUrl) => {
        return fetch(`${serverUrl}/health`)
          .then((res) => {
            if (!res.ok) throw new Error(`HTTP ${res.status}`)
            return res.json()
          })
          .then((data) => {
            return getServerToken().then((token) => {
              if (!token) {
                sendResponse({ ok: true, serverRunning: true, paired: false, data })
                return
              }
              return fetch(`${serverUrl}/verify_token`, {
                method: 'GET',
                headers: {
                  Authorization: `Bearer ${token}`,
                },
              })
                .then((authRes) => {
                  if (authRes.ok) {
                    sendResponse({ ok: true, serverRunning: true, paired: true, data })
                  } else if (authRes.status === 401) {
                    sendResponse({
                      ok: true,
                      serverRunning: true,
                      paired: false,
                      tokenExpired: true,
                    })
                  } else {
                    sendResponse({
                      ok: true,
                      serverRunning: true,
                      paired: false,
                      error: `verify_failed_${authRes.status}`,
                    })
                  }
                })
                .catch(() => {
                  sendResponse({ ok: false, serverRunning: false, error: 'network_unreachable' })
                })
            })
          })
      })
      .catch((err) =>
        sendResponse({ ok: false, serverRunning: false, error: (err as Error).message }),
      )
    return true
  }

  if (message.type === 'GET_BATCH_LIMITS') {
    getBatchLimits()
      .then((limits) => sendResponse({ ok: true, limits }))
      .catch((err) => sendResponse({ ok: false, error: err.message }))
    return true
  }

  if (message.type === 'ENSURE_CONTENT_SCRIPT') {
    if (_sender.tab) {
      sendResponse({ ok: false, error: 'forbidden' })
      return true
    }
    const tabId = message.tabId
    if (typeof tabId !== 'number') {
      sendResponse({ ok: false, error: '缺少 tabId' })
      return true
    }
    ensureContentScriptInjected(tabId)
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: err.message }))
    return true
  }

  if (message.type === 'TRANSLATE_BATCH') {
    // 必须捕获 chrome.storage.local.get 异常并调用 sendResponse，否则 return true 会使消息通道挂起直至超时
    Promise.all([getServerToken(), getServerUrl()])
      .then(async ([token, serverUrl]) => {
        const doFetch = async () => {
          const res = await fetch(`${serverUrl}/translate`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
              ...(token ? { Authorization: `Bearer ${token}` } : {}),
            },
            body: JSON.stringify({
              items: message.items,
              source_lang: message.source_lang,
              target_lang: message.target_lang,
              engine: message.engine,
            }),
          })
          if (!res.ok) {
            const err = new Error(`HTTP ${res.status}: ${res.statusText}`)
            ;(err as Error & { status?: number }).status = res.status
            throw err
          }
          return res.json()
        }

        try {
          const data = await doFetch()
          sendResponse({ ok: true, data })
        } catch (firstErr) {
          // 非 4xx 错误带随机抖动重试一次，避免冷启动或并发切批同时打满本地服务端口
          const status = (firstErr as Error & { status?: number }).status
          if (!status || status >= 500) {
            const jitterMs = 250 + Math.floor(Math.random() * 350)
            await new Promise((r) => setTimeout(r, jitterMs))
            try {
              const retryData = await doFetch()
              sendResponse({ ok: true, data: retryData })
              return
            } catch (retryErr) {
              sendResponse({
                ok: false,
                error: (retryErr as Error).message,
                status: (retryErr as Error & { status?: number }).status,
              })
              return
            }
          }
          sendResponse({
            ok: false,
            error: (firstErr as Error).message,
            status,
          })
        }
      })
      .catch((err: unknown) => {
        sendResponse({ ok: false, error: (err as Error)?.message ?? String(err) })
      })
    return true
  }
})

chrome.tabs.onUpdated.addListener(async (tabId, changeInfo, tab) => {
  if (changeInfo.status === 'complete' && tab.url && tab.url.startsWith('http')) {
    try {
      const url = new URL(tab.url)
      const host = url.hostname
      const cfg = await chrome.storage.local.get([
        'transly_site_rules',
        'transly_target_lang',
        'transly_engine',
        'transly_mode',
        'transly_server_token',
      ])

      const rules = cfg.transly_site_rules || {}
      const siteRule = normalizeSiteRule(rules[host])
      if (siteRule.auto && cfg.transly_server_token) {
        // 导航事件不具备 activeTab 授权，自动注入前须检查用户已授予的可选宿主权限
        const originPattern = `${url.protocol}//${url.host}/*`
        const granted = await chrome.permissions
          .contains({ origins: [originPattern] })
          .catch(() => false)
        if (!granted) {
          console.warn(
            `[Transly] 站点 ${host} 未授予自动翻译权限，跳过自动注入。请在插件弹窗重新勾选以授权。`,
          )
          return
        }
        await ensureContentScriptInjected(tabId)
        chrome.tabs.sendMessage(tabId, {
          type: 'START_PAGE_TRANSLATION',
          target_lang: siteRule.targetLang || cfg.transly_target_lang || 'zh-CN',
          engine: siteRule.engine || cfg.transly_engine || 'google',
          mode: normalizeTranslationMode(cfg.transly_mode),
        })
      }
    } catch (err) {
      console.warn('[Transly] 站点自动翻译触发异常:', err)
    }
  }
})
