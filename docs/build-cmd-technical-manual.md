# build.cmd 技术说明书

> 对应实现：`build.cmd`（仓库根）与 `tools\build_gui.ps1`。
> 文档描述当前实现的结构、关键设计决策、扩展方式与排错方法。

## 1. 文件组成

| 文件 | 作用 |
| --- | --- |
| `build.cmd` | 极薄的批处理启动器：切换 UTF-8 代码页、定位脚本、以固定 Windows PowerShell 5.1 调用 `tools\build_gui.ps1` 并透传参数与退出码（纯 ASCII） |
| `tools\build_gui.ps1` | 全部逻辑：WinForms UI、环境检测、自动安装、构建任务编排、日志与失败处理（UTF-8 with BOM） |
| `build_installer.bat` | 既有 Windows 安装包脚本（保留不变，行为被 `build.cmd 2` 的步骤复现） |
| `build_win.bat` | 既有 Windows 程序构建脚本（保留不变） |
| `installer\coninote.nsi` | NSIS 安装包脚本，输出 `..\dist\ConiNote-Setup-0.1.0.exe` |
| `android\local.properties` | 可选，提供 Android SDK 目录（`sdk.dir`） |
| `android\gradlew.bat` | 可选，存在时优先使用项目 Gradle Wrapper |

设计原则：**批处理只做转发，PowerShell 脚本不依赖项目外任何模块，UI 与业务逻辑以函数分隔，依赖项与构建任务全部表驱动。**

## 2. 架构与执行流程

```
build.cmd [1|2|3] [-CheckOnly]
  │  设置 chcp 65001、ROOT、检查 tools\build_gui.ps1
  │  "%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
  │     -NoProfile -ExecutionPolicy Bypass -File tools\build_gui.ps1 %*
  ▼
build_gui.ps1
  ├─ 参数解析：$Choice ∈ {1,2,3}；$FromGui = -not $Choice
  ├─ 无 Choice → Show-ChoiceDialog（GUI 目标选择；取消 exit 0）
  ├─ 初始化：TempDir、SdkDir（android\local.properties → 根 local.properties → ANDROID_HOME → ANDROID_SDK_ROOT → LOCALAPPDATA）
  ├─ Get-RequiredDependencies(IncludeWindows, IncludeAndroid)  // 依赖表
  ├─ Invoke-EnvironmentSetup
  │    ├─ 逐项执行 Check
  │    ├─ CheckOnly → 打印 [OK]/[MISSING]，返回是否全部通过
  │    ├─ 无缺失 → 返回 true
  │    ├─ 命令行模式 → 打印缺失与提示，返回 false
  │    └─ 图形模式 → 汇总弹窗 → 逐项：确认弹窗 → 安装进度窗口 → Install → 复检
  ├─ 环境不就绪 → exit 1
  ├─ Get-BuildJobs(Choice) → 顺序 Invoke-BuildJob
  │    ├─ windows: cargo build --release -p coninote-win → cargo test -p coninote-core -- --test-threads=1 → makensis installer\coninote.nsi
  │    └─ android: cmd /d /c ""<gradlew.bat 或 gradle.bat>" assembleDebug"（工作目录 android\，会话内设置 ANDROID_HOME/ANDROID_SDK_ROOT/JAVA_HOME）
  ├─ Get-BuildResultDetails / Get-BuildTargetFolders
  ├─ 图形模式 Show-ProgressSuccess（保持窗口，可打开目录/复制日志/关闭）
  └─ finally 删除 TempDir；exit $exitCode
```

## 3. 入口层：`build.cmd`

```bat
@echo off
setlocal
chcp 65001 >nul
set "ROOT=%~dp0"
set "PS1=%ROOT%tools\build_gui.ps1"
if not exist "%PS1%" (
    echo Missing build helper: %PS1%
    exit /b 1
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%PS1%" %*
set "EXIT_CODE=%ERRORLEVEL%"
exit /b %EXIT_CODE%
```

要点：

- 使用绝对路径调用系统自带的 PowerShell 5.1，避免依赖 `PATH` 或 PowerShell 7。
- `-NoProfile` 防止用户配置文件污染；`-ExecutionPolicy Bypass` 仅对本次进程放宽策略，不改系统配置。
- `%*` 原样透传参数（`1`、`3 -CheckOnly` 等），参数合法性由 PowerShell 的 `param([ValidateSet('1','2','3')][string]$Choice, [switch]$CheckOnly)` 校验；非法值由 PowerShell 报错并返回非 0。
- 用 `%~dp0` 定位脚本，支持从任意工作目录、含空格/中文的路径启动。
- `build.cmd` 本身保持纯 ASCII 编码；`build_gui.ps1` 必须保存为 **UTF-8 with BOM**，否则 Windows PowerShell 5.1 会把中文按 ANSI 读取导致乱码或解析错误。

## 4. 脚本分区与关键函数

| 分区 | 主要函数 |
| --- | --- |
| 参数与全局状态 | `$Choice`、`$CheckOnly`、`$script:Root`（脚本父目录）、`$script:AppTitle`、`$script:FromGui`、`$script:TempDir`、`$script:SdkDir`、`$script:GradleVersion`、`$script:FailureHandled`；启用 TLS 1.2；加载 WinForms/Drawing 程序集 |
| UI 层 | `Show-ChoiceDialog`、`Show-ConfirmInstallDialog`、`Show-ManualInstructions`、`New-ProgressUi`、`Update-ProgressUi`、`Close-ProgressUi`、`Wait-ProgressUiClosed`、`Show-ProgressFailure`、`Show-ProgressSuccess`、`Open-TargetFolders` |
| 进程与下载工具 | `Add-ToSessionPath`、`Quote-ProcessArg`、`Join-ProcessArguments`、`Read-LogTail`、`Invoke-WithProgress`、`Invoke-DownloadWithProgress`、`Invoke-QuickCapture`、`Find-ExecutablePath`、`Get-Cargo*Exe` |
| 环境检测 | `Test-RustToolchain`、`Test-RustTarget`、`Test-MsvcBuildTools`、`Get-MakensisExe`、`Test-NsisToolset`、`Get-JavaMajorVersion`、`Get-JavaCandidates`、`Get-JavaHomeFromExe`、`Find-JavaJdk`、`Test-JavaJdk`、`Get-GradleBat`、`Get-GradleVersionInfo`、`Test-Gradle`、`Resolve-LocalPropertiesValue`、`Get-AndroidSdkDir`、`Get-SdkManagerPath`、`Test-AndroidCmdlineTools`、`Test-AndroidLicenses`、`Get-MissingAndroidPackages`、`Test-AndroidPackages` |
| 安装器 | `Install-RustToolchain`、`Install-RustTarget`、`Install-MsvcBuildTools`、`Install-NsisToolset`、`Install-Gradle`、`Install-JavaJdk`、`Get-AndroidCmdlineToolsUrl`、`Install-AndroidCmdlineTools`、`New-YesResponseFile`、`Install-AndroidLicenses`、`Install-AndroidPackages` |
| 依赖清单与编排 | `Get-RequiredDependencies`、`Invoke-EnvironmentSetup` |
| 构建任务 | `Get-BuildJobs`、`Get-WindowsBuildSteps`、`Get-AndroidBuildSteps`、`Invoke-BuildJob`、`Get-BuildResultDetails`、`Get-BuildTargetFolders` |
| 主流程 | 参数分派、异常兜底、TempDir 清理、退出码 |

### 4.1 数据约定

- **检测结果**：`@{ Ok = [bool]; Detail = [string] }`。
- **依赖描述**（hashtable）：`Id`、`Name`、`Reason`、`InstallDescription`、`Estimate`、`RequiresAdmin`、`Manual`、`Check`（scriptblock，无参）、`Install`（scriptblock，参数 `$ui`）。
- **构建任务**：`@{ Id = 'windows'|'android'; Title = [string] }`。具体命令由 `Get-WindowsBuildSteps` / `Get-AndroidBuildSteps` 生成步骤列表，每步包含 `FilePath`、`ArgumentLine`、`WorkingDirectory`、`Status`。
- **进度 UI 对象**（hashtable）：窗体与各控件引用、`TargetFolders`、`StartTime`、`Marquee`、`AllowClose`、`Failed`。通过控件 `Tag` 回传给按钮事件处理器，避免 PowerShell 闭包作用域问题。

### 4.2 目标与依赖映射

- `Choice = 1`：Windows + Android；`2`：仅 Windows；`3`：仅 Android。
- `Get-BuildJobs` 按选择生成有序任务列表：Windows 在前、Android 在后。
- `Get-RequiredDependencies` 按 `IncludeWindows` / `IncludeAndroid` 追加依赖，Rust 工具链为公共项只出现一次。
- 依赖顺序有意安排：先 Rust 基础工具链，再 Windows 专属（target、MSVC、NSIS）；Android 侧先 JDK、Gradle、Rust target，再 command-line tools、许可、SDK 组件（后者依赖 sdkmanager 与许可）。

### 4.3 `Invoke-EnvironmentSetup` 编排

1. 先全量执行所有 `Check` 并保存结果（UI 线程在同一步完成检查）。
2. `-CheckOnly`：格式化输出后直接返回是否全部 `Ok`（图形模式也会先经过目标选择窗口）。
3. 无缺失返回 `true`。
4. 命令行模式：打印每项缺失与「请运行 build.cmd（不带参数）使用图形界面自动安装，或按提示手动安装」，返回 `false`。
5. 图形模式：
   - 弹出汇总信息框；
   - 遍历缺失项：进入前再次 `Check`，已满足则跳过；否则显示确认框。取消则调用 `Show-ManualInstructions` 并返回 `false`；
   - 为当前项创建进度窗口，`& $dep.Install $ui` 执行安装；
   - 安装抛异常：`Show-ProgressFailure` 展示错误与 `Manual` 提示并返回 `false`（此窗口由用户手动关闭）；
   - 安装完成：`Close-ProgressUi` 后复检，不通过则弹窗说明可能需重开终端/重启，返回 `false`；
   - 循环结束后对**全部**依赖做一次最终复检，打印「所有构建环境已就绪。」。

注意：`Show-ProgressFailure` 会阻塞等待用户关闭日志窗口（`Wait-ProgressUiClosed`），因此安装失败路径中不会继续执行后续依赖。

### 4.4 子进程执行：`Invoke-WithProgress`

这是脚本可靠性的核心，处理了 PowerShell 5.1 的多个坑：

- 普通进程：`Start-Process -WindowStyle Hidden -RedirectStandardOutput <tmp>.out -RedirectStandardError <tmp>.err`，避免子进程输出污染进度窗口；日志文件写到 `$script:TempDir`，命令结束后删除。
- 提权进程（`-Elevated`）：`Start-Process -Verb RunAs`。`Start-Process` 在 `RunAs` 下不支持重定向，因此只记录「执行：文件 参数」「如出现 UAC 请选择是」，退出后仅记录退出码。安装器输出通过其自身日志或后续检测确认结果。
- 退出码缓存：`$null = $process.Handle` 在等待前访问 `Handle`，确保 PowerShell 5.1 能正确读取已退出进程的 `ExitCode`。
- 轮询：每 150ms 检查 `HasExited` 并刷新已用时；每 300ms 用 `Read-LogTail` 以 `FileShare.ReadWrite` 读取正在写入的 stdout/stderr 尾部（45 + 25 行）刷新日志，避免文件被占用。
- 完成后读取完整输出，合并后最多显示最后 3000 行；命令行模式用 `Write-Host` 输出完整 stdout/stderr。
- 退出码不在 `$SuccessCodes`（默认 `@(0)`，MSI/VS/winget 安装允许 `3010`、`1641`）时抛出异常，异常消息包含退出码、可执行文件及最后 15 行输出。
- 参数转义由 `Quote-ProcessArg` / `Join-ProcessArguments` 处理（含空白或引号时加双引号并转义内部引号）。

### 4.5 下载：`Invoke-DownloadWithProgress`

- 使用 `.NET HttpWebRequest`（兼容 PS 5.1）：`UserAgent = ConiNoteBuild/1.0`、自动重定向、`Timeout = 60s`、`ReadWriteTimeout = 300s`。
- 64 KB 缓冲流式写文件；每 120ms 刷新一次进度：已知总长时显示 MB 与百分比，未知总长显示已下载 MB 并保持跑马灯。
- `try/finally` 保证关闭流与响应。
- 脚本顶部设置 `ServicePointManager.SecurityProtocol = Tls12` 以兼容旧系统默认值。
- 只有 Gradle 下载执行 SHA256 校验（`31C55713E40233A8303827CEB42CA48A47267A0AD4BAB9177123121E71524C26`，与 Gradle 8.10.2 官方 `gradle-8.10.2-bin.zip.sha256` 一致）；其余安装器依赖官方 HTTPS 域名。

### 4.6 环境检测细节

- **Rust**：`Find-ExecutablePath` 先 `Get-Command`，再回退到 `%CARGO_HOME%\bin`（未定义时 `%USERPROFILE%\.cargo\bin`）。target 检查调用 `rustup target list --installed` 精确匹配行。
- **MSVC**：`%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`；找不到 vswhere 时退化为 PATH 中查找 `link.exe`。
- **NSIS**：`Get-MakensisExe` 按 `%NSIS_MAKENSIS%`、PATH 中的 `makensis.exe`、常见安装目录、`D:\soft\NSIS\makensis.exe`、仓库 `tools\nsis\makensis.exe` 顺序查找。
- **JDK**：`Get-JavaCandidates` 收集 `JAVA_HOME\bin\java.exe`、PATH 中 `java.exe`、常见安装根目录下所有版本子目录（倒序）；`Get-JavaMajorVersion` 从 `java -version` 输出解析主版本（兼容 `1.8` 形式）；要求 ≥ 17 并且同目录有 `javac.exe`，或 PATH 的 `javac.exe` ≥ 17；`Get-JavaHomeFromExe` 通过 `-XshowSettings:properties -version` 解析 `java.home`（兼容 Oracle `javapath` 链接）。
- **Gradle**：`Get-GradleBat` 依次选择 `android\gradlew.bat`、`%LOCALAPPDATA%\Programs\Gradle\gradle-8.10.2\bin\gradle.bat`、PATH 中 `gradle.bat` / `gradle`；`Get-GradleVersionInfo` 通过 `cmd /d /c ""<bat>" --version"` 捕获输出并解析 `Gradle X.Y.Z`，要求 8.9+（或更高主版本）。Wrapper 存在时直接视为通过。
- **Android SDK 路径**：`Resolve-LocalPropertiesValue` 模拟 Java properties 的反斜杠转义（`D\:/soft/Android/Sdk` → `D:\soft\Android\Sdk`）；依次取 `android\local.properties`、根 `local.properties`、`ANDROID_HOME`、`ANDROID_SDK_ROOT`、`%LOCALAPPDATA%\Android\Sdk`。
- **sdkmanager**：在 `$SdkDir\cmdline-tools` 递归查找 `sdkmanager.bat`（按完整路径倒序取第一个），再回退 PATH。
- **SDK 组件**：直接检查关键文件是否存在，避免每次运行都启动较慢的 `sdkmanager --list`；`build-tools` 用 `[version]::TryParse` 判断是否存在 ≥ 34.0.0 的版本目录。

### 4.7 安装器实现要点

| 依赖 | 来源 / 命令 | 权限 | 备注 |
| --- | --- | --- | --- |
| Rust 工具链 | `https://win.rustup.rs/x86_64` → `rustup-init.exe -y --default-toolchain stable --profile minimal` | 用户级 | 安装后 `Add-ToSessionPath` 把 `%USERPROFILE%\.cargo\bin` 加入当前进程 PATH，后续步骤立即可见 |
| Rust target | `rustup target add <triple>` | 用户级 | 复用已定位的 `rustup.exe` |
| MSVC Build Tools | `https://aka.ms/vs/17/release/vs_BuildTools.exe --quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended` | 提权 | 成功码 0/3010/1641 |
| NSIS | `winget install --id NSIS.NSIS -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity` | 提权 | 未找到 winget 时抛出异常并提示手动安装 |
| Gradle | `https://services.gradle.org/distributions/gradle-8.10.2-bin.zip` | 用户级 | SHA256 校验；解压到 `%LOCALAPPDATA%\Programs\Gradle\gradle-8.10.2`（先清空旧目录） |
| JDK 17 | `https://api.adoptium.net/v3/installer/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse?project=jdk` → `msiexec /i <msi> /qn /norestart` | 提权 | 安装后重新检测并更新当前会话 `JAVA_HOME` 与 PATH |
| Android cmdline-tools | 解析 `https://dl.google.com/android/repository/repository2-3.xml` 中 `cmdline-tools;latest` 的 Windows archive，失败回退 `commandlinetools-win-13114758_latest.zip` | 用户级 | 解压到 `<SDK>\cmdline-tools\latest` |
| Android 许可 | `sdkmanager.bat --sdk_root=<SDK> --licenses < yes.txt`（经 `cmd.exe /d /c ""...""`） | 用户级 | 响应文件含 100 行 `y`，写入 `$TempDir` |
| Android 组件 | `sdkmanager.bat --sdk_root=<SDK> "platforms;android-35" "build-tools;34.0.0" "platform-tools" "ndk;27.2.12479018" < yes.txt` | 用户级 | 只传 `Get-MissingAndroidPackages` 返回的缺失项 |

`cmd.exe /c` 的引号约定：整体命令用 `/d /c ""...""` 包裹（外层引号给 cmd，内层引号给可执行文件路径），重定向放在内层引号内。

### 4.8 构建任务

- **Windows**（`$Job.Id -eq 'windows'`）：会话内先把 Cargo bin 加入 PATH，然后依次执行三步（工作目录均为仓库根）：
  1. `cargo.exe build --release -p coninote-win`
  2. `cargo.exe test -p coninote-core -- --test-threads=1`（单线程运行，避免并行 LAN 同步测试争用端口导致偶发失败）
  3. `makensis.exe <root>\installer\coninote.nsi`（NSIS 脚本内的相对路径以脚本所在目录解析，产物写入 `dist\ConiNote-Setup-0.1.0.exe`）
  - 产物：`target\release\coninote.exe` 与 `dist\ConiNote-Setup-*.exe`（取最新修改时间）；目标文件夹优先 `dist`，否则 `target\release`。
- **Android**（`$Job.Id -eq 'android'`）：
  - 执行前把 `$env:ANDROID_HOME` / `$env:ANDROID_SDK_ROOT` 设为解析出的 `$script:SdkDir`；`$env:JAVA_HOME` 设为检测到的 JDK 并把它与 Cargo bin 加入 PATH；若使用便携 Gradle 则把其 `bin` 加入 PATH。
  - 文件：`$env:SystemRoot\System32\cmd.exe`，参数 `/d /c ""<android\gradlew.bat 或 gradle.bat>" assembleDebug"`，工作目录 `<root>\android`。
  - 产物：`android\app\build\outputs\apk\debug\app-debug.apk`。
- 图形模式每个任务新建进度窗口，上一个成功窗口在新任务开始前关闭（`Close-ProgressUi`），最终只保留最后一个任务的窗口用于成功展示；失败窗口直接保留。
- `Invoke-BuildJob` 在图形模式捕获异常后设置 `$script:FailureHandled = $true` 并重新抛出，避免主流程 `catch` 重复弹窗。

### 4.9 主流程与退出码

```
Choice 为空 → Show-ChoiceDialog；仍为空 → exit 0（用户取消选择）
TempDir = %TEMP%\coninote-build-<GUID>
try
  deps = Get-RequiredDependencies
  envReady = Invoke-EnvironmentSetup
  若 !envReady → exitCode = 1
  否则若 CheckOnly → exitCode = 0
  否则 执行构建任务 → 展示结果/失败 → 成功 exitCode = 0
catch → 打印「构建失败」；图形模式且未处理则弹错误框；exitCode = 1
finally → 删除 TempDir
exit $exitCode
```

| 退出码 | 含义 |
| --- | --- |
| 0 | 成功；选择窗口取消；`-CheckOnly` 全部通过 |
| 1 | 任一环境检查失败/安装取消或失败/复检失败；任一构建任务失败；未捕获异常 |
| 其他非 0 | 参数校验失败（PowerShell 抛出）等 |

### 4.10 UI 事件与状态管理

- 单线程 STA + `[System.Windows.Forms.Application]::DoEvents()` 消息泵；耗时循环（进程轮询、下载）内持续调用 `Update-ProgressUi` 刷新控件。
- 进度窗口默认 `AllowClose = $false`，`FormClosing` 事件取消关闭；成功/失败处理函数将 `AllowClose` 置 `$true` 后才允许关闭。
- 按钮点击处理器通过 `$sender.Tag` 取得 `$ui` 哈希表，操作「打开目标文件夹」「复制日志」「关闭」。
- `Show-ProgressFailure` / `Show-ProgressSuccess` 最后调用 `Wait-ProgressUiClosed` 阻塞直到用户关闭窗口，形成清晰的终态停留点。

## 5. 扩展指南

### 5.1 新增一个构建目标

1. 在 `Get-BuildJobs` 中根据新的 `$SelectedChoice` 追加任务（`Id`、`Title`）。
2. 在 `Invoke-BuildJob` 中为新的 `Id` 准备环境变量并返回 `Get-XxxBuildSteps` 生成的步骤列表。
3. 在 `Get-BuildResultDetails` 与 `Get-BuildTargetFolders` 中补充产物路径与目录。
4. 在 `Show-ChoiceDialog` 增加按钮，并在 `param` 的 `ValidateSet` 与 `$includeWindows` / `$includeAndroid` 判断中支持新编号。
5. 更新文档与 `build.cmd` 用法说明。

### 5.2 新增一个环境依赖

1. 写检测函数 `Test-Xxx`：只读、快速、返回 `@{ Ok; Detail }`，Detail 使用中文并说明缺失原因或找到的位置。优先检查确切文件存在性，避免每次启动重型工具。
2. 写安装函数 `Install-Xxx -Ui $ui`：使用 `Invoke-DownloadWithProgress` 与 `Invoke-WithProgress`；需要提权时加 `-Elevated`；下载包放 `$script:TempDir`；需要校验哈希则校验；安装后如需在当前会话生效，更新 `$env:PATH` / `$env:JAVA_HOME`。
3. 在 `Get-RequiredDependencies` 的对应平台分支追加依赖描述（所有字段齐全，`Manual` 写清楚可直接复制的手动命令）。
4. 若安装器会连带满足其他项，无需特殊处理——`Invoke-EnvironmentSetup` 会在每项安装前重新检测。
5. 在 `-CheckOnly` 与桌面干净环境下验证检测、安装、复检全流程。

### 5.3 调整构建脚本或产物路径

- 只改 `Get-WindowsBuildSteps` / `Get-AndroidBuildSteps` 的命令与工作目录；保持「成功窗口展示产物并支持打开目录」的行为。

## 6. 兼容性与排错

### 6.1 PowerShell 5.1 注意事项

- **编码**：`build_gui.ps1` 必须是 UTF-8 with BOM。无 BOM 时中文在 PS 5.1 下按系统 ANSI 代码页解释。
- **`ExitCode` 需先取 `Handle`**：见 `Invoke-WithProgress`，否则可能读到 `$null`。
- **`$HOME` 是只读自动变量**：脚本内不要用 `$home` 作为局部变量名（JDK 路径变量使用 `$javaHome`）。
- **`Start-Process -Verb RunAs` 不能同时使用输出重定向**：提权安装器只能显示在单独窗口或静默运行，进度通过状态文本与退出码体现。
- **`GetNewClosure` 与 `$sender.Tag`**：事件处理器使用 `$sender.Tag` 而非闭包捕获局部变量，避免作用域陷阱（选择窗口按钮除外，它用 `GetNewClosure()`）。
- **路径与参数引号**：统一用 `-LiteralPath`；传给子进程的参数用 `Join-ProcessArguments` 转义；`cmd /c` 注意双层引号。
- **`FileShare.ReadWrite`**：读取正在写入的日志文件时必须允许共享写，否则轮询会抛异常。
- **`[System.Windows.Forms.Application]::DoEvents()`**：在长时间同步循环中防止窗口假死；不要在本流程中跨线程操作控件。

### 6.2 常见问题定位

| 现象 | 排查方向 |
| --- | --- |
| 双击后无中文或乱码 | `build_gui.ps1` 是否保存为 UTF-8 BOM；`build.cmd` 是否执行了 `chcp 65001` |
| 检测总显示缺失，但命令行里命令可用 | 检测逻辑是否只检查 PATH 或固定目录；确认当前进程 PATH 是否已在安装后被 `Add-ToSessionPath` 更新 |
| JDK/MSVC 刚安装完复检仍失败 | 新装环境变量可能需要新终端/重启；查看弹出说明并重开 `build.cmd` |
| Android 构建找不到 SDK / 用了错误 JDK | 检查 `android\local.properties` 的 `sdk.dir` 转义；`Invoke-BuildJob` 是否已设置 `ANDROID_HOME` / `ANDROID_SDK_ROOT` / `JAVA_HOME` |
| Windows 构建测试失败 | 查看失败窗口或命令行尾部输出；脚本以 `--test-threads=1` 运行核心测试，若仍失败可按提示单独运行 `cargo test -p coninote-core` 定位 |
| 构建失败但看不到原因 | 图形模式失败窗口保留完整尾部日志，可点「复制日志」；命令行模式最后 15 行输出会作为异常详情打印 |
| 下载卡住或失败 | 检查网络/代理与对应官方域名连通性；`Invoke-DownloadWithProgress` 超时 60s/300s；Gradle 校验失败会抛异常并打印实际哈希 |
| 提权安装器无输出 | 正常现象：`-Elevated` 分支不重定向输出，观察 UAC 与安装窗口/后续复检结果 |

### 6.3 验证清单

```powershell
# 仅检查环境（不弹窗、不安装）
.\build.cmd 3 -CheckOnly

# 命令行构建（无 UI）
.\build.cmd 2
.\build.cmd 3
.\build.cmd 1

# 图形界面
.\build.cmd
```

- 在环境齐全、缺失部分依赖、构建故意失败三种情况下分别确认退出码与 UI 终态。
- 确认 `%TEMP%\coninote-build-*` 已清理，`dist\ConiNote-Setup-0.1.0.exe` 与 `android\app\build\outputs\apk\debug\app-debug.apk` 路径正确。
- 路径含空格与中文时重复验证。

## 7. 安全与边界

- 所有安装仅来自官方来源；Gradle 包校验 SHA256；提权操作弹出 UAC 由用户确认，脚本不绕过 UAC。
- 仅写入仓库构建输出目录（`dist\`、`target\`、`android\app\build\`）、`%LOCALAPPDATA%\Programs\Gradle` 工具缓存与系统临时目录；不修改用户文档、配置或数据库。
- 删除操作仅限于本次创建的 `$TempDir` 与 Gradle / cmdline-tools 的目标安装目录（覆盖前先清空自身工具缓存目录）。
- 不持久化修改机器级 `PATH` 或执行策略；环境变量调整仅作用于当前 PowerShell 进程（安装器自身写入的系统环境变量除外）。
