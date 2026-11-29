import { applyStaticTranslations, t } from '../i18n'
import { normalizeSiteRule, normalizeTranslationMode } from '../shared/siteRules'

function describeError(errType?: string): string {
  switch (errType) {
    case 'rejected':
      return t('pairingRejected')
    case 'timeout':
      return t('pairingTimeout')
    case 'network_unreachable':
    case 'desktop_unreachable':
      return t('pairingDesktopUnreachable')
    default:
      if (errType && errType.startsWith('verify_failed_')) {
        return t('pairingVerifyFailed')
      }
      return t('pairingFailedGeneric')
  }
}

const statusEl = document.getElementById('conn-status') as HTMLElement
const btnTranslate = document.getElementById('btn-translate') as HTMLButtonElement
const btnCancel = document.getElementById('btn-cancel') as HTMLButtonElement
const btnRetry = document.getElementById('btn-retry') as HTMLButtonElement
const btnRestore = document.getElementById('btn-restore') as HTMLButtonElement
const inputToken = document.getElementById('input-token') as HTMLInputElement
const btnSaveToken = document.getElementById('btn-save-token') as HTMLButtonElement
const btnAutoPair = document.getElementById('btn-auto-pair') as HTMLButtonElement
const pairingMessage = document.getElementById('pairing-message') as HTMLElement
const selectEngine = document.getElementById('select-engine') as HTMLSelectElement
const selectLang = document.getElementById('select-lang') as HTMLSelectElement
const progressBox = document.getElementById('progress-box') as HTMLElement
const progressText = document.getElementById('progress-text') as HTMLElement
const progressCount = document.getElementById('progress-count') as HTMLElement
const progressBar = document.getElementById('progress-bar') as HTMLElement

applyStaticTranslations()

chrome.storage.local.get(
  ['transly_server_token', 'transly_engine', 'transly_target_lang', 'transly_mode'],
  (res) => {
    if (res.transly_server_token) {
      inputToken.value = res.transly_server_token
    }
    if (res.transly_engine) {
      selectEngine.value = res.transly_engine
    }
    if (res.transly_target_lang && selectLang) {
      selectLang.value = res.transly_target_lang
    }
    const mode = normalizeTranslationMode(res.transly_mode)
    const radio = document.querySelector<HTMLInputElement>(
      `input[name="transly_mode"][value="${mode}"]`,
    )
    if (radio) radio.checked = true
  },
)

document.querySelectorAll<HTMLInputElement>('input[name="transly_mode"]').forEach((el) => {
  el.addEventListener('change', () => {
    if (el.checked) {
      chrome.storage.local.set({ transly_mode: normalizeTranslationMode(el.value) })
    }
  })
})

const checkSiteAuto = document.getElementById('check-site-auto') as HTMLInputElement | null
const btnToggleSiteRules = document.getElementById('btn-toggle-site-rules')
const siteRulesDetails = document.getElementById('site-rules-details')
const selectSiteLang = document.getElementById('select-site-lang') as HTMLSelectElement | null
const inputSiteExclude = document.getElementById('input-site-exclude') as HTMLInputElement | null
const checkSiteDisableInput = document.getElementById(
  'check-site-disable-input',
) as HTMLInputElement | null

if (btnToggleSiteRules && siteRulesDetails) {
  btnToggleSiteRules.addEventListener('click', () => {
    siteRulesDetails.style.display = siteRulesDetails.style.display === 'none' ? 'block' : 'none'
  })
}

let currentHost: string | null = null
let currentOriginPattern: string | null = null

let siteRuleWriteQueue = Promise.resolve()

function saveCurrentSiteRule() {
  const host = currentHost
  if (!host) return
  siteRuleWriteQueue = siteRuleWriteQueue.then(async () => {
    const res = await chrome.storage.local.get(['transly_site_rules'])
    const rules = res.transly_site_rules || {}
    const auto = checkSiteAuto ? checkSiteAuto.checked : false
    const targetLang = selectSiteLang && selectSiteLang.value ? selectSiteLang.value : undefined
    const excludeSelectors =
      inputSiteExclude && inputSiteExclude.value.trim() ? inputSiteExclude.value.trim() : undefined
    const disableInputAssistant = checkSiteDisableInput ? checkSiteDisableInput.checked : false

    if (!auto && !targetLang && !excludeSelectors && !disableInputAssistant) {
      delete rules[host]
    } else {
      rules[host] = {
        auto,
        targetLang,
        excludeSelectors,
        disableInputAssistant,
      }
    }
    await chrome.storage.local.set({ transly_site_rules: rules })
  })
}

let activeTabId: number | null = null

chrome.tabs.query({ active: true, currentWindow: true }).then(([tab]) => {
  activeTabId = tab?.id ?? null
  if (tab?.url) {
    try {
      const url = new URL(tab.url)
      currentHost = url.hostname
      currentOriginPattern = `${url.protocol}//${url.host}/*`
      chrome.storage.local.get(['transly_site_rules'], (res) => {
        const rules = res.transly_site_rules || {}
        const rule = normalizeSiteRule(rules[url.hostname])
        if (checkSiteAuto) {
          checkSiteAuto.checked = Boolean(rule.auto)
        }
        if (selectSiteLang && rule.targetLang) {
          selectSiteLang.value = rule.targetLang
        }
        if (inputSiteExclude && rule.excludeSelectors) {
          inputSiteExclude.value = rule.excludeSelectors
        }
        if (checkSiteDisableInput) {
          checkSiteDisableInput.checked = Boolean(rule.disableInputAssistant)
        }
      })
    } catch (err) {
      console.warn('[Transly] 读取站点规则异常:', err)
    }
  }
})

if (checkSiteAuto)
  checkSiteAuto.addEventListener('change', () => {
    if (checkSiteAuto.checked && currentOriginPattern) {
      // permissions.request 必须在用户手势同步上下文调用，故不放在 await 之后
      const request = chrome.permissions.request({ origins: [currentOriginPattern] })
      request
        .then((granted) => {
          if (!granted) {
            checkSiteAuto.checked = false
            return
          }
          saveCurrentSiteRule()
        })
        .catch((err) => {
          console.warn('[Transly] 申请站点自动翻译权限失败:', err)
          checkSiteAuto.checked = false
        })
      return
    }
    saveCurrentSiteRule()
  })
if (selectSiteLang) selectSiteLang.addEventListener('change', saveCurrentSiteRule)
if (inputSiteExclude) inputSiteExclude.addEventListener('input', saveCurrentSiteRule)
if (checkSiteDisableInput) checkSiteDisableInput.addEventListener('change', saveCurrentSiteRule)

selectEngine.addEventListener('change', () => {
  chrome.storage.local.set({ transly_engine: selectEngine.value })
})

if (selectLang) {
  selectLang.addEventListener('change', () => {
    chrome.storage.local.set({ transly_target_lang: selectLang.value })
  })
}

btnSaveToken.addEventListener('click', () => {
  const token = inputToken.value.trim()
  chrome.storage.local.set({ transly_server_token: token }, () => {
    btnSaveToken.textContent = t('btnSavedToken')
    setTimeout(() => {
      btnSaveToken.textContent = t('btnSaveToken')
    }, 1500)
    checkConnection()
  })
})

if (btnAutoPair) {
  btnAutoPair.addEventListener('click', () => {
    btnAutoPair.disabled = true
    btnAutoPair.textContent = t('pairingWaitingDesktop')
    if (pairingMessage) {
      pairingMessage.style.display = 'block'
      pairingMessage.style.color = '#4f46e5'
      pairingMessage.textContent = t('pairingWaitingDesktop')
    }

    chrome.runtime.sendMessage({ type: 'REQUEST_AUTO_PAIR' }, (res) => {
      btnAutoPair.disabled = false
      btnAutoPair.textContent = t('btnAutoPair')

      if (res && res.ok) {
        if (pairingMessage) {
          pairingMessage.style.color = '#10b981'
          pairingMessage.textContent = t('pairingSuccess')
          setTimeout(() => {
            pairingMessage.style.display = 'none'
          }, 3000)
        }
        chrome.storage.local.get(['transly_server_token'], (data) => {
          if (data.transly_server_token) {
            inputToken.value = data.transly_server_token
          }
        })
        checkConnection()
      } else {
        const errType = res?.error
        if (pairingMessage) {
          pairingMessage.style.color = '#ef4444'
          if (errType === 'rejected') {
            pairingMessage.textContent = t('pairingRejected')
          } else if (errType === 'timeout') {
            pairingMessage.textContent = t('pairingTimeout')
          } else {
            pairingMessage.textContent = describeError(errType)
          }
        }
      }
    })
  })
}

function checkConnection() {
  chrome.runtime.sendMessage({ type: 'CHECK_DESKTOP_SERVER' }, (response) => {
    if (!response || !response.serverRunning) {
      statusEl.textContent = t('connServerDown')
      statusEl.style.color = '#ef4444'
      btnTranslate.disabled = true
      if (btnAutoPair) btnAutoPair.style.display = 'none'
      return
    }

    if (response.tokenExpired) {
      statusEl.textContent = t('connTokenExpired')
      statusEl.style.color = '#f59e0b'
      btnTranslate.disabled = true
      if (btnAutoPair) btnAutoPair.style.display = 'block'
    } else if (!response.paired) {
      statusEl.textContent = t('connUnpaired')
      statusEl.style.color = '#f59e0b'
      btnTranslate.disabled = true
      if (btnAutoPair) btnAutoPair.style.display = 'block'
    } else {
      statusEl.textContent = t('connPaired')
      statusEl.style.color = '#10b981'
      btnTranslate.disabled = false
      if (btnAutoPair) btnAutoPair.style.display = 'none'
    }
  })
}

checkConnection()

function renderProgressState(state: {
  status: string
  completed: number
  total: number
  failedBatches: number
  failedCount?: number
}) {
  progressBox.style.display = 'block'
  const failedCount = state.failedCount || 0
  const pct = state.total > 0 ? Math.round((state.completed / state.total) * 100) : 0
  progressBar.style.width = `${pct}%`
  progressCount.textContent = `${state.completed}/${state.total}`
  btnCancel.style.display = state.status === 'translating' ? 'block' : 'none'
  btnRetry.style.display = failedCount > 0 && state.status !== 'translating' ? 'block' : 'none'

  if (state.status === 'finished' && state.total === 0) {
    progressText.textContent = t('progressNothingToTranslate')
    progressCount.textContent = ''
    progressBar.style.width = '0%'
    return
  }

  if (state.status === 'cancelled') {
    progressText.textContent =
      failedCount > 0
        ? t('progressCancelledRetryable', [String(failedCount)])
        : t('progressCancelled')
  } else if (state.status === 'partially_failed') {
    progressText.textContent = t('progressPartiallyFailed', [String(failedCount)])
  } else if (state.status === 'finished') {
    progressText.textContent = t('progressFinished')
  } else if (state.status === 'failed') {
    const isGoogle =
      !selectEngine.value || selectEngine.value === 'google' || selectEngine.value === 'google_web'
    progressText.textContent = isGoogle
      ? t('progressFailedGoogleNetwork')
      : t('progressFailed', [String(failedCount || state.failedBatches)])
  } else {
    progressText.textContent = t('progressTranslating')
  }
}

async function restoreProgressState() {
  const [activeTab] = await chrome.tabs.query({ active: true, currentWindow: true })
  const tabId = activeTab?.id
  if (!tabId) return

  chrome.runtime.sendMessage({ type: 'GET_TASK_PROGRESS', tabId }, (response) => {
    if (response?.ok && response.state) {
      renderProgressState(response.state)
    }
  })
}
restoreProgressState()

async function ensureInjected(tabId: number): Promise<boolean> {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage({ type: 'ENSURE_CONTENT_SCRIPT', tabId }, (res) => {
      resolve(Boolean(res?.ok))
    })
  })
}

async function sendToActiveTab(message: object) {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
  if (!tab?.id) return
  if (!(await ensureInjected(tab.id))) return
  chrome.tabs.sendMessage(tab.id, message)
}

btnCancel.addEventListener('click', () => {
  sendToActiveTab({ type: 'CANCEL_PAGE_TRANSLATION' })
})

btnRetry.addEventListener('click', () => {
  btnRetry.style.display = 'none'
  sendToActiveTab({ type: 'RETRY_FAILED_TRANSLATION' })
})

chrome.runtime.onMessage.addListener((message, sender) => {
  if (activeTabId !== null && sender.tab?.id !== activeTabId) {
    return
  }
  if (message.type === 'TRANSLATION_STARTED') {
    renderProgressState({
      status: 'translating',
      completed: 0,
      total: message.total,
      failedBatches: 0,
    })
  } else if (message.type === 'TRANSLATION_PROGRESS') {
    renderProgressState({
      status: 'translating',
      completed: message.completed,
      total: message.total,
      failedBatches: message.failedBatches,
      failedCount: message.failedCount,
    })
  } else if (
    message.type === 'TRANSLATION_FINISHED' ||
    message.type === 'TRANSLATION_PARTIAL_FAILED'
  ) {
    renderProgressState({
      status: message.type === 'TRANSLATION_PARTIAL_FAILED' ? 'partially_failed' : 'finished',
      completed: message.completed,
      total: message.total,
      failedBatches: message.failedBatches,
      failedCount: message.failedCount,
    })
    if (message.type === 'TRANSLATION_FINISHED') {
      setTimeout(() => {
        progressBox.style.display = 'none'
      }, 2500)
    }
  } else if (message.type === 'TRANSLATION_FAILED') {
    renderProgressState({
      status: 'failed',
      completed: message.completed || 0,
      total: message.total || 0,
      failedBatches: message.failedBatches || 1,
      failedCount: message.failedCount,
    })
  } else if (message.type === 'TRANSLATION_CANCELLED' || message.type === 'TRANSLATION_RESTORED') {
    renderProgressState({
      status: message.type === 'TRANSLATION_CANCELLED' ? 'cancelled' : 'restored',
      completed: message.completed || 0,
      total: message.total || 0,
      failedBatches: message.failedBatches || 0,
      failedCount: message.failedCount,
    })
    if (message.type === 'TRANSLATION_RESTORED') {
      setTimeout(() => {
        progressBox.style.display = 'none'
      }, 1500)
    }
  }
})

btnTranslate.addEventListener('click', async () => {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
  if (!tab?.id) return

  progressBox.style.display = 'block'
  progressText.textContent = t('progressAnalyzing')
  progressBar.style.width = '10%'

  if (!(await ensureInjected(tab.id))) {
    progressText.textContent = t('cannotAccessPage')
    return
  }

  const targetLang = selectLang ? selectLang.value : 'zh-CN'
  const modeRadio = document.querySelector<HTMLInputElement>('input[name="transly_mode"]:checked')
  const mode = normalizeTranslationMode(modeRadio?.value)

  chrome.tabs.sendMessage(tab.id, {
    type: 'START_PAGE_TRANSLATION',
    target_lang: targetLang,
    engine: selectEngine.value,
    mode,
  })
})

btnRestore.addEventListener('click', async () => {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
  if (tab?.id) {
    if (!(await ensureInjected(tab.id))) return
    chrome.tabs.sendMessage(tab.id, {
      type: 'RESTORE_PAGE_TRANSLATION',
    })
  }
})
