param(
    [ValidateSet('1', '2', '3')]
    [string]$Choice = '',
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot
$script:AppTitle = 'ConiNote 构建'
$script:FromGui = -not $Choice
$script:TempDir = $null
$script:SdkDir = $null
$script:GradleVersion = '8.10.2'
$script:FailureHandled = $false
[System.Net.ServicePointManager]::SecurityProtocol = [System.Net.SecurityProtocolType]::Tls12

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

# ---------------------------------------------------------------- UI helpers

function Show-ChoiceDialog {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = $script:AppTitle
    $form.ClientSize = New-Object System.Drawing.Size(430, 326)
    $form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedDialog
    $form.MaximizeBox = $false
    $form.MinimizeBox = $false
    $form.TopMost = $true
    $form.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 10)
    $form.BackColor = [System.Drawing.Color]::White

    $title = New-Object System.Windows.Forms.Label
    $title.Text = '请选择要构建的目标：'
    $title.AutoSize = $true
    $title.Location = New-Object System.Drawing.Point(24, 20)
    $title.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 11, [System.Drawing.FontStyle]::Bold)
    $form.Controls.Add($title)

    $hint = New-Object System.Windows.Forms.Label
    $hint.Text = '构建前会自动检查环境，缺失时逐步确认并自动安装。'
    $hint.AutoSize = $true
    $hint.Location = New-Object System.Drawing.Point(24, 48)
    $hint.ForeColor = [System.Drawing.Color]::DimGray
    $form.Controls.Add($hint)

    $state = @{ Choice = $null }
    $items = @(
        @{ Number = '1'; Text = '1. 构建全部（Windows + Android）' },
        @{ Number = '2'; Text = '2. 仅构建 Windows' },
        @{ Number = '3'; Text = '3. 仅构建 Android' }
    )
    $y = 84
    foreach ($item in $items) {
        $button = New-Object System.Windows.Forms.Button
        $button.Text = $item.Text
        $button.Location = New-Object System.Drawing.Point(24, $y)
        $button.Size = New-Object System.Drawing.Size(382, 46)
        $button.TextAlign = [System.Drawing.ContentAlignment]::MiddleLeft
        $button.Padding = New-Object System.Windows.Forms.Padding(12, 0, 0, 0)
        $button.BackColor = [System.Drawing.Color]::White
        $button.UseVisualStyleBackColor = $false
        $number = $item.Number
        $button.Add_Click({
            $state.Choice = $number
            $form.Close()
        }.GetNewClosure())
        $form.Controls.Add($button)
        $y += 54
    }

    $cancel = New-Object System.Windows.Forms.Button
    $cancel.Text = '取消'
    $cancel.Location = New-Object System.Drawing.Point(326, 270)
    $cancel.Size = New-Object System.Drawing.Size(80, 34)
    $cancel.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $form.Controls.Add($cancel)
    $form.CancelButton = $cancel

    [void]$form.ShowDialog()
    $form.Dispose()
    return $state.Choice
}

function Show-ConfirmInstallDialog {
    param(
        [hashtable]$Dep,
        [int]$Step,
        [int]$Total,
        [string]$Detail
    )
    $form = New-Object System.Windows.Forms.Form
    $form.Text = ($script:AppTitle + ' - 环境安装 (' + $Step + '/' + $Total + ')')
    $form.ClientSize = New-Object System.Drawing.Size(580, 420)
    $form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedDialog
    $form.MaximizeBox = $false
    $form.MinimizeBox = $false
    $form.TopMost = $true
    $form.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 10)
    $form.BackColor = [System.Drawing.Color]::White

    $heading = New-Object System.Windows.Forms.Label
    $heading.Text = ('缺少构建环境（第 ' + $Step + ' / ' + $Total + ' 项）')
    $heading.AutoSize = $true
    $heading.Location = New-Object System.Drawing.Point(24, 20)
    $heading.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 11, [System.Drawing.FontStyle]::Bold)
    $form.Controls.Add($heading)

    $name = New-Object System.Windows.Forms.Label
    $name.Text = $Dep.Name
    $name.Location = New-Object System.Drawing.Point(24, 54)
    $name.Size = New-Object System.Drawing.Size(532, 30)
    $name.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 11, [System.Drawing.FontStyle]::Bold)
    $name.ForeColor = [System.Drawing.Color]::FromArgb(180, 40, 40)
    $form.Controls.Add($name)

    $body = New-Object System.Windows.Forms.TextBox
    $body.Multiline = $true
    $body.ReadOnly = $true
    $body.ScrollBars = [System.Windows.Forms.ScrollBars]::Vertical
    $body.Location = New-Object System.Drawing.Point(24, 92)
    $body.Size = New-Object System.Drawing.Size(532, 244)
    $body.BackColor = [System.Drawing.Color]::FromArgb(248, 248, 248)
    $text = '检测结果：' + $Detail + [Environment]::NewLine + [Environment]::NewLine
    $text += '用途：' + $Dep.Reason + [Environment]::NewLine + [Environment]::NewLine
    $text += '自动安装将执行：' + [Environment]::NewLine + $Dep.InstallDescription + [Environment]::NewLine + [Environment]::NewLine
    $text += '预计耗时：' + $Dep.Estimate
    if ($Dep.RequiresAdmin) {
        $text += [Environment]::NewLine + [Environment]::NewLine + '注意：此步骤需要管理员权限，稍后会弹出 Windows 用户账户控制（UAC）窗口，请选择“是”。'
    }
    $body.Text = $text
    $form.Controls.Add($body)

    $install = New-Object System.Windows.Forms.Button
    $install.Text = '自动安装并继续'
    $install.Location = New-Object System.Drawing.Point(336, 358)
    $install.Size = New-Object System.Drawing.Size(136, 38)
    $install.DialogResult = [System.Windows.Forms.DialogResult]::OK
    $form.Controls.Add($install)

    $cancel = New-Object System.Windows.Forms.Button
    $cancel.Text = '取消构建'
    $cancel.Location = New-Object System.Drawing.Point(482, 358)
    $cancel.Size = New-Object System.Drawing.Size(92, 38)
    $cancel.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $form.Controls.Add($cancel)

    $form.AcceptButton = $install
    $form.CancelButton = $cancel
    $result = $form.ShowDialog()
    $form.Dispose()
    return ($result -eq [System.Windows.Forms.DialogResult]::OK)
}

function Show-ManualInstructions {
    param([hashtable]$Dep, [string]$Detail)
    $text = '已取消自动安装。' + [Environment]::NewLine + [Environment]::NewLine
    $text += '缺少：' + $Dep.Name + [Environment]::NewLine + $Detail + [Environment]::NewLine + [Environment]::NewLine
    $text += '可稍后手动安装：' + [Environment]::NewLine + $Dep.Manual
    [void][System.Windows.Forms.MessageBox]::Show($text, $script:AppTitle, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Information)
}

function New-ProgressUi {
    param([string]$Title, [string]$Status)
    $form = New-Object System.Windows.Forms.Form
    $form.Text = $Title
    $form.ClientSize = New-Object System.Drawing.Size(700, 480)
    $form.MinimumSize = New-Object System.Drawing.Size(600, 400)
    $form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::Sizable
    $form.MaximizeBox = $true
    $form.MinimizeBox = $true
    $form.ControlBox = $true
    $form.TopMost = $true
    $form.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 10)
    $form.BackColor = [System.Drawing.Color]::White

    $heading = New-Object System.Windows.Forms.Label
    $heading.Text = $Title
    $heading.Location = New-Object System.Drawing.Point(20, 16)
    $heading.Size = New-Object System.Drawing.Size(660, 28)
    $heading.Anchor = [System.Windows.Forms.AnchorStyles]::Top -bor [System.Windows.Forms.AnchorStyles]::Left -bor [System.Windows.Forms.AnchorStyles]::Right
    $heading.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 11, [System.Drawing.FontStyle]::Bold)
    $form.Controls.Add($heading)

    $statusLabel = New-Object System.Windows.Forms.Label
    $statusLabel.Text = $Status
    $statusLabel.Location = New-Object System.Drawing.Point(20, 50)
    $statusLabel.Size = New-Object System.Drawing.Size(660, 40)
    $statusLabel.Anchor = [System.Windows.Forms.AnchorStyles]::Top -bor [System.Windows.Forms.AnchorStyles]::Left -bor [System.Windows.Forms.AnchorStyles]::Right
    $form.Controls.Add($statusLabel)

    $bar = New-Object System.Windows.Forms.ProgressBar
    $bar.Location = New-Object System.Drawing.Point(20, 94)
    $bar.Size = New-Object System.Drawing.Size(660, 22)
    $bar.Anchor = [System.Windows.Forms.AnchorStyles]::Top -bor [System.Windows.Forms.AnchorStyles]::Left -bor [System.Windows.Forms.AnchorStyles]::Right
    $bar.Style = [System.Windows.Forms.ProgressBarStyle]::Marquee
    $bar.MarqueeAnimationSpeed = 30
    $form.Controls.Add($bar)

    $elapsed = New-Object System.Windows.Forms.Label
    $elapsed.Text = '已用时 0 秒'
    $elapsed.Location = New-Object System.Drawing.Point(20, 122)
    $elapsed.Size = New-Object System.Drawing.Size(660, 22)
    $elapsed.Anchor = [System.Windows.Forms.AnchorStyles]::Top -bor [System.Windows.Forms.AnchorStyles]::Left -bor [System.Windows.Forms.AnchorStyles]::Right
    $elapsed.ForeColor = [System.Drawing.Color]::DimGray
    $form.Controls.Add($elapsed)

    $log = New-Object System.Windows.Forms.TextBox
    $log.Multiline = $true
    $log.ReadOnly = $true
    $log.WordWrap = $true
    $log.ScrollBars = [System.Windows.Forms.ScrollBars]::Vertical
    $log.Location = New-Object System.Drawing.Point(20, 150)
    $log.Size = New-Object System.Drawing.Size(660, 270)
    $log.Anchor = [System.Windows.Forms.AnchorStyles]::Top -bor [System.Windows.Forms.AnchorStyles]::Bottom -bor [System.Windows.Forms.AnchorStyles]::Left -bor [System.Windows.Forms.AnchorStyles]::Right
    $log.BackColor = [System.Drawing.Color]::FromArgb(247, 247, 247)
    $log.Font = New-Object System.Drawing.Font('Consolas', 9)
    $form.Controls.Add($log)

    $folderButton = New-Object System.Windows.Forms.Button
    $folderButton.Text = '打开目标文件夹'
    $folderButton.Location = New-Object System.Drawing.Point(316, 436)
    $folderButton.Size = New-Object System.Drawing.Size(140, 32)
    $folderButton.Anchor = [System.Windows.Forms.AnchorStyles]::Bottom -bor [System.Windows.Forms.AnchorStyles]::Right
    $folderButton.Enabled = $false
    $form.Controls.Add($folderButton)

    $copyButton = New-Object System.Windows.Forms.Button
    $copyButton.Text = '复制日志'
    $copyButton.Location = New-Object System.Drawing.Point(466, 436)
    $copyButton.Size = New-Object System.Drawing.Size(106, 32)
    $copyButton.Anchor = [System.Windows.Forms.AnchorStyles]::Bottom -bor [System.Windows.Forms.AnchorStyles]::Right
    $form.Controls.Add($copyButton)

    $closeButton = New-Object System.Windows.Forms.Button
    $closeButton.Text = '关闭'
    $closeButton.Location = New-Object System.Drawing.Point(582, 436)
    $closeButton.Size = New-Object System.Drawing.Size(98, 32)
    $closeButton.Anchor = [System.Windows.Forms.AnchorStyles]::Bottom -bor [System.Windows.Forms.AnchorStyles]::Right
    $closeButton.Enabled = $false
    $form.Controls.Add($closeButton)

    $ui = @{
        Form = $form
        Heading = $heading
        Status = $statusLabel
        Bar = $bar
        Elapsed = $elapsed
        Log = $log
        FolderButton = $folderButton
        CopyButton = $copyButton
        CloseButton = $closeButton
        TargetFolders = @()
        StartTime = Get-Date
        Marquee = $true
        AllowClose = $false
        Failed = $false
    }
    $folderButton.Tag = $ui
    $copyButton.Tag = $ui
    $closeButton.Tag = $ui
    $folderButton.Add_Click({
        param($sender, $e)
        $state = $sender.Tag
        try { Open-TargetFolders -Folders $state.TargetFolders | Out-Null } catch {
            [void][System.Windows.Forms.MessageBox]::Show($state.Form, ('无法打开目标文件夹：' + [Environment]::NewLine + $_.Exception.Message), $script:AppTitle, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Warning)
        }
    })
    $copyButton.Add_Click({
        param($sender, $e)
        $state = $sender.Tag
        try { [System.Windows.Forms.Clipboard]::SetText($state.Log.Text) } catch {}
    })
    $closeButton.Add_Click({
        param($sender, $e)
        $state = $sender.Tag
        $state.AllowClose = $true
        $state.Form.Close()
    })
    $form.Add_FormClosing({
        param($sender, $e)
        $state = $sender.Tag
        if ($state -and -not $state.AllowClose) {
            $e.Cancel = $true
        }
    })
    $form.Tag = $ui
    $form.Show()
    [System.Windows.Forms.Application]::DoEvents()
    return $ui
}

function Update-ProgressUi {
    param(
        $Ui,
        [string]$Status = $null,
        [int]$Percent = -1,
        [string]$LogLine = $null
    )
    if ($null -eq $Ui) { return }
    if ($null -ne $Status) { $Ui.Status.Text = $Status }
    if ($Percent -ge 0) {
        if ($Ui.Marquee) {
            $Ui.Bar.Style = [System.Windows.Forms.ProgressBarStyle]::Continuous
            $Ui.Marquee = $false
        }
        $value = [Math]::Max(0, [Math]::Min(100, $Percent))
        $Ui.Bar.Value = $value
    } elseif (-not $Ui.Marquee) {
        $Ui.Bar.Style = [System.Windows.Forms.ProgressBarStyle]::Marquee
        $Ui.Marquee = $true
    }
    if ($null -ne $LogLine -and $LogLine.Length -gt 0) {
        if ($Ui.Log.Text.Length -gt 0) { $Ui.Log.AppendText([Environment]::NewLine) }
        $Ui.Log.AppendText($LogLine)
    }
    $seconds = [int]((Get-Date) - $Ui.StartTime).TotalSeconds
    $Ui.Elapsed.Text = '已用时 ' + $seconds + ' 秒'
    [System.Windows.Forms.Application]::DoEvents()
}

function Close-ProgressUi {
    param($Ui)
    if ($null -eq $Ui) { return }
    try {
        $Ui.AllowClose = $true
        if ($Ui.Form -and -not $Ui.Form.IsDisposed) { $Ui.Form.Close() }
        if ($Ui.Form) { $Ui.Form.Dispose() }
    } catch {}
    [System.Windows.Forms.Application]::DoEvents()
}

function Wait-ProgressUiClosed {
    param($Ui)
    if ($null -eq $Ui -or $null -eq $Ui.Form) { return }
    while (-not $Ui.Form.IsDisposed) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 50
    }
    [System.Windows.Forms.Application]::DoEvents()
}

function Show-ProgressFailure {
    param(
        $Ui,
        [string]$ErrorMessage,
        [string]$Caption = ($script:AppTitle + ' - 构建失败'),
        [string]$Hint = ''
    )
    if ($null -ne $Ui -and $null -ne $Ui.Form -and -not $Ui.Form.IsDisposed) {
        $Ui.Failed = $true
        $Ui.AllowClose = $true
        $Ui.Status.Text = '失败：' + (($ErrorMessage -split "\r?\n")[0])
        $Ui.Status.ForeColor = [System.Drawing.Color]::FromArgb(180, 30, 30)
        $Ui.Bar.Style = [System.Windows.Forms.ProgressBarStyle]::Continuous
        $Ui.Bar.Value = 0
        $Ui.Marquee = $false
        $Ui.CloseButton.Enabled = $true
        if ($Ui.Form.Text -notmatch '失败') { $Ui.Form.Text = $Ui.Form.Text + ' - 失败' }
        $seconds = [int]((Get-Date) - $Ui.StartTime).TotalSeconds
        $Ui.Elapsed.Text = '已用时 ' + $seconds + ' 秒'
        try {
            if ($Ui.Log.Text.Length -gt 0) { $Ui.Log.AppendText([Environment]::NewLine) }
            $Ui.Log.AppendText('============================================================' + [Environment]::NewLine)
            $Ui.Log.AppendText($ErrorMessage + [Environment]::NewLine)
            if ($Hint) { $Ui.Log.AppendText($Hint + [Environment]::NewLine) }
            $Ui.Log.AppendText('日志窗口保持打开，请向上滚动查看完整输出；关闭窗口后本次流程结束。')
            $Ui.Log.SelectionStart = $Ui.Log.Text.Length
            $Ui.Log.ScrollToCaret()
        } catch {}
        [System.Windows.Forms.Application]::DoEvents()

        $boxText = $ErrorMessage
        if ($Hint) { $boxText += [Environment]::NewLine + [Environment]::NewLine + $Hint }
        $boxText += [Environment]::NewLine + [Environment]::NewLine + '日志窗口会保持打开，点击“确定”后可查看完整日志；关闭日志窗口后程序退出。'
        [void][System.Windows.Forms.MessageBox]::Show($Ui.Form, $boxText, $Caption, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Error)
        Wait-ProgressUiClosed -Ui $Ui
        return
    }
    [void][System.Windows.Forms.MessageBox]::Show($ErrorMessage, $Caption, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Error)
}

function Open-TargetFolders {
    param([string[]]$Folders)
    $opened = 0
    foreach ($folder in @($Folders | Select-Object -Unique)) {
        if ([string]::IsNullOrWhiteSpace($folder)) { continue }
        if (-not (Test-Path -LiteralPath $folder)) { continue }
        Start-Process -FilePath 'explorer.exe' -ArgumentList ('"' + $folder + '"')
        $opened++
    }
    return $opened
}

function Show-ProgressSuccess {
    param(
        $Ui,
        [string]$Message,
        [string[]]$TargetFolders = @()
    )
    if ($null -eq $Ui -or $null -eq $Ui.Form -or $Ui.Form.IsDisposed) {
        [void][System.Windows.Forms.MessageBox]::Show($Message, $script:AppTitle, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Information)
        return
    }
    $Ui.AllowClose = $true
    $Ui.Failed = $false
    $Ui.Status.Text = '构建成功。可点击“打开目标文件夹”查看产物，或点击“关闭”退出。'
    $Ui.Status.ForeColor = [System.Drawing.Color]::FromArgb(0, 128, 0)
    $Ui.Bar.Style = [System.Windows.Forms.ProgressBarStyle]::Continuous
    $Ui.Bar.Value = 100
    $Ui.Marquee = $false
    $Ui.CloseButton.Enabled = $true
    $Ui.TargetFolders = @($TargetFolders | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -Unique)
    $Ui.FolderButton.Enabled = ($Ui.TargetFolders.Count -gt 0)
    if ($Ui.Heading.Text -notmatch '构建完成') { $Ui.Heading.Text = $Ui.Heading.Text + ' - 构建完成' }
    if ($Ui.Form.Text -notmatch '构建完成') { $Ui.Form.Text = $Ui.Form.Text + ' - 构建完成' }
    $seconds = [int]((Get-Date) - $Ui.StartTime).TotalSeconds
    $Ui.Elapsed.Text = '已用时 ' + $seconds + ' 秒'
    try {
        if ($Ui.Log.Text.Length -gt 0) { $Ui.Log.AppendText([Environment]::NewLine) }
        $Ui.Log.AppendText('============================================================' + [Environment]::NewLine)
        $Ui.Log.AppendText($Message)
        $Ui.Log.SelectionStart = $Ui.Log.Text.Length
        $Ui.Log.ScrollToCaret()
    } catch {}
    [System.Windows.Forms.Application]::DoEvents()
    Wait-ProgressUiClosed -Ui $Ui
}

# ---------------------------------------------------------------- process / download helpers

function Add-ToSessionPath {
    param([string]$Directory)
    if ([string]::IsNullOrWhiteSpace($Directory)) { return }
    if (-not (Test-Path -LiteralPath $Directory)) { return }
    $parts = $env:PATH -split ';'
    if ($parts -notcontains $Directory) {
        $env:PATH = $Directory + ';' + $env:PATH
    }
}

function Quote-ProcessArg {
    param([string]$Argument)
    if ($null -eq $Argument -or $Argument.Length -eq 0) { return '""' }
    if ($Argument -notmatch '[\s"]') { return $Argument }
    return '"' + ($Argument -replace '"', '\"') + '"'
}

function Join-ProcessArguments {
    param([string[]]$Arguments)
    $quoted = @()
    foreach ($a in $Arguments) { $quoted += (Quote-ProcessArg $a) }
    return ($quoted -join ' ')
}

function Read-LogTail {
    param([string]$Path, [int]$Tail = 60)
    if (-not (Test-Path -LiteralPath $Path)) { return @() }
    try {
        $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        $sr = New-Object System.IO.StreamReader($fs, [System.Text.Encoding]::UTF8)
        $text = $sr.ReadToEnd()
        $sr.Close()
        $fs.Close()
        if ([string]::IsNullOrEmpty($text)) { return @() }
        $lines = @($text -split "\`r?\`n" | Where-Object { $_ -ne '' })
        if ($lines.Count -gt $Tail) {
            return $lines[($lines.Count - $Tail)..($lines.Count - 1)]
        }
        return $lines
    } catch {
        return @()
    }
}

function Invoke-WithProgress {
    param(
        [string]$FilePath,
        [string]$ArgumentLine,
        [string]$WorkingDirectory = $script:Root,
        $Ui = $null,
        [string]$Status = '正在执行...',
        [int[]]$SuccessCodes = @(0),
        [switch]$Elevated
    )
    Update-ProgressUi -Ui $Ui -Status $Status -Percent -1
    $outFile = Join-Path $script:TempDir ('log-' + [guid]::NewGuid().ToString('N') + '.out')
    $errFile = Join-Path $script:TempDir ('log-' + [guid]::NewGuid().ToString('N') + '.err')
    $start = Get-Date
    $process = $null
    if ($Elevated) {
        Update-ProgressUi -Ui $Ui -LogLine ('执行：' + $FilePath + ' ' + $ArgumentLine)
        Update-ProgressUi -Ui $Ui -LogLine '如果出现用户账户控制（UAC）窗口，请选择“是”。'
        $process = Start-Process -FilePath $FilePath -ArgumentList $ArgumentLine -WorkingDirectory $WorkingDirectory -Verb RunAs -PassThru
    } else {
        $process = Start-Process -FilePath $FilePath -ArgumentList $ArgumentLine -WorkingDirectory $WorkingDirectory -PassThru -WindowStyle Hidden -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    }
    # PowerShell 5.1 的 Process.ExitCode 必须在进程退出前先取一次 Handle 才会被缓存。
    try { $null = $process.Handle } catch {}

    $lastTail = ''
    $lastRefresh = [DateTime]::MinValue
    while (-not $process.HasExited) {
        Start-Sleep -Milliseconds 150
        if ($null -ne $Ui) {
            $seconds = [int]((Get-Date) - $start).TotalSeconds
            $Ui.Elapsed.Text = '已用时 ' + $seconds + ' 秒'
            if (-not $Elevated -and ((Get-Date) - $lastRefresh).TotalMilliseconds -ge 300) {
                $lastRefresh = Get-Date
                $lines = @()
                $lines += (Read-LogTail -Path $outFile -Tail 45)
                $lines += (Read-LogTail -Path $errFile -Tail 25)
                $text = ($lines -join [Environment]::NewLine)
                if ($text -ne $lastTail) {
                    $lastTail = $text
                    $Ui.Log.Text = $text
                    $Ui.Log.SelectionStart = $Ui.Log.Text.Length
                    $Ui.Log.ScrollToCaret()
                }
            }
            [System.Windows.Forms.Application]::DoEvents()
        }
    }
    $process.WaitForExit()
    $exitCode = $process.ExitCode

    $outText = ''
    $errText = ''
    $combinedLines = @()
    if (-not $Elevated) {
        if (Test-Path -LiteralPath $outFile) { $outText = [System.IO.File]::ReadAllText($outFile) }
        if (Test-Path -LiteralPath $errFile) { $errText = [System.IO.File]::ReadAllText($errFile) }
        if ($outText) { $combinedLines += ($outText -split "\`r?\`n") }
        if ($errText) { $combinedLines += ($errText -split "\`r?\`n") }
        $combinedLines = @($combinedLines | Where-Object { $_ -ne '' })
        if ($null -ne $Ui) {
            $tail = $combinedLines
            if ($tail.Count -gt 3000) { $tail = $tail[($tail.Count - 3000)..($tail.Count - 1)] }
            $Ui.Log.Text = ($tail -join [Environment]::NewLine)
            $Ui.Log.SelectionStart = $Ui.Log.Text.Length
            $Ui.Log.ScrollToCaret()
        }
    } else {
        if ($null -ne $Ui) { Update-ProgressUi -Ui $Ui -LogLine ('进程已退出，退出码：' + $exitCode) }
    }
    if (-not $script:FromGui) {
        if ($outText) { Write-Host $outText.TrimEnd() }
        if ($errText) { Write-Host $errText.TrimEnd() }
    }
    foreach ($f in @($outFile, $errFile)) {
        if (Test-Path -LiteralPath $f) { Remove-Item -LiteralPath $f -Force -ErrorAction SilentlyContinue }
    }
    if ($SuccessCodes -notcontains $exitCode) {
        $detail = ''
        if ($combinedLines.Count -gt 0) {
            $tailLines = $combinedLines
            if ($tailLines.Count -gt 15) { $tailLines = $tailLines[($tailLines.Count - 15)..($tailLines.Count - 1)] }
            $detail = [Environment]::NewLine + [Environment]::NewLine + ($tailLines -join [Environment]::NewLine)
        }
        throw ('命令失败（退出码 ' + $exitCode + '）：' + $FilePath + $detail)
    }
}

function Invoke-DownloadWithProgress {
    param(
        [string]$Url,
        [string]$Destination,
        $Ui,
        [string]$DisplayName
    )
    $dir = Split-Path -Parent $Destination
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
    Update-ProgressUi -Ui $Ui -Status ('正在下载 ' + $DisplayName + '...') -Percent -1
    $response = $null
    $inputStream = $null
    $outputStream = $null
    try {
        $request = [System.Net.HttpWebRequest]::Create($Url)
        $request.UserAgent = 'ConiNoteBuild/1.0'
        $request.AllowAutoRedirect = $true
        $request.Timeout = 60000
        $request.ReadWriteTimeout = 300000
        $response = $request.GetResponse()
        $total = $response.ContentLength
        $inputStream = $response.GetResponseStream()
        $outputStream = [System.IO.File]::Create($Destination)
        $buffer = New-Object byte[] 65536
        $readTotal = [long]0
        $lastUpdate = [DateTime]::MinValue
        while (($count = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $outputStream.Write($buffer, 0, $count)
            $readTotal += $count
            if (((Get-Date) - $lastUpdate).TotalMilliseconds -ge 120) {
                $lastUpdate = Get-Date
                if ($total -gt 0) {
                    $percent = [int](($readTotal * 100) / $total)
                    $mbRead = [Math]::Round($readTotal / 1MB, 1)
                    $mbTotal = [Math]::Round($total / 1MB, 1)
                    Update-ProgressUi -Ui $Ui -Status ('正在下载 ' + $DisplayName + '：' + $mbRead + ' / ' + $mbTotal + ' MB') -Percent $percent
                } else {
                    $mbRead = [Math]::Round($readTotal / 1MB, 1)
                    Update-ProgressUi -Ui $Ui -Status ('正在下载 ' + $DisplayName + '：' + $mbRead + ' MB') -Percent -1
                }
            }
        }
        $outputStream.Close()
        $outputStream = $null
        $inputStream.Close()
        $inputStream = $null
        $response.Close()
        $response = $null
        Update-ProgressUi -Ui $Ui -Status ('已下载 ' + $DisplayName) -Percent 100
    } finally {
        if ($outputStream) { $outputStream.Close() }
        if ($inputStream) { $inputStream.Close() }
        if ($response) { $response.Close() }
    }
}

function Invoke-QuickCapture {
    param([string]$FilePath, [string]$Arguments)
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $FilePath
        $psi.Arguments = $Arguments
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $p = [System.Diagnostics.Process]::Start($psi)
        $stdout = $p.StandardOutput.ReadToEnd()
        $stderr = $p.StandardError.ReadToEnd()
        $p.WaitForExit()
        return @{ ExitCode = $p.ExitCode; Output = $stdout; Error = $stderr; Combined = ($stdout + [Environment]::NewLine + $stderr) }
    } catch {
        return @{ ExitCode = -1; Output = ''; Error = $_.Exception.Message; Combined = $_.Exception.Message }
    }
}

function Find-ExecutablePath {
    param([string]$Name, [string[]]$Fallbacks = @())
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source) { return $cmd.Source }
    foreach ($path in $Fallbacks) {
        if ($path -and (Test-Path -LiteralPath $path)) { return $path }
    }
    return $null
}

function Get-CargoBinDir {
    if ($env:CARGO_HOME) { return (Join-Path $env:CARGO_HOME 'bin') }
    return (Join-Path $env:USERPROFILE '.cargo\bin')
}

function Get-CargoExe {
    $bin = Get-CargoBinDir
    return (Find-ExecutablePath 'cargo.exe' @((Join-Path $bin 'cargo.exe')))
}

function Get-RustcExe {
    $bin = Get-CargoBinDir
    return (Find-ExecutablePath 'rustc.exe' @((Join-Path $bin 'rustc.exe')))
}

function Get-RustupExe {
    $bin = Get-CargoBinDir
    return (Find-ExecutablePath 'rustup.exe' @((Join-Path $bin 'rustup.exe')))
}

# ---------------------------------------------------------------- environment detection

function Test-RustToolchain {
    $missing = @()
    if (-not (Get-CargoExe)) { $missing += 'cargo' }
    if (-not (Get-RustcExe)) { $missing += 'rustc' }
    if (-not (Get-RustupExe)) { $missing += 'rustup' }
    if ($missing.Count -eq 0) {
        return @{ Ok = $true; Detail = 'cargo / rustc / rustup 已安装' }
    }
    return @{ Ok = $false; Detail = '未找到：' + ($missing -join '、') }
}

function Test-RustTarget {
    param([string]$Target)
    $rustup = Get-RustupExe
    if (-not $rustup) { return @{ Ok = $false; Detail = 'rustup 尚未安装' } }
    $res = Invoke-QuickCapture -FilePath $rustup -Arguments 'target list --installed'
    if ($res.ExitCode -ne 0) {
        return @{ Ok = $false; Detail = '无法读取已安装的 Rust 目标' }
    }
    $installed = @($res.Output -split "\`r?\`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    if ($installed -contains $Target) {
        return @{ Ok = $true; Detail = ('Rust 目标 ' + $Target + ' 已安装') }
    }
    return @{ Ok = $false; Detail = ('未安装 Rust 目标 ' + $Target) }
}

function Test-MsvcBuildTools {
    $programFilesX86 = [Environment]::GetFolderPath('ProgramFilesX86')
    $vswhere = Join-Path $programFilesX86 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $res = Invoke-QuickCapture -FilePath $vswhere -Arguments '-latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath'
        if ($res.ExitCode -eq 0 -and $res.Output.Trim().Length -gt 0) {
            return @{ Ok = $true; Detail = ('已找到 MSVC Build Tools：' + $res.Output.Trim()) }
        }
    }
    $link = Find-ExecutablePath 'link.exe' @()
    if ($link) {
        return @{ Ok = $true; Detail = ('在 PATH 中找到链接器：' + $link) }
    }
    return @{ Ok = $false; Detail = '未找到 Visual Studio Build Tools 的 MSVC C++ 生成工具（link.exe）' }
}

function Get-MakensisExe {
    if ($env:NSIS_MAKENSIS -and (Test-Path -LiteralPath $env:NSIS_MAKENSIS -PathType Leaf)) { return $env:NSIS_MAKENSIS }
    $pf = [Environment]::GetFolderPath('ProgramFiles')
    $pf86 = [Environment]::GetFolderPath('ProgramFilesX86')
    $fallbacks = @()
    if ($pf86) { $fallbacks += (Join-Path $pf86 'NSIS\makensis.exe') }
    if ($pf) { $fallbacks += (Join-Path $pf 'NSIS\makensis.exe') }
    if ($env:LOCALAPPDATA) { $fallbacks += (Join-Path $env:LOCALAPPDATA 'Programs\NSIS\makensis.exe') }
    $fallbacks += 'D:\soft\NSIS\makensis.exe'
    $fallbacks += (Join-Path $script:Root 'tools\nsis\makensis.exe')
    return (Find-ExecutablePath 'makensis.exe' $fallbacks)
}

function Test-NsisToolset {
    $makensis = Get-MakensisExe
    if ($makensis) { return @{ Ok = $true; Detail = ('已找到 NSIS 打包工具：' + $makensis) } }
    return @{ Ok = $false; Detail = '未找到 NSIS（makensis.exe）' }
}

function Get-JavaMajorVersion {
    param([string]$JavaExe)
    $res = Invoke-QuickCapture -FilePath $JavaExe -Arguments '-version'
    if ($res.Combined -match 'version "(\d+)(?:\.(\d+))?') {
        $major = [int]$Matches[1]
        if ($major -eq 1 -and $Matches[2]) { $major = [int]$Matches[2] }
        return $major
    }
    return 0
}

function Get-JavaCandidates {
    $candidates = @()
    if ($env:JAVA_HOME) { $candidates += (Join-Path $env:JAVA_HOME 'bin\java.exe') }
    $cmd = Get-Command java.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source) { $candidates += $cmd.Source }
    foreach ($base in @('C:\Program Files\Eclipse Adoptium', 'C:\Program Files\Java', 'C:\Program Files\Microsoft\jdk', 'D:\soft\Java')) {
        if (Test-Path -LiteralPath $base) {
            $dirs = Get-ChildItem -LiteralPath $base -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending
            foreach ($d in $dirs) { $candidates += (Join-Path $d.FullName 'bin\java.exe') }
        }
    }
    return @($candidates | Select-Object -Unique)
}

function Get-JavaHomeFromExe {
    param([string]$JavaExe)
    $info = Invoke-QuickCapture -FilePath $JavaExe -Arguments '-XshowSettings:properties -version'
    if ($info.Combined -match '(?m)^\s*java\.home\s*=\s*(.+?)\s*$') {
        return $Matches[1]
    }
    return (Split-Path -Parent (Split-Path -Parent $JavaExe))
}

function Find-JavaJdk {
    $javacCmd = Find-ExecutablePath 'javac.exe' @()
    $javacMajor = 0
    if ($javacCmd) { $javacMajor = Get-JavaMajorVersion -JavaExe $javacCmd }
    foreach ($javaExe in (Get-JavaCandidates)) {
        if (-not (Test-Path -LiteralPath $javaExe)) { continue }
        $major = Get-JavaMajorVersion -JavaExe $javaExe
        if ($major -lt 17) { continue }
        $javaDir = Split-Path -Parent $javaExe
        $javacExe = Join-Path $javaDir 'javac.exe'
        if ((Test-Path -LiteralPath $javacExe) -or ($javacMajor -ge 17)) {
            $javaHome = Get-JavaHomeFromExe -JavaExe $javaExe
            return @{ Ok = $true; Detail = ('已找到 JDK ' + $major + '：' + $javaHome); Home = $javaHome; Major = $major }
        }
    }
    return @{ Ok = $false; Detail = '未找到 JDK 17 或更高版本（需要 java 与 javac）'; Home = $null; Major = 0 }
}

function Test-JavaJdk {
    return (Find-JavaJdk)
}

function Get-GradleBat {
    $wrapper = Join-Path $script:Root 'android\gradlew.bat'
    if (Test-Path -LiteralPath $wrapper) {
        return @{ Path = $wrapper; IsWrapper = $true }
    }
    if ($env:LOCALAPPDATA) {
        $portable = Join-Path $env:LOCALAPPDATA ('Programs\Gradle\gradle-' + $script:GradleVersion + '\bin\gradle.bat')
        if (Test-Path -LiteralPath $portable) {
            return @{ Path = $portable; IsWrapper = $false }
        }
    }
    $cmd = Find-ExecutablePath 'gradle.bat' @()
    if (-not $cmd) { $cmd = Find-ExecutablePath 'gradle' @() }
    if ($cmd) { return @{ Path = $cmd; IsWrapper = $false } }
    return $null
}

function Get-GradleVersionInfo {
    param([string]$BatPath)
    if (-not $BatPath) { return $null }
    $ext = [System.IO.Path]::GetExtension($BatPath).ToLowerInvariant()
    if ($ext -eq '.bat' -or $ext -eq '.cmd') {
        $res = Invoke-QuickCapture -FilePath $env:ComSpec -Arguments ('/d /c ""' + $BatPath + '" --version"')
    } else {
        $res = Invoke-QuickCapture -FilePath $BatPath -Arguments '--version'
    }
    if ($res.Combined -match 'Gradle\s+(\d+)\.(\d+)(?:\.(\d+))?') {
        $major = [int]$Matches[1]
        $minor = [int]$Matches[2]
        $patch = 0
        if ($Matches.Count -gt 3 -and $Matches[3]) { $patch = [int]$Matches[3] }
        return @{ Major = $major; Minor = $minor; Patch = $patch; Text = ($major.ToString() + '.' + $minor.ToString() + '.' + $patch.ToString()) }
    }
    return $null
}

function Test-Gradle {
    $gradle = Get-GradleBat
    if (-not $gradle) {
        return @{ Ok = $false; Detail = '未找到 Gradle（需要 8.9 或更高版本，或 android\gradlew.bat）' }
    }
    if ($gradle.IsWrapper) {
        return @{ Ok = $true; Detail = ('使用项目自带 Gradle Wrapper：' + $gradle.Path) }
    }
    $ver = Get-GradleVersionInfo -BatPath $gradle.Path
    if (-not $ver) {
        return @{ Ok = $false; Detail = ('无法识别 Gradle 版本：' + $gradle.Path) }
    }
    $compatible = ($ver.Major -gt 8) -or ($ver.Major -eq 8 -and $ver.Minor -ge 9)
    if ($compatible) {
        return @{ Ok = $true; Detail = ('Gradle ' + $ver.Text + '：' + $gradle.Path) }
    }
    return @{ Ok = $false; Detail = ('Gradle 版本过低（' + $ver.Text + '，需要 8.9+）：' + $gradle.Path) }
}

function Resolve-LocalPropertiesValue {
    param([string]$Value)
    $sb = New-Object System.Text.StringBuilder
    for ($i = 0; $i -lt $Value.Length; $i++) {
        if ($Value[$i] -eq '\' -and ($i + 1) -lt $Value.Length) {
            $i++
            [void]$sb.Append($Value[$i])
        } else {
            [void]$sb.Append($Value[$i])
        }
    }
    return $sb.ToString()
}

function Get-AndroidSdkDir {
    $candidates = @(
        (Join-Path $script:Root 'android\local.properties'),
        (Join-Path $script:Root 'local.properties')
    )
    foreach ($localProperties in $candidates) {
        if (Test-Path -LiteralPath $localProperties) {
            foreach ($line in [System.IO.File]::ReadAllLines($localProperties)) {
                if ($line -match '^\s*sdk\.dir\s*=\s*(.+?)\s*$') {
                    $value = Resolve-LocalPropertiesValue -Value $Matches[1]
                    if ($value) { return ($value -replace '/', '\') }
                }
            }
        }
    }
    if ($env:ANDROID_HOME) { return ($env:ANDROID_HOME -replace '/', '\') }
    if ($env:ANDROID_SDK_ROOT) { return ($env:ANDROID_SDK_ROOT -replace '/', '\') }
    return (Join-Path $env:LOCALAPPDATA 'Android\Sdk')
}

function Get-SdkManagerPath {
    if ($script:SdkDir) {
        $toolsRoot = Join-Path $script:SdkDir 'cmdline-tools'
        if (Test-Path -LiteralPath $toolsRoot) {
            $found = Get-ChildItem -LiteralPath $toolsRoot -Recurse -Filter 'sdkmanager.bat' -ErrorAction SilentlyContinue |
                Sort-Object FullName -Descending | Select-Object -First 1
            if ($found) { return $found.FullName }
        }
    }
    $cmd = Get-Command sdkmanager.bat -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source) { return $cmd.Source }
    return $null
}

function Test-AndroidCmdlineTools {
    $sdkmanager = Get-SdkManagerPath
    if ($sdkmanager) { return @{ Ok = $true; Detail = ('已找到 sdkmanager：' + $sdkmanager) } }
    return @{ Ok = $false; Detail = ('未找到 Android SDK Command-line Tools（' + (Join-Path $script:SdkDir 'cmdline-tools\latest\bin\sdkmanager.bat') + '）') }
}

function Test-AndroidLicenses {
    $license = Join-Path $script:SdkDir 'licenses\android-sdk-license'
    if ((Test-Path -LiteralPath $license) -and ((Get-Item -LiteralPath $license).Length -gt 0)) {
        return @{ Ok = $true; Detail = 'Android SDK 许可已接受' }
    }
    return @{ Ok = $false; Detail = '尚未接受 Android SDK 许可协议（licenses\android-sdk-license 不存在）' }
}

function Get-MissingAndroidPackages {
    $missing = @()
    $sdk = $script:SdkDir
    if (-not (Test-Path -LiteralPath (Join-Path $sdk 'platforms\android-35\android.jar'))) {
        $missing += 'platforms;android-35'
    }
    $buildToolsOk = $false
    $buildToolsDir = Join-Path $sdk 'build-tools'
    if (Test-Path -LiteralPath $buildToolsDir) {
        foreach ($dir in (Get-ChildItem -LiteralPath $buildToolsDir -Directory -ErrorAction SilentlyContinue)) {
            $version = $null
            if ([version]::TryParse($dir.Name, [ref]$version)) {
                if ($version -ge [version]'34.0.0') { $buildToolsOk = $true }
            }
        }
    }
    if (-not $buildToolsOk) { $missing += 'build-tools;34.0.0' }
    if (-not (Test-Path -LiteralPath (Join-Path $sdk 'platform-tools\adb.exe'))) {
        $missing += 'platform-tools'
    }
    if (-not (Test-Path -LiteralPath (Join-Path $sdk 'ndk\27.2.12479018\source.properties'))) {
        $missing += 'ndk;27.2.12479018'
    }
    return $missing
}

function Test-AndroidPackages {
    $missing = Get-MissingAndroidPackages
    if ($missing.Count -eq 0) {
        return @{ Ok = $true; Detail = 'Android SDK 组件齐全（platform 35 / build-tools 34+ / platform-tools / NDK 27.2.12479018）' }
    }
    return @{ Ok = $false; Detail = ('缺少 Android SDK 组件：' + ($missing -join '、')) }
}

# ---------------------------------------------------------------- installers

function Install-RustToolchain {
    param($Ui)
    $installer = Join-Path $script:TempDir 'rustup-init.exe'
    Invoke-DownloadWithProgress -Url 'https://win.rustup.rs/x86_64' -Destination $installer -Ui $Ui -DisplayName 'rustup-init.exe'
    Invoke-WithProgress -FilePath $installer -ArgumentLine '-y --default-toolchain stable --profile minimal' -Ui $Ui -Status '正在安装 Rust 工具链（cargo / rustc / rustup）...' -SuccessCodes @(0)
    Add-ToSessionPath (Get-CargoBinDir)
}

function Install-RustTarget {
    param([string]$Target, $Ui)
    $rustup = Get-RustupExe
    if (-not $rustup) { throw 'rustup 未安装，无法添加 Rust 目标' }
    Invoke-WithProgress -FilePath $rustup -ArgumentLine ('target add ' + $Target) -Ui $Ui -Status ('正在安装 Rust 目标 ' + $Target + '...') -SuccessCodes @(0)
}

function Install-MsvcBuildTools {
    param($Ui)
    $installer = Join-Path $script:TempDir 'vs_BuildTools.exe'
    Invoke-DownloadWithProgress -Url 'https://aka.ms/vs/17/release/vs_BuildTools.exe' -Destination $installer -Ui $Ui -DisplayName 'Visual Studio Build Tools 安装程序'
    $args = '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    Invoke-WithProgress -FilePath $installer -ArgumentLine $args -Ui $Ui -Status '正在安装 MSVC Build Tools（可能需要 5–20 分钟，请耐心等待）...' -SuccessCodes @(0, 3010, 1641) -Elevated
}

function Install-NsisToolset {
    param($Ui)
    $winget = Find-ExecutablePath 'winget.exe' @()
    if (-not $winget) { throw '未找到 winget，无法自动安装 NSIS；请按手动安装说明操作。' }
    $args = 'install --id NSIS.NSIS -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity'
    Invoke-WithProgress -FilePath $winget -ArgumentLine $args -Ui $Ui -Status '正在通过 winget 安装 NSIS（如弹出 UAC 请选择“是”）...' -SuccessCodes @(0, 3010, 1641) -Elevated
}

function Install-Gradle {
    param($Ui)
    $version = $script:GradleVersion
    $url = 'https://services.gradle.org/distributions/gradle-' + $version + '-bin.zip'
    $expectedSha256 = '31C55713E40233A8303827CEB42CA48A47267A0AD4BAB9177123121E71524C26'
    $zipPath = Join-Path $script:TempDir ('gradle-' + $version + '-bin.zip')
    Invoke-DownloadWithProgress -Url $url -Destination $zipPath -Ui $Ui -DisplayName ('Gradle ' + $version)
    Update-ProgressUi -Ui $Ui -Status '正在校验 Gradle 下载文件...' -Percent -1
    $actual = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($actual -ne $expectedSha256) { throw ('Gradle 下载校验失败：' + $actual) }
    Update-ProgressUi -Ui $Ui -Status '正在解压 Gradle（约需 1 分钟）...' -Percent -1
    $extractDir = Join-Path $script:TempDir 'gradle-extract'
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $inner = Join-Path $extractDir ('gradle-' + $version)
    if (-not (Test-Path -LiteralPath (Join-Path $inner 'bin\gradle.bat'))) { throw 'Gradle 压缩包内容异常' }
    $baseDir = Join-Path $env:LOCALAPPDATA 'Programs\Gradle'
    New-Item -ItemType Directory -Path $baseDir -Force | Out-Null
    $dest = Join-Path $baseDir ('gradle-' + $version)
    if (Test-Path -LiteralPath $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
    Copy-Item -LiteralPath $inner -Destination $dest -Recurse -Force
    Add-ToSessionPath (Join-Path $dest 'bin')
}

function Install-JavaJdk {
    param($Ui)
    $msi = Join-Path $script:TempDir 'Temurin17-jdk.msi'
    $url = 'https://api.adoptium.net/v3/installer/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse?project=jdk'
    Invoke-DownloadWithProgress -Url $url -Destination $msi -Ui $Ui -DisplayName 'Adoptium Temurin JDK 17'
    $argLine = '/i "' + $msi + '" /qn /norestart'
    Invoke-WithProgress -FilePath 'msiexec.exe' -ArgumentLine $argLine -Ui $Ui -Status '正在安装 Adoptium Temurin JDK 17...' -SuccessCodes @(0, 3010, 1641) -Elevated
    $jdk = Find-JavaJdk
    if ($jdk.Home) {
        $env:JAVA_HOME = $jdk.Home
        Add-ToSessionPath (Join-Path $jdk.Home 'bin')
    }
}

function Get-AndroidCmdlineToolsUrl {
    param($Ui)
    Update-ProgressUi -Ui $Ui -Status '正在获取 Android Command-line Tools 下载地址...' -Percent -1
    try {
        $xmlText = (Invoke-WebRequest -Uri 'https://dl.google.com/android/repository/repository2-3.xml' -UseBasicParsing -TimeoutSec 60).Content
        [xml]$xml = $xmlText
        $package = $xml.SelectSingleNode("//remotePackage[@path='cmdline-tools;latest']")
        if ($package) {
            foreach ($archive in $package.SelectNodes('.//archive')) {
                $hostNode = $archive.SelectSingleNode('host-os')
                $urlNode = $archive.SelectSingleNode('.//complete/url')
                if ($urlNode -and (-not $hostNode -or $hostNode.InnerText.Trim() -eq 'windows')) {
                    return ('https://dl.google.com/android/repository/' + $urlNode.InnerText.Trim())
                }
            }
        }
    } catch {}
    return 'https://dl.google.com/android/repository/commandlinetools-win-13114758_latest.zip'
}

function Install-AndroidCmdlineTools {
    param($Ui)
    $sdk = $script:SdkDir
    if (-not (Test-Path -LiteralPath $sdk)) {
        New-Item -ItemType Directory -Path $sdk -Force | Out-Null
    }
    $url = Get-AndroidCmdlineToolsUrl -Ui $Ui
    $zipPath = Join-Path $script:TempDir 'cmdline-tools.zip'
    Invoke-DownloadWithProgress -Url $url -Destination $zipPath -Ui $Ui -DisplayName 'Android Command-line Tools'
    Update-ProgressUi -Ui $Ui -Status '正在解压 Android Command-line Tools...' -Percent -1
    $extractDir = Join-Path $script:TempDir 'cmdline-tools-extract'
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $inner = Join-Path $extractDir 'cmdline-tools'
    if (-not (Test-Path -LiteralPath $inner)) {
        $first = Get-ChildItem -LiteralPath $extractDir -Directory | Select-Object -First 1
        if (-not $first) { throw 'Android Command-line Tools 压缩包内容异常' }
        $inner = $first.FullName
    }
    $parent = Join-Path $sdk 'cmdline-tools'
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    $dest = Join-Path $parent 'latest'
    if (Test-Path -LiteralPath $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
    Copy-Item -LiteralPath $inner -Destination $dest -Recurse -Force
}

function New-YesResponseFile {
    $path = Join-Path $script:TempDir ('licenses-' + [guid]::NewGuid().ToString('N') + '.txt')
    $lines = @()
    for ($i = 0; $i -lt 100; $i++) { $lines += 'y' }
    [System.IO.File]::WriteAllLines($path, $lines, [System.Text.Encoding]::ASCII)
    return $path
}

function Install-AndroidLicenses {
    param($Ui)
    $sdkmanager = Get-SdkManagerPath
    if (-not $sdkmanager) { throw 'sdkmanager 未安装' }
    $resp = New-YesResponseFile
    $cmdLine = '/d /c ""' + $sdkmanager + '" --sdk_root="' + $script:SdkDir + '" --licenses < "' + $resp + '""'
    Invoke-WithProgress -FilePath 'cmd.exe' -ArgumentLine $cmdLine -Ui $Ui -Status '正在接受 Android SDK 许可协议...' -SuccessCodes @(0)
}

function Install-AndroidPackages {
    param($Ui)
    $sdkmanager = Get-SdkManagerPath
    if (-not $sdkmanager) { throw 'sdkmanager 未安装' }
    $missing = Get-MissingAndroidPackages
    if ($missing.Count -eq 0) { return }
    $resp = New-YesResponseFile
    $quotedArgs = @('--sdk_root="' + $script:SdkDir + '"')
    foreach ($pkg in $missing) { $quotedArgs += ('"' + $pkg + '"') }
    $cmdLine = '/d /c ""' + $sdkmanager + '" ' + ($quotedArgs -join ' ') + ' < "' + $resp + '""'
    Invoke-WithProgress -FilePath 'cmd.exe' -ArgumentLine $cmdLine -Ui $Ui -Status ('正在安装 Android SDK 组件（' + ($missing -join '、') + '）...') -SuccessCodes @(0)
}

# ---------------------------------------------------------------- dependency list

function Get-RequiredDependencies {
    param([bool]$IncludeWindows, [bool]$IncludeAndroid)
    $deps = @()

    $deps += @{
        Id = 'rust-toolchain'
        Name = 'Rust 工具链（cargo / rustc / rustup）'
        Reason = 'Windows 桌面程序、核心测试与 Android JNI 库都由 Cargo 构建。'
        InstallDescription = '从 https://win.rustup.rs/x86_64 下载官方 rustup-init.exe，按当前用户静默安装 stable 工具链（minimal profile）。'
        Estimate = '约 1–3 分钟'
        RequiresAdmin = $false
        Manual = '运行 winget install Rustlang.Rustup，或访问 https://rustup.rs 下载 rustup-init.exe 安装。'
        Check = { Test-RustToolchain }
        Install = {
            param($ui)
            Install-RustToolchain -Ui $ui
        }
    }

    if ($IncludeWindows) {
        $deps += @{
            Id = 'rust-target-windows'
            Name = 'Rust 目标 x86_64-pc-windows-msvc'
            Reason = 'Windows 桌面程序 coninote-win 需要编译为 x86_64-pc-windows-msvc。'
            InstallDescription = '运行 rustup target add x86_64-pc-windows-msvc。'
            Estimate = '约 10–60 秒'
            RequiresAdmin = $false
            Manual = '运行 rustup target add x86_64-pc-windows-msvc。'
            Check = { Test-RustTarget -Target 'x86_64-pc-windows-msvc' }
            Install = {
                param($ui)
                Install-RustTarget -Target 'x86_64-pc-windows-msvc' -Ui $ui
            }
        }
        $deps += @{
            Id = 'msvc-build-tools'
            Name = 'MSVC Build Tools（Visual Studio C++ 生成工具）'
            Reason = 'Rust 在 Windows 上链接 coninote.exe 需要 MSVC 链接器与 Windows SDK。'
            InstallDescription = '下载 Visual Studio Build Tools 引导程序，以管理员权限静默安装 VCTools 工作负载及推荐组件。'
            Estimate = '约 5–20 分钟（下载量较大）'
            RequiresAdmin = $true
            Manual = '下载 https://aka.ms/vs/17/release/vs_BuildTools.exe，或运行 winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"。'
            Check = { Test-MsvcBuildTools }
            Install = {
                param($ui)
                Install-MsvcBuildTools -Ui $ui
            }
        }
        $deps += @{
            Id = 'nsis-toolset'
            Name = 'NSIS（makensis，EXE 安装包）'
            Reason = 'Windows 构建会使用 installer\coninote.nsi 生成 dist\ConiNote-Setup-0.1.0.exe 安装程序。'
            InstallDescription = '通过 winget 安装官方 NSIS（NSIS.NSIS），自动接受包协议并静默安装。'
            Estimate = '约 30–90 秒'
            RequiresAdmin = $true
            Manual = '运行 winget install --id NSIS.NSIS -e，或访问 https://nsis.sourceforge.io/Download 安装 NSIS 3.x，确保 makensis.exe 在 PATH 中或设置环境变量 NSIS_MAKENSIS。'
            Check = { Test-NsisToolset }
            Install = {
                param($ui)
                Install-NsisToolset -Ui $ui
            }
        }
    }

    if ($IncludeAndroid) {
        $deps += @{
            Id = 'java'
            Name = 'JDK 17+（java / javac）'
            Reason = 'Gradle 构建 Android APK 需要 JDK 17 或更高版本。'
            InstallDescription = '从 Adoptium 下载 Temurin JDK 17 MSI，并以管理员权限静默安装。'
            Estimate = '约 1–3 分钟'
            RequiresAdmin = $true
            Manual = '运行 winget install EclipseAdoptium.Temurin.17.JDK，或从 https://adoptium.net 安装 JDK 17+ 并设置 JAVA_HOME。'
            Check = { Test-JavaJdk }
            Install = {
                param($ui)
                Install-JavaJdk -Ui $ui
            }
        }
        $deps += @{
            Id = 'gradle'
            Name = 'Gradle 8.9+（或项目 Gradle Wrapper）'
            Reason = 'android 工程未包含 gradlew.bat，需要通过 Gradle 执行 assembleDebug（Android Gradle Plugin 8.7.2）。'
            InstallDescription = '从 services.gradle.org 下载 Gradle 8.10.2 压缩包，校验 SHA256 后解压到 %LOCALAPPDATA%\Programs\Gradle\gradle-8.10.2 并加入当前会话 PATH。'
            Estimate = '约 1–3 分钟（下载约 130 MB）'
            RequiresAdmin = $false
            Manual = '下载 https://services.gradle.org/distributions/gradle-8.10.2-bin.zip 并解压，把 bin 目录加入 PATH；或在 android\ 目录放置 Gradle Wrapper（gradlew.bat）。'
            Check = { Test-Gradle }
            Install = {
                param($ui)
                Install-Gradle -Ui $ui
            }
        }
        $deps += @{
            Id = 'rust-target-aarch64'
            Name = 'Rust 目标 aarch64-linux-android'
            Reason = 'Android arm64-v8a 的 Rust JNI 库 libconinote_jni.so 需要交叉编译到 aarch64-linux-android。'
            InstallDescription = '运行 rustup target add aarch64-linux-android。'
            Estimate = '约 10–60 秒'
            RequiresAdmin = $false
            Manual = '运行 rustup target add aarch64-linux-android。'
            Check = { Test-RustTarget -Target 'aarch64-linux-android' }
            Install = {
                param($ui)
                Install-RustTarget -Target 'aarch64-linux-android' -Ui $ui
            }
        }
        $deps += @{
            Id = 'rust-target-x86_64'
            Name = 'Rust 目标 x86_64-linux-android'
            Reason = 'Android x86_64 ABI 的 Rust JNI 库 libconinote_jni.so 需要交叉编译到 x86_64-linux-android。'
            InstallDescription = '运行 rustup target add x86_64-linux-android。'
            Estimate = '约 10–60 秒'
            RequiresAdmin = $false
            Manual = '运行 rustup target add x86_64-linux-android。'
            Check = { Test-RustTarget -Target 'x86_64-linux-android' }
            Install = {
                param($ui)
                Install-RustTarget -Target 'x86_64-linux-android' -Ui $ui
            }
        }
        $deps += @{
            Id = 'android-cmdline-tools'
            Name = 'Android SDK Command-line Tools'
            Reason = '需要通过 sdkmanager 安装 Android SDK 组件并管理许可协议。'
            InstallDescription = '下载 Google 官方 Android Command-line Tools，解压到 SDK 目录的 cmdline-tools\latest。'
            Estimate = '约 1–2 分钟'
            RequiresAdmin = $false
            Manual = '从 Android 开发者网站下载 Command-line Tools，解压到 <Android SDK>\cmdline-tools\latest。'
            Check = { Test-AndroidCmdlineTools }
            Install = {
                param($ui)
                Install-AndroidCmdlineTools -Ui $ui
            }
        }
        $deps += @{
            Id = 'android-licenses'
            Name = 'Android SDK 许可协议'
            Reason = '安装 platform、build-tools、platform-tools 与 NDK 前必须接受 Android SDK 许可。'
            InstallDescription = '运行 sdkmanager --licenses 并自动输入 y 接受许可协议。'
            Estimate = '约 5–15 秒'
            RequiresAdmin = $false
            Manual = '运行 <Android SDK>\cmdline-tools\latest\bin\sdkmanager.bat --licenses 并接受许可。'
            Check = { Test-AndroidLicenses }
            Install = {
                param($ui)
                Install-AndroidLicenses -Ui $ui
            }
        }
        $deps += @{
            Id = 'android-sdk-packages'
            Name = 'Android SDK 平台与 NDK 组件'
            Reason = '项目需要 compileSdk 35、build-tools 34+、platform-tools 与 NDK 27.2.12479018。'
            InstallDescription = '运行 sdkmanager 安装 platforms;android-35、build-tools;34.0.0、platform-tools、ndk;27.2.12479018。'
            Estimate = '约 3–15 分钟（NDK 下载量较大）'
            RequiresAdmin = $false
            Manual = '运行 sdkmanager "platforms;android-35" "build-tools;34.0.0" "platform-tools" "ndk;27.2.12479018"。'
            Check = { Test-AndroidPackages }
            Install = {
                param($ui)
                Install-AndroidPackages -Ui $ui
            }
        }
    }
    return $deps
}

function Invoke-EnvironmentSetup {
    param([array]$Dependencies)
    $results = @()
    foreach ($dep in $Dependencies) {
        $check = & $dep.Check
        $results += @{ Dep = $dep; Result = $check }
    }

    if ($script:CheckOnly) {
        foreach ($entry in $results) {
            if ($entry.Result.Ok) {
                Write-Host ('[OK]      ' + $entry.Dep.Name + ' - ' + $entry.Result.Detail)
            } else {
                Write-Host ('[MISSING] ' + $entry.Dep.Name + ' - ' + $entry.Result.Detail)
            }
        }
        $allOk = @($results | Where-Object { -not $_.Result.Ok }).Count -eq 0
        return $allOk
    }

    $missing = @($results | Where-Object { -not $_.Result.Ok })
    if ($missing.Count -eq 0) {
        Write-Host '环境检查通过。'
        return $true
    }
    foreach ($entry in $missing) {
        Write-Host ('缺少环境：' + $entry.Dep.Name + ' - ' + $entry.Result.Detail)
    }
    if (-not $script:FromGui) {
        Write-Host '请运行 build.cmd（不带参数）使用图形界面自动安装，或按提示手动安装。'
        return $false
    }

    $summaryLines = @('环境检查完成：共 ' + $results.Count + ' 项，缺少 ' + $missing.Count + ' 项。', '')
    foreach ($entry in $results) {
        if ($entry.Result.Ok) {
            $summaryLines += ('[已安装] ' + $entry.Dep.Name)
        } else {
            $summaryLines += ('[缺失]   ' + $entry.Dep.Name + '：' + $entry.Result.Detail)
        }
    }
    $summaryLines += ''
    $summaryLines += '点击“确定”后将逐项询问是否自动安装，并显示安装进度。'
    [void][System.Windows.Forms.MessageBox]::Show(($summaryLines -join [Environment]::NewLine), ($script:AppTitle + ' - 环境检查'), [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Information)

    $step = 0
    $total = $missing.Count
    foreach ($entry in $missing) {
        $step++
        $dep = $entry.Dep
        $current = & $dep.Check
        if ($current.Ok) { continue }
        if (-not (Show-ConfirmInstallDialog -Dep $dep -Step $step -Total $total -Detail $current.Detail)) {
            Show-ManualInstructions -Dep $dep -Detail $current.Detail
            return $false
        }
        $ui = New-ProgressUi -Title ('正在安装构建环境 (' + $step + '/' + $total + ')') -Status ('准备安装：' + $dep.Name)
        try {
            & $dep.Install $ui
        } catch {
            $err = $_.Exception.Message
            $msg = '自动安装失败：' + [Environment]::NewLine + $err
            $hint = '手动安装方法：' + [Environment]::NewLine + $dep.Manual
            Show-ProgressFailure -Ui $ui -ErrorMessage $msg -Caption ($script:AppTitle + ' - 安装失败') -Hint $hint
            return $false
        }
        Close-ProgressUi $ui
        $after = & $dep.Check
        if (-not $after.Ok) {
            $msg = '安装程序已结束，但环境检测仍未通过：' + [Environment]::NewLine + $after.Detail + [Environment]::NewLine + [Environment]::NewLine
            $msg += '如果刚安装 MSVC Build Tools 或 JDK，可能需要重新打开终端或重启电脑后再试。' + [Environment]::NewLine + '手动安装方法：' + [Environment]::NewLine + $dep.Manual
            [void][System.Windows.Forms.MessageBox]::Show($msg, ($script:AppTitle + ' - 检测未通过'), [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Warning)
            return $false
        }
    }

    foreach ($dep in $Dependencies) {
        $check = & $dep.Check
        if (-not $check.Ok) {
            Write-Host ('环境复检失败：' + $dep.Name + ' - ' + $check.Detail)
            return $false
        }
    }
    Write-Host '所有构建环境已就绪。'
    return $true
}

# ---------------------------------------------------------------- build jobs

function Get-BuildJobs {
    param([string]$SelectedChoice)
    $jobs = @()
    if ($SelectedChoice -eq '1' -or $SelectedChoice -eq '2') {
        $jobs += @{ Id = 'windows'; Title = 'Windows（Release + 核心测试 + NSIS 安装包）' }
    }
    if ($SelectedChoice -eq '1' -or $SelectedChoice -eq '3') {
        $jobs += @{ Id = 'android'; Title = 'Android（assembleDebug）' }
    }
    return $jobs
}

function Get-WindowsBuildSteps {
    $cargo = Get-CargoExe
    if (-not $cargo) { throw '未找到 cargo.exe' }
    $makensis = Get-MakensisExe
    if (-not $makensis) { throw '未找到 makensis.exe（NSIS）' }
    $nsi = Join-Path $script:Root 'installer\coninote.nsi'
    return @(
        @{
            FilePath = $cargo
            ArgumentLine = (Join-ProcessArguments @('build', '--release', '-p', 'coninote-win'))
            WorkingDirectory = $script:Root
            Status = '正在编译 Windows 桌面程序（cargo build --release -p coninote-win）...'
        },
        @{
            FilePath = $cargo
            ArgumentLine = (Join-ProcessArguments @('test', '-p', 'coninote-core', '--', '--test-threads=1'))
            WorkingDirectory = $script:Root
            Status = '正在运行核心测试（cargo test -p coninote-core）...'
        },
        @{
            FilePath = $makensis
            ArgumentLine = (Join-ProcessArguments @($nsi))
            WorkingDirectory = $script:Root
            Status = '正在生成 NSIS 安装包（makensis installer\coninote.nsi）...'
        }
    )
}

function Get-AndroidBuildSteps {
    $gradle = Get-GradleBat
    if (-not $gradle) { throw '未找到 Gradle（gradlew.bat 或 gradle.bat）' }
    $androidDir = Join-Path $script:Root 'android'
    return @(
        @{
            FilePath = (Join-Path $env:SystemRoot 'System32\cmd.exe')
            ArgumentLine = ('/d /c ""' + $gradle.Path + '" assembleDebug"')
            WorkingDirectory = $androidDir
            Status = '正在构建 Android APK（assembleDebug）...'
        }
    )
}

function Invoke-BuildJob {
    param([hashtable]$Job, [int]$Step, [int]$Total)
    $steps = @()
    if ($Job.Id -eq 'windows') {
        Add-ToSessionPath (Get-CargoBinDir)
        $steps = @(Get-WindowsBuildSteps)
    } elseif ($Job.Id -eq 'android') {
        $script:SdkDir = Get-AndroidSdkDir
        $env:ANDROID_HOME = $script:SdkDir
        $env:ANDROID_SDK_ROOT = $script:SdkDir
        Add-ToSessionPath (Get-CargoBinDir)
        $jdk = Find-JavaJdk
        if ($jdk.Home) {
            $env:JAVA_HOME = $jdk.Home
            Add-ToSessionPath (Join-Path $jdk.Home 'bin')
        }
        $gradle = Get-GradleBat
        if ($gradle -and $env:LOCALAPPDATA) {
            $portable = Join-Path $env:LOCALAPPDATA ('Programs\Gradle\gradle-' + $script:GradleVersion + '\bin')
            if ((Test-Path -LiteralPath $portable) -and ($gradle.Path -like ($portable + '*'))) {
                Add-ToSessionPath $portable
            }
        }
        $steps = @(Get-AndroidBuildSteps)
    } else {
        throw ('未知的构建任务：' + $Job.Id)
    }

    if ($script:FromGui) {
        $ui = New-ProgressUi -Title ('正在构建 (' + $Step + '/' + $Total + ')') -Status ('正在构建 ' + $Job.Title + '...')
        try {
            foreach ($stepItem in $steps) {
                Invoke-WithProgress -FilePath $stepItem.FilePath -ArgumentLine $stepItem.ArgumentLine -WorkingDirectory $stepItem.WorkingDirectory -Ui $ui -Status $stepItem.Status -SuccessCodes @(0)
            }
        } catch {
            $errMsg = $_.Exception.Message
            $script:FailureHandled = $true
            Show-ProgressFailure -Ui $ui -ErrorMessage ('构建失败：' + $errMsg) -Caption ($script:AppTitle + ' - 构建失败')
            throw
        }
        return $ui
    } else {
        Write-Host ''
        Write-Host ('==> 构建 ' + $Job.Title) -ForegroundColor Cyan
        foreach ($stepItem in $steps) {
            Invoke-WithProgress -FilePath $stepItem.FilePath -ArgumentLine $stepItem.ArgumentLine -WorkingDirectory $stepItem.WorkingDirectory -Ui $null -Status $stepItem.Status -SuccessCodes @(0)
        }
        return $null
    }
}

function Get-BuildResultDetails {
    param([array]$Jobs)
    $details = @()
    foreach ($job in $Jobs) {
        if ($job.Id -eq 'windows') {
            $exe = Join-Path $script:Root 'target\release\coninote.exe'
            if (Test-Path -LiteralPath $exe) { $details += ('Windows 程序：' + $exe) }
            $dist = Join-Path $script:Root 'dist'
            $setup = Get-ChildItem -LiteralPath $dist -Filter 'ConiNote-Setup-*.exe' -ErrorAction SilentlyContinue |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1
            if ($setup) { $details += ('安装包：' + $setup.FullName) }
        } elseif ($job.Id -eq 'android') {
            $apk = Join-Path $script:Root 'android\app\build\outputs\apk\debug\app-debug.apk'
            if (Test-Path -LiteralPath $apk) { $details += ('APK：' + $apk) }
        }
    }
    return $details
}

function Get-BuildTargetFolders {
    param([array]$Jobs)
    $folders = @()
    foreach ($job in $Jobs) {
        if ($job.Id -eq 'windows') {
            $dist = Join-Path $script:Root 'dist'
            $release = Join-Path $script:Root 'target\release'
            if (Test-Path -LiteralPath $dist) { $folders += $dist }
            elseif (Test-Path -LiteralPath $release) { $folders += $release }
        } elseif ($job.Id -eq 'android') {
            $apkDir = Join-Path $script:Root 'android\app\build\outputs\apk\debug'
            $apkRoot = Join-Path $script:Root 'android\app\build\outputs\apk'
            if (Test-Path -LiteralPath $apkDir) { $folders += $apkDir }
            elseif (Test-Path -LiteralPath $apkRoot) { $folders += $apkRoot }
        }
    }
    return @($folders | Select-Object -Unique)
}

# ---------------------------------------------------------------- main

$selected = $Choice
if (-not $selected) { $selected = Show-ChoiceDialog }
if (-not $selected) { exit 0 }

$script:TempDir = Join-Path $env:TEMP ('coninote-build-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $script:TempDir -Force | Out-Null
$script:SdkDir = Get-AndroidSdkDir

$includeWindows = $selected -eq '1' -or $selected -eq '2'
$includeAndroid = $selected -eq '1' -or $selected -eq '3'
$exitCode = 0

try {
    $deps = Get-RequiredDependencies -IncludeWindows $includeWindows -IncludeAndroid $includeAndroid
    $envReady = Invoke-EnvironmentSetup -Dependencies $deps
    if (-not $envReady) {
        $exitCode = 1
    } elseif ($script:CheckOnly) {
        $exitCode = 0
    } else {
        $jobs = Get-BuildJobs -SelectedChoice $selected
        $index = 0
        $lastUi = $null
        foreach ($job in $jobs) {
            if ($null -ne $lastUi) { Close-ProgressUi $lastUi; $lastUi = $null }
            $index++
            $jobUi = Invoke-BuildJob -Job $job -Step $index -Total $jobs.Count
            if ($null -ne $jobUi) { $lastUi = $jobUi }
        }
        $details = Get-BuildResultDetails -Jobs $jobs
        $message = '构建完成。'
        if ($details.Count -gt 0) {
            $message += [Environment]::NewLine + [Environment]::NewLine + ($details -join [Environment]::NewLine)
        }
        Write-Host ''
        Write-Host $message -ForegroundColor Green
        if ($script:FromGui) {
            if ($null -ne $lastUi) {
                $targetFolders = Get-BuildTargetFolders -Jobs $jobs
                Show-ProgressSuccess -Ui $lastUi -Message $message -TargetFolders $targetFolders
            } else {
                [void][System.Windows.Forms.MessageBox]::Show($message, $script:AppTitle, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Information)
            }
        }
    }
} catch {
    $message = $_.Exception.Message
    Write-Host ''
    Write-Host ('构建失败: ' + $message) -ForegroundColor Red
    if ($script:FromGui -and -not $script:FailureHandled) {
        [void][System.Windows.Forms.MessageBox]::Show(('构建失败：' + [Environment]::NewLine + $message), $script:AppTitle, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Error)
    }
    $exitCode = 1
} finally {
    if ($script:TempDir -and (Test-Path -LiteralPath $script:TempDir)) {
        Remove-Item -LiteralPath $script:TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
exit $exitCode
