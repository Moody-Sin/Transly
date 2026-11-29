import fs from 'node:fs'
import path from 'node:path'

const rootDir = path.resolve(import.meta.dirname, '..')
const rawTag = process.argv[2] || process.env.GITHUB_REF_NAME || ''

const fail = (message) => {
  console.error(`[Release Version] ${message}`)
  process.exit(1)
}

if (!rawTag) {
  fail('缺少发布 tag：请传入 v<major>.<minor>.<patch> 或设置 GITHUB_REF_NAME')
}

const tagMatch = rawTag.match(/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/)
if (!tagMatch) {
  fail(`非法发布 tag "${rawTag}"：只允许稳定语义化版本 v<major>.<minor>.<patch>`)
}
const expectedVersion = rawTag.slice(1)

const readJson = (relativePath) => {
  const fullPath = path.join(rootDir, relativePath)
  try {
    return JSON.parse(fs.readFileSync(fullPath, 'utf8'))
  } catch (error) {
    fail(`无法读取 ${relativePath}: ${error.message}`)
  }
}

const cargoToml = fs.readFileSync(path.join(rootDir, 'src-tauri', 'Cargo.toml'), 'utf8')
const cargoVersion = cargoToml.match(/\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1]

const sources = [
  ['根 package.json', readJson('package.json').version],
  ['extension/package.json', readJson('extension/package.json').version],
  ['extension/manifest.json', readJson('extension/manifest.json').version],
  ['src-tauri/tauri.conf.json', readJson('src-tauri/tauri.conf.json').version],
  ['src-tauri/Cargo.toml', cargoVersion],
]

const mismatches = sources.filter(([, version]) => version !== expectedVersion)
for (const [label, version] of sources) {
  console.log(`[Release Version] ${label}: ${version ?? '缺失'}`)
}

if (mismatches.length > 0) {
  fail(
    `tag 版本 ${expectedVersion} 与以下版本源不一致：${mismatches
      .map(([label, version]) => `${label}=${version ?? '缺失'}`)
      .join('，')}`,
  )
}

console.log(`[Release Version] ✔ tag 与应用/扩展版本一致：${expectedVersion}`)
