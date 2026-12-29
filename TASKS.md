# TASKS.md - Android 平板端三栏界面适配（对齐 Windows 桌面版）

> **执行规范**：每次仅领取并完成一个状态为 `[ ]` 的任务；修改完成后必须运行验证命令确保编译通过，再将状态更新为 `[x]` 并进入下一个任务。

---

## 阶段一：设计规范提取与现有架构审计

- [ ] **T01：提取 Windows 端视觉与布局规范**
  - **目标**：阅读 `crates/coninote-win/src/ui.rs`、`ui_common.rs`、`ui_preview.rs`、`ui_block_editor.rs` 和 `gdi.rs`，提炼 Windows 端的色彩体系（亮色/暗色背景、侧边栏底色、选中态高亮、分割线）、字号层级、三栏宽度比例及顶部工具栏图标/操作排布。
  - **产出**：在 `docs/android-tablet-ui-spec.md` 中记录完整的 UI 映射规范与组件对照表。
  - **验证**：确认规范文档已生成且包含明确的色值（Hex）、尺寸（dp）与交互对齐点。

- [ ] **T02：审计 Android 端现有 UI 架构与状态流**
  - **目标**：检查 `android/app/src/main/` 下的 Activity、Fragment/Compose 页面结构、资源目录（`res/`）及 `BlockEditorController.kt` 的绑定方式，明确当前单栏导航（文件夹 -> 列表 -> 编辑器）的数据传递与生命周期机制。
  - **产出**：在 `docs/android-tablet-ui-spec.md` 末尾补充 Android 端需要解耦的视图模块清单及状态共享方案（确保多栏同时可见时状态实时同步）。
  - **验证**：运行 `cd android && gradle assembleDebug` 确认基线构建正常。

---

## 阶段二：Android 平板多栏容器与响应式骨架

- [ ] **T03：构建自适应分栏布局框架（`sw600dp` 断点）**
  - **目标**：搭建大屏响应式容器（平板 `sw600dp` 及以上或横屏模式下启用三栏并排常驻布局；手机端 `< 600dp` 竖屏保持原有单栏页面切换不变）。实现第一栏（文件夹与标签侧边栏）和第二栏（笔记列表栏）的独立容器及基础分割线。
  - **产出**：新增/重构平板适配布局文件（如 `layout-sw600dp` 或自适应 Composable 容器）及侧边栏折叠开关逻辑。
  - **验证**：运行 `cd android && gradle assembleDebug` 编译无报错，确认手机端路由未受破坏。

- [ ] **T04：对齐第一栏（文件夹与标签栏）与第二栏（笔记列表栏）视觉**
  - **目标**：依据 `docs/android-tablet-ui-spec.md`，1:1 复刻 Windows 端的左侧文件夹树（全部笔记、置顶、工作、学习、个人、已锁定、最近删除、标签列表）及中间笔记列表（时间分组头：置顶、今天、昨天、过去7天等；笔记摘要卡片、选中高亮态、置顶/锁定徽标）。
  - **产出**：完成前两栏的样式、间距、配色及点击联动（点击文件夹实时刷新中间列表，点击笔记高亮并通知右侧栏）。
  - **验证**：运行 `cd android && gradle assembleDebug` 编译通过。

---

## 阶段三：右侧主编辑区融合与工具栏对齐

- [ ] **T05：集成右侧主编辑/预览区与 `BlockEditorController`**
  - **目标**：将笔记预览与块级编辑器（`BlockEditorController.kt`）嵌入平板三栏布局的第三栏主区域，支持无笔记选中时的空状态占位视图、点击即编辑、斜杠命令（`/`）及实时协同光标渲染。
  - **产出**：完成中间列表与右侧编辑区的双向状态绑定（编辑标题/正文/置顶/删除时，中间列表卡片实时更新）。
  - **验证**：运行 `cd android && gradle assembleDebug` 编译通过。

- [ ] **T06：1:1 复刻 Windows 端顶部工具栏与同步状态交互**
  - **目标**：在平板界面顶部复刻 Windows 版的统一工具栏排布，包括侧边栏折叠按钮、新建笔记、置顶、锁定（SHA-256 密码验证）、删除、全局搜索框，以及局域网（LAN）/ SSH 同步状态指示器与“立即同步”触发入口。
  - **产出**：完成工具栏交互与 `coninote-jni` 底层引擎接口的对接。
  - **验证**：运行 `cd android && gradle assembleDebug` 编译通过。

---

## 阶段四：细节打磨、文档同步与全量回归

- [ ] **T07：平板交互细节优化（键盘快捷键、拖拽分栏与空状态）**
  - **目标**：适配平板外接键盘快捷键（如 `Ctrl+N` 新建、`Ctrl+F` 搜索、`Ctrl+Z/Y` 撤销重做），支持拖动调节三栏分隔条宽度（带最小/最大宽度限制及本地持久化），优化软键盘弹出时的编辑器视口自适应。
  - **产出**：完成大屏细节体验增强与边界条件保护。
  - **验证**：运行 `cd android && gradle assembleDebug` 编译通过。

- [ ] **T08：文档更新与跨平台全量构建验证**
  - **目标**：更新 `AGENTS.md` 与 `README.md` 中关于 Android 平板端自适应三栏 UI 的架构说明，清理临时代码与冗余资源。
  - **产出**：最新文档与干净的代码提交状态。
  - **验证**：执行 `.\build.cmd 3`（或 `cd android && gradle assembleDebug`）确认最终 APK 打包成功。


# Formal Verification & Boundary Fuzzing Tasks (`TASKS.md`)

> **AI Coding Agent 单任务闭环执行协议（必读）**：
> 1. **严格单任务闭环**：每次会话仅认领并完成 **1 个** `TODO` 任务。完成验证后将其标记为 `DONE`，提交原子化变更即停止，严禁跨任务顺手修改。
> 2. **零破坏性操作与数据隔离**：所有存储、同步及模糊测试必须使用隔离的临时目录（`tempfile::tempdir()`），严禁触碰用户真实笔记目录、`attachments/` 或生产环境 SSH 配置；严禁删除或覆写现有 `crates/coninote-core/tests/core_tests.rs`。
> 3. **特征门控与构建隔离**：所有 Verus 规约（`requires` / `ensures` / `invariant`）必须通过 `#[cfg(verus_keep_ghost)]` 或独立 `verus` feature 隔离，确保默认 `cargo build --release -p coninote-win`、`cargo test -p coninote-core` 与 Android NDK `buildRustJni` 编译零依赖、零性能损耗。
> 4. **问题闭环记录**：若验证中发现真实代码缺陷，须按 `PROBLEMS_REPORTS_SPEC.md` 规范在 `problems/` 下生成报告后再修复。

---

## Phase 1: 验证基础设施与隔离脚手架

### [ ] T-FV-01: 配置 Rust 侧 Verus 特征门控与验证脚本
- **Status**: `TODO`
- **Target**: `Cargo.toml`, `crates/coninote-core/Cargo.toml`, `scripts/verify_verus.ps1`, `scripts/verify_verus.sh`
- **Goal**: 在不污染标准 MSVC 与 Android NDK 构建的前提下，接入 Verus 形式化验证工具链。
- **Steps**:
  1. 在 `crates/coninote-core/Cargo.toml` 中添加可选 feature `formal-verify` 与 `vstd`（设为 optional 或仅在 `cfg(verus_keep_ghost)` 下启用）。
  2. 编写 `scripts/verify_verus.ps1` 与 `scripts/verify_verus.sh`，自动检测 `verus` 二进制并针对指定模块运行证明检查，缺失工具时输出清晰安装指引与非零退出码。
  3. 验证 `cargo test -p coninote-core` 与 `.\build.cmd 2 -CheckOnly` 均正常通过。
- **Acceptance Criteria**:
  - 标准 Rust 构建（Windows/Android）不引入任何 Verus 外部 crate 依赖。
  - 运行验证脚本可成功校验一个空示例证明函数。

### [ ] T-FV-02: 搭建 Quint 模型检测与属性模糊测试工作区
- **Status**: `TODO`
- **Target**: `formal/quint/`, `crates/coninote-fuzz/` (或 `crates/coninote-core/tests/fuzz_props.rs`), `Cargo.toml`
- **Goal**: 建立跨端协同与状态机 Quint 模型目录，以及基于 `proptest` 的确定性模糊测试套件。
- **Steps**:
  1. 创建 `formal/quint/` 目录并初始化 `README.md` 与 `scripts/verify_quint.sh`（封装 `quint typecheck` 与 `quint verify --max-steps=15`）。
  2. 在 `crates/coninote-core` 的 `[dev-dependencies]` 中引入 `proptest`，创建 `crates/coninote-core/tests/proptest_suite.rs` 骨架。
  3. 运行 `cargo test -p coninote-core --test proptest_suite` 验证环境就绪。
- **Acceptance Criteria**:
  - `formal/quint/` 目录结构就绪且 Quint 检查脚本可执行。
  - `proptest_suite` 可在隔离环境下稳定运行。

---

## Phase 2: `coninote-core` 核心算法全量 Verus 形式化证明

### [ ] T-FV-03: Verus 证明 `crdt.rs` 确定性 Diff、Lamport 时钟与 3-Way 合并收敛性
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/crdt.rs` [0.1.1]
- **Goal**: 使用 Verus 证明实时协同编辑核心算法（prefix/suffix `EditOp` 提取、Lamport 时钟偏序、三路行级合并）的数学不变量与无 panic 保证。
- **Steps**:
  1. 为 `EditOp` 计算函数添加前置/后置条件：证明应用生成的 `EditOp` 到旧文本必能精确还原新文本（Round-trip 正确性），且切片索引严格满足字符/字节边界不越界。
  2. 为 Lamport 时钟更新与事件排序添加 Verus 证明：证明严格单调递增（`clock' > max(local, remote)`）及全序决胜规则（Tie-breaking）的反对称性与传递性。
  3. 为 3-Way 合并函数证明无冲突区间的保留性（非重叠修改不丢失）及合并结果的确定性。
- **Acceptance Criteria**:
  - `scripts/verify_verus.*` 针对 `crdt.rs` 报告 0 errors，所有证明条件 discharged。
  - 现有 `core_tests.rs` 全部通过。

### [ ] T-FV-04: Verus 证明 `block_doc.rs` 块级文档模型与 Undo/Redo 状态不变量
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/block_doc.rs` [0.1.1]
- **Goal**: 证明块级文档（标题、列表、代码块、LaTeX 块、表格、行内样式）在任意结构变更与撤销/重做操作下保持结构合法性与索引安全。
- **Steps**:
  1. 定义 `BlockDocument::well_formed(&self)` 规约函数（如：至少存在标题/根块、表格每行列数一致、行内样式区间 `[start, end)` 有序且不超出文本长度）。
  2. 为插入块、删除块、合并/拆分块、表格增删行列等操作添加 Verus 证明，确保操作保持 `well_formed` 不变量且绝不发生整数下溢/越界。
  3. 为 `undo()` / `redo()` 栈操作证明栈指针边界安全与状态回退幂等性。
- **Acceptance Criteria**:
  - Verus 成功验证 `block_doc.rs` 核心模型操作与 Undo/Redo 栈。

### [ ] T-FV-05: Verus 证明 `markdown.rs` 与 `latex.rs` 离线解析器的终止性与内存安全
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/markdown.rs`, `crates/coninote-core/src/latex.rs` [0.1.1]
- **Goal**: 证明 Markdown 解析、`#tag` / `[[Wiki Links]]` 提取及离线 LaTeX → Unicode 渲染器在任意畸形 UTF-8 输入下必定终止且无切片越界。
- **Steps**:
  1. 为扫描器游标（Cursor）添加 Verus `decreases` 终止性度量，证明所有循环与递归（如嵌套 `$...$` / `$$...$$`、分数 `\frac{}{}`、根号 `\sqrt{}`）严格消耗输入或深度递减。
  2. 证明所有字符串切片操作均位于合法 UTF-8 字符边界上，绝不触发 Rust 运行时 `byte index is not a char boundary` panic。
- **Acceptance Criteria**:
  - Verus 通过 `markdown.rs` 与 `latex.rs` 的终止性与切片边界证明。

### [ ] T-FV-06: Verus 证明 `note.rs` 笔记锁（SHA-256）与文件夹/时间分桶逻辑
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/note.rs`, `crates/coninote-core/src/app_engine.rs` [0.1.1]
- **Goal**: 证明笔记锁定访问控制、文件夹归类（`All Notes`, `Pinned`, `Locked`, `Recently Deleted` 等）与时间分桶分类的完备性与互斥性。
- **Steps**:
  1. 证明锁定笔记在未通过 SHA-256 口令哈希校验前，敏感正文访问接口恒返回锁定占位或拒绝状态（Non-bypassable Lock Invariant）。
  2. 证明时间分桶函数（`Pinned`, `Today`, `Yesterday`, `Previous 7 Days`, `Previous 30 Days`, `Older`）在任意时间戳输入下构成全覆盖且互不重叠的划分，且时间戳倒流（时钟回拨）时不会触发无符号整数减法溢出。
- **Acceptance Criteria**:
  - Verus 完整证明 `note.rs` 与 `app_engine.rs` 中的访问控制与时间分桶不变量。

### [ ] T-FV-07: Verus 证明 `json.rs` 手写 JSON 编解码器的安全边界
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/json.rs` [0.1.1]
- **Goal**: 证明自定义 JSON 解析器/序列化器在面对截断包、深度嵌套或非法转义序列时无越界访问与栈溢出。
- **Steps**:
  1. 为递归解析添加显式递归深度上限参数，并用 Verus `decreases max_depth` 证明深度有界。
  2. 证明所有字节读取索引 `pos <= buf.len()`，转义字符解码不会越过缓冲区末尾。
- **Acceptance Criteria**:
  - Verus 成功验证 `json.rs` 的深度有界性与缓冲区边界安全。

### [ ] T-FV-08: Verus 证明 `note_store.rs`、`lan_sync.rs` 与 `ssh_sync.rs` 协议帧与路径安全
- **Status**: `TODO`
- **Target**: `crates/coninote-core/src/note_store.rs`, `crates/coninote-core/src/lan_sync.rs`, `crates/coninote-core/src/ssh_sync.rs` [0.1.1]
- **Goal**: 证明磁盘存储路径防穿越、TCP 长度前缀帧解析防整数溢出，以及双向同步状态机的单调收敛前置条件。
- **Steps**:
  1. 在 `note_store.rs` 中定义路径规范化规约，证明笔记 ID 与 `attachments/` 相对路径解析结果严格位于存储根目录之内（防 `../` 路径穿越）。
  2. 在 `lan_sync.rs` 中证明长度前缀 TCP 帧（端口 48321）在读取 `u32`/`u64` 长度头并校验 `MAX_FRAME_SIZE` 后，缓冲区分配与读取绝不发生算术溢出。
  3. 在 `ssh_sync.rs` 中证明 YAML frontmatter 解析与三路合并触发条件不会在远程删除与本地未修改同时发生时产生数据覆写（Tombstone / 冲突保留不变量）。
- **Acceptance Criteria**:
  - Verus 验证 `note_store.rs`、`lan_sync.rs` 与 `ssh_sync.rs` 核心安全规约通过。

---

## Phase 3: 跨端与 Kotlin 侧 Quint 模型检测

### [ ] T-FV-09: 建立跨端实时协同编辑（Windows ↔ Android）Quint 形式化模型
- **Status**: `TODO`
- **Target**: `formal/quint/realtime_collab.qnt`
- **Goal**: 对 Windows 与 Android 双端同时编辑同一篇笔记的 `EditOp` 广播、Lamport 时钟排序与 3-Way 行合并建立 Quint 状态机模型并验证最终一致性。
- **Steps**:
  1. 建模多节点（Windows / Android）、网络消息延迟/乱序/重复投递、本地编辑、远程 `EditOp` 接收与 3-Way 合并动作。
  2. 编写不变量（Invariants）：
     - `EventualConvergence`: 当所有在途消息投递完毕且无新编辑时，双端文档内容完全一致。
     - `MonotonicLamportClock`: 任意节点的本地时钟永不倒退。
     - `NoSilentDataLoss`: 互不冲突的并发段落修改均保留在最终文档中。
  3. 运行 `quint verify` 验证不变量并修复模型或映射至 `crdt.rs` 的边界隐患。
- **Acceptance Criteria**:
  - `quint verify formal/quint/realtime_collab.qnt` 无反例通过。

### [ ] T-FV-10: 建立 LAN 自动发现（UDP 48320）与 TCP 长连接重连状态机 Quint 模型
- **Status**: `TODO`
- **Target**: `formal/quint/lan_sync_fsm.qnt`
- **Goal**: 形式化验证局域网组播发现、手动 IP:Port 连接、TCP Keepalive 断线检测及 `Auto-Sync ON / Pause Auto-Sync / Sync Now` 切换状态机。
- **Steps**:
  1. 建模设备状态（`Disconnected`, `Discovering`, `Connecting`, `Connected`, `Paused`）、Wi-Fi 丢失、应用关闭与自动重连退避逻辑。
  2. 验证以下安全属性：
     - `PausedBlocksAutoConnect`: 当用户切换至 `Pause Auto-Sync` 时，系统绝不发起后台自动重连，仅响应显式 `Sync Now`。
     - `NoDuplicateActiveSessions`: 同一对端设备 ID 最多维持一条有效同步会话，防止双向同时发起连接导致死锁或回声风暴（Echo Loop）。
- **Acceptance Criteria**:
  - `quint verify formal/quint/lan_sync_fsm.qnt` 通过所有安全属性检查。

### [ ] T-FV-11: 建立 SSH 远程 Linux 目录三方同步（Linux / Windows / Android）Quint 模型
- **Status**: `TODO`
- **Target**: `formal/quint/ssh_three_way_sync.qnt`
- **Goal**: 验证客户端与远端 Linux 目录（含 `scripts/coninote-watch.sh` 触发变更）并发增删改 `.md` 与 `attachments/` 时的收敛性与防误删属性。
- **Steps**:
  1. 建模本地快照基线（Base）、本地工作区、远端 SSH 目录、YAML frontmatter 元数据更新及附件引用。
  2. 验证：本地未同步的离线编辑不会被远端旧版本覆盖；并发编辑同一行时生成确定性合并结果或冲突副本而非静默丢弃。
- **Acceptance Criteria**:
  - `quint verify formal/quint/ssh_three_way_sync.qnt` 验证通过。

### [ ] T-FV-12: 建立 Android `BlockEditorController.kt` 编辑器交互与选区状态机 Quint 模型及代码对齐
- **Status**: `TODO`
- **Target**: `formal/quint/android_block_editor.qnt`, `android/app/src/main/java/com/coninote/app/BlockEditorController.kt` [0.1.1]
- **Goal**: 建模 Android 端块编辑器（Slash `/` 菜单、IME 输入法组合态 Composition、跨段落长按选区与蓝色手柄拖拽、浮动栏 Copy/Select All/Done）的状态转换，消除状态竞争。
- **Steps**:
  1. 在 `android_block_editor.qnt` 中建模 IME 组合输入与远程 `EditOp` 到达的并发交错、选区起止游标（`selectionStart <= selectionEnd`）及 Slash 菜单开关状态。
  2. 验证不变量：远程协同更新到达时不会打断正在进行的 IME 组合态或导致选区手柄越界崩溃；退出编辑或点击 `Done` 后选中态与浮动工具栏干净重置。
  3. 依据模型检查结论，在 `BlockEditorController.kt` 中补充显式状态守卫（State Guards）与断言。
- **Acceptance Criteria**:
  - `quint verify formal/quint/android_block_editor.qnt` 验证通过，且 `BlockEditorController.kt` 完成状态守卫对齐。

---

## Phase 4: 边界契约与自动化模糊测试（Fuzzing）

### [ ] T-FV-13: 强化 `coninote-jni` 跨语言边界契约与异常输入 Fuzz 测试
- **Status**: `TODO`
- **Target**: `crates/coninote-jni/src/lib.rs`, `crates/coninote-jni/tests/jni_boundary_fuzz.rs` [0.1.1]
- **Goal**: 确保 Kotlin 通过 JNI 调用 Rust 核心引擎时，任何空指针、非法 UTF-8 字节、无效句柄、畸形 JSON 指令或并发调用均不会导致 Native 层 Segfault 或未捕获 Panic 跨越 FFI 边界。
- **Steps**:
  1. 审查 `crates/coninote-jni/src/lib.rs` 中所有 `#[no_mangle] pub extern "system" fn`，确保 100% 入口包裹在 `std::panic::catch_unwind` 中，并将 Panic 转换为安全的错误返回码或 Java 异常。
  2. 验证句柄生命周期管理（创建/访问/销毁）在重复释放（Double-free）或并发访问时安全返回错误而非悬垂指针解引用。
  3. 编写 `jni_boundary_fuzz.rs` 使用 `proptest` 对所有暴露给 Kotlin 的字符串/字节解析与文档操作接口进行随机畸形输入压测。
- **Acceptance Criteria**:
  - `crates/coninote-jni/src/lib.rs` 无任何未包裹 `catch_unwind` 的外部导出函数，模糊测试 10,000+ 用例零崩溃。

### [ ] T-FV-14: 解析器（Markdown / LaTeX / JSON / YAML Frontmatter）差分与覆盖率模糊测试
- **Status**: `TODO`
- **Target**: `crates/coninote-core/tests/proptest_suite.rs`
- **Goal**: 使用高强度随机生成语法树与边界字符（Emoji、组合变音符、超长嵌套公式、畸形表格、空字节）验证解析与序列化往返一致性（Round-trip）及零 panic。
- **Steps**:
  1. 编写基于结构化策略（Structured Proptest Strategies）的生成器，生成合法与半合法的 `BlockDocument`、LaTeX 表达式、YAML frontmatter 笔记及 LAN JSON 消息。
  2. 验证 `parse(serialize(doc)) == doc`（语义等价性）及任意随机 UTF-8 字节流输入 `parse_markdown` / `render_latex` / `parse_json` 均安全返回而非崩溃或死循环。
- **Acceptance Criteria**:
  - `proptest` 配置至少 5,000 次迭代在 CI/本地测试中全绿通过，单次运行耗时可控（< 30s）。

### [ ] T-FV-15: 模拟网络对抗与磁盘存储混沌模糊测试（LAN / SSH / NoteStore）
- **Status**: `TODO`
- **Target**: `crates/coninote-core/tests/sync_chaos_fuzz.rs`
- **Goal**: 在内存通道与隔离临时目录中模拟丢包、乱序、半包粘包、重复 `EditOp`、附件缺失及并发写入，验证同步引擎与存储层的数据完整性。
- **Steps**:
  1. 构建确定性网络模拟器（Deterministic Network Simulator），随机打乱、延迟或复制双端 `EditOp` 消息序列，断言最终双端文本与 `crdt` 模型 100% 一致。
  2. 对 `lan_sync` 帧解码器注入随机截断与超大长度头字节流，验证严格拒绝恶意帧且内存占用有界。
  3. 对 `note_store` 在 `tempfile::tempdir()` 中执行并发保存、重命名、锁定与软删除测试，验证无临时文件残留与笔记损坏。
- **Acceptance Criteria**:
  - `cargo test -p coninote-core --test sync_chaos_fuzz` 全部通过，且测试结束后临时目录完全清理。

---

## Phase 5: 回归门禁与工程文档收尾

### [ ] T-FV-16: 集成形式化验证门禁与更新项目验证文档
- **Status**: `TODO`
- **Target**: `AGENTS.md`, `README.md`, `docs/formal-verification.md`
- **Goal**: 将 Verus、Quint 与模糊测试检查命令固化到开发规范文档中，形成可持续演进的回归门禁。
- **Steps**:
  1. 编写 `docs/formal-verification.md`，记录各模块对应的 Verus 规约、Quint 状态机模型与模糊测试覆盖范围及运行命令。
  2. 更新 `AGENTS.md`，要求后续修改 `crates/coninote-core`、`crates/coninote-jni` 或 `BlockEditorController.kt` 时必须运行对应的属性测试与模型检查。
  3. 运行全量 `cargo test -p coninote-core` 确认仓库处于完全健康状态。
- **Acceptance Criteria**:
  - 文档清晰完整，全量回归测试 100% 通过。
