# 第 1 轮全量验证报告

日期：2026-11-30
主题：文档翻译完成度分母口径修复与桌面 UI E2E 文件选择器稳定性修复

## 门禁结果

| 命令 | 退出码 | 关键输出 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 通过 |
| `cargo test --workspace` | 0 | `transly-core` 245 passed，`src-tauri` 86 passed，0 failed |
| `pnpm run lint` | 0 | 通过 |
| `pnpm run format:check` | 0 | All matched files use Prettier code style |
| `pnpm run build` | 0 | Vite build 完成，1624 modules transformed |
| `pnpm run test:task` | 0 | 107 passed，0 failed |
| `pnpm run test:e2e` | 0 | UI 11 项、扩展 11 项、Firefox 包校验全部通过 |
| `pnpm run test:e2e:live` | 0 | 真实 Google 网络、Rust 鉴权与扩展链路通过 |
| `pnpm run generate:bindings` + `git diff --exit-code src/bindings.ts` | 0 | 绑定无 diff |
| `git diff --check` | 0 | 通过 |

## 稳定性复验

首次修复（每次 `filechooser` 后立即 `setFiles`）在本机 Windows 连续 3 次通过，但推送后 CI 的 Ubuntu runner 上用例 11 **仍必现** `filechooser` 等待 30 秒超时（run 46321007986，job 141528872315）。

探针脚本实测根因：首次 `setFiles` 后 React 立即重渲染并移除 `document-dropzone`，`document.activeElement` 随之变为 `BODY`；第二次按键不再作用于按钮，因此**永远不会**产生第二个 `filechooser` 事件。CI 机器渲染较慢，竞态窗口更宽，暴露得更稳定。

最终修复：只触发一次文件选择器。修复后本机 `pnpm run test:e2e:ui` 通过，且 CI 的「前端与插件编译检查」任务（含 Ubuntu 上的 UI E2E）通过。

## 仓库卫生

- 未发现被跟踪的 `target/`、`dist/`、`dist-firefox/`、`node_modules/` 或 `.superpowers/`。
- 未发现被跟踪的超大文件（大于 1 MiB）。
- `Cargo.lock` 与 `pnpm-lock.yaml` 未变更。
- 当前工作树改动仅包含本轮源码、测试脚本、文档与计划文件。
- 本机未安装 `gitleaks`，因此未执行本地 gitleaks 命令。CI 的 gitleaks 门禁仍需在 CI 环境执行。

## 集成与发布

| 项目 | 结果 |
|---|---|
| 分支 | `auto/2026-11-30-document-chunk-count` |
| 提交 | `cdde7f8` fix(test): stabilize document progress and UI e2e；`68cc327` fix(test): trigger document file chooser once to avoid race |
| PR | #3 `fix(test): stabilize document progress and UI E2E` |
| CI | run 46322239610，6/6 通过：Rust Linux / Windows / macOS、前端与插件编译检查、仓库卫生检查、Gitleaks 密钥扫描 |
| 合并 | squash 合并至 `main`，合并提交 `4749c27` |
| 合并后 | `main` 与 `origin/main` 同步，工作区干净 |

首次推送的 run 46321007986 中「前端与插件编译检查」失败（用例 11 超时），已按根因修复并在第二轮 CI 中通过。

## 结论

本轮规定的本地 Rust、前端、任务单测、UI、扩展、Firefox 和 Live E2E 门禁全部通过。绑定同步、diff 检查和仓库卫生检查通过。远程 CI 6/6 通过后已合并至 `main`，工作区干净。

## 遗留问题

- 本机未安装 `gitleaks`，该门禁由 CI 执行并已通过。
- UTF-8 BOM 会击穿 Markdown Frontmatter 免翻保护，并使带 BOM 的 JSON 整体退化为纯文本（键名与数值类型全丢）。Windows 记事本保存的 UTF-8 普遍带 BOM，命中率高、后果重，建议作为下一轮主题优先处理。
- 文档大小上限存在跨层漂移：前端仅按 10 MB 字节拒绝，后端限制 1,000,000 字符，1–10 MB 的 ASCII 文档会先被接受、上传后才被拒绝。
- CI 的 `push` 触发条件只监听 `main`/`dev`，`auto/**` 分支推送不触发 CI；本轮 PR 事件触发了检查，但无人值守分支的 CI 触发仍需补齐。
