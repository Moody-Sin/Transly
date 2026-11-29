import { useCallback, useEffect, useRef, useState } from 'react'

export interface TransientMessage<T> {
  value: T
  error: boolean
  set: (next: T, options?: { error?: boolean; clearAfterMs?: number }) => void
}

export function useTransientMessage<T>(initial: T): TransientMessage<T> {
  const [value, setValue] = useState<T>(initial)
  const [error, setError] = useState(false)
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  const clearTimer = useCallback(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current)
      timerRef.current = null
    }
  }, [])

  const set = useCallback(
    (next: T, options?: { error?: boolean; clearAfterMs?: number }) => {
      clearTimer()
      setValue(next)
      setError(options?.error ?? false)
      const delay = options?.clearAfterMs
      if (delay !== undefined && delay > 0) {
        timerRef.current = setTimeout(() => {
          timerRef.current = null
          setValue(initial)
          setError(false)
        }, delay)
      }
    },
    [clearTimer, initial],
  )

  useEffect(() => clearTimer, [clearTimer])

  return { value, error, set }
}
