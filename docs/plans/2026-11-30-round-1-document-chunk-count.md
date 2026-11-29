# 无人值守开发第 1 轮计划：文档翻译完成度统计口径修复

## 基本信息

- 日期：2026-11-30
- 阶段：无人值守持续开发第 1 阶段（基线审计与选题）
- 本轮唯一主题：**修复文档翻译完成度 `total_chunks` 把不可翻译块计入分母导致的完成度误报**
- 责任人：架构师（transly-core 实现）、测试员（失败回归测试与验证）、桌面端（若需调整展示契约）

## 基线审计

- 工作树：`git status --short` 无输出，工作树干净。
- 当前分支：`main...origin/main [ahead 4]`，本地 `main` 领先远端 4 个提交；本轮基于当前 `main`，禁止 force push 或改写历史。
- 最近提交：
  - `88f60cc refactor(comments): 按「只写约束」标准收敛全仓库注释`
  - `ba16e91 fix(audit): 修复评审发现的缓存、切批与事件订阅缺陷`
  - `b6c210c fix(audit): 修复译文代码块术语保护、优化 L1 缓存并拆分前端弹窗`
  - `e74f4cb fix(audit): 修复全仓库审计发现并加固发布流水线`
- 基线测试：
  - `cargo test --workspace`：通过；`transly-core` 242 个测试、`src-tauri` 86 个测试均通过。
  - `pnpm run test:task`：107 个测试通过。
- CI：`.github/workflows/ci.yml` 已包含 fmt、clippy、workspace test、覆盖率、前端 lint/build、扩展 E2E、Live E2E 与仓库卫生检查。

## 候选评估（按价值/风险/成本排序）

| 排名 | 候选改进 | 价值 | 风险 | 成本 | 结论 |
|---|---:|---|---|---|---|
| 1 | **文档翻译完成度统计口径漂移**：`crates/transly-core/src/document/mod.rs` 的 `total_chunks` 使用全部解析块数（含 Markdown 代码占位块、空 JSON 字符串等不可翻译块），但 `translated_chunks` 只统计真正送翻的块；前端 `src/DocumentPanel.tsx` 直接展示 `translated_chunks / total_chunks`，全量成功的文档会显示“已翻译 2 / 3 块”。 | 高：所有含独立代码块/公式块/空字符串叶子的 MD、JSON、SRT 文档都会误报未完成，用户会误以为失败并重复操作。 | 低：只改核心统计口径与测试，不改变翻译内容、缓存或网络链路。 | 低：`document/mod.rs` 一处计数 + 回归测试。 | **选定本轮主题** |
| 2 | 文档大小上限跨层漂移：`src/DocumentPanel.tsx:70` 只按 10 MB 字节拒绝，而 `src-tauri/src/commands/document.rs:11` 限制 `MAX_DOCUMENT_CONTENT_CHARS = 1_000_000` 字符；1–10 MB 的 ASCII 文档会先被前端接受、上传后才被后端拒绝。 | 中：大文档用户会在等待后收到“文档内容超过长度上限”，体验割裂。 | 低：只改校验与提示，不触碰翻译逻辑。 | 低：前后端共享常量或前端字符计数校验。 |
| 3 | CI 发布门禁缺口：`.github/workflows/ci.yml` 的 `push` 只监听 `main`/`dev`，无人值守分支 `auto/**` 推送不会触发 CI；`release.yml` 的 tag 构建也不直接运行测试。 | 高（对无人值守流程）：分支可能未经 CI 就进入合并/发布流程。 | 中：涉及 CI 触发与发布流程，需要确认 GitHub 分支策略。 | 低-中：YAML 与静态校验脚本。 |

## 为什么选第 1 项

1. **确定性缺陷**：已用临时探针实际复现，不是主观优化。
2. **用户可感知**：完成度百分比/块数是文档翻译的唯一完成反馈；错误分母直接误导用户。
3. **最小可验证**：核心函数是纯逻辑，可写单元测试固定行为；修复不涉及 Tauri 层或外部 API。
4. **符合分层**：统计口径属于 `transly-core` 文档解析/流水线职责，不在 UI 层打补丁。

## 复现证据（基线）

探针代码（临时文件，已清理）：

```rust
use transly_core::document::{translate_document_content, DocumentFormat};

let content = "Paragraph one.\n\n```rust\nfn main() {}\n```\n\nParagraph two.";
let outcome = translate_document_content(deps, content, DocumentFormat::Md, "en", "zh-CN").await?;
```

实际输出：

```text
total_chunks=3, translated_chunks=2,
content=[translated: Paragraph one.]

```rust
fn main() {}
```

[translated: Paragraph two.]
```

断言 `outcome.translated_chunks == outcome.total_chunks` 失败：左侧 `2`，右侧 `3`。说明 Markdown 代码块被计入了总块数，但没有进入翻译请求。

## 期望行为

- `DocumentTranslateOutcome.total_chunks` 应表示**可翻译块数**（与进度事件 `total_chunks` 一致），而不是解析出的全部块数。
- `translated_chunks` 仍表示成功翻译的块数；所有可翻译块成功时两者相等。
- Markdown 独立代码块/公式占位块、JSON 空字符串叶子、SRT 空文本行等“不送翻”的块不得计入分母。
- 不为空但不可翻译的块保留原文，不得改变输出文档内容。
- 若文档没有任何可翻译块，返回 `total_chunks = 0`、`translated_chunks = 0`，前端显示 `0 / 0` 而不是伪失败比例。

## 实施步骤（测试先行）

1. **测试员**在 `crates/transly-core/src/document/mod.rs` 的 `#[cfg(test)] mod tests` 中新增失败回归测试：
   - `test_markdown_code_fence_not_counted_in_total_chunks`：Markdown 含独立代码块 + 两段正文，使用 `MockEchoEngine`，断言 `total_chunks == 2` 且 `translated_chunks == 2`，并断言代码块原样保留。
   - 可选补充 `test_json_empty_string_not_counted_in_total_chunks`：JSON 含空字符串叶子，断言分母只统计非空字符串。
   - 运行目标测试并记录失败输出（当前应显示 `2 != 3` 或对应比例），确认缺陷真实存在。
2. **架构师**在 `crates/transly-core/src/document/mod.rs` 修复统计：
   - 将 `total_chunks` 的来源从 `chunks.len()` 改为与 `total_translatable = reqs.len()` 一致的口径。
   - 保持 `chunks` 与 `translatable_indices` 的映射不变；不改变 `translated_results` 的填充与 reconstructor 的输入。
   - 同步检查 `src-tauri/src/commands/document.rs` 的 DTO 映射与 `src/DocumentPanel.tsx` 文案，确认无需额外契约变更；如需要，仅补充字段注释/文档，不扩大 UI 改动。
3. **回归验证**：按验收命令全量执行。
4. **收尾**：更新 `CHANGELOG.md` 的 `[未发布]` 修复条目；如产生可复用经验，简短记录到 `lessons.md`。

## 验收标准

必须全部通过，且 `cargo test` 的目标回归测试在修复前为 FAILED、修复后为 PASSED：

```bash
cargo test -p transly-core document::tests::test_markdown_code_fence_not_counted_in_total_chunks -- --exact
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm run lint
pnpm run build
pnpm run test:task
pnpm run generate:bindings
git diff --exit-code src/bindings.ts
git status --short
```

真实 E2E 门禁（按项目规则执行）：

```bash
pnpm run test:e2e:ui
pnpm run test:e2e:extension
```

通过标准：

- 新增回归测试在修复前 FAILED，修复后 PASSED。
- `cargo test --workspace` 全绿（transly-core + src-tauri 全量）。
- `pnpm run lint`、`pnpm run build`、`pnpm run test:task` 全绿。
- `src/bindings.ts` 无 diff。
- 工作树只包含本轮文档/核心代码/测试/CHANGELOG 变更，无构建产物或密钥。
- 若真实 E2E 因环境缺少浏览器/网络无法执行，必须如实记录失败或跳过原因，不得声称“全绿”。

## 非目标

- 不改 Markdown 解析器对代码块/公式的提取规则。
- 不改 `DocumentTranslateOutcomeDto` 的字段名称或前端布局。
- 不处理候选 2/3 的大小上限与 CI 触发问题；留待后续轮次单独评估。
- 不重构 `document/mod.rs` 的流水线结构。

## 交接给测试员

请以 `crates/transly-core/src/document/mod.rs` 为落点先写失败回归测试，确认 `total_chunks` 当前把独立代码块计入分母；失败输出请贴到本组，随后由架构师实施最小修复并复跑全量命令。
