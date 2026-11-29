export function applyIfCurrent<T>(gen: number, current: number, value: T): T | null {
  return gen === current ? value : null
}
