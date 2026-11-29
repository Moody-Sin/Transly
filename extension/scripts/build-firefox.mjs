import fs from 'node:fs'
import path from 'node:path'

const rootDir = path.resolve(import.meta.dirname, '..')
const distDir = path.join(rootDir, 'dist')
const firefoxDistDir = path.join(rootDir, 'dist-firefox')

if (!fs.existsSync(distDir)) {
  console.error('[Firefox Build Error] dist 目录不存在，请先执行标准构建')
  process.exit(1)
}

// fs.cpSync 不清理目标目录的旧文件，复制前先清空以防残留跨版本旧产物
if (fs.existsSync(firefoxDistDir)) {
  fs.rmSync(firefoxDistDir, { recursive: true, force: true })
}
fs.mkdirSync(firefoxDistDir, { recursive: true })

fs.cpSync(distDir, firefoxDistDir, { recursive: true })

const chromeManifest = JSON.parse(fs.readFileSync(path.join(distDir, 'manifest.json'), 'utf8'))

const firefoxManifest = {
  ...chromeManifest,
  browser_specific_settings: {
    gecko: {
      // Firefox addons-linter 要求 Gecko ID 为合法 UUID 字面量
      id: '{d4e73b40-7988-4e89-a2e6-81525a74e2d3}',
      strict_min_version: '109.0',
    },
  },
  // Firefox MV3 使用 background.scripts
  background: {
    scripts: ['background.js'],
  },
}
delete firefoxManifest.key

fs.writeFileSync(
  path.join(firefoxDistDir, 'manifest.json'),
  JSON.stringify(firefoxManifest, null, 2),
  'utf8',
)

console.log('[Firefox Build] Firefox 专属产物已就绪于 extension/dist-firefox')
