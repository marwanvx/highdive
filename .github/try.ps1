# Records the released Highdive doing one task on this throwaway Windows desktop.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$prompt = 'Open weavesilk.com and draw a big glowing phoenix with its wings spread, in fire colours'
$out = $env:HIGHDIVE_SHOTS
New-Item $out -ItemType Directory -Force | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot([string]$name) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $g.Dispose(); $bitmap.Save("$out\$name.png"); $bitmap.Dispose()
}

choco install ffmpeg -y --no-progress | Out-Null
$release = 'https://github.com/marwanvx/highdive/releases/download/v0.5.0/Highdive-0.5.0-windows-x64-setup.exe'
$setup = "$env:RUNNER_TEMP\setup.exe"
Invoke-WebRequest $release -OutFile $setup
$sum = [Text.Encoding]::ASCII.GetString([byte[]](Invoke-WebRequest "$release.sha256").Content).Split(' ')[0]
if ((Get-FileHash $setup).Hash -ne $sum) { throw 'installer hash mismatch' }
Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/DIR=C:\hd' -Wait
$hd = (Get-ChildItem C:\hd -Recurse -Filter highdive.exe | Select-Object -First 1).FullName

Invoke-RestMethod https://claude.ai/install.ps1 | Invoke-Expression
$env:PATH = "$HOME\.local\bin;$env:PATH"
claude --version

New-Item "$env:APPDATA\highdive" -ItemType Directory -Force | Out-Null
Set-Content "$env:APPDATA\highdive\config.toml" ('engine = "claude-code"', 'model = "claude-sonnet-5-6"', 'pointer_speed = "fast"', 'update_automatically = false')

$policy = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
New-Item $policy -Force | Out-Null
foreach ($p in 'BrowserSignin', 'DefaultBrowserSettingEnabled', 'PromotionalTabsEnabled', 'PrivacySandboxPromptEnabled') { Set-ItemProperty $policy $p 0 -Type DWord }
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 2
Start-Process "$env:ProgramFiles\Google\Chrome\Application\chrome.exe" -ArgumentList '--no-first-run', '--no-default-browser-check', '--start-maximized', 'about:blank'
Start-Process $hd
Start-Sleep 10
& $hd doctor | Out-Host
Shot before

$info = [Diagnostics.ProcessStartInfo]::new((Get-Command ffmpeg).Source, "-y -f gdigrab -framerate 30 -i desktop -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -loglevel error $out\demo.mp4")
$info.RedirectStandardInput = $true; $info.UseShellExecute = $false
$ffmpeg = [Diagnostics.Process]::Start($info)
try {
    Start-Sleep 2
    & $hd type | Out-Host
    Start-Sleep 2
    Shot box
    foreach ($c in $prompt.ToCharArray()) { [System.Windows.Forms.SendKeys]::SendWait([string]$c); Start-Sleep -Milliseconds 35 }
    Start-Sleep 1
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    # The task is over when its saved chat has not grown for a minute.
    $started = Get-Date
    do {
        Start-Sleep 5
        $chat = Get-ChildItem "$env:LOCALAPPDATA\highdive\chats" -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1
        $waited = ((Get-Date) - $started).TotalSeconds
        $idle = if ($chat) { ((Get-Date) - $chat.LastWriteTime).TotalSeconds } else { 0 }
    } until (($chat -and $idle -gt 60) -or (-not $chat -and $waited -gt 60) -or $waited -gt 420)
}
finally {
    Shot after
    $ffmpeg.StandardInput.Write('q'); $ffmpeg.WaitForExit(30000) | Out-Null
    & $hd timing | Out-Host
    if ($chat) { Get-Content $chat.FullName | ForEach-Object { $_.Substring(0, [Math]::Min(300, $_.Length)) } }
}
