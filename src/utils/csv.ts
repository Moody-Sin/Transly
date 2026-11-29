export function escapeCsvField(value: string): string {
  return `"${value.replace(/"/g, '""')}"`
}

export function guardCsvFormulaInjection(value: string): string {
  return /^[=+\-@\t\r]/.test(value) ? `'${value}` : value
}

export function formatCsvRow(fields: readonly string[]): string {
  return fields.map(escapeCsvField).join(',')
}

// 游离引号按字面量处理不抛错；未闭合引号按 RFC 4180 吞掉后续内容。
export function parseCsv(text: string): string[][] {
  const src = text.charCodeAt(0) === 0xfeff ? text.slice(1) : text
  const rows: string[][] = []
  let row: string[] = []
  let field = ''
  let inQuotes = false

  for (let i = 0; i < src.length; i += 1) {
    const ch = src[i]
    if (inQuotes) {
      if (ch === '"') {
        if (src[i + 1] === '"') {
          field += '"'
          i += 1
        } else {
          inQuotes = false
        }
      } else {
        field += ch
      }
      continue
    }
    if (ch === '"') {
      inQuotes = true
      continue
    }
    if (ch === ',') {
      row.push(field)
      field = ''
      continue
    }
    if (ch === '\r' || ch === '\n') {
      if (ch === '\r' && src[i + 1] === '\n') i += 1
      row.push(field)
      field = ''
      rows.push(row)
      row = []
      continue
    }
    field += ch
  }

  if (field !== '' || row.length > 0) {
    row.push(field)
    rows.push(row)
  }
  return rows
}

export interface GlossaryCsvRow {
  source: string
  target: string
  matchCase: boolean
}

const GLOSSARY_HEADER = ['source', 'target', 'match_case']

export function formatGlossaryCsv(rows: readonly GlossaryCsvRow[]): string {
  const body = rows.map((r) => formatCsvRow([r.source, r.target, String(r.matchCase)]))
  return [formatCsvRow(GLOSSARY_HEADER), ...body].join('\n')
}

export function parseGlossaryCsv(text: string): GlossaryCsvRow[] {
  const out: GlossaryCsvRow[] = []
  for (const cells of parseCsv(text)) {
    if (cells.length === 0) continue
    const source = (cells[0] ?? '').trim()
    const target = (cells[1] ?? '').trim()
    if (!source || !target) continue
    if (
      source.toLowerCase() === GLOSSARY_HEADER[0] &&
      target.toLowerCase() === GLOSSARY_HEADER[1]
    ) {
      continue
    }
    const matchCase = (cells[2] ?? '').trim().toLowerCase() !== 'false'
    out.push({ source, target, matchCase })
  }
  return out
}
