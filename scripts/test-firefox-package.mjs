import fs from 'node:fs'
import path from 'node:path'
import assert from 'node:assert/strict'

const rootDir = path.resolve(import.meta.dirname, '..')
const firefoxDistDir = path.join(rootDir, 'extension', 'dist-firefox')
const extensionPkg = JSON.parse(
  fs.readFileSync(path.join(rootDir, 'extension', 'package.json'), 'utf8'),
)
const expectedVersion = process.env.TRANSLY_EXT_VERSION?.trim() || extensionPkg.version

console.log('[Firefox Validation] 正在验证 Firefox 扩展产物...')

assert.ok(fs.existsSync(firefoxDistDir), 'dist-firefox 目录必须存在')

const manifestPath = path.join(firefoxDistDir, 'manifest.json')
assert.ok(fs.existsSync(manifestPath), 'manifest.json 必须存在')

const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))

assert.strictEqual(manifest.manifest_version, 3, 'Firefox 扩展必须是 MV3 规范')
assert.ok(manifest.name, 'name 字段必须存在')
assert.match(
  manifest.version ?? '',
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/,
  'version 必须是稳定语义化版本',
)
assert.strictEqual(
  manifest.version,
  expectedVersion,
  `Firefox manifest 版本必须与发布版本一致（期望 ${expectedVersion}）`,
)

assert.strictEqual(manifest.key, undefined, 'Firefox 产物不得包含 Chrome 专属 key 字段')

assert.ok(manifest.browser_specific_settings?.gecko?.id, '必须包含 gecko.id')
assert.strictEqual(
  manifest.browser_specific_settings.gecko.id,
  '{d4e73b40-7988-4e89-a2e6-81525a74e2d3}',
  'gecko.id 必须与服务端白名单精准一致',
)
assert.strictEqual(
  manifest.browser_specific_settings.gecko.strict_min_version,
  '109.0',
  'strict_min_version 必须指定 109.0 以上',
)

assert.ok(
  manifest.background?.scripts?.includes('background.js'),
  'background 必须包含 background.js',
)
assert.strictEqual(
  manifest.background?.service_worker,
  undefined,
  'Firefox 不使用 service_worker 声明',
)

const requiredFiles = [
  'background.js',
  'content.js',
  'selection.js',
  'popup.js',
  'popup.html',
  '_locales/zh_CN/messages.json',
  '_locales/en/messages.json',
]

for (const relPath of requiredFiles) {
  const fullPath = path.join(firefoxDistDir, relPath)
  assert.ok(fs.existsSync(fullPath), `产物缺少必要文件: ${relPath}`)
  const stat = fs.statSync(fullPath)
  assert.ok(stat.size > 0, `文件不可为空: ${relPath}`)
}

console.log('✔ Firefox 扩展产物完整性与 Gecko MV3 规范校验 100% 通过！')
