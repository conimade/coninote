# AGENTS.md — ConiNote 项目开发与安全通用宪章

本文件是所有 AI Coding Agents（OpenCode / Claude Code / Cursor 等）在 ConiNote 仓库工作的**最高优先级行为准则**。在编写、修改或删除任何代码、配置与脚本前，必须严格遵守以下条款；与其他文档冲突时，以本文件的数据安全红线为准。

> **项目速览**：ConiNote 是 Apple Notes 风格的跨平台笔记应用。共享原生 Rust 核心
> `coninote-core` + 原生 Windows Win32/GDI+ 桌面端 `coninote-win`（Rust）+ 原生
> Android Kotlin + Rust JNI 端 `coninote-jni`。支持 LAN 实时协同（UDP 发现
> `239.255.42.99:48320` + TCP 长度前缀 JSON `48321`）与 SSH 远程 Linux 目录同步。
> 用户数据以人类可读的 YAML-frontmatter Markdown 文件持久化。



## Windows Shell Rules
- Current OS is Windows , You can use ( `pwsh.exe`), if failed, then `powershell.exe`. Never generate Linux/POSIX commands (`grep`, `sed`, `awk`, `cat`, `head`, `tail`, `ls -la`, `rm -rf`, `export`, `which`).
- Prefer OpenCode built-in tools (`read`, `edit`, `write`, `glob`, `grep`) for file reading and searching instead of shell commands.
- When shell commands are needed, use native PowerShell cmdlets (`Get-Content`, `Select-String`, `Get-ChildItem`, `Remove-Item -Recurse -Force`, `$env:VAR=...`).
- all python code/script/file should using `uv` to run, if `uv` not install, install `uv` first

## PowerShell Environment Rules (`pwsh` 7+ vs. `powershell` 5.1)

1. **Check the Host Version First**
   - Always check `$PSVersionTable.PSVersion.Major` if environment behavior is uncertain.
   - `pwsh.exe` = PowerShell 7+ (.NET Core / .NET 8+).
   - `powershell.exe` = Windows PowerShell 5.1 (.NET Framework 4.x).

2. **Syntax & Operators (Do NOT use PS 7+ syntax in PS 5.1)**
   - **Ternary operator (`?:`)**: Supported in `pwsh` 7+, **syntax error** in 5.1. Use `if (...) { ... } else { ... }`.
   - **Pipeline chain operators (`&&` and `||`)**: Supported in `pwsh` 7+, **invalid** in 5.1. Use `; if ($LASTEXITCODE -eq 0) { ... }` or `-ErrorAction Stop` with `try/catch`.
   - **Null-coalescing (`??` and `??=`)**: Supported in `pwsh` 7+, **syntax error** in 5.1. Use `if ($null -eq $var) { ... }`.

3. **File Encoding (Crucial for UTF-8 & Non-ASCII Characters)**
   - **`pwsh` 7+**: Defaults to **UTF-8 without BOM** across `Out-File`, `Set-Content`, and `>`.
   - **`powershell` 5.1**: Defaults to **UTF-16 LE** (`>` / `Out-File`) or **Windows ANSI/GBK** (`Set-Content`), and reads UTF-8 files without BOM as ANSI (causing garbled text).
   - **Rule**: When writing scripts compatible with both, explicitly pass `-Encoding UTF8` (or use `[System.IO.File]::WriteAllText($path, $text, [System.Text.UTF8Encoding]::new($false))` for strict UTF-8 without BOM).

4. **Cmdlet Parameter & Behavior Differences**
   - **`Invoke-RestMethod` / `Invoke-WebRequest`**:
     - In `powershell` 5.1, `Invoke-WebRequest` uses Internet Explorer's DOM parser unless `-UseBasicParsing` is passed (which fails in headless/Server Core environments). Always include `-UseBasicParsing` if 5.1 compatibility is needed.
     - In `pwsh` 7+, HTTP errors throw an exception by default, and `-SkipHttpErrorCheck` is available (not in 5.1).
   - **`ConvertFrom-Json`**:
     - `-AsHashtable` exists in `pwsh` 7+ only; `powershell` 5.1 only outputs `PSCustomObject`.
   - **`Get-ChildItem` / `Remove-Item`**:
     - Symbolic links and junctions behave differently (`-FollowSymlink` and `-Depth` edge cases). In 5.1, `Remove-Item -Recurse` on directory junctions can traverse into target folders if not handled carefully.
   - **`Start-Process`**:
     - `-ArgumentList` in 5.1 struggles with empty strings or nested quotes compared to `pwsh` 7+.

5. **Module & Execution Policy**
   - `pwsh` 7+ and `powershell` 5.1 have **separate module paths** (`Documents\PowerShell\Modules` vs. `Documents\WindowsPowerShell\Modules`) and **separate `$PROFILE` paths**.
   - Windows-only legacy modules (like older WMI `Get-WmiObject`) are removed in `pwsh` 7+; always prefer CIM cmdlets (`Get-CimInstance`), which work in both.

---

## 1. 执行纪律与防死循环规范（Execution Rules）
- **行动优先（Action Over Deliberation）**：在调用工具前，分析思考不超过 3 句话。立即通过读取文件、运行命令或局部修改来验证假设，禁止空想。
- **拒绝分析瘫痪（No Analysis Paralysis）**：遇到多种实现方式时，选择最简单、可工作的方案直接落地，用编译器和测试结果验证，而不是反复权衡。本项目优先复用 `coninote-core` 已有实现（`json.rs`、`crdt.rs`、`markdown.rs`、`latex.rs` 等），不重复造轮子。
- **严格循环限制（Strict Loop Limit）**：在没有产生实质性状态变更（修改代码、运行新测试、切换排查方向）之前，严禁重复相同的推理步骤或反复重读同一份文件。

---

## 2. 工作区导航与必读顺序（Context Navigation）
在修改任何代码前，按顺序检查以下文档：
1. **需求与架构设计**：阅读 `./README.md`（本项目唯一真实来源 Source of Truth），确认功能边界、三端架构与同步协议设计。
2. **开发与安全宪章**：阅读本文件（`./AGENTS.md`），确认数据安全红线与技术栈约束。
3. **构建系统文档**：涉及构建/打包脚本时，阅读 `./docs/build-cmd-requirements.md` 与 `./docs/build-cmd-technical-manual.md`。
4. **原子化任务清单**：
   - 阅读 `./TASKS.md`（若存在），每次**仅领取 1 个未完成的 `[ ]` 任务**。完成编码并通过第 7 节验证门禁后标记 `[x]`，git commit，再进入下一个任务。已经完成的任务移动到 archives 里面，然后从 TASKS.md 里面删除。
   - 在修复代码库中的问题后，阅读根目录下的 **[`PROBLEMS_REPORTS_SPEC.md`](./PROBLEMS_REPORTS_SPEC.md)**, 标准化地记录问题分析与修复过程。所有修复的问题都必须在 `problems/` 目录下生成对应的分析报告，以便于知识沉淀、代码审查和后续回溯。

**代码导航速查**：

| 路径 | 职责 |
| --- | --- |
| `crates/coninote-core/src/note.rs` / `note_store.rs` | 笔记模型、YAML-frontmatter 解析/序列化、本地存储（`notes/*.md`、`attachments/`、`settings.json`、`known_devices.json`） |
| `crates/coninote-core/src/block_doc.rs` | 共享块文档模型（解析/序列化/undo/表格/内联样式） |
| `crates/coninote-core/src/crdt.rs` | Lamport clock + 3-way line merge 合并引擎 |
| `crates/coninote-core/src/lan_sync.rs` / `ssh_sync.rs` | LAN 发现与同步、SSH 远程目录同步 |
| `crates/coninote-core/src/markdown.rs` / `latex.rs` / `json.rs` / `app_engine.rs` | Markdown/离线 LaTeX 渲染、JSON、应用引擎 |
| `crates/coninote-core/tests/core_tests.rs` | 核心测试（每次改动必须通过） |
| `crates/coninote-win/src/` | Win32/GDI+ 桌面 UI（`ui*.rs`、`gdi.rs`），纯表现层 |
| `crates/coninote-jni/src/lib.rs` | Android JNI 桥接 cdylib，薄胶水层 |
| `android/app/src/main/java/com/coninote/app/` | Kotlin UI 与 `BlockEditorController.kt`；Gradle `buildRustJni` 任务调用 Cargo |
| `scripts/coninote-watch.sh` | Linux SSH 目录实时监听脚本 |
| `build.cmd` / `build_win.bat` / `build_installer.bat` / `installer/` / `tools/` | 一键构建与 NSIS 打包（受保护路径，见第 4 节） |

---

## 3. 数据安全与持久化红线（最高优先级）
保障用户数据（`notes/*.md`、`attachments/`、`settings.json`、`known_devices.json`、远程 Linux 目录中的 `.md` 存档）的完整性与向后兼容性是最高原则：

1. **严禁破坏性数据结构变更**：
   - 严禁"清空重建"式升级：`DROP TABLE`、`TRUNCATE`、Android `fallbackToDestructiveMigration()`、版本升级时删除重建 `notes/`、`attachments/` 或配置文件。
   - 任何 frontmatter 字段、`Note` 结构体、`BlockDocument` 序列化格式、`settings.json` schema 的变更，必须编写**显式无损增量迁移**：旧版 `.md` 与配置必须继续可读，新增字段提供安全默认值（参照 `load_settings_unlocked` 中 `as_*_or(default)` 的容错模式）。
2. **逻辑删除优先（Soft Delete）**：
   - 删除笔记默认走 `deleted` 标记 + `Recently Deleted` 回收站（`delete_note(id, permanent=false)` 路径），并递增 Lamport clock 以便同步。
   - 物理删除（`permanent=true` / `fs::remove_file`）仅在用户明确触发且具备二次确认时允许；同步端必须传播删除标记（tombstone），严禁因远端状态直接删除本地或远端文件。
3. **强制原子写入（Atomic Write）**：
   - 保存或更新任何用户文件时，**严禁直接打开原文件覆盖写入**（防止崩溃/断电导致文件损坏清空）。
   - 以 `note_store.rs` 中 `write_file_atomic` 为基准实现：`写入临时文件 (.tmp) -> 刷盘校验 (fsync) -> 原子重命名 (rename)`，可选先备份 `.bak`。新增写入路径一律采用该模式；改造既有直写路径属于第 4 节高风险变更，需先确认。
4. **并发与主线程安全**：
   - 文件 I/O、LAN/SSH 网络请求、批量 Markdown/LaTeX 解析必须在后台线程执行，严禁阻塞 Win32 消息循环或 Android 主线程。
   - `NoteStore` 内部状态的访问必须经过其 `Mutex`，禁止绕过锁直接读写。
5. **合并安全（本项目特有）**：
   - 并发冲突必须走既有 Lamport clock + `crdt.rs::three_way_merge`，严禁"整篇覆盖、后写者赢"或丢弃远端编辑。
   - 修改合并/时钟/`EditOp` 逻辑必须补充多端并发编辑的回归测试。
6. **密钥与敏感信息隔离**：
   - SSH 主机/用户名/私钥路径、笔记锁口令及其 SHA-256 哈希（`lock_hash`）严禁硬编码、写入日志或提交至 Git。
   - 附件文件名必须经 `sanitize_attachment_name` 校验，严禁路径穿越（`../`、绝对路径、盘符）。

---

## 4. 变更前强制确认机制（Stop-and-Ask Gate）
执行以下高风险操作前，**必须停止编码，向开发者列出影响范围与迁移/回滚方案，获得明确批准后再动手**：
1. **数据契约变更**：`Note` 结构体 / YAML frontmatter schema、`block_doc.rs` 序列化格式、`settings.json` / `known_devices.json` 结构。
2. **跨端通信契约变更**：JNI 函数签名（`coninote-jni` ↔ Kotlin）、LAN 同步 JSON 协议与 `EditOp` 格式、UDP/TCP 端口与握手流程、SSH 同步文件布局——任何改动必须评估 Windows / Android / Linux 三端新旧版本混跑的兼容性。
3. **底层存储与迁移逻辑变更**：`note_store.rs` / `ssh_sync.rs` 的保存、读取、序列化、版本升级底层代码，以及 `crdt.rs` 合并引擎。
4. **批量数据操作**：批量更新、批量删除笔记/附件清理、同步驱动的大范围文件删除逻辑。
5. **核心工程配置变更**：根 `Cargo.toml`（workspace）与依赖增删、`android/` Gradle 配置、`build.cmd`、`build_win.bat`、`build_installer.bat`、`installer/`、`scripts/`、`tools/`。

---

## 5. 架构边界与技术栈约束
- **技术栈锁定**：共享核心为 Rust（edition 2021，workspace 成员：`coninote-core` / `coninote-win` / `coninote-jni`）；Windows 端为原生 Win32/GDI+（Rust），**严禁引入 Electron / Tauri / WebView / Qt 等任何 UI 框架或外部引擎**；Android 端为 Kotlin + Rust JNI，未经批准严禁引入 Compose 等重型框架。
- **单一事实来源**：解析、序列化、合并、Markdown/LaTeX 渲染、标签提取等业务逻辑只允许存在于 `coninote-core`，严禁在 Kotlin 或 Windows UI 侧重复实现；core 保持零 UI 依赖，可被 Windows MSVC 与 Android NDK 编译。
- **职责解耦**：`coninote-win` 的 `ui*.rs` 仅做表现层；`coninote-jni` 仅做薄胶水（类型转换 + 调用 core），禁止掺杂业务逻辑；Kotlin 侧仅做 UI 与控制器。
- **依赖纪律**：优先使用 std 与既有自研模块；新增 crate / Gradle 依赖须先获批准；`Cargo.lock` 必须随依赖变更一并提交。
- **三端一致性**：修改共享行为时必须同时考虑 Windows 与 Android 路径，序列化与合并结果必须跨平台确定性一致。

---

## 6. 调试隔离与命令行操作禁令
1. **严禁污染真实数据**：
   - 测试代码、Mock 脚本必须使用独立临时目录（`TempDir`）构造 `NoteStore`，严禁读写开发机上的真实用户数据目录。
   - LAN/SSH 同步调试只能指向本地一次性目录与测试设备，严禁连接真实生产服务器或向真实局域网设备广播同步数据。
2. **禁止破坏现场式调试**：
   - 严禁执行或建议卸载重装、`adb shell pm clear com.coninote.app`、删除应用数据目录、清空 `notes/` 或 `settings.json` 来"修复" Bug，必须通过日志分析与无损修复解决问题。
3. **高危 Git 与代码操作禁令**：
   - **严禁执行** `git reset --hard`、`git clean -fd`、`rm -rf`、`git push --force`。
   - **严禁**为绕过编译或测试失败而删除已有测试、`#[ignore]` 失败用例、注释断言、关闭静态检查，或吞掉关键写入路径的错误。

---

## 7. 单任务原子化验证门禁（Verification Gate）
每次仅完成 1 个任务。修改后按影响范围运行以下校验，**全部通过后方可标记任务完成并 commit**：

- **构建与类型检查（必跑）**：`cargo check --workspace`
- **核心自动化测试（必跑）**：`cargo test -p coninote-core`
- **Windows 端改动**：`cargo build --release -p coninote-win`（或运行 `build_win.bat`）
- **JNI / Android 端改动**：`cd android && gradle assembleDebug`（自动触发 `buildRustJni`；需 JDK 17+、Gradle 8.9+、Android SDK 35、NDK 27.2.12479018，以及 `rustup target add aarch64-linux-android x86_64-linux-android`）
- **构建环境自检（环境不确定时）**：`.\build.cmd 2 -CheckOnly`（Windows）/ `.\build.cmd 3 -CheckOnly`（Android）
- **安装包改动**：`.\build_installer.bat`（需 NSIS `makensis`，产物 `dist\ConiNote-Setup-0.1.0.exe`）

**补充测试要求**：涉及存储、同步、合并的变更，必须在 `crates/coninote-core/tests/core_tests.rs` 补充对应用例（并发编辑收敛、旧格式兼容升级、写入中断恢复）。测试必须确定性、可重复，不依赖真实网络与真实用户数据。
