import type { DocumentFormat } from '../bindings'

export function detectDocumentFormat(filename: string): DocumentFormat | null {
  const lower = filename.trim().toLowerCase()
  if (lower.endsWith('.txt')) {
    return 'txt'
  }
  if (lower.endsWith('.md') || lower.endsWith('.markdown')) {
    return 'md'
  }
  if (lower.endsWith('.srt')) {
    return 'srt'
  }
  if (lower.endsWith('.json')) {
    return 'json'
  }
  if (lower.endsWith('.html') || lower.endsWith('.htm')) {
    return 'html'
  }
  return null
}

export function generateExportFilename(originalName: string, targetLang: string): string {
  const clean = originalName.trim()
  const lastDot = clean.lastIndexOf('.')
  if (lastDot > 0) {
    const base = clean.slice(0, lastDot)
    const ext = clean.slice(lastDot)
    return `${base}.${targetLang}${ext}`
  }
  return `${clean}.${targetLang}.txt`
}

export function formatFileSize(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}
