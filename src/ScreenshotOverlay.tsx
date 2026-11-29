import { useEffect, useMemo, useRef, useState } from 'react'
import {
  commands,
  type OcrBlockDto,
  type OcrErrorDto,
  type ScreenshotBlockResultDto,
  type ScreenshotSessionDto,
} from './bindings'
import { getTranslation, Locale } from './i18n'
import {
  parseLocalePreference,
  parseThemePreference,
  parseEnginePreference,
  parseTargetLanguagePreference,
  LOCALE_STORAGE_KEY,
} from './utils/prefs'
import {
  computeFloatingToolbarPosition,
  fitFontSize,
  pct,
  toPercentStyle,
} from './utils/screenshotLayout'

const MIN_SELECTION_PX = 8

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

type Point = { x: number; y: number }

// tauri-specta 将 Rust f32 映射为 number | null，此处用非空 number 便于本地计算并兼容 NormRect
type Selection = { x: number; y: number; w: number; h: number }

export default function ScreenshotOverlay() {
  const [locale, setLocale] = useState<Locale>(() =>
    parseLocalePreference(localStorage.getItem(LOCALE_STORAGE_KEY)),
  )
  const t = getTranslation(locale)

  // 后端 OcrErrorDto.message 为硬编码中文，渲染时须按 t.ocrError[kind] 重新映射
  const formatOcrError = (err: OcrErrorDto | string) =>
    typeof err === 'string' ? err : t.ocrError[err.kind] || err.message

  const renderError = (err: OverlayError | string): string => {
    if (typeof err === 'string') return err
    if (err.source === 'ocr') return formatOcrError(err.dto)
    return err.message
  }

  const [session, setSession] = useState<ScreenshotSessionDto | null>(null)
  type OverlayError = { source: 'ocr'; dto: OcrErrorDto } | { source: 'translate'; message: string }
  const [error, setError] = useState<OverlayError | string | null>(null)
  const [anchor, setAnchor] = useState<Point | null>(null)
  const [pointer, setPointer] = useState<Point | null>(null)
  const [blocks, setBlocks] = useState<OcrBlockDto[]>([])
  const [busy, setBusy] = useState(false)
  const [showTranslation, setShowTranslation] = useState(true)
  const [closed, setClosed] = useState(false)
  const dragging = useRef(false)

  const [targetLang, setTargetLang] = useState<string>(() =>
    parseTargetLanguagePreference(localStorage.getItem('transly_main_target_lang')),
  )
  const [engine, setEngine] = useState<string>(() =>
    parseEnginePreference(localStorage.getItem('transly_main_engine')),
  )
  const [results, setResults] = useState<Map<number, ScreenshotBlockResultDto>>(new Map())
  const [translating, setTranslating] = useState(false)
  const [copyState, setCopyState] = useState<'idle' | 'ok' | 'fail'>('idle')
  const [copiedBlockIndex, setCopiedBlockIndex] = useState<number | null>(null)
  const translateGen = useRef(0)

  const copyBlock = (content: string, index: number) => {
    const clean = content.trim()
    if (!clean) return
    navigator.clipboard
      .writeText(clean)
      .then(() => {
        setCopiedBlockIndex(index)
        setTimeout(() => setCopiedBlockIndex(null), 1500)
      })
      .catch(() => {})
  }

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
      document.documentElement.classList.toggle('dark', isDark)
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

  // 后端 getScreenshotSession 为幂等读，可安全承受 React.StrictMode 双次挂载
  useEffect(() => {
    let alive = true
    commands
      .getScreenshotSession()
      .then((res) => {
        if (!alive) return
        if (res.status === 'ok') {
          setSession(res.data)
          setTargetLang(res.data.target_lang)
          setEngine(res.data.engine)
        } else {
          setError({ source: 'ocr', dto: res.error })
        }
      })
      .catch((e: unknown) => {
        if (alive) setError(e instanceof Error ? e.message : String(e))
      })
    return () => {
      alive = false
    }
  }, [])

  const cancel = () => {
    setClosed(true)
    commands.cancelScreenshotTranslation().catch(() => {})
  }

  const reselect = () => {
    setAnchor(null)
    setPointer(null)
    setBlocks([])
    setResults(new Map())
    setError(null)
  }

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        setClosed(true)
        commands.cancelScreenshotTranslation().catch(() => {})
      } else if (e.key === ' ' || e.code === 'Space') {
        const tag = (e.target as HTMLElement | null)?.tagName
        if (tag !== 'SELECT' && tag !== 'INPUT' && blocks.length > 0) {
          e.preventDefault()
          setShowTranslation((v) => !v)
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [blocks.length])

  const toNormalized = (e: React.PointerEvent): Point => ({
    x: clamp01(e.clientX / window.innerWidth),
    y: clamp01(e.clientY / window.innerHeight),
  })

  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button === 2) {
      cancel()
      return
    }
    if (busy || e.button !== 0) return
    const point = toNormalized(e)
    dragging.current = true
    setError(null)
    setAnchor(point)
    setPointer(point)
    e.currentTarget.setPointerCapture(e.pointerId)
  }

  const onPointerMove = (e: React.PointerEvent) => {
    if (!dragging.current) return
    setPointer(toNormalized(e))
  }

  const onPointerUp = (e: React.PointerEvent) => {
    if (!dragging.current) return
    dragging.current = false
    const from = anchor
    const to = toNormalized(e)
    if (!from) return

    const rect: Selection = {
      x: Math.min(from.x, to.x),
      y: Math.min(from.y, to.y),
      w: Math.abs(to.x - from.x),
      h: Math.abs(to.y - from.y),
    }
    setPointer(to)

    const physicalWidth = rect.w * (session?.image_width ?? 0)
    const physicalHeight = rect.h * (session?.image_height ?? 0)
    if (physicalWidth < MIN_SELECTION_PX || physicalHeight < MIN_SELECTION_PX) {
      setAnchor(null)
      setPointer(null)
      return
    }

    void submit(rect)
  }

  const submit = async (rect: Selection) => {
    if (!session) return
    setBusy(true)
    setError(null)
    setBlocks([])
    setResults(new Map())
    try {
      const res = await commands.recognizeScreenshotSelection(rect, session.generation, targetLang)
      if (res.status === 'error') {
        setError({ source: 'ocr', dto: res.error })
        return
      }
      setBlocks(res.data)
      if (res.data.length > 0) {
        await translate(res.data, targetLang, engine)
      }
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const translate = async (target: OcrBlockDto[], lang: string, eng: string, only?: number[]) => {
    if (!session || target.length === 0) return
    const mine = ++translateGen.current
    setTranslating(true)
    setError(null)
    try {
      const subset = only ? target.filter((b) => only.includes(b.index)) : target
      const res = await commands.translateScreenshotBlocks(
        subset.map((b) => b.text),
        lang,
        eng,
        session.generation,
      )
      if (mine !== translateGen.current) return
      if (res.status === 'error') {
        const errMap = t.error as Record<string, string>
        setError({ source: 'translate', message: errMap[res.error.kind] || res.error.message })
        return
      }
      // 部分失败或重试占位会让下标与块顺序脱钩，须按 block.index 回填
      setResults((prev) => {
        const next = new Map(prev)
        subset.forEach((b, i) => {
          const r = res.data[i]
          if (r) next.set(b.index, { ...r, index: b.index })
        })
        return next
      })
    } catch (e: unknown) {
      if (mine === translateGen.current) {
        setError(e instanceof Error ? e.message : String(e))
      }
    } finally {
      if (mine === translateGen.current) setTranslating(false)
    }
  }

  const getSelectedText = () =>
    blocks
      .map((b) => {
        if (!showTranslation) return b.text
        const r = results.get(b.index)
        return r && !r.failed && r.text ? r.text : b.text
      })
      .filter((text) => text.trim().length > 0)
      .join('\n')

  const selection: Selection | null =
    anchor && pointer
      ? {
          x: Math.min(anchor.x, pointer.x),
          y: Math.min(anchor.y, pointer.y),
          w: Math.abs(pointer.x - anchor.x),
          h: Math.abs(pointer.y - anchor.y),
        }
      : null

  const toolbarPos =
    selection && selection.w > 0 && selection.h > 0
      ? computeFloatingToolbarPosition(
          {
            x: selection.x * window.innerWidth,
            y: selection.y * window.innerHeight,
            w: selection.w * window.innerWidth,
            h: selection.h * window.innerHeight,
          },
          { width: window.innerWidth, height: window.innerHeight },
          { width: 520, height: 42 },
          8,
          8,
        )
      : null

  const blockFontSizes = useMemo(() => {
    const map = new Map<number, number>()
    for (const block of blocks) {
      const r = results.get(block.index)
      const text = r && !r.failed ? r.text : block.text
      const boxPx = {
        w: (block.w ?? 0) * window.innerWidth,
        h: (block.h ?? 0) * window.innerHeight,
      }
      map.set(block.index, fitFontSize(text, boxPx, { maxPx: 22, minPx: 9 }) ?? 9)
    }
    return map
  }, [blocks, results])

  if (closed) return null

  const physicalWidth = selection ? Math.round(selection.w * (session?.image_width ?? 0)) : 0
  const physicalHeight = selection ? Math.round(selection.h * (session?.image_height ?? 0)) : 0
  // 避免顶边选区的尺寸提示条被外层 overflow-hidden 裁出视口
  const sizeHintBelowTop = selection != null && selection.y * window.innerHeight < 32

  return (
    <div
      data-testid="shot-surface"
      role="application"
      aria-label={t.screenshot.title}
      className="fixed inset-0 cursor-crosshair touch-none select-none overflow-hidden bg-slate-950"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={() => {
        dragging.current = false
      }}
      onContextMenu={(e) => {
        e.preventDefault()
        cancel()
      }}
    >
      {session && (
        <img
          data-testid="shot-frame"
          src={session.image_url}
          alt=""
          draggable={false}
          className="pointer-events-none absolute inset-0 h-full w-full object-fill select-none"
        />
      )}

      {selection && (
        <div
          data-testid="shot-selection"
          className="pointer-events-none absolute border border-indigo-400 shadow-[0_0_0_100vmax_rgba(15,23,42,0.45)]"
          style={{
            left: pct(selection.x),
            top: pct(selection.y),
            width: pct(selection.w),
            height: pct(selection.h),
          }}
        >
          {[
            '-left-[3px] -top-[3px]',
            '-right-[3px] -top-[3px]',
            '-bottom-[3px] -left-[3px]',
            '-bottom-[3px] -right-[3px]',
          ].map((position) => (
            <span key={position} className={`absolute h-1.5 w-1.5 bg-indigo-400 ${position}`} />
          ))}
        </div>
      )}

      {showTranslation &&
        blocks.map((block) => {
          const r = results.get(block.index)
          const failed = r?.failed === true
          const text = r && !r.failed ? r.text : block.text
          const fontSize = blockFontSizes.get(block.index) ?? 9
          return (
            <div
              key={block.index}
              data-testid="shot-block"
              data-failed={failed ? 'true' : 'false'}
              className={`group absolute break-words select-text cursor-text overflow-hidden rounded px-1 py-0.5 text-left leading-tight transition-[box-shadow,background-color] hover:overflow-visible hover:z-30 hover:!h-auto hover:shadow-lg hover:ring-1 hover:ring-indigo-400/50 ${
                failed
                  ? 'border border-rose-400 bg-rose-50/95 text-rose-700 dark:bg-rose-950/90 dark:text-rose-300'
                  : 'border border-slate-200/90 bg-white/95 text-slate-900 shadow-sm dark:border-slate-700/90 dark:bg-slate-800/95 dark:text-slate-100'
              }`}
              style={{
                ...toPercentStyle({
                  x: block.x ?? 0,
                  y: block.y ?? 0,
                  w: block.w ?? 0,
                  h: block.h ?? 0,
                }),
                minHeight: pct(block.h ?? 0),
                fontSize: `${fontSize}px`,
              }}
              onPointerDown={(e) => {
                if (e.button === 2) {
                  cancel()
                  return
                }
                e.stopPropagation()
              }}
              onDoubleClick={(e) => {
                e.stopPropagation()
                copyBlock(text, block.index)
              }}
              title={failed ? (r?.error_message ?? t.screenshot.translateFailed) : text}
            >
              {text}
              {copiedBlockIndex === block.index && (
                <span className="pointer-events-none absolute right-0.5 top-0.5 rounded bg-emerald-600 px-1 py-0.5 text-[9px] font-medium text-white shadow">
                  {t.translation.copied}
                </span>
              )}
              {!failed && (
                <button
                  type="button"
                  aria-label={t.translation.copy}
                  className="pointer-events-auto ml-1 inline-flex items-center opacity-0 group-hover:opacity-100 transition-opacity rounded bg-slate-200/80 hover:bg-slate-300 px-1 py-0.5 text-[9px] text-slate-700 dark:bg-slate-700 dark:text-slate-200 dark:hover:bg-slate-600"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation()
                    copyBlock(text, block.index)
                  }}
                  title={t.translation.copy}
                >
                  {t.translation.copy}
                </button>
              )}
              {failed && (
                <button
                  type="button"
                  data-testid="shot-block-retry"
                  className="pointer-events-auto ml-1 rounded bg-rose-200 dark:bg-rose-900/60 px-1 text-[10px] font-medium text-rose-800 dark:text-rose-200 hover:bg-rose-300 dark:hover:bg-rose-800/60"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation()
                    void translate(blocks, targetLang, engine, [block.index])
                  }}
                >
                  {t.task.btnRetry}
                </button>
              )}
            </div>
          )
        })}

      {selection && physicalWidth > 0 && (
        <div
          data-testid="shot-size"
          className="absolute rounded bg-slate-900/80 px-1.5 py-0.5 text-[11px] text-slate-100"
          style={{
            left: pct(selection.x),
            top: sizeHintBelowTop
              ? `calc(${pct(selection.y)} + 0.375rem)`
              : `calc(${pct(selection.y)} - 1.6rem)`,
          }}
        >
          {t.screenshot.sizeHint
            .replace('{w}', String(physicalWidth))
            .replace('{h}', String(physicalHeight))}
        </div>
      )}

      {blocks.length === 0 && !busy && !translating && (
        <div
          data-testid="shot-initial-bar"
          className="absolute left-1/2 top-3 flex -translate-x-1/2 items-center gap-3 rounded-lg border border-slate-200/90 bg-white/95 px-3.5 py-1.5 text-xs text-slate-800 shadow-xl backdrop-blur-sm dark:border-slate-700/90 dark:bg-slate-900/95 dark:text-slate-100"
          onPointerDown={(e) => e.stopPropagation()}
        >
          <span className="font-medium text-slate-700 dark:text-slate-200">
            {t.screenshot.title}
          </span>
          <button
            type="button"
            className="rounded bg-slate-100 px-2 py-0.5 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
            onClick={cancel}
          >
            {t.screenshot.cancel}
          </button>
        </div>
      )}

      {(blocks.length > 0 || busy || translating) && (
        <div
          data-testid="shot-toolbar"
          className="absolute z-40 flex items-center gap-2 rounded-lg border border-slate-200/90 bg-white/95 px-3 py-1.5 text-xs text-slate-800 shadow-xl backdrop-blur-sm transition-all duration-150 max-w-[calc(100vw-16px)] overflow-x-auto whitespace-nowrap dark:border-slate-700/90 dark:bg-slate-900/95 dark:text-slate-100"
          style={
            toolbarPos
              ? { left: `${toolbarPos.left}px`, top: `${toolbarPos.top}px` }
              : { left: '50%', top: '0.75rem', transform: 'translateX(-50%)' }
          }
          onPointerDown={(e) => e.stopPropagation()}
        >
          {busy || translating ? (
            <span
              role="status"
              aria-live="polite"
              className="flex items-center gap-1.5 font-medium text-indigo-600 dark:text-indigo-400"
            >
              <span className="inline-block h-2.5 w-2.5 animate-spin rounded-full border-2 border-indigo-600 border-t-transparent dark:border-indigo-400" />
              {busy ? t.screenshot.recognizing : t.screenshot.translating}
            </span>
          ) : (
            <>
              <select
                data-testid="shot-engine"
                aria-label={t.translation.engineSelect}
                value={engine}
                onChange={(e) => {
                  const next = e.target.value
                  setEngine(next)
                  void translate(blocks, targetLang, next)
                }}
                className="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 text-[11px] text-slate-700 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
              >
                <option value="google">{t.translation.engineGoogle}</option>
                <option value="offline">{t.translation.engineOffline}</option>
                <option value="deepl">{t.translation.engineDeepl}</option>
                <option value="deepseek">{t.translation.engineDeepseek}</option>
                <option value="openai">{t.translation.engineOpenai}</option>
              </select>
              <select
                data-testid="shot-lang"
                aria-label={t.app.switchLanguage}
                value={targetLang}
                onChange={(e) => {
                  const next = e.target.value
                  setTargetLang(next)
                  void translate(blocks, next, engine)
                }}
                className="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 text-[11px] text-slate-700 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
              >
                <option value="zh-CN">{t.languages['zh-CN']}</option>
                <option value="en">{t.languages.en}</option>
                <option value="ja">{t.languages.ja}</option>
                <option value="ko">{t.languages.ko}</option>
                <option value="fr">{t.languages.fr}</option>
                <option value="de">{t.languages.de}</option>
              </select>
              <button
                type="button"
                data-testid="shot-reselect"
                className="rounded bg-slate-100 px-2 py-0.5 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
                onClick={reselect}
                title={t.screenshot.reselect}
              >
                {t.screenshot.reselect}
              </button>
              <button
                type="button"
                data-testid="shot-copy"
                className="rounded bg-slate-100 px-2 py-0.5 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
                onClick={() => {
                  const text = getSelectedText()
                  navigator.clipboard
                    .writeText(text)
                    .then(() => {
                      setCopyState('ok')
                      setTimeout(() => setCopyState('idle'), 1500)
                    })
                    .catch(() => {
                      setCopyState('fail')
                      setTimeout(() => setCopyState('idle'), 1500)
                    })
                }}
              >
                {copyState === 'ok' ? t.translation.copied : t.translation.copy}
              </button>
              <button
                type="button"
                data-testid="shot-to-main"
                className="rounded bg-slate-100 px-2 py-0.5 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
                onClick={() => {
                  const text = getSelectedText()
                  commands.pushScreenshotTextToMain(text).catch(() => {})
                }}
              >
                {t.screenshot.sendToMain}
              </button>
              <button
                type="button"
                aria-label={
                  showTranslation ? t.screenshot.showOriginal : t.screenshot.showTranslation
                }
                className="flex items-center gap-1 rounded bg-indigo-50 px-2 py-0.5 font-medium text-indigo-700 hover:bg-indigo-100 dark:bg-indigo-950 dark:text-indigo-300"
                onClick={() => setShowTranslation((v) => !v)}
                title={t.screenshot.spaceTip}
              >
                <span>
                  {showTranslation ? t.screenshot.showOriginal : t.screenshot.showTranslation}
                </span>
                <kbd className="rounded bg-indigo-200/60 px-1 font-mono text-[9px] text-indigo-800 dark:bg-indigo-900/60 dark:text-indigo-200">
                  Space
                </kbd>
              </button>
            </>
          )}
          <button
            type="button"
            className="rounded bg-slate-100 px-2 py-0.5 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
            onClick={cancel}
          >
            {t.screenshot.cancel}
          </button>
        </div>
      )}

      {error && (
        <div
          data-testid="shot-error"
          role="alert"
          className="absolute bottom-4 left-1/2 -translate-x-1/2 flex items-center gap-2 rounded bg-rose-600/95 px-3 py-1.5 text-xs text-white shadow-lg"
          onPointerDown={(e) => e.stopPropagation()}
        >
          <span>{renderError(error)}</span>
          <button
            type="button"
            className="ml-1 text-white/80 hover:text-white"
            onClick={() => setError(null)}
          >
            ✕
          </button>
        </div>
      )}
    </div>
  )
}
