// chrome.scripting.executeScript 与 popup.html 均为经典脚本上下文（非 ESM），逐入口独立构建以禁止 Rollup 拆分共享 ESM chunk
import fs from 'node:fs'
import path from 'node:path'
import { build } from 'vite'

const rootDir = path.resolve(import.meta.dirname, '..')
const distDir = path.join(rootDir, 'dist')
const ENTRIES = ['background', 'content', 'selection', 'popup']

for (const [index, name] of ENTRIES.entries()) {
  await build({
    root: rootDir,
    configFile: false,
    logLevel: 'warn',
    build: {
      outDir: distDir,
      emptyOutDir: index === 0,
      rollupOptions: {
        input: { [name]: path.join(rootDir, 'src', name, 'index.ts') },
        output: {
          entryFileNames: '[name].js',
          inlineDynamicImports: true,
          format: name === 'background' ? 'es' : 'iife',
          name: name === 'background' ? undefined : `Transly_${name}`,
        },
      },
    },
  })
}

const IMPORT_PATTERN = /^\s*(?:import|export)\s/m
for (const name of ENTRIES) {
  const file = path.join(distDir, `${name}.js`)
  const code = fs.readFileSync(file, 'utf8')
  if (IMPORT_PATTERN.test(code)) {
    throw new Error(`[Extension Build] dist/${name}.js 含有 ESM 导入，无法在经典脚本上下文运行`)
  }
}

const leftovers = fs.existsSync(path.join(distDir, 'assets'))
if (leftovers) {
  throw new Error('[Extension Build] dist/assets 非空，说明仍存在被拆出的共享 chunk')
}

console.log(`[Extension Build] ${ENTRIES.join(', ')} 已构建为自包含产物`)
