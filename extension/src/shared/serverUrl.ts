export const DEFAULT_LOCAL_SERVER_URL = 'http://127.0.0.1:39281'

// 安全不变性：仅允许本地回环 HTTP 地址，防止 Bearer Token 外泄至远程主机
export function normalizeLoopbackServerUrl(urlStr: string | null | undefined): string | null {
  if (!urlStr || typeof urlStr !== 'string') return null
  const trimmed = urlStr.trim()
  if (!trimmed) return null

  try {
    const parsed = new URL(trimmed)
    if (parsed.protocol !== 'http:') {
      return null
    }

    const host = parsed.hostname.toLowerCase()
    if (host !== '127.0.0.1' && host !== 'localhost' && host !== '::1' && host !== '[::1]') {
      return null
    }

    const port = parsed.port ? `:${parsed.port}` : ''
    return `${parsed.protocol}//${parsed.hostname}${port}`
  } catch {
    return null
  }
}

export function normalizeServerPort(port: unknown): number | null {
  if (typeof port === 'number' && Number.isInteger(port) && port >= 1 && port <= 65535) {
    return port
  }
  if (typeof port === 'string') {
    const trimmed = port.trim()
    if (/^\d+$/.test(trimmed)) {
      const num = parseInt(trimmed, 10)
      if (num >= 1 && num <= 65535) {
        return num
      }
    }
  }
  return null
}
