# Transly 经验教训与开发备忘 (LESSONS.md)

本文件用于记录项目开发与迭代过程中反复踩坑、具有长期工程指导价值的核心经验教训。

---

### 1. 浏览器富文本段落保真与 LLM 占位符容错
- **现象**：大模型（尤其在整页批量或多语种翻译时）偶发会在特殊占位符括线内部引入空格或格式微调（如将 `⟦T_1⟧` 输出为 `⟦ T_1 ⟧` 或 `⟦/T_1 ⟧`）。
- **教训**：
  - 无论在 Rust 核心层（`preserve.rs`）还是浏览器插件端（`richText.ts`），占位符提取和还原切禁使用严格的子串查找（`indexOf`）；
  - 必须采用宽松正则（如 `⟦\s*T_(\d+)\s*⟧`）先对输入执行统一归一化替换，再进行语序回填和 DOM 节点恢复，杜绝占位符数量比对失配导致整段回退丢译文。

### 2. 独立多窗口桌面应用的引擎状态同步
- **现象**：主窗口与划词悬浮迷你窗（`FloatWindow`）解耦运行时，若悬浮窗内引擎状态被硬编码为 `google`，会导致用户在设置中配置的 DeepSeek / DeepL / 本地 Ollama 在高频悬浮查词场景下完全不生效。
- **教训**：
  - 所有次级独立窗口（悬浮窗、通知栏、弹窗）在初始化时，必须通过统一 IPC 读取用户的首选偏好（`getPreferredReplaceEngine`）；
  - 界面上需提供可见的引擎切换控件，确保不同窗口的交互体验与能力预期完全对齐。

### 3. 跨端关键契约参数严禁双边硬编码
- **现象**：配对会话倒计时 TTL、分批上限等跨端数值如果在前后端各写一份（如前端硬编码 `60` 秒），两端升级不一致时会导致倒计时脱节或批次 413 拒绝。
- **教训**：
  - 遵循单一契约来源（Single Source of Truth）：服务端通过 `/health` 或事件广播（如 `transly://pairing-requested` 携带 `expires_in`）权威下发，前端直接消费后端动态下发的参数。

### 4. LaTeX 数学公式保真识别边界
- **现象**：Markdown 中的 LaTeX 数学公式（`$...$`、`$$...$$`）容易被外部翻译引擎误翻译或反斜杠破坏，但在提取行内公式时容易误伤日常金额符号（如 `$100 and $200`）。
- **教训**：
  - 行内公式识别必须遵循规范约束：排除反斜杠转义（`\$`），左 `$` 之后不得紧跟空白或数字（规避货币符号），右 `$` 前不得为反斜杠或空白，且行内公式不得跨行。

### 5. Playwright 浏览器扩展 E2E 测试的信道选择与 Chrome 137+ 限制
- **现象**：在 Linux CI（GitHub Actions `ubuntu-latest`）中若优先使用 `{ channel: 'chrome' }` 启动持久上下文，会命中系统预装的品牌版 Google Chrome，而 Chrome 137+ 已彻底移除品牌版对 `--load-extension` 参数的支持，导致扩展静默不加载、`waitForEvent('serviceworker')` 超时失败。
- **教训**：
  - 加载未打包 MV3 扩展的自动化测试必须优先使用 Playwright 自带的 Chromium（`{ channel: 'chromium' }` 或默认无 channel 配置，对应 Chrome for Testing），并在启动循环内校验 Service Worker 就绪后再锁定浏览器上下文。

### 6. React 异步 State 更新与立即触发命令的 Ref 时序竞态
- **现象**：在下拉框 `onChange` 中先调用 `setEngine(newEng)` 再立即调用 `runner.run(text)` 时，由于 React 状态更新异步生效，Hook 内部通过 `engineRef.current = engine` 同步的 Ref 仍停留在上一轮渲染的旧值，导致重跑请求实际发往旧引擎。
- **教训**：
  - 当命令式触发函数紧随 `setState` 同步调用时，必须通过调用参数（如 `run(text, { engine: newEng })`）显式传递新值并立即覆写内部 Ref，切忌假设 `setState` 后下一行代码能从渲染期同步的 Ref 中读到新状态。

### 7. 只读用途与破坏性写入共用同一「兜底」函数
- **现象**：`poll_clipboard_change` 在超时后回退返回「最后一次读到的非空文本」，以兼容「所选内容恰好等于旧剪贴板」。该函数被划词浮窗（只读）与划词原地替换（会模拟 Ctrl+V 覆盖光标处）共用。用户未选中文本时误触替换快捷键，旧剪贴板内容会被当成选区文本翻译并粘贴，改写用户文档。
- **教训**：
  - 一个带「兜底返回值」的探测函数被多个调用方共用时，必须按**副作用等级**区分策略（本项目引入 `UnchangedFallback::{ReturnLastSeen, Abort}`）。破坏性写路径一律 fail-closed：宁可漏做一次，也不能改写用户数据。
  - 项目原有单测 `test_poll_clipboard_change_fallback_on_same_content_timeout` 恰恰「断言」了这个危险兜底 —— 测试通过不等于行为正确，它只固化了当时的实现。

### 8. 术语库在源端与译文端各 apply 一次会反向改写正确译文
- **现象**：词库同时含 `apple→苹果` 与 `苹果→Apple` 时，英译中流程先做源端预替换（`I like apple` → `I like 苹果`），引擎译出 `我喜欢苹果`，译文端后替换再命中反向词条，最终产出 `我喜欢Apple`。
- **教训**：
  - `Glossary::apply` 本身是**方向无关**的。译文端后替换必须跳过「该片段已是某术语的目标词」的情形（`apply_to_translation`），否则双向词条会互相改写。
  - 同一函数被两种语义（源端预替换 / 译文端后替换）复用时，应拆成两个具名入口，而非靠调用方自觉。

### 9. 长耗时操作独占全局读连接会拖垮整个应用
- **现象**：历史导出是流式逐行写入，看似没有内存问题，但整个导出循环被包在 `with_reader` 闭包内，全程独占唯一的读连接互斥锁。导出十万条期间，缓存查询、划词查词、插件整页翻译全部排队阻塞。
- **教训**：
  - 评估阻塞风险时要同时看「数据量」与**「持锁范围」**：流式 ≠ 不阻塞。WAL 模式下大体量只读任务应另开独立连接，不要复用共享连接。
  - 本项目 `cache.rs` 的 L1（4096 有界 LRU）与 L2（SQLite 十万条）容量不同属正常设计，审查时不要仅凭数值差异就判定为缺陷。
  - 另开的 SQLite 连接**必须与主连接同样设置 `PRAGMA busy_timeout`**：默认 0ms 会在写事务/WAL checkpoint 的竞争瞬间直接抛 `database is locked`，反而让长导出中途失败。

### 10. 「跳过已正确结果」的过滤条件不能取全集并集
- **现象**：为修复双向词条反转（见第 8 条），译文端后替换最初实现为「命中的片段属于全部词条目标词集合就跳过」，且 targets 做了小写折叠。结果 `apple→苹果` 与 `苹果→Apple` 并存时，`Apple` 折叠成 `apple` 撞上源词 `apple`，导致引擎**未翻译**的源术语在译文端永久无法纠正。
- **教训**：
  - 判定「该不该跳过」必须基于**当前命中词条自身**的属性（`meta.source` 是否属于目标词集合），而不是「命中的文本片段是否属于某个全局集合」。
  - 大小写折叠会制造假碰撞，做集合判定时需谨慎选择是否折叠。
  - 完全对称的互为反义词条（`A→B` 且 `B→A`）在语义上无法判定期望产出，此时保守不替换是正确行为，应当用测试**固化这一边界**而非试图「修复」。

### 11. 单元测试必须验证「能捕获原缺陷」
- **现象**：本轮新增的两个测试（术语库、导出并发）初版均为「迎合实现的假测试」——把实现改回缺陷版后测试**依然通过**。例如导出并发测试用 `cache.get()` 探测阻塞，而 `get()` 先命中 L1 内存缓存，根本没触碰 reader 锁；术语库测试则直接断言了错误行为。
- **教训**：
  - 新增回归测试后，**必须把实现临时改回缺陷版并确认测试 FAILED**，再恢复修复。这是区分「真测试」与「摆设」的唯一可靠手段。
  - 探测并发/阻塞时要注意**被测路径是否真的会走到争用点**：L1 缓存、提前 return、短路分支都会让测试失去意义。可用受控 Writer/Reader 把执行钉在临界区内做确定性判定，而不是依赖计时。
  - 断言错误行为（`assert_eq!(x, "错误的期望值")`）比不写测试更危险，它会把缺陷固化为「契约」。

### 12. E2E 的「静默降级」会把真实链路失效伪装成通过
- **现象**：`test-extension-e2e.mjs` 在找不到或拉不起 `transly_test_server` 时会降级到 Mock 桩，但结尾横幅**无论走哪条路径**都打印「真实环境端到端测试 100% 通过」。真实 Rust 服务的 Bearer 鉴权、CORS 白名单、切批校验在这条路径上完全没被执行，而报告读起来与真实通过毫无区别。
- **教训**：
  - 测试的降级路径**必须让报告如实反映实际覆盖范围**，否则门禁退化为摆设。本次改为按实际后端来源拼接横幅（「真实环境」/「Mock 桩降级」），并在降级时用 `console.warn` 显著告警。
  - 与第 11 条同源：**「测试通过」不等于「被测对象正确」**，还取决于「是否真的测到了它」。审查 E2E 脚本时，除了断言本身，必须追问「失败时它会不会悄悄换一条更容易通过的路」。
  - 反面对照：`test-desktop-ui-e2e.mjs` 用 Tauri IPC Mock 是有意为之（前端无法在浏览器里拉起 Tauri 运行时），属已知边界；而本脚本在 CI 里**先编译了真实服务**，降级即异常，两者的可接受度不同，不能一概而论。

### 13. 手抄算法常数是最隐蔽的缺陷来源，边界值测试抓不到
- **现象**：`cache.rs` 的 `format_timestamp_iso` 手写 Howard Hinnant 民用历法算法时，把三个闰年修正除数写成 `1024 / 1461 / 142401`，正确值是 `1460 / 36524 / 146096`。`1461` 与正确值 `146097/4` 形近，且 `146096` 就在同一个函数上一行刚出现过——典型的手抄串行。后果是 u32 下溢：debug 构建在 1970–2037 年间 **1672 天** panic，release 产出 `1970-28071671-3435973839T00:00:00Z` 这类畸形时间戳。
- **教训**：
  - **手写日期/历法/进制转换算法时，常数必须逐字比对权威实现**，不要凭记忆或"看着像"抄写。能用成熟库（`chrono`/`time`）就不要手写。
  - 这类缺陷**边界值测试完全抓不到**：原测试断言 `format_timestamp_iso(0)` 与 `(-100)`，而 epoch 与负数钳制恰好是错误实现下也正确的两个点。必须用**表驱动的真实日期对照**（期望值来自独立可信来源，如 JS `Date.toISOString`）+ **连续多年逐日扫描**才能覆盖。
  - 逐日扫描的断言要检查**字段是否越界**（年 ∈ 合理区间、月 ∈ 1..12、日 ∈ 1..31），而不是只比对几个固定值——下溢产生的是 `28071671` 这种离谱数字，越界判定能廉价地捕获它。
  - 再次印证第 11 条：审查「看起来已经测过」的纯函数时，要问「现有断言是不是恰好都落在实现正确的那几个点上」。

### 14. 限流只约束「瞬时突发」而不约束「稳态速率」等于没限流
- **现象**：`pairing.rs` 的全局限流为「10 秒窗口内最多 3 个新会话」，直觉上足够安全。但会话 TTL 是 60 秒，稳态下同时在世的会话数趋近 **进入速率 × 存活时长** = (3/10)×60 = **18**，而会话表容量只有 16 —— 攻击者按窗口节奏稳定请求约 50 秒即可占满全部槽位并长期保持，正常扩展再也配不上对。原注释还断言「灌满至少需要约 50 秒，其间早先的会话已过期」，而首个会话要到 60 秒才过期，50 秒时容量已经打满。
- **教训**：
  - 评估限流是否有效，**不能只看窗口内的突发额度**，必须计算**稳态占用** = 准入速率 × 资源存活时长，再与该资源的容量比较。只有 `准入速率 × TTL < 容量` 才谈得上「无法占满」。
  - 现有测试只覆盖了**同一窗口内的密集请求**（瞬时突发），这类测试对「跨窗口持续请求」的慢速攻击**完全无感**——攻击者恰恰是靠「耐心」而非「并发」取胜。补测试时要用常量算术直接断言不变式（快、确定性），而不是靠真实 sleep 模拟慢速攻击（慢、易 flaky）。
  - 一个模块**完全没有单测**（如 `pairing.rs`）本身就是风险信号：安全关键逻辑没有任何东西阻止后人调错常量。修复时应顺手把不变式写成断言，让「改坏参数」立刻被 CI 拦下。



### 15. 上游库的「坐标单位」必须逐函数实测，同一 API 族内都可能自相矛盾
- **现象**：`tao` 在 Linux 上，`Monitor::position()` / `size()` / `cursor_position()` 三个函数都做了 `LogicalPosition::to_physical(scale)`（返回**物理**像素），唯独 `monitor_from_point(x, y)` 把入参**原样喂给 GDK** 的 `monitor_at_point()`（GDK 吃**逻辑**坐标）。同一 crate、同一坐标域，入口单位与出口单位不一致。计划原本打算「用光标物理坐标调 `monitor_from_point` 定位覆盖窗」，在 `GDK_SCALE=2` 下会把物理坐标当逻辑坐标用，直接选错屏或返回 `None`。
- **教训**：
  - 跨库传坐标前，**必须打开上游源码逐个函数确认单位**，不能因为「同一个 struct 上的方法」就假定单位一致。已用探针在 Xvfb（`GDK_BACKEND=x11 GDK_SCALE=2`）实测：`Monitor::size()` 报 2560×1440、`cursor_position()` 报 (1800,900) 均为物理量，而逻辑框只有 1280×720 —— 两者不可能同时成立。
  - **宁可不依赖可疑 API**：改为「取全部显示器 + 光标物理坐标，自己在 core 里做矩形包含判定」。纯几何逻辑可单测、可反向验证，比信任一个单位语义不明的上游函数安全得多。
  - 同理，macOS 的 `Monitor::size()` 是 `CGDisplayPixelsWide()`（**已是物理像素**）再套 `from_logical()`（**再乘一次 scale**），Retina 下会双重放大；`position()` 却用 `CGDisplayBounds`（逻辑点）乘 scale（正确）。**捕获后必须做尺寸自校验**，这是唯一能同时兜住「上游单位改了」与「三平台 DPI 差异」的写法。
  - 探针脚本用完即删（本次置于 `/tmp/probe`，不落仓库）。

### 16. 依赖的「可选性」要按平台特性核算，不能按功能语义推断
- **现象**：`xcap 0.9.8` 只在 Wayland 录屏路径用到 `pipewire/libspa`，从功能语义看「不支持 Wayland 就用不上」。但实际依赖树里 pipewire 是**非 optional** 的：`libspa 0.10.1` 无条件引用 `spa_video_info_raw.flags`（pipewire 1.0 才引入），在 Ubuntu 22.04（pipewire 0.3.48）上编译直接失败。CI 的 `ubuntu-latest`（24.04，pipewire 1.0.5）却能过——**同一份代码在开发机与 CI 上表现相反**，这类「只在旧发行版炸」的依赖最难在 CI 里暴露。
- **教训**：
  - 评估一个新依赖前，先 `cargo tree` 看**整棵依赖树**是否有非 optional 的重型系统依赖，而不是看文档里的功能描述。能用「零 build.rs、零系统头文件」的纯 Rust crate（如 `xcb`）就别引 C 绑定链。
  - **反向验证同样适用于依赖**：CI 绿不等于能构建。若本机与 CI 的系统库版本不同，务必在本机也跑一次完整构建（本次正是本机先炸才发现的）。
  - 移除该依赖后需回头**重估 CI 的 apt 清单**：原先为 xcap 准备的 `libpipewire-0.3-dev libwayland-dev libegl-dev libclang-dev pkg-config` 全部不再需要；`libxcb1-dev` 虽由 `libwebkit2gtk-4.1-dev → libgtk-3-dev → libx11-dev` 传递带入，仍应显式声明（它是我们代码的直接依赖，不该靠别人的传递依赖）。
  - 另核实：`xcb` crate 的 randr 扩展**零 `extern "C"`**，全部走 X11 wire protocol（`xcb_get_conn_funcs!`），因此**不需要 `libxcb-randr.so` / `libxcb-randr0-dev`**——依赖是否真的需要某个 `.so`，要看生成的绑定里有没有 `#[link]`，不能靠包名猜。

### 17. 「无法验证」时不要凭推测改动已通过的代码
- **现象**：本次因工具链故障（Bash 分类器不可用）长时间无法运行 `cargo fmt` / `cargo clippy`。等待期间，我凭对借用检查器（RFC 1245 的 match 临时作用域、Polonius 限制）的**记忆与推测**，改写了 `merge_words_into_lines` 与 `merge_lines_into_paragraphs` 两处 `match` 结构，并给每处都写了「原写法必然编译失败」的断言式注释。而这批代码此前**确实编译并跑过测试**（4 个测试失败 → 修复 → 全绿 → 反向验证确认 FAILED），即原写法本就是对的。改动纯属无谓，且两处注释的论断我根本无法证实。
- **教训**：
  - **「已通过测试的代码」是比任何推测都强的证据**。在缺少编译器反馈时，风险只应通过**减少改动**来降低，绝不该通过**增加未经证实的改动**来降低。
  - 注释里**不要写无法证伪的断言**（如「原写法必然编译失败」）。这类注释一旦写错，会把错误认知固化成后人信赖的「契约」，比没有注释更糟——与第 11 条「断言错误行为比不写测试更危险」同源。
  - 想验证「某种写法是否编译得过」有零成本办法：写一个 5 行的**最小复现片段**单独试，而不是直接在业务代码里改一版赌它能过。本次连这步也没做，是纯粹的顺序错误。
  - 推论：工具链不可用时，正确动作是**做只读的核查与调研**（本次查清了 xcb 的 `GetImage`/randr `GetMonitors` 精确签名、`OpenAIEngine` 等长保证等事实），或**写新代码**（新代码无论如何都要编译验证），而不是「顺手整理」已有代码。

### 18. `#[cfg]` 的字面门控 ≠ 实际是否启用；feature 是否开启只能问 cargo
- **现象**：写阶段 2 交接单时，我看到 `objc2-core-graphics` 的 `mod.rs` 里 `CGDisplayCreateImage` 标着 `#[cfg(all(feature = "CGDirectDisplay", feature = "CGImage"))]`，而 `Cargo.toml` 只写了 `features = ["CGImage"]`，于是断言「必须补 `CGDirectDisplay`，否则 macOS 编译失败」，并把它列为「会导致编译失败的实际缺陷，必须顺带修掉」。**这是错的**：`CGImage` 所在 crate 的 `default` feature 列表**本身就含** `CGDirectDisplay`，而我们没设 `default-features = false`，两者本来就是开着的。`cargo tree --target aarch64-apple-darwin -e features -i objc2-core-graphics` 直接列出 `feature "CGDirectDisplay"` 已启用。若真按这条断言改了 `Cargo.toml`，就是给后人留一条无从证实的「必须」。
- **教训**：
  - **cargo feature 是跨依赖边求并集的**：看到某个 `#[cfg(feature = ...)]`，不能只看「我这一行写了什么」，还要看**同一 crate 的 default 列表**、以及**其他依赖方是否也声明了它**。判定的唯一可靠来源是 `cargo tree -e features`，不是阅读 `#[cfg]`。
  - 引用上游 `#[cfg]` 门控作为「会编译失败」的证据时，**必须同时给出 feature 求并集后的实际状态**。只引 `#[cfg]` 是**片面的证据**，得不出结论。
  - 这条是第 17 条的同型复发：**在无法执行验证的环境里，凭局部证据写下了强断言**。当时的正确动作就是跑那条 `cargo tree`——它零成本、只读、且立刻就给出了反证。**「差一步就能验证」不等于「无法验证」**，不许用后者为自己的推测免责。
  - 附带查实的真实陷阱（替换掉了上面那条错的）：该函数带 `#[deprecated]`，**`-D warnings` 下必须 `#[allow(deprecated)]`**——这才是 macOS 分支真正会踩的坑。

### 19. 宿主 clippy 看不到被 `cfg` 剔除的平台代码，必须另找类型检查途径
- **现象**：`src-tauri/src/screencap/{windows,macos}.rs` 在 Linux 上被三段式 `cfg` 整个剔除，`cargo clippy --workspace --all-targets -- -D warnings` **完全不会编译它们**。其中真实的类型错误（`unwrap_or_else(CGMainDisplayID)` 因为 `extern "C-unwind" fn` 不实现 `FnOnce()` 而编不过）与 clippy 缺陷（`BITMAPINFO::default()` 后逐字段赋值触发 `field_reassign_with_default`）在本机全部静默通过，只会在 CI 的 macOS/Windows runner 上炸。
- **教训**：
  - 「本机 clippy 通过」对 `#[cfg]` 剔除的平台代码**零证据价值**。写完平台分支后必须显式确认这份代码被编译过。
  - 整仓交叉 `cargo check --target <triple>` 常被无关的原生构建脚本挡住（本次 Windows 卡在 `webview2-com-sys`/`ring` 的 `lib.exe`，macOS 卡在 `objc2-exception-helper`/`libsqlite3-sys` 的 SDK）。**绕法**：在 `/tmp` 建一个只依赖该平台 crate（`windows` / `objc2-core-graphics`）并 `include` 真实源文件（用 sed 把 `use transly_core::...` 换成桩模块）的**隔离 scratch crate**，再 `cargo clippy --target <triple> -- -D warnings`。本次据此修掉 2 处真实缺陷。
  - scratch crate 必须建在 `/tmp`、用完即删，不得落仓库。

### 20. specta 把非 Option 的 `f32` 也生成为 `number | null`
- **现象**：`NormRect`/`OcrBlockDto` 里 `pub x: f32` 经 specta 生成的 TS 是 `x: number | null`（f32 无法表达 NaN/Infinity，故映射为可空）。前端按 `number` 写 `rect.x * 100` 会直接 `TS18047: possibly null`；`ScreenshotSessionDto` 的字段名也保持 snake_case（`image_url`），不是 camelCase。
- **教训**：新增 IPC 结构前先跑 `cargo run -p src-tauri --bin export_bindings` 并**按生成的 `bindings.ts` 写前端**，不要按 Rust 源码推测字段名与可空性。前端内部计算用的矩形另起一个字段非空的本地类型（结构上仍可直接作为参数传入），避免把可空性扩散到全部算术。

### 21. 全屏覆盖窗的「假失焦」必须在建窗后设宽限期，否则窗口一闪即关
- **现象**：阶段 2 的覆盖窗在 Windows 真机上**创建后 52ms 就自我销毁**（CDP Target 事件时间线：`+980ms created` → `+1113ms 加载 #shot` → `+1165ms destroyed`）。根因是既有的 `focused_once` 守卫只挡「建窗**前**的假失焦」，挡不住建窗**后**紧跟着的那次：`set_focus()` 的成功回调早于窗口真正稳定持有焦点，系统随即把焦点还给上一个前台窗口，于是 `Focused(true)` 之后紧跟 `Focused(false)`，守卫判定「用户点了别处」→ `cancel()`。功能完全不可用（窗口一闪即关，用户根本来不及框选）。
- **教训**：
  - 「拿到过焦点」**不等于**「焦点已稳定」。任何「失焦即收起」的全屏窗（截图覆盖、取色器、画中画）都要在**建窗后**再设一段宽限期，而不只是「先见过一次 true」。本实现取 1.2s（实测窗口初始化 < 200ms），并用 `created_at: Instant` 落地。
  - 这类缺陷**在单测和前端 E2E 里 100% 看不见**：它们不经过真实窗口管理器，`Focused` 事件根本不产生。**只有真机跑起来才能暴露**——这正是「优先使用真实端到端测试验证」的价值所在。
  - 定位手法可复用：用 CDP 的 `Target.setDiscoverTargets` 订阅 `targetCreated`/`targetDestroyed`，能得到窗口生灭的**精确毫秒时间线**，比轮询页面列表可靠得多（后者受 Playwright 目标发现延迟干扰，曾让我误判成「窗口从未出现」）。

### 22. `destroy()` 是异步的，`is_visible()` 也不是「像素已撤下」的可靠信号
- **现象**：连按两次截图快捷键时，第二张冻结帧里叠着**上一次的框选工具栏**（放大后清晰可读「拖动框选要翻译的区域」「取消（Esc）」）。根因：`close_existing_overlays()` 用异步的 `destroy()` 关旧窗后**立刻**捕获屏幕，而旧窗的像素此时仍在屏上（实测 `destroy()` 返回后约 1.1s 才真正消失）。
- **更隐蔽的一层**：第一版修复用 `hide()` + 轮询 `is_visible()` 等待，**仍然复现**。因为 `hide()` 一调用 `is_visible()` 立刻返回 `false`，但 DWM 合成器要再过几帧才把窗口像素从屏幕上撤下——**`is_visible()` 反映的是窗口的可见标志，不是屏幕上的实际像素**。最终解法是在确认不可见后**再补一段真实沉降等待**（250ms）。
- **教训**：
  - 任何「先关窗、再截屏」的流程都必须问一句：**我等的这个信号，是否等价于「像素已从屏幕上消失」？** 窗口 API 的可见性/销毁状态都不是。
  - 修复这类竞态不能只靠「加 await」——必须先测量真实延迟（本次用 CDP Target 事件量到 1.1s），再据此设等待与超时，并保留「超时不阻断功能、但要打印诊断」的降级。
  - 验证方式同样要防自欺：**把两帧的同一区域裁切放大后并排比对**，才能确认工具栏文字真的消失。靠「区域平均亮度」这类启发式会误报（终端白字同样很亮，本次就先误报后误证了一轮）。

### 23. `tesseract` 的 `tsv` 必须放在选项**之后**，否则静默输出乱码而非报错
- **现象**：写 `tesseract - - tsv -l chi_sim` 时，识别结果是一堆垃圾（`你好世界` → `Prof`/`F-`/`MR`；`测试文本识别` → `ITATWRA`），**且没有任何报错**。一度误判为「Ubuntu 22.04 自带的 2018 版 chi_sim 数据质量太差」，甚至去下载了 tessdata_best 想替换。
- **真相**：`tsv` 是**输出格式配置名**，必须作为最后一个位置参数（`tesseract - - -l chi_sim tsv`），放在选项之前时会被当成**输入文件名**解析。正确用法下，2018 版老数据识别中文 conf 达 89–96（`你好世界`、`测试文本识别` 全对），**根本不需要换数据**。
- **教训**：
  - 外部 CLI 的**参数顺序**是一份隐性契约，写错时往往**不报错而是给错结果**。集成任何 CLI 前必须先用手工构造的最小样例（自己画一张已知文字的图）跑通并**肉眼核对输出**，不能只看退出码。
  - 排查「识别质量差」时，先分三步证伪：① 输入图是否真的含清晰文字（**把图读出来看**）；② CLI 调用是否正确（换一种等价写法对比）；③ 才是模型/数据质量。本次在 ① ② 都未验证时就跳到 ③，白下了 28MB 数据。
  - 同时确认了 `-l chi_sim+eng` 与单独 `-l chi_sim` 在本机都能正确识别中英混合文本，故语言包拼接策略不必为「英文必须单独加载」而复杂化。
  - 另：`TESSDATA_PREFIX` 在 tesseract 4.1.1 上行为不可靠（指向父目录与指向 tessdata 目录本身都曾失败），**`--tessdata-dir` 参数才是可靠用法**；若非必要不要依赖该环境变量。

### 24. 注册快捷键前「先注销目标键」会静默抢走别的功能的快捷键
- **现象**：阶段 5 的 `set_screenshot_shortcut` 照抄既有两份快捷键的实现，在注册前先 `unregister(clean)`（本意是避开「用户没改键却重复保存」的 `AlreadyRegistered`）。真机实测：把截图键设成划词已占用的 `Alt+Shift+D` 时，**函数返回 `Ok`、`screenshot_error` 为 `null`、UI 毫无告警**，而划词的快捷键已被悄悄注销——用户会发现「划词突然不工作了」且查不到任何原因。
- **根因**：`unregister(clean)` 无条件注销该加速键，**不区分它是谁注册的**。注销后 `on_shortcut` 自然注册成功，于是「冲突」被自己抹平了。
- **教训**：
  - 「先注销再注册」只对**自己拥有的资源**成立。多路功能共用一个全局命名空间（全局快捷键、系统托盘、单例锁、注册表键）时，**只能注销自己上次注册的那个值**，然后把冲突如实报给用户。让 `on_shortcut` 返回 `AlreadyRegistered` 才是正确行为——那正是设置页要展示的信息。
  - 这类缺陷**单测和前端 E2E 都抓不到**：mock 里没有真实的 OS 级注册表，`AlreadyRegistered` 根本不会发生。**只有真机注入真实快捷键才暴露**（本次靠 Playwright `Input.dispatchKeyEvent` + 真实 `on_shortcut` 复现）。凡是「与操作系统共享命名空间」的逻辑，都必须有真机验收环节。
  - 排查时先做**对照实验**：同一段代码在「目标键空闲」与「目标键被占用」两种输入下的返回值差异，直接指向了「注销抹平冲突」这个根因。

### 25. 批量流水线缓存写回严禁在循环中逐条单事务执行
- **现象**：`batch_pipeline.rs` 在执行完引擎批量翻译后，对翻译成功的项在 `for` 循环中逐条调用 `cache.set`。当一批翻译包含 30 个小项时，连续获取 30 次写锁并产生 30 次独立隐式 SQLite 事务与磁盘 I/O，而底层早已有原子批量 `cache.set_batch` 接口。
- **教训**：
  - 流水线批量处理的“读、译、写”三阶段粒度必须严格对称：读时用了批量 `get_by_keys`，写时同样必须收集成功项后单次调用 `set_batch` 统一写入。
  - 在高并发或大批量翻译场景下，多次独立事务会严重占用 SQLite 独占写锁并造成界面假死。

### 26. 大模型流式输出与代码占位符保护的取消边界
- **现象**：大模型流式翻译时，后端提前通过 `stash_code_blocks` 生成 `⟦TRANSLY_CODE_N⟧` 占位符并通过打字机模式逐字广播。若用户在输出中途主动取消任务，前端设计规范要求“保留已生成的半截译文”，但此时译文末尾或内部残留着未被 `restore_code_blocks` 还原的专有括线占位符。
- **教训**：
  - 任何包含“预保护占位符”的流水线，在支持“主动打断且保留中间态”时，都必须为取消路径设计专门的文本清洗（Sanitize）或快速还原逻辑，杜绝底层临时占位标记泄漏到面向用户的展示层。

### 27. `chrome.storage.local.get` 的 Promise 会 reject，挂在 `.then` 链上的消息通道会永久悬挂
- **现象**：扩展 background 的 `TRANSLATE_BATCH` 分支写成 `Promise.all([getServerToken(), getServerUrl()]).then(async (...) => { ... }); return true`，末尾没有 `.catch()`。`getServerToken` / `getServerUrl` 底层是 `chrome.storage.local.get`（MV3 的 Promise 版），存储损坏或配额满时会 reject。
- **后果**：`.then` 不执行 → `sendResponse` 永远不被调用 → 而 `return true` 已经把消息通道保住了，content script 只能等到 `The message port closed before a response was received` 超时 → 整批静默失败 → 连续 2 批后误触熔断。**用户看到的是「整页翻译毫无反应」，控制台里没有任何报错。**
- **教训**：
  - 在 chrome 扩展里，`return true` 是「我会异步回 `sendResponse`」的**承诺**。只要写下它，就必须保证**每一条**路径（成功 / 业务失败 / 意外 reject）都真的调用了 `sendResponse`，`Promise` 链末尾的 `.catch` 不是可选项。
  - 这类缺陷静态检查抓不到：TypeScript 不认为「缺少 catch」是错误，`no-floating-promises` 规则也没开。**审查时要专门看每个 `return true` 的后续是否有兜底分支。**

### 28. 切批逻辑必须同时受「项数 / 字符总量 / 单条上限」三个约束
- **现象**：`plan_batch_ranges` 只按项数（30）与字符总量（50000）切批，不看单条上限（10000）。一条 20000 字的段落既没超项数也没超总量，会被安进一个含 29 条正常段落的批里。
- **后果**：服务端 `translate_batch_handler` 发现某项超 `MAX_ITEM_CHARS` 就返回 **413 拒整批**（不是逐项报错）。那 29 条合法段落跟着一起失败；扩展端虽有 413 对半拆的重试，但会多飞 log₂(30) ≈ 5 轮请求，且首屏译文显著延迟。
- **教训**：
  - 切批函数的**每一个上限参数都必须真的用上**。`BatchLimits.maxItemChars` 这个字段被声明、被从 `/health` 拉取、被写进 fallback 常量，却从未参与切批判断——**声明了却不用的参数比没有更坏**，它让读者以为已经处理了。
  - 服务端「先总量后单条」的校验顺序决定了错误粒度：总量超限 → 整批 413；单条超限 → 也是整批 413。既然后者是整批粒度，客户端就必须提前隔离，不能指望服务端逐项报错。
  - 单测只在**单条**超限时验证「独占一批」是不够的，必须覆盖「超单条上限但未超总量上限」这一档——那才是真正被漏掉的情形。

### 29. 拆大文件前先算「拆完要几个 props」
- **现象**：评审建议拆分 2130 行的 `App.tsx`。实测统计：设置面板那段 JSX（686 行）引用了 App 顶层 **74 个** state / handler。
- **结论**：机械抽取会产出一个 74 props 的组件——比 2000 行单文件更难维护，且每个 props 都是一次新的漏传机会。拆分的正确前置条件是把状态先收敛（`useSettingsState` 这类 hook），那是另一件事，不能混在「拆文件」里做。
- **教训**：**拆文件的收益取决于边界是否天然。** 纯展示、参数少的（`ScreenshotOverlay` 的模态、`HistoryPanel`）值得拆；逻辑与状态深度缠绕的，机械拆会制造更多问题。测量一次（数 props）比争论一小时便宜。同理 `commands/mod.rs` 值得拆：44 个命令函数各自独立，`pub use` 重导出即可保住原有路径，`generate:bindings` 后 diff 为零——这是天然边界。

### 30. 真实端到端集成测试服务需兼备零依赖 Stub 与公网真实双模态
- **现象**：原测试服务 `transly_test_server` 过去硬编码为 `StubEngine`，导致浏览器扩展全链路测试只能断言包含 `[E2E译文]` 的固定桩字符串，无法对真实 Google/DeepL 公网 API 连通性、真实网络返回解析、动态术语库干预及真实 DOM 渲染开展真机验收。
- **教训**：
  - 测试后端入口应设计为**双模驱动**：缺省状态保持零网络、零凭据的确定性 Stub，保障无网 CI 稳定运行；通过环境变量（如 `TRANSLY_TEST_REAL_ENGINE=1`）无缝切换至真实引擎连接池，实现公网实机端到端真实测试。

### 31. Axum 强类型 JSON 反序列化对松散字段类型的严格拒绝 (422)
- **现象**：`transly-core` 的 `BatchItemRequest` 为了支持 DOM 节点的 uuid / xpath 等任意稳定标识，将 `id` 定义为 `String`。跨端构造 JSON 时若误传为数字（如 `{ id: 1 }`），Axum 的 `Json<T>` 提取器会在进入业务 handler 前直接以 `422 Unprocessable Entity` 拒绝，且无自定义业务错误体。
- **教训**：
  - 跨进程/语言调用时，对标有 string 的 DTO 标识字段必须显式序列化为字符串；同时排查 Axum 422 错误时，首要关注请求 JSON 字段与 Rust struct 的类型定义差异。

### 32. 截图翻译端到端关键边界：高分屏 DPI 折算、多栏横向间距与 CJK 语义单字
- **现象**：
  1. 在高分屏（Retina / Windows 150% 缩放）上，截图覆盖窗译文字号算得过大并被 `overflow-hidden` 截断；
  2. Windows OCR 在超过 2600 像素下采样后未按比例还原词坐标，导致 4K 屏幕上全部译文框严重缩小并向左上角偏移；
  3. 截图单字汉字（如“门”、“开”）被 `filter_blocks` 误当做单字母噪点丢弃；
  4. 多栏排版在同一水平高度时，`merge_words_into_lines` 仅按垂直高度判定同行，将左右两栏文本强制水平串联为单行；
  5. 覆盖层重试按钮由于缺失 `pointerdown` 阻止冒泡，点击时直接触发底层框选并瞬间销毁所有译文块。
- **教训**：
  - CSS 字号（`style.fontSize`）必须与 DOM 容器的 **CSS 逻辑像素**（`window.innerWidth / innerHeight`）匹配，严禁直接使用后端物理像素计算；
  - 平台 OCR 在内部做尺寸规整/下采样后，必须将像素包围盒**按比例缩放回原始输入图坐标系**再交付通用聚合层；
  - 噪点过滤必须尊重 CJK 语言特性，单个 CJK 汉字/假名本身即是独立表意词，绝不可按西文字符数 `< 2` 粗暴拦截；
  - 行聚合不仅要检查垂直中心间距，还必须校验相邻词的水平间距（`LINE_MERGE_MAX_X_GAP_RATIO`），超出阈值时必须分段；
  - 覆盖层上的交互控件（按钮/下拉框）必须拦截 `pointerdown` 事件冒泡，防止画板拖拽状态机抢占事件。

### 33. 多语言硬编码与非激活态暗黑模式对比度泄漏
- **现象**：
  1. 在深色模式下，主窗口非活动 Tab、悬浮窗操作按钮及历史记录卡片仅设置了浅色背景（如 `bg-slate-100` / `bg-indigo-50`），未配对 `dark:bg-slate-800` 等变体，导致深色背景中出现亮灰与反白反光块；
  2. 文档翻译面板与状态卡片中局部存在硬编码中文（如“重新选择”、“未翻译”），切换英文后无法国际化。
- **教训**：
  - Tailwind 暗黑适配不仅要检查主容器背景，更要重点排查未激活 Tab、Badge、轻量辅助按钮及 Hover 态；
  - 所有面向用户的状态提示与按钮文案必须统一纳入 `i18n` 字典架构，严禁在 JSX/TSX 中裸写字符串。

### 34. Web Speech API Utterance 必须维持全局引用防止 GC 状态假死
- **现象**：在 Chromium 和 WebKit（Tauri WebView）内核中，`SpeechSynthesisUtterance` 实例若仅作为函数局部变量，长文本发音时极易被 JavaScript 引擎垃圾回收，导致底层的 `onend` 与 `onerror` 回调静默丢失，前端按钮状态永久卡在“播放中”。
- **教训**：
  - 必须在模块作用域持有 `activeUtterance` 强引用，并在 `stopSpeaking`、`onend`、`onerror` 中主动释放；
  - 每次触发新发音前应显式调用 `window.speechSynthesis.cancel()` 避免堆叠和串音。

### 35. 连通性测试复用业务接口时必须保证即测即清与前置自动保存
- **现象**：设置面板若复用业务翻译接口 `commands.translate` 进行连通性探测，会将测试用例（如 `'Hello' -> '你好'`）落盘到 SQLite 缓存并在历史面板中造成脏条目；且未保存新输入的 Key 时直接测试会产生旧配置的假通过。
- **教训**：
  - 测试前必须自动同步保存输入框中的最新密钥与端点配置；
  - 测试完成后必须立即从历史中检索并删除该测试条目，实现零副作用的即测即清。

### 36. 多候选 OCR 引擎遍历必须以「识别出有效文字」为跳出判据，严禁在首个引擎空结果时短路返回
- **现象**：Windows WinRT OCR 在按候选语言优先级遍历（如 `["en-US", "system", "zh-Hans-CN"]`）时，首个引擎（`en-US`）创建成功且执行正常，但面对纯中文画面解析出 0 个词（`words.is_empty()`）。代码直接在循环首轮末尾无条件执行 `return Ok(words)`，导致后续真正具备中文识别能力的 `system` 或 `zh-Hans-CN` 引擎被彻底短路，截取中文画面直接报错“未能从图片中识别到有效文字”。
- **教训**：
  - 兜底候选机制的核心是“前置引擎未产出有效业务结果时继续回退下一个”，**不能将「系统 API 调用未报错」等同于「业务识别成功」**；
  - 只有当解析出的有效文字块非空（`!words.is_empty()`）时才可提前返回，空结果必须 `continue` 尝试后续候选语言包，全部遍历耗尽后方可返回空或报错。

### 37. 绝对定位元素的百分比 min-height 参照包含块，严禁误用 `hover:min-h-full` 实现自适应展开
- **现象**：全屏覆盖层中文字块采用 `position: absolute` 定位。为实现悬停时不被 `overflow-hidden` 截断且不小于原框，使用了 `hover:h-auto hover:min-h-full`。但绝对定位元素的百分比高度基准是最近定位祖先（全屏视口 800px），导致悬停时文字块恶性垂直撑满全屏；且普通 `hover:h-auto` 无法覆盖行内 `style.height`。
- **教训**：
  - 覆盖 JSX 行内 `style.height` 必须使用 Tailwind 的重要性修饰符 `hover:!h-auto`；
  - 保持原框高度下限应在行内直接绑定 `minHeight: pct(h)`，绝不可对绝对定位元素声明 `min-h-full`。

### 38. SQLite 普通表（Rowid 表）的隐式 rowid 列不可显式写入索引定义
- **现象**：为优化 `ORDER BY created_at DESC, rowid DESC`，在 `cache.rs` 建表时尝试执行 `CREATE INDEX idx_cache_created_at_rowid ON translation_cache(created_at DESC, rowid DESC);`，SQLite 直接报错 `Database(SqlInputError { msg: "no such column: rowid" })`，导致全仓所有涉及缓存的测试批量崩溃。
- **教训**：
  - 在 SQLite 默认的普通表（非 WITHOUT ROWID 表）中，`rowid` 是内置隐藏主键，**每个 B-tree 二级索引的叶子节点内部天然包含该行的 `rowid`**；
  - 严禁在 `CREATE INDEX` 列名单中显式指定 `rowid`，只需创建单列索引 `CREATE INDEX idx_cache_created_at ON translation_cache(created_at DESC)` 即可被查询优化器同时用来覆盖 `ORDER BY created_at DESC, rowid DESC`；
  - 再次印证：数据库索引不是“按 ORDER BY 照抄列名”，必须尊重数据库底层存储引擎的模型。

### 39. specta 对 Rust 函数入参存在硬上限（<= 10 个参数）
- **现象**：为 `translate_document` 命令平铺传入 12 个参数（含各种状态 State 依赖），执行 `cargo run -p src-tauri --bin export_bindings` 时报错 `the trait bound fn(...) -> ... SpectaFn<_> is not satisfied`，编译直接中断。
- **教训**：
  - `tauri-specta` / `specta` 的 `SpectaFn` 宏仅对 0 到 10 个参数的函数类型实现了 Trait，超过 10 个参数无法参与导出；
  - 架构设计上，应当将多个分散的状态依赖（如 `cache`, `pool`, `glossary`, `cache_controller`, `stream_registry`）统一封装进组合依赖结构体（如 `deps: tauri::State<'_, Arc<TranslationDependencies>>`），既绕开参数个数上限，又大幅降低函数的参数混乱度。




### 40. tauri-specta 跨模块命令必须使用定义模块的完整路径
- **现象**：把 `commands/mod.rs` 按领域拆成 `translation`、`history` 等子模块后，仅在 `mod.rs` 用 `pub use` 重导出命令函数，`collect_commands!` 仍报 `cannot find __cmd__translate` / `__tauri_command_name_translate`。
- **教训**：
  - `#[tauri::command]` 在**函数定义所在模块**生成 `__cmd__*`、`__tauri_command_name_*` 与 specta 的 `__specta__fn__*` 宏；`pub use` 只导出函数，不导出这些宏；
  - `app_command_builder!` 中每条命令必须写成 `$crate::commands::<子模块>::<函数>`，与函数定义位置严格一致。

### 41. 跨平台/不同编辑器换行符导致全库假差异，必须用 `.gitattributes` 固化 `eol=lf`
- **现象**：工作区未改动任何业务逻辑，但 168 个文件因换行符被整体转为 CRLF（`\r\n`），`git status` 呈现多达 44,962 行伪增删，若误提会导致全库 `git blame` 归属断裂污染。
- **教训**：
  - 项目根目录必须通过 `.gitattributes` 显式声明 `* text=auto eol=lf`，锁死 LF 换行规则；
  - 遇到全仓大面积换行符差异时，严禁直接提交，应先用 `git restore .` 恢复，再用 `.gitattributes` 防御。

### 42. Tesseract OCR 合成点阵字模须兼容现代 Tesseract 5.x 的分词与置信度算法
- **现象**：`ocr_e2e.rs` 用极简 5x7 点阵像素绘制合成测试图。在老版本（Ubuntu 22.04 / Tesseract 4.1.1）下置信度 > 50%，但高版本（Tesseract 5.5.3）结合 `chi_sim+eng` 多语言识别时，5x7 点阵在 `W` 和 `O` 的狭窄间距处易被识别为粘连或低置信度（< 0.5），触发 `MIN_BLOCK_CONFIDENCE` 过滤导致用例偶发断言失败。
- **教训**：
  - 合成文字用于真实 OCR 引擎回归测试时，应采用标准 7x9 点阵字模与合理的字符间距步长（`spacing=9`、`scale=3`），在 Tesseract 4.x 与 5.x 下均能稳定输出 70%~86% 以上的高置信度，避免在不同开发者系统上出现环境假阴性。
