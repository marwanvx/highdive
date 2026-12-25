# A Windows Server Core container has Windows and nothing else: no developer tools, no Qt and no
# Visual C++ runtime. The programs must start there from what the zip holds.
param([string]$Download, [string]$Report)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
New-Item $Report -ItemType Directory -Force | Out-Null
$work = Join-Path $env:RUNNER_TEMP 'hd-container'
New-Item $work -ItemType Directory -Force | Out-Null
$zip = Get-ChildItem $Download -Recurse -Filter *.zip | Select-Object -First 1
Expand-Archive $zip.FullName $work
icacls $work /grant '*S-1-1-0:(OI)(CI)M' /T /Q | Out-Null

Set-Content (Join-Path $work 'inside.ps1') -Encoding utf8BOM @'
$app = (Get-ChildItem C:\hd -Directory -Filter Highdive-*).FullName
$failed = 0
foreach ($dll in 'vcruntime140.dll', 'msvcp140.dll') {
    "$dll in System32: $(Test-Path C:\Windows\System32\$dll)"
}
& "$app\highdive.exe" --version; if ($LASTEXITCODE) { "highdive --version: $LASTEXITCODE"; $failed = 1 }
& "$app\highdive.exe" doctor; "doctor: exit $LASTEXITCODE"; if ($LASTEXITCODE -notin 0, 1) { $failed = 1 }
$daemon = Start-Process "$app\highdive.exe" -ArgumentList daemon -PassThru -RedirectStandardError C:\hd\daemon.err
Start-Sleep 5
$said = & "$app\highdive.exe" stop 2>&1
"daemon says: $said"; if ("$said" -notmatch 'idle') { $failed = 1 }
# No one sees a window here, and Server Core lacks parts of the desktop that Qt calls: this only shows
# that Qt loads from the folder. Its ending is reported, not judged; the other test judges the bar.
$env:QT_LOGGING_RULES = 'qt.qpa.*=true;qt.scenegraph.general=true'
$bar = Start-Process "$app\highdive-ui.exe" -PassThru -RedirectStandardError C:\hd\bar.err
Start-Sleep 15
if ($bar.HasExited) { "bar: ended with $($bar.ExitCode)" } else {
    "bar: running after 15 s with $(@((Get-Process -Id $bar.Id).Modules | Where-Object FileName -like "$app\*").Count) modules from the folder"
    $bar.Kill()
}
$daemon.Kill()
Get-Content C:\hd\daemon.err -ErrorAction SilentlyContinue
Get-Content C:\hd\bar.err -Tail 40 -ErrorAction SilentlyContinue
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000 } -ErrorAction SilentlyContinue | ForEach-Object Message
exit $failed
'@
# Some runner images come with the service stopped.
Start-Service docker
docker pull --quiet mcr.microsoft.com/windows/servercore:ltsc2025
if ($LASTEXITCODE) { throw 'no container image' }
docker run --rm --user ContainerUser -v "${work}:C:\hd" mcr.microsoft.com/windows/servercore:ltsc2025 `
    powershell -NoProfile -ExecutionPolicy Bypass -File C:\hd\inside.ps1 2>&1 | Tee-Object -FilePath (Join-Path $Report 'container.txt')
if ($LASTEXITCODE) { throw "failed in the container: $LASTEXITCODE" }
