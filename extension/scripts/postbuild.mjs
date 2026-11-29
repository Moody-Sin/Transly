import fs from 'node:fs'
import path from 'node:path'

const rootDir = path.resolve(import.meta.dirname, '..')
const distDir = path.join(rootDir, 'dist')

if (!fs.existsSync(distDir)) {
  fs.mkdirSync(distDir, { recursive: true })
}

// Chrome Web Store 要求上传包的 manifest.version 必须递增，优先使用 CI 传入的 TRANSLY_EXT_VERSION
const pkg = JSON.parse(fs.readFileSync(path.join(rootDir, 'package.json'), 'utf8'))
const injectedVersion = process.env.TRANSLY_EXT_VERSION?.trim()
const version = injectedVersion || pkg.version

if (injectedVersion && injectedVersion !== pkg.version) {
  console.log(
    `[Extension Build] 版本号由 ${pkg.version} 覆盖为 ${injectedVersion}（来自 TRANSLY_EXT_VERSION）`,
  )
}

const manifest = JSON.parse(fs.readFileSync(path.join(rootDir, 'manifest.json'), 'utf8'))
manifest.version = version
fs.writeFileSync(path.join(distDir, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`)

fs.copyFileSync(path.join(rootDir, 'popup.html'), path.join(distDir, 'popup.html'))

fs.cpSync(path.join(rootDir, '_locales'), path.join(distDir, '_locales'), { recursive: true })

console.log(
  `[Extension Build] manifest.json (v${version}), popup.html and _locales/ successfully copied to dist/`,
)
