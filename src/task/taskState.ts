// 仅作类型导入以在类型剥离时擦除，避免 node:test 运行时加载依赖 @tauri-apps/api 的 bindings 模块。
import type { ErrorKind } from '../bindings'
export type { ErrorKind }
export type TaskState = 'idle' | 'running' | 'succeeded' | 'failed' | 'cancelled'

export interface TaskError {
  kind: ErrorKind
  message: string
  retryable: boolean
}

const TERMINAL: ReadonlySet<TaskState> = new Set<TaskState>(['succeeded', 'failed', 'cancelled'])

export function isTerminal(state: TaskState): boolean {
  return TERMINAL.has(state)
}

export function canRetry(state: TaskState, error: TaskError | null): boolean {
  return state === 'failed' && error?.retryable === true
}

export function canRetryExecution(
  state: TaskState,
  error: TaskError | null,
  hasLastRun: boolean,
): boolean {
  return hasLastRun && canRetry(state, error)
}

export function nextState(
  current: TaskState,
  event: 'submit' | 'resolve' | 'reject' | 'cancel' | 'reset',
): TaskState {
  switch (event) {
    case 'submit':
      return 'running'
    case 'resolve':
      return 'succeeded'
    case 'reject':
      return 'failed'
    case 'cancel':
      return isTerminal(current) ? current : 'cancelled'
    case 'reset':
      return 'idle'
  }
}
