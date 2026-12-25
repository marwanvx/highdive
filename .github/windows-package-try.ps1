# The zip as a person gets it: marked as downloaded, extracted by Explorer's own code into a folder
# with spaces and three scripts in its name, scanned by Defender, and run by a new standard user
# with nothing but Windows on PATH. For CI only: it creates an account and changes Defender.
param([string]$Download, [string]$Report)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
New-Item $Report -ItemType Directory -Force | Out-Null
$Report = (Resolve-Path $Report).Path
$script:failed = @()
function Say([string]$text) { Write-Host $text; Add-Content (Join-Path $Report 'report.txt') $text -Encoding utf8 }
function Check([bool]$ok, [string]$what) {
    if ($ok) { Say "ok   $what" } else { Say "FAIL $what"; $script:failed += $what }
}
function Await([scriptblock]$probe, [int]$seconds = 30) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $v = & $probe
        if ($v) { return $v }
        Start-Sleep -Milliseconds 20
    }
    return $null
}

Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    delegate bool Each(IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr w);
    [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);
    public static IntPtr[] Visible() {
        var found = new List<IntPtr>();
        EnumWindows((w, l) => { if (IsWindowVisible(w)) found.Add(w); return true; }, IntPtr.Zero);
        return found.ToArray();
    }
    public static string Title(IntPtr w) { var s = new StringBuilder(256); GetWindowTextW(w, s, 256); return s.ToString(); }
    public static string Class(IntPtr w) { var s = new StringBuilder(256); GetClassNameW(w, s, 256); return s.ToString(); }
}
'@
function Describe([IntPtr]$w) {
    $id = 0; [void][Win]::GetWindowThreadProcessId($w, [ref]$id)
    "$((Get-Process -Id $id -ErrorAction SilentlyContinue).Name) | $([Win]::Class($w)) | $([Win]::Title($w))"
}
# What a dialog says, as a screen reader would read it.
function Words([IntPtr]$w) {
    $all = [System.Windows.Automation.AutomationElement]::FromHandle($w).FindAll(
        [System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    (@($all | ForEach-Object { $_.Current.Name }) -ne '') -join ' / '
}
function Shot([string]$name) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $g.Dispose()
    $bitmap.Save((Join-Path $Report "$name.png"))
    $bitmap.Dispose()
}

$zip = Get-ChildItem $Download -Recurse -Filter *.zip | Select-Object -First 1
$sum = (Get-Content "$($zip.FullName).sha256" -Raw).Split(' ')[0]
Check ((Get-FileHash $zip.FullName).Hash -eq $sum) "the SHA-256 file matches $($zip.Name)"
Say ("zip: {0:n1} MB" -f ($zip.Length / 1MB))

$root = 'C:\hd-package'
$folder = Join-Path $root 'My downloads Zoë مروان 日本'
New-Item $folder -ItemType Directory -Force | Out-Null
$copy = Join-Path $folder $zip.Name
Copy-Item $zip.FullName $copy
# As a browser leaves a downloaded file.
Set-Content $copy -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3"
$shell = New-Object -ComObject Shell.Application
$items = $shell.NameSpace($copy).Items()
$shell.NameSpace($folder).CopyHere($items, 0x614)
$app = Join-Path $folder $zip.BaseName
$expected = [IO.Compression.ZipFile]::OpenRead($copy)
$count = $expected.Entries.Count; $expected.Dispose()
Check ($null -ne (Await { (Test-Path $app) -and @(Get-ChildItem $app -Recurse -File).Count -eq $count } 120)) "Explorer extracts all $count files"
$files = Get-ChildItem $app -Recurse -File
$marked = @($files | Where-Object { Get-Item $_.FullName -Stream Zone.Identifier -ErrorAction SilentlyContinue })
Say "mark of the web: Explorer passed it on to $($marked.Count) of $($files.Count) extracted files"
$files | ForEach-Object { Set-Content $_.FullName -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3" }

# ---- Defender. Runner images switch it off and exclude whole drives; undo both.
foreach ($excluded in (Get-MpPreference).ExclusionPath) { Remove-MpPreference -ExclusionPath $excluded }
Set-MpPreference -DisableRealtimeMonitoring $false -DisableIOAVProtection $false -MAPSReporting Advanced -SubmitSamplesConsent NeverSend
$mp = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe"
& $mp -SignatureUpdate | Out-Host
$status = Get-MpComputerStatus
Say "Defender: engine $($status.AMEngineVersion), signatures $($status.AntivirusSignatureVersion), real-time protection $($status.RealTimeProtectionEnabled)"
foreach ($target in $copy, $app) {
    $said = & $mp -Scan -ScanType 3 -File $target
    $code = $LASTEXITCODE
    Say "Defender scan of $(Split-Path $target -Leaf): exit $code; $(($said | Where-Object { $_ -match 'found|Threat|skipped' }) -join ' ')"
    Check ($code -eq 0 -and (Test-Path $target)) "Defender finds nothing in $(Split-Path $target -Leaf)"
}

# ---- What opening it from Explorer shows. ShellExecute obeys the mark; it waits while a dialog is up.
$before = [Win]::Visible()
$start = Join-Path $app 'Start Highdive.exe'
$answer = Join-Path $Report 'opened.txt'
$open = "try { Start-Process -FilePath '$start' -ErrorAction Stop; 'started' } catch { `$_.Exception.Message } | Set-Content -LiteralPath '$answer'"
$opener = Start-Process pwsh -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($open))) -PassThru
# Not hidden: a warning the shell puts up would inherit that and wait unseen.
Start-Sleep -Seconds 15
$told = if (Test-Path $answer) { (Get-Content $answer -Raw).Trim() } else { 'still waiting for an answer' }
Say "the shell's answer to opening it: $told; processes: $((Get-Process highdive, highdive-ui, 'Start Highdive' -ErrorAction SilentlyContinue).Name -join ', ')"
# The shell's warning belongs to the program that asked, so only consoles are left out.
$new = @([Win]::Visible() | Where-Object { $_ -notin $before -and [Win]::Class($_) -notmatch 'Console|CASCADIA' })
Say "opening the marked program from the shell shows: $(if ($new) { ($new | ForEach-Object { Describe $_ }) -join '; ' } else { 'no window' })"
$new | ForEach-Object { Say "  it says: $(Words $_)" }
Say "SmartScreen setting of this machine: $((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -ErrorAction SilentlyContinue).SmartScreenEnabled)"
Shot 'opened-marked'
$new | ForEach-Object { [void][Win]::PostMessageW($_, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
Start-Sleep 2
Stop-Process -Id $opener.Id -Force -ErrorAction SilentlyContinue
Get-Process highdive, highdive-ui, 'Start Highdive' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 2

# ---- Run from inside the zip, Explorer extracts the one program clicked: it must say what to do.
$alone = Join-Path $folder 'alone'
New-Item $alone -ItemType Directory | Out-Null
Copy-Item $start $alone
Unblock-File (Join-Path $alone 'Start Highdive.exe')
$single = Start-Process (Join-Path $alone 'Start Highdive.exe') -PassThru
$box = Await { [Win]::Visible() | Where-Object {
        $id = 0; [void][Win]::GetWindowThreadProcessId($_, [ref]$id)
        $id -eq $single.Id -and [Win]::Class($_) -eq '#32770' } | Select-Object -First 1 } 15
$said = if ($box) { Words $box }
Check ($said -match 'Extract All') "started on its own, it asks for the whole zip to be extracted: $said"
Stop-Process -Id $single.Id -Force -ErrorAction SilentlyContinue
[void]$single.WaitForExit(5000)

# ---- A new standard user.
$name = 'Zoë Мир'
$password = ConvertTo-SecureString ('Hd1!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
$account = New-LocalUser -Name $name -Password $password
$credential = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
function Mine { @(Get-Process -IncludeUserName | Where-Object UserName -eq "$env:COMPUTERNAME\$name") }
function Ours { @(Mine | Where-Object { $_.Path -like "$app\*" }) }
try {
    Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name
    icacls $root /grant "$($name):(OI)(CI)M" /T /Q | Out-Null
    $clean = 'set "PATH=%SystemRoot%\system32;%SystemRoot%"&& '
    function As-User([string]$command) {
        Start-Process cmd.exe -ArgumentList "/d /c `"$clean$command`"" -Credential $credential -LoadUserProfile `
            -UseNewEnvironment -WorkingDirectory $root -PassThru -WindowStyle Hidden
    }
    function Said-AsUser([string]$command) {
        $out = Join-Path $root 'said.txt'
        $process = As-User "$command > `"$out`" 2>&1"
        $null = $process.Handle
        if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$command did not end" }
        $script:code = $process.ExitCode
        (Get-Content $out -Raw -Encoding utf8)
    }
    $groups = Said-AsUser 'whoami /groups'
    Check ($code -eq 0 -and $groups -notmatch 'S-1-5-32-544') "the user is not an administrator"

    $highdive = Join-Path $app 'highdive.exe'
    function Bar-Window([string]$title) {
        $ids = @(Ours | Where-Object Name -eq 'highdive-ui' | ForEach-Object Id)
        foreach ($w in [Win]::Visible()) {
            $id = 0; [void][Win]::GetWindowThreadProcessId($w, [ref]$id)
            if ($id -in $ids -and [Win]::Title($w) -ceq $title) { return $w }
        }
    }
    function Start-Highdive([string]$which) {
        $before = [Win]::Visible()
        $watch = [Diagnostics.Stopwatch]::StartNew()
        [void](As-User "`"$start`"")
        $shown = @{}
        $bar = Await {
            foreach ($w in [Win]::Visible()) { if ($w -notin $before) { $shown[[Win]::Class($w)] = $true } }
            Bar-Window 'Highdive'
        } 60
        Say "$which start: bar on screen after $($watch.ElapsedMilliseconds) ms"
        Check ($null -ne $bar) "$which start: the bar appears"
        $consoles = @($shown.Keys | Where-Object { $_ -match 'Console|CASCADIA|PseudoConsole' })
        Check (-not $consoles) "$which start: no console window appeared ($($shown.Keys -join ', '))"
        return $bar
    }
    $bar = Start-Highdive 'first'
    $said = Said-AsUser "`"$highdive`" stop"
    Check ("$said".Trim() -eq 'idle') "the daemon answers ($("$said".Trim()))"
    $settings = Await { Bar-Window 'Highdive settings' }
    Check ($null -ne $settings) "Settings is open on a first start"
    Check ([Win]::AreDpiAwarenessContextsEqual([Win]::GetWindowDpiAwarenessContext($bar), [IntPtr](-4))) "the bar is per-monitor-v2 DPI aware"
    $doctor = Said-AsUser "`"$highdive`" doctor"
    Say "doctor as this user:`n$doctor"
    Start-Sleep 3

    # Every module of every process comes from the folder or from Windows.
    $loaded = @()
    foreach ($process in Ours) {
        $modules = @((Get-Process -Id $process.Id).Modules.FileName)
        $loaded += $modules
        $foreign = @($modules | Where-Object {
                $_ -notlike "$app\*" -and $_ -notlike "$env:SystemRoot\*" -and
                $_ -notlike "$env:ProgramFiles\Windows Defender\*" -and $_ -notlike "$env:ProgramData\Microsoft\Windows Defender\*" })
        $runtime = @($modules | Where-Object { (Split-Path $_ -Leaf) -match '^(msvcp|vcruntime|concrt|vccorlib|qt6)' -and $_ -notlike "$app\*" -and (Split-Path $_ -Leaf) -notmatch '_(clr|win)' })
        Check ($modules.Count -gt 10 -and -not $foreign) "$($process.Name): $($modules.Count) modules, all from the folder or Windows $($foreign -join ', ')"
        Check (-not $runtime) "$($process.Name): the Visual C++ runtime and Qt come from the folder $($runtime -join ', ')"
    }
    $unused = Get-ChildItem $app -Recurse -Filter *.dll | Where-Object { $_.FullName -notin $loaded } |
        ForEach-Object { $_.FullName.Substring($app.Length + 1) }
    Say "DLLs in the zip that the bar with Settings did not load: $($unused -join ', ')"

    $profilePath = (Get-CimInstance Win32_UserProfile | Where-Object SID -eq $account.SID.Value).LocalPath
    $log = Join-Path $profilePath 'AppData\Local\highdive\highdive-ui.log'
    Say "profile: $profilePath"
    Say "bar log: $(if (Test-Path $log) { "`n" + (Get-Content $log -Raw -Encoding utf8) } else { 'none' })"

    function Quit-Highdive([string]$which) {
        $window = Await { Bar-Window 'Highdive settings' } 5
        if (-not $window) {
            [void](Said-AsUser "`"$highdive`" settings")
            $window = Await { Bar-Window 'Highdive settings' }
        }
        $button = if ($window) {
            $is = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, 'Quit Highdive')
            Await { [System.Windows.Automation.AutomationElement]::FromHandle($window).FindFirst([System.Windows.Automation.TreeScope]::Descendants, $is) } 10
        }
        Check ($null -ne $button) "$which quit: Settings has 'Quit Highdive'"
        if ($button) { $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
        Check ($null -ne (Await { (Ours).Count -eq 0 } 15)) "$which quit: no process of Highdive is left $((Ours).Name -join ', ')"
    }
    Quit-Highdive 'first'
    [void](Start-Highdive 'second')
    Quit-Highdive 'second'
    Say "threats Defender saw meanwhile: $(@(Get-MpThreatDetection).Count)"
    Check (@(Get-MpThreatDetection).Count -eq 0) "Defender stopped nothing"

    Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue -ErrorVariable locked
    Check (-not (Test-Path $folder)) "the folder can be deleted afterwards $($locked -join '; ')"
}
finally {
    Mine | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 2
    Get-CimInstance Win32_UserProfile | Where-Object SID -eq $account.SID.Value | Remove-CimInstance -ErrorAction Continue
    Remove-LocalUser -Name $name
    Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
}
if ($failed) { throw "failed: $($failed -join '; ')" }
