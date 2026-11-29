import { useState, useEffect, useRef, useCallback } from 'react'
import {
  Languages,
  ArrowLeftRight,
  Copy,
  Check,
  Key,
  Settings,
  X,
  Globe,
  Image as ImageIcon,
  Camera,
  Volume2,
} from 'lucide-react'
import { commands } from './bindings'
import type {
  CacheEntry,
  EngineCapabilitiesDto,
  OfflineEngineStatusDto,
  ProxyMode,
  ServerStatus,
} from './bindings'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { getTranslation, Locale } from './i18n'
import type { I18nSchema } from './i18n'
import { useTaskRunner } from './task/useTaskRunner'
import { useTransientMessage } from './utils/useTransientMessage'
import { canRetry } from './task/taskState'
import HistoryPanel from './HistoryPanel'
import DocumentPanel from './DocumentPanel'
import { SettingsModal } from './SettingsModal'
import { PairingDialog, type PairingRequestState } from './PairingDialog'
import { OcrConfirmDialog } from './OcrConfirmDialog'
import { speakText, stopSpeaking } from './utils/speech'
import {
  LOCALE_STORAGE_KEY,
  parseEnginePreference,
  parseTargetLanguagePreference,
  parseLlmStylePreference,
  parseLocalePreference,
  parseThemePreference,
  type LlmStylePreference,
  type ThemePreference,
} from './utils/prefs'

const ENGINE_OPTIONS = [
  { id: 'google', labelKey: 'engineGoogle' },
  { id: 'offline', labelKey: 'engineOffline' },
  { id: 'deepl', labelKey: 'engineDeepl' },
  { id: 'deepseek', labelKey: 'engineDeepseek' },
  { id: 'openai', labelKey: 'engineOpenai' },
] as const satisfies ReadonlyArray<{ id: string; labelKey: keyof I18nSchema['translation'] }>

export default function App() {
  const [locale, setLocale] = useState<Locale>(() =>
    parseLocalePreference(localStorage.getItem(LOCALE_STORAGE_KEY)),
  )
  const t = getTranslation(locale)

  useEffect(() => {
    localStorage.setItem(LOCALE_STORAGE_KEY, locale)
  }, [locale])

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key !== LOCALE_STORAGE_KEY) return
      setLocale(parseLocalePreference(e.newValue))
    }
    window.addEventListener('storage', onStorage)
    return () => window.removeEventListener('storage', onStorage)
  }, [])

  const [sourceText, setSourceText] = useState('')
  const [targetLang, setTargetLang] = useState<string>(() =>
    parseTargetLanguagePreference(localStorage.getItem('transly_main_target_lang')),
  )
  const [engine, setEngine] = useState<string>(() =>
    parseEnginePreference(localStorage.getItem('transly_main_engine')),
  )
  const [copied, setCopied] = useState(false)
  const [isSpeaking, setIsSpeaking] = useState(false)
  const [serverToken, setServerToken] = useState<string>('')
  const [tokenCopied, setTokenCopied] = useState(false)
  const [rotatingToken, setRotatingToken] = useState(false)

  useEffect(() => {
    localStorage.setItem('transly_main_target_lang', targetLang)
    commands.savePreferredTargetLang(targetLang).catch(() => {})
  }, [targetLang])

  useEffect(() => {
    localStorage.setItem('transly_main_engine', engine)
  }, [engine])

  const [showSettings, setShowSettings] = useState(false)
  const [activeTab, setActiveTab] = useState<'translate' | 'history' | 'document'>('translate')
  const [deeplConfigured, setDeeplConfigured] = useState(false)
  const [deepseekConfigured, setDeepseekConfigured] = useState(false)
  const [openaiConfigured, setOpenaiConfigured] = useState(false)
  const [deeplKey, setDeeplKey] = useState('')
  const [deepseekKey, setDeepseekKey] = useState('')
  const [openaiKey, setOpenaiKey] = useState('')
  const [showDeeplKey, setShowDeeplKey] = useState(false)
  const [showDeepseekKey, setShowDeepseekKey] = useState(false)
  const [showOpenaiKey, setShowOpenaiKey] = useState(false)
  const [engineTestStatus, setEngineTestStatus] = useState<
    Record<string, { state: 'testing' | 'success' | 'error'; message: string }>
  >({})
  const [proxyTestStatus, setProxyTestStatus] = useState<{
    state: 'testing' | 'success' | 'error'
    message: string
  } | null>(null)
  const [deepseekBaseUrl, setDeepseekBaseUrl] = useState('')
  const [deepseekModel, setDeepseekModel] = useState('')
  const [openaiBaseUrl, setOpenaiBaseUrl] = useState('')
  const [openaiModel, setOpenaiModel] = useState('')
  const [clipboardMonitor, setClipboardMonitor] = useState(false)
  const [cacheEnabled, setCacheEnabled] = useState(true)
  const [glossarySearch, setGlossarySearch] = useState('')
  const [glossarySource, setGlossarySource] = useState('')
  const [glossaryTarget, setGlossaryTarget] = useState('')
  const [glossaryMatchCase, setGlossaryMatchCase] = useState(true)
  const [glossaryList, setGlossaryList] = useState<
    Array<{ source: string; target: string; match_case: boolean }>
  >([])
  const saveStatusState = useTransientMessage<string | null>(null)
  const saveStatus = saveStatusState.value
  const saveStatusIsError = saveStatusState.error
  const setSaveStatus = (msg: string | null, isError = false, clearAfterMs?: number) => {
    saveStatusState.set(msg, { error: isError, clearAfterMs })
  }
  const [capabilities, setCapabilities] = useState<EngineCapabilitiesDto | null>(null)
  const [ocrLoading, setOcrLoading] = useState(false)
  const [ocrError, setOcrError] = useState<string | null>(null)
  const [ocrConfirmOpen, setOcrConfirmOpen] = useState(false)
  const [serverStatus, setServerStatus] = useState<ServerStatus | null>(null)
  const [offlineStatus, setOfflineStatus] = useState<OfflineEngineStatusDto | null>(null)
  const [customShortcut, setCustomShortcut] = useState('Alt+Shift+D')
  const [shortcutConflict, setShortcutConflict] = useState<string>('')
  const [customReplaceShortcut, setCustomReplaceShortcut] = useState('Alt+Shift+R')
  const [replaceShortcutConflict, setReplaceShortcutConflict] = useState<string>('')
  const [customScreenshotShortcut, setCustomScreenshotShortcut] = useState('Alt+Shift+S')
  const [screenshotShortcutConflict, setScreenshotShortcutConflict] = useState<string>('')
  const [screenshotCapability, setScreenshotCapability] = useState<{
    supported: boolean
    reason: string | null
  } | null>(null)
  const [preferredReplaceEngine, setPreferredReplaceEngine] = useState('google')
  const [proxyMode, setProxyMode] = useState<ProxyMode>('auto')
  const [proxyUrl, setProxyUrl] = useState('')
  const [proxySaving, setProxySaving] = useState(false)

  const [toastError, setToastError] = useState<string | null>(null)
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const showToastError = (message: string) => {
    setToastError(message)
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current)
    toastTimerRef.current = setTimeout(() => {
      toastTimerRef.current = null
      setToastError(null)
    }, 3000)
  }

  const isMountedRef = useRef(true)

  useEffect(
    () => () => {
      isMountedRef.current = false
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current)
      stopSpeaking()
    },
    [],
  )

  const [theme, setTheme] = useState<ThemePreference>(() =>
    parseThemePreference(localStorage.getItem('transly_theme')),
  )
  const [llmStyle, setLlmStyle] = useState<LlmStylePreference>(() =>
    parseLlmStylePreference(localStorage.getItem('transly_llm_style')),
  )

  useEffect(() => {
    const applyTheme = () => {
      const isDark =
        theme === 'dark' ||
        (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
      if (isDark) {
        document.documentElement.classList.add('dark')
      } else {
        document.documentElement.classList.remove('dark')
      }
    }

    applyTheme()
    localStorage.setItem('transly_theme', theme)

    const mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
    const handleChange = () => {
      if (theme === 'system') applyTheme()
    }
    mediaQuery.addEventListener('change', handleChange)
    return () => mediaQuery.removeEventListener('change', handleChange)
  }, [theme])

  const [pairingRequest, setPairingRequest] = useState<PairingRequestState | null>(null)
  const [pairingError, setPairingError] = useState<string | null>(null)
  const [pairingBusy, setPairingBusy] = useState(false)
  const pairingTtlRef = useRef<number>(0)

  const closeSettings = useCallback(() => setShowSettings(false), [])
  const closePairing = useCallback(() => setPairingRequest(null), [])
  const closeOcrConfirm = useCallback(() => setOcrConfirmOpen(false), [])

  const runner = useTaskRunner(engine, targetLang)
  // runner 每次渲染新建，用 ref 避免流式分块重渲染时反复重建事件订阅
  const runnerRunRef = useRef(runner.run)
  runnerRunRef.current = runner.run
  const { state, text: translatedText, error, engine: usedEngine } = runner.snapshot
  const isTranslating = state === 'running'

  const showNetworkEngineHint =
    error?.kind === 'network' && (engine === 'google' || engine === 'google_web')

  const loadGlossaryList = () => {
    commands
      .getGlossaryTerms()
      .then((res) => {
        if (res.status === 'ok') {
          setGlossaryList(res.data)
        } else {
          console.warn('[Transly] 读取术语库失败：', res.error)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取术语库失败：', err)
      })
  }

  const checkConfiguredKeys = () => {
    commands
      .isApiKeyConfigured('deepl')
      .then(setDeeplConfigured)
      .catch((err) => console.warn('[Transly] 读取 DeepL 密钥状态失败：', err))
    commands
      .isApiKeyConfigured('deepseek')
      .then(setDeepseekConfigured)
      .catch((err) => console.warn('[Transly] 读取 DeepSeek 密钥状态失败：', err))
    commands
      .isApiKeyConfigured('openai')
      .then(setOpenaiConfigured)
      .catch((err) => console.warn('[Transly] 读取 OpenAI 密钥状态失败：', err))

    commands
      .getLlmConfig('deepseek')
      .then((res) => {
        if (res.status === 'ok') {
          setDeepseekBaseUrl(res.data.base_url || '')
          setDeepseekModel(res.data.model || '')
        }
      })
      .catch((err) => console.warn('[Transly] 读取 DeepSeek 配置失败：', err))

    commands
      .getLlmConfig('openai')
      .then((res) => {
        if (res.status === 'ok') {
          setOpenaiBaseUrl(res.data.base_url || '')
          setOpenaiModel(res.data.model || '')
        }
      })
      .catch((err) => console.warn('[Transly] 读取 OpenAI 配置失败：', err))
  }

  useEffect(() => {
    if (window.location.hash === '#float') return

    commands
      .getServerToken()
      .then((res) => {
        if (res.status === 'ok') {
          setServerToken(res.data)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取配对 Token 失败：', err)
      })

    checkConfiguredKeys()

    commands
      .getClipboardMonitor()
      .then((enabled) => {
        setClipboardMonitor(enabled)
      })
      .catch((err) => {
        console.warn('[Transly] 读取剪贴板监听状态失败：', err)
      })

    commands
      .getCacheEnabled()
      .then((enabled) => {
        setCacheEnabled(enabled)
      })
      .catch((err) => {
        console.warn('[Transly] 读取缓存开关失败：', err)
      })

    commands
      .getOfflineEngineStatus()
      .then((res) => {
        if (res.status === 'ok') {
          setOfflineStatus(res.data)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取离线引擎状态失败：', err)
      })

    commands
      .getShortcut()
      .then((res) => {
        if (res.status === 'ok') {
          setCustomShortcut(res.data)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取快捷键失败：', err)
      })

    commands
      .getReplaceShortcut()
      .then((res) => {
        if (res.status === 'ok') {
          setCustomReplaceShortcut(res.data)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取划词替换快捷键失败：', err)
      })

    commands
      .getPreferredReplaceEngine()
      .then((res) => {
        if (res.status === 'ok') {
          setPreferredReplaceEngine(res.data)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取划词替换首选引擎失败：', err)
      })

    commands
      .getProxyConfig()
      .then((res) => {
        if (res.status === 'ok') {
          setProxyMode(res.data.mode)
          setProxyUrl(res.data.url || '')
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取代理配置失败：', err)
      })

    commands
      .getShortcutStatus()
      .then((status) => {
        setShortcutConflict(status.translate_error || '')
        setReplaceShortcutConflict(status.replace_error || '')
        setScreenshotShortcutConflict(status.screenshot_error || '')
      })
      .catch((err) => {
        console.warn('[Transly] 读取快捷键注册状态失败：', err)
      })

    commands
      .getScreenshotCapability()
      .then((cap) =>
        setScreenshotCapability({ supported: cap.supported, reason: cap.reason ?? null }),
      )
      .catch((err) => {
        console.warn('[Transly] 读取截图能力失败：', err)
      })

    commands
      .getScreenshotShortcut()
      .then((res) => {
        if (res.status === 'ok') setCustomScreenshotShortcut(res.data)
      })
      .catch((err) => {
        console.warn('[Transly] 读取截图快捷键失败：', err)
      })

    commands
      .getLlmStyle()
      .then((res) => {
        if (res.status === 'ok') {
          const val = parseLlmStylePreference(res.data)
          setLlmStyle(val)
          localStorage.setItem('transly_llm_style', val)
        }
      })
      .catch((err) => {
        console.warn('[Transly] 读取 LLM 风格失败：', err)
      })

    loadGlossaryList()
  }, [])

  useEffect(() => {
    commands
      .getPairingTtlSeconds()
      .then((ttl) => {
        if (ttl > 0) pairingTtlRef.current = ttl
      })
      .catch(() => {})

    let unlisten: (() => void) | undefined
    let disposed = false
    listen<{ session_id: string; browser_hint?: string; expires_in?: number }>(
      'transly://pairing-requested',
      async (event) => {
        setPairingError(null)
        setPairingBusy(false)
        const expiresIn =
          event.payload.expires_in ?? (pairingTtlRef.current > 0 ? pairingTtlRef.current : 60)
        pairingInitialCountdownRef.current = expiresIn
        setPairingRequest({
          sessionId: event.payload.session_id,
          browserHint: event.payload.browser_hint,
          countdown: expiresIn,
        })
        try {
          const win = getCurrentWindow()
          await win.show()
          await win.setFocus()
        } catch {
          // 非 Tauri 窗口环境无法显示
        }
      },
    )
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch((err) => {
        console.warn('[Transly] 配对请求事件订阅失败：', err)
      })

    return () => {
      disposed = true
      if (unlisten) unlisten()
    }
  }, [])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    listen<{ text: string }>('transly://screenshot-to-main', (event) => {
      const text = event.payload.text ?? ''
      if (!text.trim()) return
      setSourceText(text)
      runnerRunRef.current(text, { source: 'input', debounceMs: 0 })
    })
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch((err) => {
        console.warn('[Transly] 截图送主窗口事件订阅失败：', err)
      })
    return () => {
      disposed = true
      if (unlisten) unlisten()
    }
  }, [])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    listen<{ engine: string; message: string }>('transly://replacement-failed', (event) => {
      showToastError(
        `${t.settings.replacementFailedPrefix} [${event.payload.engine}]: ${event.payload.message}`,
      )
      if (
        typeof window !== 'undefined' &&
        'Notification' in window &&
        Notification.permission === 'granted'
      ) {
        try {
          new Notification(t.settings.replacementFailedPrefix, {
            body: `[${event.payload.engine}]: ${event.payload.message}`,
          })
        } catch {
          // 系统通知不可用时仍保留内联 Toast
        }
      }
    })
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch((err) => {
        console.warn('[Transly] 原地替换错误事件订阅失败：', err)
      })

    return () => {
      disposed = true
      if (unlisten) unlisten()
    }
  }, [t])

  useEffect(() => {
    if (
      typeof window !== 'undefined' &&
      'Notification' in window &&
      Notification.permission === 'default'
    ) {
      Notification.requestPermission().catch(() => {})
    }
  }, [])

  // 依赖必须是稳定的 sessionId，避免倒计时每秒重建 pairingRequest 导致频繁重置定时器
  const pairingSessionId = pairingRequest?.sessionId ?? null
  const pairingCountdownRef = useRef(0)
  const pairingInitialCountdownRef = useRef(0)

  useEffect(() => {
    if (!pairingSessionId) return
    pairingCountdownRef.current = pairingInitialCountdownRef.current
    const timer = setInterval(() => {
      const next = pairingCountdownRef.current - 1
      if (next <= 0) {
        pairingCountdownRef.current = 0
        setPairingRequest(null)
        return
      }
      pairingCountdownRef.current = next
      setPairingRequest((prev) => (prev ? { ...prev, countdown: next } : null))
    }, 1000)

    return () => clearInterval(timer)
  }, [pairingSessionId])

  const handleApprovePairing = async (sessionId: string) => {
    setPairingBusy(true)
    setPairingError(null)
    try {
      const res = await commands.approvePairing(sessionId)
      if (res.status === 'error') {
        setPairingError(res.error)
        return
      }
      setPairingRequest(null)
    } catch (err) {
      setPairingError(
        err instanceof Error && err.message ? err.message : t.app.pairingApproveFailed,
      )
    } finally {
      setPairingBusy(false)
    }
  }

  const handleRejectPairing = async (sessionId: string) => {
    setPairingBusy(true)
    setPairingError(null)
    try {
      const res = await commands.rejectPairing(sessionId)
      if (res.status === 'error') {
        setPairingError(res.error)
        return
      }
      setPairingRequest(null)
    } catch (err) {
      setPairingError(err instanceof Error && err.message ? err.message : t.app.pairingRejectFailed)
    } finally {
      setPairingBusy(false)
    }
  }

  useEffect(() => {
    if (window.location.hash === '#float') return

    let cancelled = false
    let attempts = 0
    let timer: ReturnType<typeof setTimeout> | null = null
    const poll = () => {
      commands
        .getServerStatus()
        .then((status) => {
          if (cancelled) return
          setServerStatus(status)
          attempts += 1
          if (status.state === 'starting' && attempts < 10) {
            timer = setTimeout(poll, 500)
          }
        })
        .catch((err) => {
          console.warn('[Transly] 读取本地服务状态失败：', err)
        })
    }
    poll()
    return () => {
      cancelled = true
      if (timer) clearTimeout(timer)
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    commands
      .getEngineCapabilities(engine)
      .then((res) => {
        if (!cancelled && res.status === 'ok') setCapabilities(res.data)
      })
      .catch((err) => {
        console.warn('[Transly] 读取引擎能力失败：', err)
      })
    return () => {
      cancelled = true
    }
  }, [engine])

  const handleToggleCacheEnabled = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = e.target.checked
    setCacheEnabled(val)
    try {
      const res = await commands.setCacheEnabled(val)
      if (res.status === 'error') {
        setCacheEnabled(!val)
        setSaveStatus(res.error, true, 2500)
      }
    } catch (err) {
      setCacheEnabled(!val)
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusSaveFailed,
        true,
        2500,
      )
    }
  }

  const handleToggleClipboardMonitor = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = e.target.checked
    setClipboardMonitor(val)
    try {
      const res = await commands.setClipboardMonitor(val)
      if (res.status === 'error') {
        setClipboardMonitor(!val)
        setSaveStatus(res.error, true, 2500)
      }
    } catch (err) {
      setClipboardMonitor(!val)
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusSaveFailed,
        true,
        2500,
      )
    }
  }

  const handleSaveShortcut = async () => {
    try {
      const res = await commands.setShortcut(customShortcut.trim())
      if (res.status === 'ok') {
        setSaveStatus(t.settings.statusShortcutSaved, false, 2000)
        // 组合键保存成功不代表 OS 注册成功（可能被其他软件占用），需查询真实注册状态
        const status = await commands.getShortcutStatus()
        setShortcutConflict(status.translate_error || '')
      } else {
        setSaveStatus(res.error, true)
      }
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusShortcutFailed,
        true,
      )
    }
  }

  const handleSaveReplaceShortcut = async () => {
    try {
      const res = await commands.setReplaceShortcut(customReplaceShortcut.trim())
      if (res.status === 'ok') {
        setSaveStatus(t.settings.statusShortcutSaved, false, 2000)
        const status = await commands.getShortcutStatus()
        setReplaceShortcutConflict(status.replace_error || '')
      } else {
        setSaveStatus(res.error, true)
      }
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusShortcutFailed,
        true,
      )
    }
  }

  const handleSaveScreenshotShortcut = async () => {
    try {
      const res = await commands.setScreenshotShortcut(customScreenshotShortcut.trim())
      if (res.status === 'ok') {
        setSaveStatus(t.settings.statusShortcutSaved, false, 2000)
        const status = await commands.getShortcutStatus()
        setScreenshotShortcutConflict(status.screenshot_error || '')
      } else {
        setSaveStatus(res.error, true)
      }
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusShortcutFailed,
        true,
      )
    }
  }

  const handleSavePreferredReplaceEngine = async (val: string) => {
    setPreferredReplaceEngine(val)
    try {
      const res = await commands.savePreferredReplaceEngine(val)
      if (res.status === 'ok') {
        setSaveStatus(t.settings.statusReplaceEngineSaved, false, 2000)
      } else {
        setSaveStatus(res.error, true)
      }
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusReplaceEngineFailed,
        true,
      )
    }
  }

  const handleSaveProxyConfig = async (newMode: ProxyMode, newUrl: string) => {
    setProxySaving(true)
    try {
      const res = await commands.saveProxyConfig({
        mode: newMode,
        url: newMode === 'manual' ? newUrl.trim() : null,
      })
      if (res.status === 'ok') {
        setProxyMode(newMode)
        setProxyUrl(newUrl)
        setSaveStatus(t.settings.statusProxySaved, false, 2500)
      } else {
        setSaveStatus(`${t.settings.statusProxySaveFailed}: ${res.error}`, true, 4000)
      }
    } catch (err) {
      setSaveStatus(
        `${t.settings.statusProxySaveFailed}: ${err instanceof Error ? err.message : String(err)}`,
        true,
        4000,
      )
    } finally {
      setProxySaving(false)
    }
  }

  const handleRotateToken = async () => {
    if (rotatingToken) return
    setRotatingToken(true)
    try {
      const res = await commands.rotateServerToken()
      if (res.status === 'ok') {
        setServerToken(res.data)
        setSaveStatus(t.settings.statusTokenRotated, false, 2500)
      } else {
        setSaveStatus(res.error, true)
      }
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusTokenRotateFailed,
        true,
      )
    } finally {
      setRotatingToken(false)
    }
  }

  const handleCopyToken = () => {
    if (!serverToken) return
    navigator.clipboard
      .writeText(serverToken)
      .then(() => {
        setTokenCopied(true)
        setTimeout(() => setTokenCopied(false), 2000)
      })
      .catch((e: unknown) => {
        showToastError(e instanceof Error && e.message ? e.message : t.translation.copyFailed)
      })
  }

  const handleSaveKeys = async () => {
    setSaveStatus(t.settings.statusSaving)
    try {
      if (deeplKey.trim()) {
        const res = await commands.saveApiKey('deepl', deeplKey.trim())
        if (res.status === 'error') throw new Error(res.error)
        setDeeplKey('')
      }
      if (deepseekKey.trim()) {
        const res = await commands.saveApiKey('deepseek', deepseekKey.trim())
        if (res.status === 'error') throw new Error(res.error)
        setDeepseekKey('')
      }
      if (openaiKey.trim()) {
        const res = await commands.saveApiKey('openai', openaiKey.trim())
        if (res.status === 'error') throw new Error(res.error)
        setOpenaiKey('')
      }
      const deepseekRes = await commands.saveLlmConfig(
        'deepseek',
        deepseekBaseUrl.trim() || null,
        deepseekModel.trim() || null,
      )
      if (deepseekRes.status === 'error') throw new Error(deepseekRes.error)
      const openaiRes = await commands.saveLlmConfig(
        'openai',
        openaiBaseUrl.trim() || null,
        openaiModel.trim() || null,
      )
      if (openaiRes.status === 'error') throw new Error(openaiRes.error)
      checkConfiguredKeys()
      setSaveStatus(t.settings.statusKeysSaved, false, 2500)
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusSaveFailed,
        true,
      )
    }
  }

  const handleDeleteKey = async (eng: string) => {
    try {
      const res = await commands.deleteApiKey(eng)
      if (res.status === 'error') throw new Error(res.error)
      checkConfiguredKeys()
      setSaveStatus(t.settings.statusKeyDeleted, false, 2000)
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusKeyDeleteFailed,
        true,
      )
    }
  }

  const cleanupTestHistory = async (engineId: string) => {
    try {
      const histRes = await commands.getTranslationHistory(5, 0)
      if (histRes.status === 'ok') {
        const testEntry = histRes.data.find(
          (item) => item.source_text === 'Hello' && item.engine === engineId,
        )
        if (testEntry) {
          await commands.deleteHistoryEntry(testEntry.cache_key)
        }
      }
    } catch {
      // 记录清理失败不影响翻译流程
    }
  }

  const handleTestEngine = async (engineId: string) => {
    try {
      if (engineId === 'deepl' && deeplKey.trim()) {
        const res = await commands.saveApiKey('deepl', deeplKey.trim())
        if (res.status === 'error') throw new Error(res.error)
        setDeeplKey('')
      } else if (engineId === 'deepseek') {
        if (deepseekKey.trim()) {
          const res = await commands.saveApiKey('deepseek', deepseekKey.trim())
          if (res.status === 'error') throw new Error(res.error)
          setDeepseekKey('')
        }
        await commands.saveLlmConfig(
          'deepseek',
          deepseekBaseUrl.trim() || null,
          deepseekModel.trim() || null,
        )
      } else if (engineId === 'openai') {
        if (openaiKey.trim()) {
          const res = await commands.saveApiKey('openai', openaiKey.trim())
          if (res.status === 'error') throw new Error(res.error)
          setOpenaiKey('')
        }
        await commands.saveLlmConfig(
          'openai',
          openaiBaseUrl.trim() || null,
          openaiModel.trim() || null,
        )
      }
      checkConfiguredKeys()
    } catch (saveErr) {
      if (!isMountedRef.current) return
      const msg = saveErr instanceof Error ? saveErr.message : String(saveErr)
      setEngineTestStatus((prev) => ({
        ...prev,
        [engineId]: {
          state: 'error',
          message: t.settings.testFailed.replace('{msg}', msg),
        },
      }))
      return
    }

    setEngineTestStatus((prev) => ({
      ...prev,
      [engineId]: { state: 'testing', message: t.settings.testingConnection },
    }))
    const start = performance.now()
    try {
      const res = await commands.translate('Hello', 'en', 'zh-CN', engineId)
      const duration = Math.round(performance.now() - start)

      await cleanupTestHistory(engineId)

      if (!isMountedRef.current) return
      if (res.status === 'ok') {
        setEngineTestStatus((prev) => ({
          ...prev,
          [engineId]: {
            state: 'success',
            message: t.settings.testSuccess.replace('{ms}', String(duration)),
          },
        }))
      } else {
        const errMsg = res.error.message || t.error[res.error.kind] || ''
        setEngineTestStatus((prev) => ({
          ...prev,
          [engineId]: {
            state: 'error',
            message: t.settings.testFailed.replace('{msg}', errMsg),
          },
        }))
      }
    } catch (err) {
      if (!isMountedRef.current) return
      const msg = err instanceof Error && err.message ? err.message : String(err)
      setEngineTestStatus((prev) => ({
        ...prev,
        [engineId]: {
          state: 'error',
          message: t.settings.testFailed.replace('{msg}', msg),
        },
      }))
    }
  }

  const handleTestProxy = async () => {
    if (proxyMode === 'manual' && proxyUrl.trim()) {
      try {
        await handleSaveProxyConfig('manual', proxyUrl.trim())
      } catch {
        // 配置保存失败不应阻断连通性测试
      }
    }

    setProxyTestStatus({ state: 'testing', message: t.settings.testingConnection })
    const start = performance.now()
    try {
      const res = await commands.translate('Hello', 'en', 'zh-CN', 'google')
      const duration = Math.round(performance.now() - start)

      await cleanupTestHistory('google')

      if (!isMountedRef.current) return
      if (res.status === 'ok') {
        setProxyTestStatus({
          state: 'success',
          message: t.settings.proxyTestSuccess.replace('{ms}', String(duration)),
        })
      } else {
        const errMsg = res.error.message || t.error[res.error.kind] || ''
        setProxyTestStatus({
          state: 'error',
          message: t.settings.proxyTestFailed.replace('{msg}', errMsg),
        })
      }
    } catch (err) {
      if (!isMountedRef.current) return
      const msg = err instanceof Error && err.message ? err.message : String(err)
      setProxyTestStatus({
        state: 'error',
        message: t.settings.proxyTestFailed.replace('{msg}', msg),
      })
    }
  }

  const handleAddGlossary = async () => {
    if (!glossarySource.trim() || !glossaryTarget.trim()) return
    try {
      const res = await commands.addGlossaryTerm(
        glossarySource.trim(),
        glossaryTarget.trim(),
        glossaryMatchCase,
      )
      if (res.status === 'error') throw new Error(res.error)
      setGlossarySource('')
      setGlossaryTarget('')
      setGlossaryMatchCase(true)
      loadGlossaryList()
      setSaveStatus(t.settings.statusGlossaryAdded, false, 2000)
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusGlossaryFailed,
        true,
      )
    }
  }

  const handleDeleteGlossary = async (source: string) => {
    try {
      const res = await commands.deleteGlossaryTerm(source)
      if (res.status === 'error') throw new Error(res.error)
      loadGlossaryList()
    } catch (err) {
      setSaveStatus(
        err instanceof Error && err.message ? err.message : t.settings.statusGlossaryFailed,
        true,
      )
    }
  }

  const handleClearSource = () => {
    setSourceText('')
    runner.reset()
  }

  const handleCopy = () => {
    if (!translatedText) return
    navigator.clipboard
      .writeText(translatedText)
      .then(() => {
        setCopied(true)
        setTimeout(() => setCopied(false), 2000)
      })
      .catch((e: unknown) => {
        showToastError(e instanceof Error && e.message ? e.message : t.translation.copyFailed)
      })
  }

  const handleSpeak = (text: string, lang: string) => {
    if (isSpeaking) {
      stopSpeaking()
      setIsSpeaking(false)
      return
    }
    setIsSpeaking(true)
    speakText(text, lang, runner.snapshot.detectedLang, {
      onStart: () => setIsSpeaking(true),
      onEnd: () => setIsSpeaking(false),
      onError: () => setIsSpeaking(false),
    })
  }

  const runOcrClipboard = async () => {
    setOcrLoading(true)
    setOcrError(null)
    try {
      const res = await commands.ocrClipboardImage(targetLang)
      if (res.status === 'ok') {
        const text = res.data.trim()
        setSourceText(text)
        // 图片 OCR 结果走主输入框链路，source 须为 input 以区分文本剪贴板监听
        runner.run(text, { source: 'input', debounceMs: 0 })
      } else {
        const errMap = t.ocrError
        setOcrError(errMap[res.error.kind] || res.error.message)
      }
    } catch (e) {
      setOcrError(String(e))
    } finally {
      setOcrLoading(false)
    }
  }

  const handleOcrClipboard = () => {
    if (sourceText.trim()) {
      setOcrConfirmOpen(true)
      return
    }
    void runOcrClipboard()
  }

  const handleScreenshot = async () => {
    setOcrError(null)
    try {
      const res = await commands.startScreenshotTranslation()
      if (res.status === 'error') {
        const errMap = t.ocrError
        setOcrError(errMap[res.error.kind] || res.error.message)
      }
    } catch (e) {
      setOcrError(e instanceof Error && e.message ? e.message : String(e))
    }
  }

  const handleSwapLanguages = () => {
    const currentTarget = runner.snapshot.effectiveTargetLang || targetLang
    const currentDetected = runner.snapshot.detectedLang
    let nextTarget: string
    if (currentTarget === 'en') {
      nextTarget = currentDetected && currentDetected.startsWith('zh') ? currentDetected : 'zh-CN'
    } else if (currentTarget === 'zh-CN' || currentTarget.startsWith('zh')) {
      nextTarget =
        currentDetected && currentDetected !== 'zh-CN' && currentDetected !== 'zh'
          ? currentDetected
          : 'en'
    } else {
      nextTarget = currentDetected && currentDetected.startsWith('zh') ? 'zh-CN' : 'en'
    }

    setTargetLang(nextTarget)

    if (translatedText && translatedText.trim()) {
      const newSource = translatedText
      setSourceText(newSource)
      runner.run(newSource, {
        source: 'input',
        targetLang: nextTarget,
        forceTargetLang: true,
      })
    } else if (sourceText.trim()) {
      runner.run(sourceText, {
        source: 'input',
        targetLang: nextTarget,
        forceTargetLang: true,
      })
    }
  }

  const handleUseHistoryEntry = (entry: CacheEntry) => {
    setSourceText(entry.source_text)
    setTargetLang(entry.target_lang)
    setActiveTab('translate')
    runner.run(entry.source_text, {
      source: 'input',
      targetLang: entry.target_lang,
      forceTargetLang: true,
    })
  }

  return (
    <div className="flex h-screen flex-col bg-slate-50 dark:bg-slate-950 font-sans text-slate-800 dark:text-slate-100">
      <header className="flex h-12 items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4">
        <div className="flex items-center gap-2">
          <Languages className="h-5 w-5 text-indigo-600 dark:text-indigo-400" />
          <span className="font-semibold text-slate-800 dark:text-slate-100">Transly</span>
        </div>
        <div className="flex items-center gap-3 text-xs text-slate-500 dark:text-slate-400">
          <button
            onClick={() => setLocale(locale === 'zh-CN' ? 'en' : 'zh-CN')}
            className="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
            title={t.app.switchLanguage}
          >
            <Globe className="h-3.5 w-3.5 text-indigo-500 dark:text-indigo-400" />
            <span>{locale === 'zh-CN' ? 'EN' : t.translation.languageZhCN}</span>
          </button>
          {serverToken && (
            <button
              onClick={handleCopyToken}
              title={t.app.copyToken}
              className="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
            >
              <Key className="h-3.5 w-3.5 text-indigo-500 dark:text-indigo-400" />
              <span>{tokenCopied ? t.app.tokenCopied : t.app.copyToken}</span>
            </button>
          )}
          <button
            onClick={() => setShowSettings(true)}
            className="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
            title={t.app.settings}
          >
            <Settings className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
            <span>{t.app.settings}</span>
          </button>
        </div>
      </header>

      <main className="flex flex-1 flex-col p-4 gap-4">
        <div className="flex items-center gap-1">
          <button
            data-testid="tab-translate"
            onClick={() => setActiveTab('translate')}
            className={`rounded px-3 py-1 text-xs font-medium transition-colors ${
              activeTab === 'translate'
                ? 'bg-indigo-600 text-white'
                : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-700'
            }`}
          >
            {t.history.tabTranslate}
          </button>
          <button
            data-testid="tab-history"
            onClick={() => setActiveTab('history')}
            className={`rounded px-3 py-1 text-xs font-medium transition-colors ${
              activeTab === 'history'
                ? 'bg-indigo-600 text-white'
                : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-700'
            }`}
          >
            {t.history.tabHistory}
          </button>
          <button
            data-testid="tab-document"
            onClick={() => setActiveTab('document')}
            className={`rounded px-3 py-1 text-xs font-medium transition-colors ${
              activeTab === 'document'
                ? 'bg-indigo-600 text-white'
                : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-700'
            }`}
          >
            {t.history.tabDocument}
          </button>
        </div>

        {activeTab === 'translate' && (
          <>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-3">
                <span className="text-xs font-medium text-slate-500 dark:text-slate-400">
                  {runner.snapshot.detectedLang
                    ? `${t.translation.detectedLang}: ${runner.snapshot.detectedLang}`
                    : t.translation.autoDetect}
                </span>
                <button
                  type="button"
                  data-testid="swap-languages"
                  onClick={handleSwapLanguages}
                  title={t.translation.swapLanguages}
                  className="rounded p-1 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-800 hover:text-indigo-600 dark:hover:text-indigo-400 transition-colors cursor-pointer"
                >
                  <ArrowLeftRight className="h-3.5 w-3.5" />
                </button>
                <div className="flex items-center gap-1.5">
                  <select
                    value={targetLang}
                    onChange={(e) => {
                      const newLang = e.target.value
                      setTargetLang(newLang)
                      if (sourceText.trim()) {
                        // setState 异步且须锁死目标语言，避免「中译中」润色被智能对转改写为英文
                        runner.run(sourceText, {
                          source: 'input',
                          targetLang: newLang,
                          forceTargetLang: true,
                        })
                      }
                    }}
                    className="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-700 dark:text-slate-200 shadow-sm focus:border-indigo-500 focus:outline-none cursor-pointer"
                  >
                    <option value="zh-CN">{t.languages['zh-CN']}</option>
                    <option value="en">{t.languages.en}</option>
                    <option value="ja">{t.languages.ja}</option>
                    <option value="ko">{t.languages.ko}</option>
                    <option value="fr">{t.languages.fr}</option>
                    <option value="de">{t.languages.de}</option>
                  </select>
                  {runner.snapshot.effectiveTargetLang &&
                    runner.snapshot.effectiveTargetLang !== targetLang && (
                      <span className="rounded bg-indigo-50 dark:bg-indigo-950/60 px-1.5 py-0.5 text-[10px] font-medium text-indigo-600 dark:text-indigo-400 border border-indigo-200 dark:border-indigo-800">
                        {t.translation.smartRoutingTo}:{' '}
                        {t.languages[
                          runner.snapshot.effectiveTargetLang as keyof typeof t.languages
                        ] || runner.snapshot.effectiveTargetLang}
                      </span>
                    )}
                </div>
              </div>

              <div className="flex items-center gap-2">
                <span className="text-xs text-slate-500 dark:text-slate-400">
                  {t.translation.engineSelect}:
                </span>
                <select
                  value={engine}
                  onChange={(e) => {
                    const newEng = e.target.value
                    setEngine(newEng)
                    if (sourceText.trim()) {
                      runner.run(sourceText, {
                        source: 'input',
                        engine: newEng,
                        forceTargetLang: true,
                      })
                    }
                  }}
                  className="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-700 dark:text-slate-200 shadow-sm focus:border-indigo-500 focus:outline-none cursor-pointer"
                >
                  {ENGINE_OPTIONS.map(({ id, labelKey }) => (
                    <option key={id} value={id}>
                      {t.translation[labelKey]}
                    </option>
                  ))}
                </select>
              </div>

              {capabilities && (
                <div className="text-[10px] text-slate-400">
                  {capabilities.name}
                  {capabilities.supports_batch &&
                    ` · ${t.translation.maxBatch}${capabilities.max_batch_size}`}
                  {capabilities.requires_api_key && ` · ${t.translation.apiKeyRequired}`}
                </div>
              )}
            </div>

            <div className="grid flex-1 grid-cols-2 gap-4">
              <div className="flex flex-col rounded-lg border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-3 shadow-sm focus-within:border-indigo-500 dark:focus-within:border-indigo-400">
                <textarea
                  value={sourceText}
                  onChange={(e) => {
                    const v = e.target.value
                    setSourceText(v)
                    runner.run(v, { source: 'input', debounceMs: 500 })
                  }}
                  onKeyDown={(e) => {
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault()
                      if (sourceText.trim() && !isTranslating) {
                        runner.run(sourceText, {
                          source: 'input',
                          forceTargetLang: true,
                        })
                      }
                    } else if (e.key === 'Escape') {
                      if (sourceText) {
                        e.preventDefault()
                        handleClearSource()
                      }
                    }
                  }}
                  placeholder={t.translation.inputPlaceholder}
                  className="flex-1 resize-none bg-transparent text-sm text-slate-800 dark:text-slate-100 outline-none placeholder:text-slate-400 dark:placeholder:text-slate-500"
                />
                {error && (
                  <div className="mt-1 flex flex-col gap-1 text-xs">
                    <div className="flex items-start gap-2">
                      <span className="text-rose-500">{t.error[error.kind]}</span>
                      {canRetry(state, error) && (
                        <button
                          onClick={runner.retry}
                          className="rounded border border-rose-200 dark:border-rose-900/60 bg-rose-50 dark:bg-rose-950/40 px-1.5 py-0.5 font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-100 dark:hover:bg-rose-900/60"
                        >
                          {t.task.btnRetry}
                        </button>
                      )}
                    </div>
                    {showNetworkEngineHint && (
                      <span className="text-amber-600">{t.error.networkHintGoogle}</span>
                    )}
                  </div>
                )}
                {screenshotCapability && !screenshotCapability.supported && (
                  <div className="mt-1 rounded bg-amber-50 px-2 py-1 text-xs text-amber-700 border border-amber-200 dark:bg-amber-950/40 dark:text-amber-400 dark:border-amber-900">
                    {t.translation.screenshotUnsupported}：{screenshotCapability.reason}
                  </div>
                )}
                {ocrError && (
                  <div className="mt-1 flex items-center justify-between rounded bg-rose-50 dark:bg-rose-950/40 px-2 py-1 text-xs text-rose-600 dark:text-rose-400 border border-rose-200 dark:border-rose-900/60">
                    <span>{ocrError}</span>
                    <button
                      onClick={() => setOcrError(null)}
                      className="text-slate-400 hover:text-slate-600 dark:hover:text-slate-300 ml-2"
                      title={t.translation.btnClose}
                    >
                      ✕
                    </button>
                  </div>
                )}
                <div className="mt-2 flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={handleScreenshot}
                      disabled={
                        isTranslating ||
                        (screenshotCapability !== null && !screenshotCapability.supported)
                      }
                      className="flex items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-600 dark:text-slate-300 shadow-sm hover:bg-slate-100 dark:hover:bg-slate-700 disabled:opacity-50"
                      title={
                        screenshotCapability && !screenshotCapability.supported
                          ? (screenshotCapability.reason ?? t.translation.screenshotUnsupported)
                          : t.translation.btnScreenshot
                      }
                    >
                      <Camera className="h-3.5 w-3.5 text-indigo-500" />
                      <span>{t.translation.btnScreenshot}</span>
                    </button>
                    <button
                      type="button"
                      onClick={handleOcrClipboard}
                      disabled={ocrLoading || isTranslating}
                      className="flex items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-600 dark:text-slate-300 shadow-sm hover:bg-slate-100 dark:hover:bg-slate-700 disabled:opacity-50"
                      title={t.translation.btnOcrPaste}
                    >
                      <ImageIcon className="h-3.5 w-3.5 text-indigo-500" />
                      <span>
                        {ocrLoading ? t.translation.ocrRunning : t.translation.btnOcrPaste}
                      </span>
                    </button>
                    {sourceText.trim() && (
                      <button
                        type="button"
                        onClick={handleClearSource}
                        className="rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2 py-1.5 text-xs text-slate-500 dark:text-slate-400 shadow-sm hover:bg-slate-100 dark:hover:bg-slate-700"
                        title={t.translation.clearText}
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    )}
                    {sourceText.length > 0 && (
                      <span
                        className={`text-[10px] ${
                          sourceText.length > 4000
                            ? 'text-amber-500 dark:text-amber-400 font-medium'
                            : 'text-slate-400'
                        }`}
                      >
                        {t.translation.charCount.replace('{n}', String(sourceText.length))}
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    {isTranslating && (
                      <button
                        onClick={runner.cancel}
                        className="rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2 py-1 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                      >
                        {t.task.btnCancel}
                      </button>
                    )}
                    <button
                      onClick={() =>
                        runner.run(sourceText, {
                          source: 'input',
                          forceTargetLang: true,
                        })
                      }
                      title={t.translation.shortcutHint}
                      disabled={isTranslating || !sourceText.trim()}
                      className="rounded bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white shadow-sm hover:bg-indigo-700 disabled:opacity-50 transition-colors"
                    >
                      {isTranslating ? t.translation.translating : t.translation.btnTranslate}
                    </button>
                  </div>
                </div>
              </div>

              <div className="flex flex-col rounded-lg border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-3 shadow-sm">
                <div className="flex-1 overflow-auto text-sm text-slate-800 dark:text-slate-100 whitespace-pre-wrap">
                  {translatedText ? (
                    <span>
                      {translatedText}
                      {isTranslating && (
                        <span className="inline-block w-1.5 h-3.5 ml-0.5 bg-indigo-500 animate-pulse align-middle" />
                      )}
                    </span>
                  ) : isTranslating ? (
                    <span className="text-slate-400 flex items-center gap-1.5">
                      <span className="inline-block w-1.5 h-3.5 bg-indigo-500 animate-pulse" />
                      {t.translation.translating}
                    </span>
                  ) : (
                    <span className="text-slate-400">{t.translation.outputPlaceholder}</span>
                  )}
                </div>
                <div className="mt-2 flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    {usedEngine && (
                      <span className="text-[10px] text-slate-400">engine: {usedEngine}</span>
                    )}
                    {runner.snapshot.durationMs != null && runner.snapshot.durationMs > 0 && (
                      <span className="text-[10px] text-slate-400">
                        · {(runner.snapshot.durationMs / 1000).toFixed(1)}s
                      </span>
                    )}
                  </div>
                  {translatedText && (
                    <div className="flex items-center gap-1.5 justify-end">
                      <button
                        data-testid="btn-reverse-translate"
                        onClick={handleSwapLanguages}
                        className="flex items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2 py-1 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700 transition-colors"
                        title={t.translation.reverseTranslate}
                      >
                        <ArrowLeftRight className="h-3.5 w-3.5 text-indigo-500" />
                        <span>{t.translation.reverseTranslate}</span>
                      </button>
                      <button
                        onClick={() => handleSpeak(translatedText, targetLang)}
                        className={`flex items-center gap-1 rounded border px-2 py-1 text-xs transition-colors ${
                          isSpeaking
                            ? 'border-indigo-500 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-600 dark:text-indigo-400'
                            : 'border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
                        }`}
                        title={isSpeaking ? t.translation.stopSpeak : t.translation.speak}
                      >
                        <Volume2
                          className={`h-3.5 w-3.5 ${isSpeaking ? 'animate-pulse text-indigo-600 dark:text-indigo-400' : ''}`}
                        />
                        <span>{isSpeaking ? t.translation.speaking : t.translation.speak}</span>
                      </button>
                      <button
                        onClick={handleCopy}
                        className="flex items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2.5 py-1 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700 transition-colors"
                      >
                        {copied ? (
                          <Check className="h-3.5 w-3.5 text-emerald-600" />
                        ) : (
                          <Copy className="h-3.5 w-3.5" />
                        )}
                        <span>{copied ? t.translation.copied : t.translation.copy}</span>
                      </button>
                    </div>
                  )}
                </div>
              </div>
            </div>
          </>
        )}

        {activeTab === 'history' && (
          <HistoryPanel t={t} locale={locale} onSelectEntry={handleUseHistoryEntry} />
        )}
        {activeTab === 'document' && (
          <DocumentPanel t={t} targetLang={targetLang} engine={engine} />
        )}
      </main>
      <SettingsModal
        open={showSettings}
        onClose={closeSettings}
        locale={locale}
        t={t}
        theme={theme}
        setTheme={setTheme}
        deeplKey={deeplKey}
        setDeeplKey={setDeeplKey}
        deeplConfigured={deeplConfigured}
        deepseekKey={deepseekKey}
        setDeepseekKey={setDeepseekKey}
        deepseekConfigured={deepseekConfigured}
        openaiKey={openaiKey}
        setOpenaiKey={setOpenaiKey}
        openaiConfigured={openaiConfigured}
        showDeeplKey={showDeeplKey}
        setShowDeeplKey={setShowDeeplKey}
        showDeepseekKey={showDeepseekKey}
        setShowDeepseekKey={setShowDeepseekKey}
        showOpenaiKey={showOpenaiKey}
        setShowOpenaiKey={setShowOpenaiKey}
        deepseekBaseUrl={deepseekBaseUrl}
        setDeepseekBaseUrl={setDeepseekBaseUrl}
        deepseekModel={deepseekModel}
        setDeepseekModel={setDeepseekModel}
        openaiBaseUrl={openaiBaseUrl}
        setOpenaiBaseUrl={setOpenaiBaseUrl}
        openaiModel={openaiModel}
        setOpenaiModel={setOpenaiModel}
        engineTestStatus={engineTestStatus}
        handleTestEngine={handleTestEngine}
        handleDeleteKey={handleDeleteKey}
        handleSaveKeys={handleSaveKeys}
        customShortcut={customShortcut}
        setCustomShortcut={setCustomShortcut}
        handleSaveShortcut={handleSaveShortcut}
        shortcutConflict={shortcutConflict}
        customReplaceShortcut={customReplaceShortcut}
        setCustomReplaceShortcut={setCustomReplaceShortcut}
        handleSaveReplaceShortcut={handleSaveReplaceShortcut}
        replaceShortcutConflict={replaceShortcutConflict}
        customScreenshotShortcut={customScreenshotShortcut}
        setCustomScreenshotShortcut={setCustomScreenshotShortcut}
        handleSaveScreenshotShortcut={handleSaveScreenshotShortcut}
        screenshotShortcutConflict={screenshotShortcutConflict}
        preferredReplaceEngine={preferredReplaceEngine}
        handleSavePreferredReplaceEngine={handleSavePreferredReplaceEngine}
        llmStyle={llmStyle}
        setLlmStyle={setLlmStyle}
        proxyMode={proxyMode}
        setProxyMode={setProxyMode}
        proxyUrl={proxyUrl}
        setProxyUrl={setProxyUrl}
        proxySaving={proxySaving}
        handleSaveProxyConfig={handleSaveProxyConfig}
        handleTestProxy={handleTestProxy}
        proxyTestStatus={proxyTestStatus}
        clipboardMonitor={clipboardMonitor}
        handleToggleClipboardMonitor={handleToggleClipboardMonitor}
        handleRotateToken={handleRotateToken}
        rotatingToken={rotatingToken}
        serverStatus={serverStatus}
        offlineStatus={offlineStatus}
        cacheEnabled={cacheEnabled}
        handleToggleCacheEnabled={handleToggleCacheEnabled}
        glossaryList={glossaryList}
        glossarySearch={glossarySearch}
        glossarySource={glossarySource}
        glossaryTarget={glossaryTarget}
        glossaryMatchCase={glossaryMatchCase}
        setGlossarySearch={setGlossarySearch}
        setGlossarySource={setGlossarySource}
        setGlossaryTarget={setGlossaryTarget}
        setGlossaryMatchCase={setGlossaryMatchCase}
        handleAddGlossary={handleAddGlossary}
        handleDeleteGlossary={handleDeleteGlossary}
        loadGlossaryList={loadGlossaryList}
        saveStatus={saveStatus}
        saveStatusIsError={saveStatusIsError}
        setSaveStatus={setSaveStatus}
      />

      <PairingDialog
        request={pairingRequest}
        busy={pairingBusy}
        error={pairingError}
        t={t}
        onApprove={handleApprovePairing}
        onReject={handleRejectPairing}
        onClose={closePairing}
      />

      <OcrConfirmDialog
        open={ocrConfirmOpen}
        sourceTextLength={sourceText.length}
        t={t}
        onClose={closeOcrConfirm}
        onConfirm={() => {
          setOcrConfirmOpen(false)
          void runOcrClipboard()
        }}
      />

      {toastError && (
        <div
          role="alert"
          className="fixed bottom-4 left-1/2 z-[60] -translate-x-1/2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-600 shadow-lg"
        >
          {toastError}
        </div>
      )}
    </div>
  )
}
