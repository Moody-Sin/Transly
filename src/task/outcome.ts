import type { TaskError } from './taskState.ts'

export type TranslateFailure = { status: 'error'; error: TaskError }

export function toFailureOutcome(err: unknown): TranslateFailure {
  return {
    status: 'error',
    error: {
      kind: 'internal',
      message: err instanceof Error ? err.message : String(err),
      retryable: true,
    },
  }
}

export function sanitizeCancelledStreamText(text: string): string {
  if (!text) return ''
  return text.replace(/⟦\s*TRANSLY_CODE_\d+\s*⟧/g, '[代码]').replace(/⟦\s*TRANSLY_CODE_[^⟧]*$/g, '')
}
