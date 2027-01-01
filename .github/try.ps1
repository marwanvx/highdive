# Records the released Highdive doing one task on this throwaway Windows desktop.
# $dry: everything but sending the task, to check the screen before spending a real run.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$dry = $false
$prompts = 'Open Notepad and write a short email inviting a friend to try Highdive',
    'Add a haiku about it at the end',
    'Now switch Windows to dark mode'
$out = $env:HIGHDIVE_SHOTS
New-Item $out -ItemType Directory -Force | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Hd -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr w, int how);
[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, string c, uint d);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, uint m, IntPtr wp, IntPtr lp);
'@
# The runner's paging-file notice comes late and sometimes again.
function Close-Notice {
    foreach ($try in 1..10) {
        $w = [Hd.Win]::FindWindow('#32770', 'System Properties')
        if ($w -eq [IntPtr]::Zero) { return }
        [Hd.Win]::PostMessage($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Start-Sleep 1
    }
    throw 'the System Properties notice would not close'
}
function Shot([string]$name) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $g.Dispose(); $bitmap.Save("$out\$name.png"); $bitmap.Dispose()
}
function Quiet-Desktop {
    Get-Process ServerManager, AzureArcSysTray -ErrorAction SilentlyContinue | Stop-Process -Force
    # The runner's paging-file notice, and this script's own terminal.
    Get-Process | Where-Object MainWindowTitle -eq 'System Properties' | Stop-Process -Force
    Get-Process WindowsTerminal, OpenConsole, conhost -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | ForEach-Object { [Hd.Win]::ShowWindow($_.MainWindowHandle, 0) | Out-Null }
    (New-Object -ComObject Shell.Application).MinimizeAll()
}

# ---- Fail early: screen, sign-in.
$size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size
if ($size.Width -ne 1920) { throw "screen is $size, not 1920x1080" }
if (-not $env:CLAUDE_CODE_OAUTH_TOKEN) { throw 'the CLAUDE_CODE_OAUTH_TOKEN secret is empty' }
Invoke-RestMethod https://claude.ai/install.ps1 | Invoke-Expression
$env:PATH = "$HOME\.local\bin;$env:PATH"
claude --version
# Highdive 0.5.0 wants a plan name, which Claude reports for a saved sign-in but not for a token
# in the environment. This machine is thrown away after the run.
New-Item "$HOME\.claude" -ItemType Directory -Force | Out-Null
@{ claudeAiOauth = @{ accessToken = $env:CLAUDE_CODE_OAUTH_TOKEN; refreshToken = $null; expiresAt = 4102444800000; scopes = @('user:inference'); subscriptionType = 'max' } } |
    ConvertTo-Json -Depth 4 | Set-Content "$HOME\.claude\.credentials.json"
Remove-Item Env:CLAUDE_CODE_OAUTH_TOKEN
claude -p 'Reply with the word ready' --model haiku
if ($LASTEXITCODE) { throw 'Claude did not answer: check the token and the plan limit' }

# ---- Tools and the released Highdive.
choco install ffmpeg -y --no-progress | Out-Null
$null = Get-Command ffmpeg, ffprobe
$release = 'https://github.com/marwanvx/highdive/releases/download/v0.5.0/Highdive-0.5.0-windows-x64-setup.exe'
$setup = "$env:RUNNER_TEMP\setup.exe"
Invoke-WebRequest $release -OutFile $setup
$sum = [Text.Encoding]::ASCII.GetString([byte[]](Invoke-WebRequest "$release.sha256").Content).Split(' ')[0]
if ((Get-FileHash $setup).Hash -ne $sum) { throw 'installer hash mismatch' }
Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/DIR=C:\hd' -Wait
$hd = (Get-ChildItem C:\hd -Recurse -Filter highdive.exe | Select-Object -First 1).FullName
New-Item "$env:APPDATA\highdive" -ItemType Directory -Force | Out-Null
Set-Content "$env:APPDATA\highdive\config.toml" ('engine = "claude-code"', 'model = "claude-sonnet-5-6"', 'pointer_speed = "fast"', 'update_automatically = false')

# ---- A clean screen: no welcome pages, pop-ups, notifications or icons.
$chrome = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
New-Item $chrome -Force | Out-Null
foreach ($p in 'BrowserSignin', 'DefaultBrowserSettingEnabled', 'PromotionalTabsEnabled', 'PrivacySandboxPromptEnabled', 'TranslateEnabled', 'PasswordManagerEnabled') { Set-ItemProperty $chrome $p 0 -Type DWord }
Set-ItemProperty $chrome DefaultNotificationsSetting 2 -Type DWord
$edge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
New-Item $edge -Force | Out-Null
Set-ItemProperty $edge HideFirstRunExperience 1 -Type DWord
foreach ($p in 'BrowserSignin', 'DefaultBrowserSettingEnabled', 'TranslateEnabled', 'PasswordManagerEnabled', 'HubsSidebarEnabled') { Set-ItemProperty $edge $p 0 -Type DWord }
$toast = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\PushNotifications'
if (-not (Test-Path $toast)) { New-Item $toast | Out-Null }
# A runner may refuse this one; there is then nothing to switch off.
Set-ItemProperty $toast ToastEnabled 0 -Type DWord -ErrorAction SilentlyContinue
New-Item 'HKLM:\SYSTEM\CurrentControlSet\Control\Network\NewNetworkWindowOff' -Force | Out-Null
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' HideIcons 1 -Type DWord
Set-ItemProperty 'HKCU:\Control Panel\Desktop' PaintDesktopVersion 0
# A soft blue to purple background.
$wall = "$env:RUNNER_TEMP\wall.png"
$bitmap = [System.Drawing.Bitmap]::new(1920, 1080)
$g = [System.Drawing.Graphics]::FromImage($bitmap)
$brush = [System.Drawing.Drawing2D.LinearGradientBrush]::new([System.Drawing.Rectangle]::new(0, 0, 1920, 1080), [System.Drawing.Color]::FromArgb(64, 120, 242), [System.Drawing.Color]::FromArgb(142, 84, 214), 35.0)
$g.FillRectangle($brush, 0, 0, 1920, 1080)
$g.Dispose(); $bitmap.Save($wall); $bitmap.Dispose()
Set-ItemProperty 'HKCU:\Control Panel\Desktop' WallpaperStyle '10'
# Large enough to read in a video.
New-Item 'HKCU:\Software\Microsoft\Notepad' -ErrorAction SilentlyContinue | Out-Null
Set-ItemProperty 'HKCU:\Software\Microsoft\Notepad' iPointSize 160 -Type DWord
Stop-Process -Name explorer -Force
Start-Sleep 8
[Hd.Win]::SystemParametersInfo(20, 0, $wall, 3) | Out-Null
Quiet-Desktop

if ($dry) {
    # What the task will meet.
    Start-Process notepad; Start-Sleep 6; Shot notepad
    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Process 'ms-settings:personalization-colors'; Start-Sleep 10; Shot colors
    Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force
}

Quiet-Desktop
Start-Process $hd
Start-Sleep 10
& $hd doctor | Out-Host
Quiet-Desktop
Start-Sleep 2
Close-Notice
Start-Sleep 5
Close-Notice
Shot before

# ---- Record. Matroska survives a forced stop; it becomes MP4 afterwards.
$info = [Diagnostics.ProcessStartInfo]::new((Get-Command ffmpeg).Source, "-y -f gdigrab -framerate 30 -i desktop -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -loglevel error $out\raw.mkv")
$info.RedirectStandardInput = $true; $info.UseShellExecute = $false
$ffmpeg = [Diagnostics.Process]::Start($info)
$chats = "$env:LOCALAPPDATA\highdive\chats"
try {
    Start-Sleep 2
    $number = 0
    foreach ($prompt in $prompts) {
        $number++
        & $hd type | Out-Host
        if ($LASTEXITCODE) { throw "the text box did not open: $LASTEXITCODE" }
        Start-Sleep 1
        foreach ($c in $prompt.ToCharArray()) { [System.Windows.Forms.SendKeys]::SendWait([string]$c); Start-Sleep -Milliseconds 35 }
        Start-Sleep -Milliseconds 500
        Shot "typed$number"
        if ($dry) {
            [System.Windows.Forms.SendKeys]::SendWait('{ESC}')
            Start-Sleep 2
            break
        }
        [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
        $started = Get-Date
        do {
            Start-Sleep 2
            $waited = ((Get-Date) - $started).TotalSeconds
            $files = Get-ChildItem $chats -File -ErrorAction SilentlyContinue
            if (-not $files -and $waited -gt 30) { throw 'the request was not sent' }
            $ends = @(if ($files) { $files | Get-Content | Select-String -SimpleMatch '"event":"end"' })
            if ($waited -gt 240) { throw "request $number did not end in 4 minutes" }
        } until ($ends.Count -ge $number)
        "ended after $([int]$waited) s: $($ends[-1].Line)"
        Shot "done$number"
        Start-Sleep 2
    }
}
finally {
    Shot after
    $ffmpeg.StandardInput.Write('q')
    if (-not $ffmpeg.WaitForExit(30000)) { $ffmpeg.Kill() }
    ffmpeg -y -loglevel error -i "$out\raw.mkv" -c copy -movflags +faststart "$out\demo.mp4"
    Remove-Item "$out\raw.mkv"
    "video seconds: $(ffprobe -v error -show_entries format=duration -of csv=p=0 "$out\demo.mp4")"
    & $hd timing | Out-Host
    Get-ChildItem $chats -File -ErrorAction SilentlyContinue | Get-Content | ForEach-Object { $_.Substring(0, [Math]::Min(300, $_.Length)) }
}
