import { useState, useEffect, useRef } from 'react'
import { Languages, Copy, Check, Volume2, Pin, PinOff } from 'lucide-react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { commands } from './bindings'
import { getTranslation, Locale } from './i18n'
import { useTaskRunner } from './task/useTaskRunner'
import { canRetry } from './task/taskState'
import { speakText, stopSpeaking } from './utils/speech'
import {
  parseLocalePreference,
  parseThemePreference,
  parseEnginePreference,
  parseTargetLanguagePreference,
  LOCALE_STORAGE_KEY,
} from './utils/prefs'

export default function FloatWindow() {
  const [locale, setLocale] = useState<Locale>(() =>
    parseLocalePreference(localStorage.getItem(LOCALE_STORAGE_KEY)),
  )
  const t = getTranslation(locale)
  const [targetLang, setTargetLang] = useState<string>(() =>
    parseTargetLanguagePreference(localStorage.getItem('transly_main_target_lang')),
  )
  const [engine, setEngine] = useState<string>(() =>
    parseEnginePreference(localStorage.getItem('transly_main_engine')),
  )
  const [copied, setCopied] = useState(false)
  const [isSpeaking, setIsSpeaking] = useState(false)
  const [copyError, setCopyError] = useState<string | null>(null)
  const [isFloatPinned, setIsFloatPinned] = useState(false)

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key !== LOCALE_STORAGE_KEY) return
      setLocale(parseLocalePreference(e.newValue))
    }
    window.addEventListener('storage', onStorage)
    return () => window.removeEventListener('storage', onStorage)
  }, [])

  useEffect(() => {
    const syncTheme = () => {
      const theme = parseThemePreference(localStorage.getItem('transly_theme'))
      const isDark =
        theme === 'dark' ||
        (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
      if (isDark) {
        document.documentElement.classList.add('dark')
      } else {
        document.documentElement.classList.remove('dark')
      }
    }
    syncTheme()
    const mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
    mediaQuery.addEventListener('change', syncTheme)
    window.addEventListener('storage', syncTheme)
    return () => {
      mediaQuery.removeEventListener('change', syncTheme)
      window.removeEventListener('storage', syncTheme)
    }
  }, [])

  useEffect(() => () => stopSpeaking(), [])

  useEffect(() => {
    let cancelled = false
    commands
      .getPreferredReplaceEngine()
      .then((res) => {
        if (!cancelled && res.status === 'ok' && res.data) {
          setEngine(res.data)
        }
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  const runner = useTaskRunner(engine, targetLang, { isPinned: isFloatPinned })
  // runner 每次渲染重建，用 ref 取最新快照避免流式期间每个 chunk 重绑监听
  const runnerRef = useRef(runner)
  runnerRef.current = runner
  const { state, text: translatedText, error } = runner.snapshot
  const isTranslating = state === 'running'

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        getCurrentWindow()
          .hide()
          .catch((err) => console.warn('[Transly] 隐藏浮窗失败：', err))
      } else if ((e.ctrlKey || e.metaKey) && (e.key === 's' || e.key === 'S')) {
        e.preventDefault()
        const currentActive = runnerRef.current.snapshot.effectiveTargetLang || targetLang
        const nextLang =
          currentActive === 'zh-CN' || currentActive.startsWith('zh') ? 'en' : 'zh-CN'
        setTargetLang(nextLang)
        if (runnerRef.current.snapshot.sourceText) {
          runnerRef.current.run(runnerRef.current.snapshot.sourceText, {
            targetLang: nextLang,
            forceTargetLang: true,
          })
        }
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [targetLang])

  const showNetworkEngineHint =
    error?.kind === 'network' && (engine === 'google' || engine === 'google_web')

  const handleCopy = () => {
    if (!translatedText) return
    navigator.clipboard
      .writeText(translatedText)
      .then(() => {
        setCopyError(null)
        setCopied(true)
        setTimeout(() => setCopied(false), 2000)
      })
      .catch((e: unknown) => {
        setCopyError(e instanceof Error && e.message ? e.message : t.translation.copyFailed)
        setTimeout(() => setCopyError(null), 2500)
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

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden rounded-xl border border-indigo-100 dark:border-slate-800 bg-white/95 dark:bg-slate-900/95 p-3.5 shadow-2xl backdrop-blur-md select-none text-slate-800 dark:text-slate-100">
      <div
        data-tauri-drag-region
        className="flex cursor-move items-center justify-between border-b border-slate-100 dark:border-slate-800 pb-2"
      >
        <div data-tauri-drag-region className="flex items-center gap-1.5">
          <Languages className="h-4 w-4 text-indigo-600 dark:text-indigo-400" />
          <span
            data-tauri-drag-region
            className="text-xs font-semibold text-slate-800 dark:text-slate-200"
          >
            {t.float.title}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={() => {
              const next = !isFloatPinned
              setIsFloatPinned(next)
              commands.setFloatSticky(next).catch(() => {})
            }}
            className={`rounded p-1 transition-colors ${
              isFloatPinned
                ? 'bg-indigo-100 dark:bg-indigo-950 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-200 dark:hover:bg-indigo-900'
                : 'text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-600 dark:hover:text-slate-300'
            }`}
            title={isFloatPinned ? t.float.unpin : t.float.pin}
          >
            {isFloatPinned ? <PinOff className="h-3.5 w-3.5" /> : <Pin className="h-3.5 w-3.5" />}
          </button>
          {isTranslating && (
            <button
              onClick={runner.cancel}
              className="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
            >
              {t.task.btnCancel}
            </button>
          )}
          <select
            value={engine}
            onChange={(e) => {
              const newEng = e.target.value
              setEngine(newEng)
              if (runner.snapshot.sourceText) {
                // React state 更新异步，须同步传入新引擎
                runner.run(runner.snapshot.sourceText, { engine: newEng })
              }
            }}
            className="rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-700 dark:text-slate-200 outline-none"
          >
            <option value="google">{t.translation.engineGoogle}</option>
            <option value="offline">{t.translation.engineOffline}</option>
            <option value="deepl">{t.translation.engineDeepl}</option>
            <option value="deepseek">{t.translation.engineDeepseek}</option>
            <option value="openai">{t.translation.engineOpenai}</option>
          </select>
          <select
            value={targetLang}
            onChange={(e) => {
              const newLang = e.target.value
              setTargetLang(newLang)
              if (runner.snapshot.sourceText) {
                runner.run(runner.snapshot.sourceText, {
                  targetLang: newLang,
                  forceTargetLang: true,
                })
              }
            }}
            className="rounded border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-700 dark:text-slate-200 outline-none"
          >
            <option value="zh-CN">{t.languages['zh-CN']}</option>
            <option value="en">{t.languages.en}</option>
            <option value="ja">{t.languages.ja}</option>
            <option value="ko">{t.languages.ko}</option>
            <option value="fr">{t.languages.fr}</option>
            <option value="de">{t.languages.de}</option>
          </select>
        </div>
      </div>

      <div className="my-2 flex-1 overflow-auto rounded-lg bg-slate-50/70 dark:bg-slate-800/70 p-2 text-xs leading-relaxed text-slate-800 dark:text-slate-200 border border-slate-100 dark:border-slate-800">
        {isTranslating ? (
          <span className="text-slate-400 animate-pulse">{t.float.translating}</span>
        ) : error ? (
          <div className="flex flex-col gap-1">
            <span className="text-rose-500">{t.error[error.kind]}</span>
            {canRetry(state, error) && (
              <button
                onClick={runner.retry}
                className="self-start rounded bg-rose-50 dark:bg-rose-950/50 px-2 py-0.5 text-[11px] font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-100 dark:hover:bg-rose-900/50 border border-rose-200 dark:border-rose-900/60"
              >
                {t.task.btnRetry}
              </button>
            )}
            {showNetworkEngineHint && (
              <span className="text-[10px] leading-snug text-amber-600">
                {t.error.networkHintGoogle}
              </span>
            )}
          </div>
        ) : (
          translatedText || <span className="text-slate-400">{t.float.placeholder}</span>
        )}
      </div>

      <div className="flex items-center justify-between pt-1">
        <span
          className={`text-[10px] truncate max-w-[200px] ${copyError ? 'text-rose-500' : 'text-slate-400'}`}
        >
          {copyError
            ? copyError
            : state === 'cancelled'
              ? t.task.cancelled
              : runner.snapshot.sourceText
                ? `“${runner.snapshot.sourceText.slice(0, 24)}...”${runner.snapshot.durationMs != null && runner.snapshot.durationMs > 0 ? ` (${(runner.snapshot.durationMs / 1000).toFixed(1)}s)` : ''}`
                : t.float.autoHideNotice}
        </span>
        {translatedText && (
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => handleSpeak(translatedText, targetLang)}
              className={`flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors ${
                isSpeaking
                  ? 'border border-indigo-500 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-600 dark:text-indigo-400'
                  : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700'
              }`}
              title={isSpeaking ? t.translation.stopSpeak : t.translation.speak}
            >
              <Volume2
                className={`h-3 w-3 ${isSpeaking ? 'animate-pulse text-indigo-600 dark:text-indigo-400' : ''}`}
              />
              <span>{isSpeaking ? t.translation.speaking : t.translation.speak}</span>
            </button>
            <button
              onClick={handleCopy}
              className="flex items-center gap-1 rounded bg-indigo-50 dark:bg-indigo-950/60 px-2 py-0.5 text-[11px] font-medium text-indigo-600 dark:text-indigo-400 hover:bg-indigo-100 dark:hover:bg-indigo-900/60 transition-colors"
            >
              {copied ? (
                <Check className="h-3 w-3 text-emerald-600" />
              ) : (
                <Copy className="h-3 w-3" />
              )}
              <span>{copied ? t.translation.copied : t.translation.copy}</span>
            </button>
          </div>
        )}
      </div>
    </div>
  )
}
