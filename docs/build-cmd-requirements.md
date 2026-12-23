# build.cmd 需求文档

> 适用对象：ConiNote 仓库根目录的 `build.cmd` 与 `tools\build_gui.ps1`
> 目标读者：项目维护者、首次在干净 Windows 机器上构建的开发者、后续需要扩展构建目标或环境依赖的人。

## 1. 背景与目标

ConiNote 同时包含 Windows（Rust Win32/GDI+ 桌面程序 + NSIS 安装包）与 Android（Gradle + Kotlin + Rust JNI）两条构建链路，依赖较多：
Rust 工具链与多个 target、MSVC Build Tools、NSIS、JDK 17+、Gradle 8.9+、Android SDK Command-line Tools、SDK 许可、platform/build-tools/platform-tools/NDK。

在新机器上手动安装这些环境步骤繁琐、报错分散。因此提供 **一个双击即可运行的统一构建入口** `build.cmd`：

1. 图形化选择构建目标；
2. 构建前自动检测全部所需环境；
3. 缺失环境逐项说明用途、安装方式与预计耗时，用户确认后自动下载并静默安装；
4. 安装与构建过程有可视化进度、实时日志与明确的成功/失败终态；
5. 同时保留纯命令行参数模式，便于自动化和 CI。

## 2. 用户与使用场景

| 角色 | 场景 | 期望 |
| --- | --- | --- |
| 首次拉取仓库的开发者 | 双击 `build.cmd` | 不必查文档，按弹窗完成环境安装并拿到产物 |
| 日常开发者 | 双击并选择只构建 Windows 或只构建 Android | 跳过无关环境检测，更快完成构建 |
| 自动化 / CI | `build.cmd 1`、`build.cmd 3 -CheckOnly` | 不弹 UI、不自动安装，用退出码表示结果，日志直接输出到控制台 |
| 维护者 | 新增构建目标或环境依赖 | 只需在依赖清单 / 构建任务表中增加一项，不必改动 UI 与主流程 |

## 3. 范围

### 3.1 范围内

- 根目录 `build.cmd` 启动器。
- PowerShell 5.1 + WinForms 实现的环境检查、自动安装、构建执行与结果展示。
- 三个构建目标：`1` = 全部（Windows + Android）、`2` = Windows、`3` = Android。
- 参数模式：`build.cmd 1|2|3` 跳过目标选择窗口；`-CheckOnly` 仅检查环境。
- 每个目标的依赖检测与自动安装（下载、校验、静默安装、UAC 提权、安装后复检）。
- 构建执行、成功/失败界面、打开产物目录、复制日志。

### 3.2 范围外

- 不修改任何业务源码或既有构建脚本（`build_win.bat`、`build_installer.bat`、`installer\coninote.nsi`、`android\app\build.gradle.kts`）的行为。
- 不自动安装 Visual Studio IDE、不管理项目级依赖版本升级。
- 命令行参数模式下不自动安装环境（只报告缺失并提示）。
- 不负责 APK 签名发布、上传安装包。
- 不支持非 Windows 系统，不依赖 PowerShell 7 或任何第三方 PowerShell 模块。

## 4. 功能需求

### FR-01 入口与参数

- `build.cmd` 必须可从任意当前目录调用（使用脚本自身目录定位仓库根）。
- 无参数：打开图形界面。
- `build.cmd 1`：Windows + Android；`build.cmd 2`：Windows；`build.cmd 3`：Android。
- 可选参数 `-CheckOnly`：只做环境检查并输出结果，不安装、不构建。
- 非法参数（如 `build.cmd 9`）应报错并以非 0 退出码结束。
- 将 PowerShell 的退出码原样作为 `build.cmd` 的退出码。
- `tools\build_gui.ps1` 缺失时给出提示并退出 1。

### FR-02 目标选择

- 图形界面启动时显示选择窗口，包含三个选项按钮：「1. 构建全部（Windows + Android）」「2. 仅构建 Windows」「3. 仅构建 Android」和「取消」。
- 选择后进入对应流程；取消关闭窗口且退出码为 0（不执行任何操作）。
- 已通过命令行传入目标时不显示选择窗口。

### FR-03 依赖模型

- 每个环境依赖以一条数据描述，至少包含：
  - 唯一标识 `Id`
  - 显示名称 `Name`
  - 用途说明 `Reason`
  - 自动安装动作说明 `InstallDescription`
  - 预计耗时 `Estimate`
  - 是否需要管理员权限 `RequiresAdmin`
  - 手动安装指引 `Manual`
  - 检测函数 `Check`（返回 `Ok` 与 `Detail`）
  - 安装函数 `Install`（接收进度 UI 对象）
- 依赖按目标筛选：
  - Windows：Rust 工具链（cargo/rustc/rustup）、Rust 目标 `x86_64-pc-windows-msvc`、MSVC Build Tools、NSIS（makensis）。
  - Android：Rust 工具链、JDK 17+、Gradle 8.9+、Rust 目标 `aarch64-linux-android` 与 `x86_64-linux-android`、Android SDK Command-line Tools、Android SDK 许可、Android SDK 组件（`platforms;android-35`、`build-tools;34.0.0`、`platform-tools`、`ndk;27.2.12479018`）。
  - 两个目标同时构建时，共用依赖（Rust 工具链）只检测/安装一次。

### FR-04 环境检测

- 构建或检查前始终先执行全部依赖检测，不得跳过。
- Windows：
  - Rust：`cargo.exe`、`rustc.exe`、`rustup.exe` 均可在 PATH 或 `%CARGO_HOME%\bin` / `%USERPROFILE%\.cargo\bin` 找到。
  - Rust target：`rustup target list --installed` 包含对应目标三元组。
  - MSVC：通过 `vswhere.exe -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath` 检测，或在 PATH 中找到 `link.exe`。
  - NSIS：按 `%NSIS_MAKENSIS%`、PATH、`%ProgramFiles(x86)%\NSIS\makensis.exe`、`%ProgramFiles%\NSIS\makensis.exe`、`%LOCALAPPDATA%\Programs\NSIS\makensis.exe`、`D:\soft\NSIS\makensis.exe`、`tools\nsis\makensis.exe` 顺序查找。
- Android：
  - JDK：优先 `JAVA_HOME`，其次 PATH 中的 `java.exe`，再扫描 Eclipse Adoptium / Java / Microsoft JDK / `D:\soft\Java` 安装目录；主版本 ≥ 17 且能找到 `javac.exe`（或 PATH 中 `javac` 版本 ≥ 17）。
  - Gradle：优先 `android\gradlew.bat`，其次 `%LOCALAPPDATA%\Programs\Gradle\gradle-8.10.2\bin\gradle.bat`，再 PATH 中 `gradle.bat` / `gradle`；版本需 ≥ 8.9（AGP 8.7.2）。
  - Android SDK 目录解析顺序：`android\local.properties`（其次根目录 `local.properties`）的 `sdk.dir`（处理反斜杠转义与盘符冒号）→ `ANDROID_HOME` → `ANDROID_SDK_ROOT` → `%LOCALAPPDATA%\Android\Sdk`。
  - Command-line Tools：SDK 下 `cmdline-tools` 递归找到 `sdkmanager.bat`，或 PATH 中可找到。
  - 许可：`<SDK>\licenses\android-sdk-license` 存在且非空。
  - 组件：`platforms\android-35\android.jar`、`build-tools` 下存在版本 ≥ 34.0.0 的目录、`platform-tools\adb.exe`、`ndk\27.2.12479018\source.properties`。
- 检测函数只能读取环境，不得产生副作用或修改用户文件。

### FR-05 检查结果与安装确认（图形模式）

- 全部通过：直接进入构建。
- 存在缺失：
  - 先弹出汇总窗口，逐项列出「已安装 / 缺失」及缺失原因，并说明点击确定后将逐项询问安装。
  - 对每个缺失项依次弹出确认窗口，展示：当前第几项/共几项、依赖名称、检测详情、用途、自动安装将执行的操作、预计耗时、是否需要管理员权限（需要时提示 UAC 窗口选「是」）。
  - 用户可「自动安装并继续」或「取消构建」。
  - 取消时弹出窗口，说明缺少项以及可稍后手动安装的方法，并结束流程（退出码 1）。
  - 进入安装前再次检测当前项；若已满足则跳过确认（例如前一项安装顺带修复）。

### FR-06 自动安装

- 安装过程中显示进度窗口；单个安装失败时弹出错误信息与手动安装方法，并保留日志窗口供查看，最终退出码 1。
- 下载类安装项必须：
  - 显示下载进度（有 Content-Length 时显示 MB 与百分比，否则显示已下载 MB 的不确定进度）；
  - 支持 HTTPS，自动跟随重定向，设置超时；
  - 使用临时目录，流程结束清理；
  - Gradle 压缩包必须校验 SHA256 后才能解压使用（8.10.2 官方哈希 `31C55713E40233A8303827CEB42CA48A47267A0AD4BAB9177123121E71524C26`）。
- 需要管理员权限的安装（MSVC Build Tools、JDK MSI、NSIS winget 安装）通过 UAC 提权（`Start-Process -Verb RunAs`）静默运行，成功码允许 0 / 3010 / 1641。
- 安装完成后必须重新执行该项检测；通过才继续下一项，否则报告未通过及可能原因（如需重开终端或重启）。
- 安装器执行细节：
  - Rust：下载 `rustup-init.exe`，`-y --default-toolchain stable --profile minimal`；安装后把 Cargo bin 加入当前会话 PATH。
  - Rust target：`rustup target add <target>`。
  - MSVC：下载 `vs_BuildTools.exe`，提权静默安装 VCTools 工作负载及推荐组件。
  - NSIS：调用 winget `install --id NSIS.NSIS -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity`（提权）。
  - JDK：下载 Adoptium Temurin 17 MSI，提权 `msiexec /i <msi> /qn /norestart` 安装，并把检测到的新 JDK 写入当前会话 `JAVA_HOME` 与 PATH。
  - Gradle：下载 `https://services.gradle.org/distributions/gradle-8.10.2-bin.zip`，校验 SHA256 后解压到 `%LOCALAPPDATA%\Programs\Gradle\gradle-8.10.2` 并加入当前会话 PATH。
  - Android Command-line Tools：从 Google 仓库清单 `repository2-3.xml` 动态解析 Windows 包地址（失败时回退固定地址），解压到 `<SDK>\cmdline-tools\latest`。
  - Android 许可：生成包含足够多 `y` 的响应文件，以 `sdkmanager --licenses < 响应文件` 非交互接受。
  - Android 组件：仅安装缺失包，以响应文件非交互确认。
- 所有安装完成后再次全量复检，全部通过才算环境就绪。

### FR-07 构建执行

- 按所选目标顺序执行构建任务（Windows 在前、Android 在后）：
  - Windows（单个任务内顺序执行 3 步）：
    1. `cargo build --release -p coninote-win`（仓库根目录）
    2. `cargo test -p coninote-core -- --test-threads=1`（仓库根目录；单线程运行避免 LAN 同步测试的端口/时序竞争）
    3. `makensis <root>\installer\coninote.nsi`（仓库根目录，产物 `dist\ConiNote-Setup-0.1.0.exe`）
  - Android：在 `android\` 目录调用 `gradle assembleDebug`（或项目 `gradlew.bat assembleDebug`），并在当前进程设置 `ANDROID_HOME` / `ANDROID_SDK_ROOT` 指向解析出的 SDK 目录，设置 `JAVA_HOME` 指向检测到的 JDK，把 Cargo bin 加入 PATH。
- 图形模式下每个构建任务使用独立进度窗口；失败时保留失败窗口并展示尾部日志。
- 命令行模式下直接在当前控制台输出子进程 stdout/stderr（执行结束后统一打印）。
- 任一构建步骤退出码非 0 视为失败，最终退出码 1，并展示最后 15 行输出作为失败详情。

### FR-08 进度、日志与终态界面

- 进度窗口为可调整大小、可最大化/最小化的 WinForms 窗口，置顶显示。
- 窗口展示：标题、当前状态文本、进度条（不确定时跑马灯，确定时百分比）、已用时秒数、日志文本框、按钮（打开目标文件夹、复制日志、关闭）。
- 子进程运行期间：
  - 每约 150ms 轮询进程状态并刷新已用时；
  - 每约 300ms 读取 stdout/stderr 日志文件尾部（stdout 45 行 + stderr 25 行）刷新日志；
  - 进程结束后显示合并日志（最多保留最后 3000 行）。
  - 保持 UI 消息泵运转（`Application.DoEvents`），窗口可拖动、可复制日志。
- 执行期间禁用关闭按钮并拦截关闭窗口操作，完成后才允许关闭。
- 成功终态：
  - 显示绿色状态文本、进度条 100%、列出产物路径；
  - 启用「打开目标文件夹」（Windows 打开 `dist`，不存在时回退 `target\release`；Android 打开 `android\app\build\outputs\apk\debug`，不存在时回退 `...\apk`）；
  - 窗口保持打开，用户点击「关闭」后流程结束，退出码 0。
- 失败终态：
  - 弹出错误对话框（含错误信息与提示）；
  - 进度窗口保留并显示完整尾部日志，标题/状态标识失败，启用「关闭」；
  - 用户关闭日志窗口后流程结束，退出码 1。
- 「复制日志」将当前日志文本写入剪贴板。
- 所有对话框均使用中文字体（Microsoft YaHei UI）和中文文案。

### FR-09 命令行模式

- 传入目标编号（1/2/3）时为命令行模式：
  - 环境全部就绪：构建并输出结果与产物路径，成功退出 0。
  - 环境有缺失：逐项打印缺失依赖，提示可用图形界面自动安装或手动安装，退出 1；不弹窗、不安装。
  - `-CheckOnly`：逐项输出 `[OK]      名称 - 详情` 或 `[MISSING] 名称 - 详情`，全部通过退出 0，否则退出 1。`-CheckOnly` 同样不自动安装。
- 命令行模式下构建子进程输出完整打印到控制台。

### FR-10 临时文件与清理

- 每次运行创建独立临时目录（`%TEMP%\coninote-build-<GUID>`）存放下载文件、安装包与子进程日志。
- 无论成功、失败或异常，流程结束时删除该临时目录。

## 5. 非功能需求

| 类别 | 要求 |
| --- | --- |
| 兼容性 | Windows 10/11 x64；仅使用系统自带 Windows PowerShell 5.1 与 .NET Framework WinForms，不依赖 PowerShell 7、第三方模块或预装 .NET SDK |
| 网络 | 安装项只从官方来源下载（rustup.rs、aka.ms、services.gradle.org、api.adoptium.net、dl.google.com、winget 源）；TLS 1.2；下载文件必须落临时目录 |
| 健壮性 | 路径含空格、中文、括号时仍能正常工作；子进程输出与退出码可靠捕获；任意异常都有可见错误与退出码 1 |
| 可维护性 | 依赖与构建任务数据化；新增依赖只需增加检测函数、安装函数和清单条目；新增目标只需改目标→任务映射 |
| 安全性 | 不触碰用户业务数据与已有构建产物（仅覆盖自己的构建输出与工具缓存）；Gradle 包校验 SHA256；不静默提权，UAC 由用户确认 |
| 交互 | 耗时操作期间界面不冻结；用户随时可看到当前步骤与最近日志 |
| 清理 | 临时目录必清理；日志窗口在失败时保留以便排查 |

## 6. 验收标准

1. 全新 Windows 机器（无 Rust / JDK / Gradle / Android SDK / NSIS / MSVC）双击 `build.cmd`，选择任一目标，可依次确认并完成环境安装，随后构建成功。
2. 环境就绪后双击 `build.cmd`，不出现任何安装确认，直接进入构建并在成功后提供「打开目标文件夹」。
3. `build.cmd 3 -CheckOnly` 在环境缺失时输出 `[MISSING]` 行并返回 1，环境齐全时输出 `[OK]` 行并返回 0。
4. `build.cmd 2` 在缺依赖时仅打印提示并返回 1，不弹窗、不启动安装。
5. 构造构建失败时，图形模式弹出错误框并保留带尾部日志的窗口；命令行模式返回 1 并打印最后 15 行输出。
6. 选择窗口点「取消」返回 0；安装确认窗口点「取消构建」给出缺失项与手动安装方法并返回 1。
7. 重复执行不会重复安装已就绪项；运行结束后 `%TEMP%\coninote-build-*` 不残留。
8. 路径含中文与空格的检出目录下构建流程不因引号问题失败。
