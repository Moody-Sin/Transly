import { useCallback, useEffect, useRef, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import { commands } from '../bindings'
import { canRetryExecution, nextState, type TaskError, type TaskState } from './taskState'
import { applyIfCurrent } from './generation'
import { sanitizeCancelledStreamText, toFailureOutcome } from './outcome'

export { applyIfCurrent }

export interface RunnerSnapshot {
  state: TaskState
  text: string
  engine: string | null
  error: TaskError | null
  source: 'input' | 'selection' | 'clipboard' | null
  sourceText: string
  detectedLang?: string | null
  effectiveTargetLang?: string | null
  durationMs?: number | null
}

export interface RunOptions {
  source?: RunnerSnapshot['source']
  debounceMs?: number
  engine?: string
  targetLang?: string
  forceTargetLang?: boolean
}

export interface TaskRunner {
  snapshot: RunnerSnapshot
  run: (text: string, opts?: RunOptions) => void
  cancel: () => void
  retry: () => void
  reset: () => void
}

interface FloatRequest {
  text: string
  source: 'selection' | 'clipboard'
  request_id: number
}

const EMPTY: RunnerSnapshot = {
  state: 'idle',
  text: '',
  engine: null,
  error: null,
  source: null,
  sourceText: '',
  detectedLang: null,
  effectiveTargetLang: null,
}

export interface UseTaskRunnerOptions {
  isPinned?: boolean
}

export function useTaskRunner(
  engine: string,
  targetLang: string,
  options?: UseTaskRunnerOptions,
): TaskRunner {
  const [snapshot, setSnapshot] = useState<RunnerSnapshot>(EMPTY)
  const snapshotRef = useRef(snapshot)
  snapshotRef.current = snapshot

  const genRef = useRef(0)
  const lastRunRef = useRef<{ text: string; source: RunnerSnapshot['source'] } | null>(null)
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const seenFloatIdsRef = useRef<Set<number>>(new Set())

  const engineRef = useRef(engine)
  const langRef = useRef(targetLang)
  engineRef.current = engine
  langRef.current = targetLang

  // 仅浮窗订阅宿主广播的 float-translate 事件，避免与主窗口重复翻译划词/剪贴板文本
  const isFloatWindow = typeof window !== 'undefined' && window.location.hash === '#float'

  const clearDebounce = useCallback(() => {
    if (debounceRef.current) {
      clearTimeout(debounceRef.current)
      debounceRef.current = null
    }
  }, [])

  const execute = useCallback(
    async (text: string, source: RunnerSnapshot['source'], forceTargetLang?: boolean) => {
      const gen = ++genRef.current
      lastRunRef.current = { text, source }
      setSnapshot((s) => ({
        ...s,
        state: nextState(s.state, 'submit'),
        text: '',
        sourceText: text,
        detectedLang: null,
        effectiveTargetLang: null,
        durationMs: null,
        error: null,
      }))

      let effectiveTarget = langRef.current
      let detected: string | null = null
      try {
        const detectRes = await commands.detectTextLanguage(text)

        if (gen !== genRef.current) return

        if (detectRes.status === 'ok' && detectRes.data) {
          detected = detectRes.data
          if (!forceTargetLang) {
            const isTargetChinese =
              effectiveTarget === 'zh' ||
              effectiveTarget === 'zh-CN' ||
              effectiveTarget === 'zh-Hans' ||
              effectiveTarget === 'zh-TW'
            const isTargetEnglish =
              effectiveTarget === 'en' || effectiveTarget === 'en-US' || effectiveTarget === 'en-GB'

            if (isTargetChinese && detected === 'zh-CN') {
              effectiveTarget = 'en'
            } else if (isTargetEnglish && detected === 'en') {
              effectiveTarget = 'zh-CN'
            }
          }
        }
      } catch {
        // 语言探测失败即按默认目标语言继续
      }

      const currentEng = engineRef.current
      const isLlm = currentEng === 'openai' || currentEng === 'deepseek'
      const startTime = Date.now()

      const reqPromise =
        isLlm && !isFloatWindow
          ? commands
              .translateStream(gen, text, 'auto', effectiveTarget, currentEng)
              .catch(toFailureOutcome)
          : commands.translate(text, 'auto', effectiveTarget, currentEng).catch(toFailureOutcome)

      const res = await reqPromise
      const elapsed = Date.now() - startTime
      if (applyIfCurrent(gen, genRef.current, true) !== true) return

      if (res.status === 'ok') {
        setSnapshot({
          state: nextState('running', 'resolve'),
          text: res.data.text,
          engine: res.data.engine,
          error: null,
          source,
          sourceText: text,
          detectedLang: detected,
          effectiveTargetLang: effectiveTarget,
          durationMs: elapsed,
        })
      } else {
        setSnapshot({
          state: nextState('running', 'reject'),
          text: '',
          engine: null,
          error: {
            kind: res.error.kind,
            message: res.error.message,
            retryable: res.error.retryable,
          },
          source,
          sourceText: text,
          detectedLang: detected,
          effectiveTargetLang: effectiveTarget,
          durationMs: elapsed,
        })
      }
    },
    [isFloatWindow],
  )

  const run = useCallback(
    (text: string, opts?: RunOptions) => {
      // 切换引擎/目标语言后立刻重跑时 React state 尚未重渲染，须同步写入新值供紧接着的 execute 读取
      if (opts?.engine !== undefined) {
        engineRef.current = opts.engine
      }
      if (opts?.targetLang !== undefined) {
        langRef.current = opts.targetLang
      }

      // 必须在空串守卫前清防抖并取消在途任务，避免清空输入后旧任务结果回写
      clearDebounce()
      const oldTaskId = genRef.current
      genRef.current += 1
      commands.cancelStreamTask(oldTaskId).catch(() => {})

      if (!text.trim()) {
        setSnapshot(EMPTY)
        lastRunRef.current = null
        return
      }

      const source = opts?.source ?? 'input'
      const delay = opts?.debounceMs ?? 0
      const forceTargetLang = opts?.forceTargetLang
      if (delay > 0) {
        const gen = genRef.current
        debounceRef.current = setTimeout(() => {
          if (gen !== genRef.current) return
          void execute(text, source, forceTargetLang)
        }, delay)
      } else {
        void execute(text, source, forceTargetLang)
      }
    },
    [clearDebounce, execute],
  )

  const cancel = useCallback(() => {
    clearDebounce()
    const activeTaskId = genRef.current
    genRef.current += 1
    commands.cancelStreamTask(activeTaskId).catch(() => {})
    setSnapshot((s) =>
      s.state === 'running'
        ? {
            ...s,
            state: nextState(s.state, 'cancel'),
            text: sanitizeCancelledStreamText(s.text),
          }
        : s,
    )
  }, [clearDebounce])

  const reset = useCallback(() => {
    clearDebounce()
    const activeTaskId = genRef.current
    genRef.current += 1
    commands.cancelStreamTask(activeTaskId).catch(() => {})
    setSnapshot(EMPTY)
    lastRunRef.current = null
  }, [clearDebounce])

  const retry = useCallback(() => {
    const last = lastRunRef.current
    if (!last) {
      console.warn('[Transly] 重试被忽略：尚无历史请求')
      return
    }
    if (!canRetryExecution(snapshotRef.current.state, snapshotRef.current.error, true)) return
    void execute(last.text, last.source)
  }, [execute])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    listen<{ task_id: number; chunk: string }>('translate-stream-chunk', (event) => {
      const payload = event.payload
      if (!payload || payload.task_id !== genRef.current) return
      setSnapshot((s) => {
        if (s.state !== 'running') return s
        return {
          ...s,
          text: s.text + payload.chunk,
        }
      })
    })
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch((err) => {
        console.warn('[Transly] translate-stream-chunk 事件订阅失败：', err)
      })

    return () => {
      disposed = true
      if (unlisten) unlisten()
    }
  }, [])

  // 浮窗首次显示前 WebView JS 尚未就绪，宿主 emit 的事件会丢失，需循环排空宿主暂存队列
  useEffect(() => {
    if (!isFloatWindow) return
    let unlisten: (() => void) | undefined
    let disposed = false
    const handle = (payload: FloatRequest | null) => {
      if (!payload?.text?.trim()) return
      if (seenFloatIdsRef.current.has(payload.request_id)) return
      seenFloatIdsRef.current.add(payload.request_id)
      if (seenFloatIdsRef.current.size > 200) {
        const kept = Array.from(seenFloatIdsRef.current).slice(-100)
        seenFloatIdsRef.current = new Set(kept)
      }
      run(payload.text, { source: payload.source })
    }
    listen<FloatRequest>('float-translate', (event) => handle(event.payload))
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch((err) => {
        console.warn('[Transly] float-translate 事件订阅失败：', err)
      })
    void (async () => {
      try {
        for (;;) {
          const res = await commands.takePendingFloatRequest()
          if (res.status !== 'ok' || !res.data.has_request) break
          handle({
            text: res.data.text,
            source: res.data.source as FloatRequest['source'],
            request_id: res.data.request_id,
          })
        }
      } catch (err) {
        console.warn('[Transly] 拉取待处理浮窗请求失败：', err)
      }
    })()
    return () => {
      disposed = true
      if (unlisten) unlisten()
    }
  }, [run, isFloatWindow])

  useEffect(
    () => () => {
      genRef.current += 1
    },
    [],
  )

  // 仅浮窗需要设置粘滞态；主窗口失焦不隐藏，误调会把浮窗永久钉住
  const isPinned = Boolean(options?.isPinned)
  const needsSticky =
    isFloatWindow && (isPinned || snapshot.state === 'running' || snapshot.error !== null)
  useEffect(() => {
    if (!isFloatWindow) return
    commands.setFloatSticky(needsSticky).catch((err) => {
      console.warn('[Transly] 设置浮窗粘滞失败：', err)
    })
  }, [needsSticky, isFloatWindow])

  return { snapshot, run, cancel, retry, reset }
}
