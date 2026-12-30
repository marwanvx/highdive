# The real bar on a real Windows desktop: build highdive-ui with --features test-driver first.
# It opens windows, clicks and types, so run it only on a throwaway machine (CI).
# Screenshots land in -Shots; every failed check is listed and the exit code is 1.
param(
    [string]$Exe = "target\debug\highdive-ui.exe",
    # The daemon with a stand-in worker: cargo build -p highdive-core --example stand_in_daemon.
    [string]$Daemon = "target\debug\examples\stand_in_daemon.exe",
    [string]$Shots = "shots",
    # "looks" for the pictures of every state, "use" for the rest, nothing for both: CI runs them side by side.
    [ValidateSet("", "looks", "use")] [string]$Part = ""
)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
$Daemon = (Resolve-Path $Daemon).Path
# The command line, beside the bar as installed.
$cli = (Resolve-Path (Join-Path (Split-Path $Exe) "highdive.exe")).Path
New-Item -ItemType Directory -Force $Shots | Out-Null
$Shots = (Resolve-Path $Shots).Path
$work = Join-Path $env:RUNNER_TEMP "highdive-screen"
New-Item -ItemType Directory -Force $work | Out-Null

Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    public delegate bool Each(IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr w);
    [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr w, IntPtr dc);
    [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int fx, int fy, uint operation);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] public static extern int GetWindowRgnBox(IntPtr w, out Rect r);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr w, int i);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool GetWindowDisplayAffinity(IntPtr w, out uint a);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr w);
    [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageTimeoutW(IntPtr w, uint m, IntPtr wp, string lp, uint f, uint ms, out IntPtr r);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfoW(uint a, uint p, ref HighContrast v, uint f);
    [StructLayout(LayoutKind.Sequential)] public struct HighContrast { public uint Size, Flags; public IntPtr Scheme; }
    public static IntPtr[] Windows(int pid) {
        var found = new List<IntPtr>();
        EnumWindows((w, l) => { uint p; GetWindowThreadProcessId(w, out p); if (p == pid && IsWindowVisible(w)) found.Add(w); return true; }, IntPtr.Zero);
        return found.ToArray();
    }
    public static string Title(IntPtr w) { var s = new StringBuilder(256); GetWindowTextW(w, s, 256); return s.ToString(); }
    public static string Class(IntPtr w) { var s = new StringBuilder(256); GetClassNameW(w, s, 256); return s.ToString(); }
}
"@
# Physical pixels, as the bar uses them.
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))

$script:failed = @()
function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Host "ok   $what" } else { Write-Host "FAIL $what"; $script:failed += $what }
}
function Await([scriptblock]$probe, [int]$seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $v = & $probe
        if ($v) { return $v }
        Start-Sleep -Milliseconds 100
    }
    return $null
}
function Grab([int]$x, [int]$y, [int]$w, [int]$h) {
    # No alpha: a screen has none, and what GDI leaves in that channel would show as white specks.
    $bitmap = [System.Drawing.Bitmap]::new($w, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $to = $g.GetHdc()
    $from = [Win]::GetDC([IntPtr]::Zero)
    # SRCCOPY | CAPTUREBLT: layered windows too.
    [void][Win]::BitBlt($to, 0, 0, $w, $h, $from, $x, $y, 0x40CC0020)
    [void][Win]::ReleaseDC([IntPtr]::Zero, $from)
    $g.ReleaseHdc($to)
    $g.Dispose()
    return $bitmap
}
function Shot([string]$name, [int]$height = 0) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    if ($height -eq 0) { $height = $screen.Height }
    $bitmap = Grab 0 0 $screen.Width $height
    $bitmap.Save((Join-Path $Shots "$name.png"))
    $bitmap.Dispose()
}
function Click([int]$x, [int]$y) {
    [void][Win]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 150
    [Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 600
}
function Keys([string]$keys) {
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Milliseconds 600
}
function Front { [Win]::Title([Win]::GetForegroundWindow()) }
function Rect([IntPtr]$w) { $r = [Win+Rect]::new(); [void][Win]::GetWindowRect($w, [ref]$r); return $r }
function Window($process, [string]$title) {
    foreach ($w in [Win]::Windows($process.Id)) {
        if ([Win]::Title($w) -ceq $title -and (Rect $w).R - (Rect $w).L -gt 1) { return $w }
    }
    return [IntPtr]::Zero
}
function WaitWindow($process, [string]$title) {
    $w = Await { $h = Window $process $title; if ($h -ne [IntPtr]::Zero) { $h } }
    if (-not $w) { throw "no window '$title' (bar exited: $($process.HasExited))" }
    return $w
}
# A control of one of our windows, by the name a screen reader reads.
function Named([IntPtr]$window, [string]$name) {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
    $is = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $name)
    return Await { $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $is) } 5
}

$driver = ([Uri](Resolve-Path (Join-Path $PSScriptRoot "Drive.qml")).Path).AbsoluteUri
$env:HIGHDIVE_UI_DRIVER = $driver
$env:XDG_STATE_HOME = Join-Path $work "state"
$env:XDG_CONFIG_HOME = Join-Path $work "config"
$env:XDG_RUNTIME_DIR = Join-Path $work "run"
# Something to show in Settings. Nothing is asked of a provider: there is no key.
New-Item -ItemType Directory -Force (Join-Path $env:XDG_CONFIG_HOME "highdive"), $env:XDG_RUNTIME_DIR | Out-Null
"engine = 'openai'`nmodel = 'gpt-5.6'`nvoice_model = 'medium'" | Set-Content (Join-Path $env:XDG_CONFIG_HOME "highdive\config.toml")

$script:runs = 0
function Start-Bar([string]$state, [hashtable]$set = @{}, [string]$binary = $Exe) {
    $old = @{}
    foreach ($k in $set.Keys) { $old[$k] = [Environment]::GetEnvironmentVariable($k); [Environment]::SetEnvironmentVariable($k, $set[$k]) }
    $script:runs++
    $process = Start-Process $binary -ArgumentList $state -PassThru -RedirectStandardError (Join-Path $work "$script:runs-$state.log")
    # Remove what was not there: an empty variable still counts as set.
    foreach ($k in $set.Keys) {
        if ($null -eq $old[$k]) { Remove-Item "env:$k" } else { Set-Item "env:$k" $old[$k] }
    }
    return $process
}
function Stop-Bar($process) {
    if (-not $process.HasExited) { $process.Kill(); [void]$process.WaitForExit(5000) }
}

# The app the user works in: a window with a text field, in a process of its own.
$appScript = Join-Path $work "app.ps1"
@'
param($color, $file)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$form = [System.Windows.Forms.Form]@{ Text = "Test app"; FormBorderStyle = "None"; WindowState = "Maximized"; BackColor = [System.Drawing.ColorTranslator]::FromHtml($color) }
$box = [System.Windows.Forms.TextBox]@{ Left = 20; Top = 600; Width = 300 }
$box.Add_TextChanged({ Set-Content -Path $file -Value $box.Text -Encoding utf8 -NoNewline })
$form.Add_MouseDown({ Add-Content -Path "$file.clicks" -Value "$($_.X) $($_.Y)" })
$form.Controls.Add($box)
$form.Add_Shown({ $form.Activate(); $box.Focus() })
[System.Windows.Forms.Application]::Run($form)
'@ | Set-Content $appScript
$typed = Join-Path $work "typed.txt"
function Start-App([string]$color) {
    Remove-Item $typed, "$typed.clicks" -ErrorAction SilentlyContinue
    $p = Start-Process pwsh -ArgumentList "-NoProfile", "-File", ('"' + $appScript + '"'), $color, ('"' + $typed + '"') -PassThru -WindowStyle Hidden
    if (-not (Await { (Front) -eq "Test app" })) {
        $w = WaitWindow $p "Test app"
        $r = Rect $w
        Click ($r.L + 100) ($r.B - 100)
    }
    Check ((Front) -eq "Test app") "the test app is in front"
    return $p
}
function Typed { if (Test-Path $typed) { (Get-Content $typed -Raw) } else { "" } }

# Settings stands clear below the bar, with a title bar as dark as the window under it.
function Check-Settings($process, [string]$what) {
    $s = Rect (WaitWindow $process "Highdive settings")
    $w = WaitWindow $process "Highdive"
    $used = [Win+Rect]::new(); [void][Win]::GetWindowRgnBox($w, [ref]$used)
    $gap = $s.T - ((Rect $w).T + $used.B)
    Check ($gap -ge 2) "Settings ($what) stands clear of the bar ($gap px)"
    $pixel = Grab ([int](($s.L + $s.R) / 2)) ($s.T + 14) 1 1
    $c = $pixel.GetPixel(0, 0); $pixel.Dispose()
    Check ($c.R -lt 80 -and $c.G -lt 80 -and $c.B -lt 80) "Settings ($what) has a dark title bar ($($c.R), $($c.G), $($c.B))"
}

$dark = "#15171c"; $light = "#f4f4f4"
$states = "idle", "working", "approval", "reply", "reply-mixed", "error", "listening", "drawing", "text"
$app = $null
$bar = $null
try {
    # ---- What people see.
    $looks = @(
        @{ name = "dark"; color = $dark; set = @{} },
        @{ name = "light"; color = $light; set = @{} },
        @{ name = "light-150"; color = $light; set = @{ QT_SCALE_FACTOR = "1.5" } },
        # The shaders, through Direct3D on the processor: what a machine with a graphics card draws.
        @{ name = "dark-gpu"; color = $dark; set = @{ QT_QUICK_BACKEND = "rhi" } }
    )
    foreach ($look in $(if ($Part -ne "use") { $looks })) {
        $app = Start-App $look.color
        # The bar draws itself the same on any desktop: over a light one, only what shows its edges.
        foreach ($state in $(if ($look.color -eq $dark) { $states } else { "idle", "approval", "reply", "text" })) {
            $bar = Start-Bar $state $look.set
            [void](WaitWindow $bar "Highdive")
            # Drive.qml acts after half a second; then the longest animation.
            Start-Sleep -Milliseconds 2500
            Shot "$($look.name)-$state" $(if ($state -eq "drawing") { 0 } else { 420 })
            Stop-Bar $bar
        }
        foreach ($state in "settings", "settings-voice", "settings-replies", "settings-keyboard") {
            $bar = Start-Bar $state $look.set
            [void](WaitWindow $bar "Highdive settings")
            Start-Sleep -Milliseconds 1500
            Shot "$($look.name)-$state"
            Check-Settings $bar "$($look.name)-$state"
            Stop-Bar $bar
        }
        Stop-Process $app -Force; $app = $null
    }

    if ($Part -eq "looks") { exit [int]($script:failed.Count -gt 0) }

    # ---- No white flash while it starts: on a dark desktop nothing near the bar turns white.
    $app = Start-App $dark
    $bar = Start-Bar "idle" 
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $worst = 0; $end = (Get-Date).AddSeconds(5)
    while ((Get-Date) -lt $end) {
        $bitmap = Grab ([int]($screen.Width / 2) - 300) 0 600 320
        $white = 0
        for ($x = 0; $x -lt 600; $x += 6) { for ($y = 0; $y -lt 320; $y += 6) { $c = $bitmap.GetPixel($x, $y); if ($c.R -gt 235 -and $c.G -gt 235 -and $c.B -gt 235) { $white++ } } }
        $bitmap.Dispose()
        $worst = [Math]::Max($worst, $white)
    }
    Check ($worst -lt 40) "no white flash at start (most white samples in a frame: $worst)"
    Stop-Bar $bar

    # ---- A running task and a question: clicks on them leave the app in front.
    foreach ($state in "working", "approval") {
        Remove-Item "$typed.clicks" -ErrorAction SilentlyContinue
        $bar = Start-Bar $state
        $w = WaitWindow $bar "Highdive"
        Start-Sleep -Seconds 2
        $r = Rect $w
        $mid = [int](($r.L + $r.R) / 2)
        Click $mid ($r.T + 30)
        Check ((Front) -eq "Test app") "clicking the bar ($state) leaves the app in front (now: $(Front))"
        if ($state -eq "approval") {
            $no = Named $w "Don't allow"
            if ($no) {
                $at = $no.Current.BoundingRectangle
                Click ([int]($at.X + $at.Width / 2)) ([int]($at.Y + $at.Height / 2))
            }
            Check ($no -and (Front) -eq "Test app") "answering the question leaves the app in front (now: $(Front))"
        }
        Check (-not (Test-Path "$typed.clicks")) "clicks on the bar ($state) do not reach the app below"
        Stop-Bar $bar
    }

    # ---- In recordings, never taking focus.
    $bar = Start-Bar "idle"
    $w = WaitWindow $bar "Highdive"
    Start-Sleep -Seconds 3
    $style = [Win]::GetWindowLongPtr($w, -20).ToInt64()
    Check (($style -band 0x08000088) -eq 0x08000088) ("the bar is topmost, a tool window and never activates (0x{0:x})" -f $style)
    Check ([Win]::AreDpiAwarenessContextsEqual([Win]::GetWindowDpiAwarenessContext($w), [IntPtr](-4))) "per-monitor-v2 DPI aware"
    $affinity = 0; [void][Win]::GetWindowDisplayAffinity($w, [ref]$affinity)
    Check ($affinity -eq 0) "not excluded from capture (affinity $affinity)"
    $r = Rect $w
    $mid = [int](($r.L + $r.R) / 2)
    $seen = Grab ($mid - 60) ($r.T + 10) 120 40
    $want = [System.Drawing.ColorTranslator]::FromHtml($dark)
    $other = 0
    for ($x = 0; $x -lt 120; $x += 4) { for ($y = 0; $y -lt 40; $y += 4) { if ($seen.GetPixel($x, $y).ToArgb() -ne $want.ToArgb()) { $other++ } } }
    $seen.Dispose()
    Check ($other -gt 0) "the bar is in a screen capture ($other samples differ from the app behind it)"
    Check ($r.T -ge 0 -and [Math]::Abs($mid - $screen.Width / 2) -le 2) "at the top centre (window $($r.L),$($r.T) to $($r.R),$($r.B))"
    Check ((Front) -eq "Test app") "showing the bar leaves the app in front"

    # The words of the idle bar, left of its buttons, open the text box, as on Linux: it takes the keyboard, Escape
    # returns it.
    Click ($mid - 40) ($r.T + 30)
    Check ((Front) -eq "Highdive input") "clicking the idle words opens the text box (in front: $(Front))"
    Check (-not (Test-Path "$typed.clicks")) "a click on the bar does not reach the app below"
    Keys "{ESC}"
    Check ((Front) -eq "Test app") "and Escape returns the keyboard (in front: $(Front))"
    [void][Win]::SetCursorPos(100, 500)
    Start-Sleep -Seconds 2
    # Inside the window but outside the part in use.
    Click ($r.L + 8) ($r.T + 200)
    Check (Test-Path "$typed.clicks") "beside the bar, clicks go through to the app"
    Click 100 610
    Keys "a"

    # The keyboard button: type, send, and the app has the keyboard again.
    [void][Win]::SetCursorPos($mid, $r.T + 30)
    Start-Sleep -Seconds 1
    foreach ($name in "Settings", "Type a request", "Start listening", "Close Highdive") {
        Check ($null -ne (Named $w $name)) "a screen reader finds '$name'"
    }
    $type = Named $w "Type a request"
    if ($type) {
        $at = $type.Current.BoundingRectangle
        Click ([int]($at.X + $at.Width / 2)) ([int]($at.Y + $at.Height / 2))
        Check ((Front) -eq "Highdive input") "the text box takes the keyboard (in front: $(Front))"
        Keys "hello"
        Check ((Typed) -eq "a") "what is typed in the box stays out of the app ('$(Typed)')"
        Keys "{ENTER}"
        Check ((Front) -eq "Test app") "sending gives the keyboard back (in front: $(Front))"
        Keys "b"
        Check ((Typed) -eq "ab") "and the app's field has the focus again ('$(Typed)')"
    }
    Stop-Bar $bar

    # As the shortcut opens it: another process asked, so Windows gave the bar no input.
    Keys "c"
    $bar = Start-Bar "text"
    [void](WaitWindow $bar "Highdive input")
    Start-Sleep -Seconds 1
    Check ((Front) -eq "Highdive input") "opened without a click, the box still gets the keyboard (in front: $(Front))"
    $box = Window $bar "Highdive input"
    $affinity = 0; [void][Win]::GetWindowDisplayAffinity($box, [ref]$affinity)
    Check ($affinity -eq 0) "the text box is not excluded from capture (affinity $affinity)"
    Check (([Win]::GetWindowLongPtr($box, -20).ToInt64() -band 0x80) -ne 0) "the text box is not in the taskbar"
    Keys "{ESC}"
    Check ((Front) -eq "Test app") "Escape gives the keyboard back (in front: $(Front))"
    Keys "d"
    Check ((Typed) -eq "abcd") "typing continues in the app ('$(Typed)')"
    Stop-Bar $bar

    # Drawings let clicks through.
    Remove-Item "$typed.clicks" -ErrorAction SilentlyContinue
    $bar = Start-Bar "drawing"
    $o = WaitWindow $bar "Highdive overlay"
    Start-Sleep -Seconds 2
    $style = [Win]::GetWindowLongPtr($o, -20).ToInt64()
    Check (($style -band 0x080000a8) -eq 0x080000a8) ("the overlay is click-through, topmost, a tool window and never activates (0x{0:x})" -f $style)
    $affinity = 0; [void][Win]::GetWindowDisplayAffinity($o, [ref]$affinity)
    Check ($affinity -eq 0) "the overlay is not excluded from capture (affinity $affinity)"
    $q = Rect $o
    Click ($q.L + 40) ($q.B - 20)
    Check ((Test-Path "$typed.clicks") -and (Front) -eq "Test app") "a click on a drawing reaches the app"
    Stop-Bar $bar

    # Settings is an ordinary window, and closing it leaves the bar.
    $bar = Start-Bar "settings"
    $s = WaitWindow $bar "Highdive settings"
    Start-Sleep -Seconds 1
    Check (([Win]::GetWindowLongPtr($s, -20).ToInt64() -band 0x08000080) -eq 0) "Settings is a normal window"
    [void][Win]::PostMessageW($s, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep -Seconds 2
    Check (-not $bar.HasExited -and (Window $bar "Highdive") -ne [IntPtr]::Zero) "closing Settings leaves the bar"
    Stop-Bar $bar

    # ---- Accessibility settings, followed while it runs.
    $bar = Start-Bar "approval"
    $w = WaitWindow $bar "Highdive"
    Start-Sleep -Seconds 3
    # The part in use follows the bar's size.
    function Used { $b = [Win+Rect]::new(); [void][Win]::GetWindowRgnBox($w, [ref]$b); $b.R - $b.L }
    $before = Used
    $key = "HKCU:\Software\Microsoft\Accessibility"
    New-Item $key -Force | Out-Null
    Set-ItemProperty $key TextScaleFactor 150 -Type DWord
    $none = [IntPtr]::Zero
    [void][Win]::SendMessageTimeoutW([IntPtr]0xffff, 0x1a, [IntPtr]::Zero, "Accessibility", 2, 2000, [ref]$none)
    Start-Sleep -Seconds 3
    $after = Used
    Check ($before -gt 0 -and $after -ge $before * 1.35) "150 % text size is followed live (bar $before to $after px)"
    Shot "text-size-150-approval" 560
    $contrast = [Win+HighContrast]@{ Size = [Runtime.InteropServices.Marshal]::SizeOf([type][Win+HighContrast]) }
    [void][Win]::SystemParametersInfoW(0x42, $contrast.Size, [ref]$contrast, 0)
    $was = $contrast.Flags
    $contrast.Flags = $was -bor 1
    [void][Win]::SystemParametersInfoW(0x43, $contrast.Size, [ref]$contrast, 3)
    Start-Sleep -Seconds 6
    Shot "high-contrast-approval" 560
    $contrast.Flags = $was
    [void][Win]::SystemParametersInfoW(0x43, $contrast.Size, [ref]$contrast, 3)
    Stop-Bar $bar
    $settings = Start-Bar "settings"
    [void](WaitWindow $settings "Highdive settings")
    Start-Sleep -Seconds 3
    Shot "text-size-150-settings"
    Check-Settings $settings "150 % text"
    Stop-Bar $settings
    Remove-ItemProperty $key TextScaleFactor

    # ---- A folder with a non-English name; no console for helpers; nothing left behind.
    $home2 = Join-Path $work "Zoë 名前 Ünï"
    New-Item -ItemType Directory -Force $home2 | Out-Null
    Copy-Item $Exe $home2
    $stub = Join-Path $home2 "highdive.exe"
    $seenFile = Join-Path $work "helper.txt"
    @"
using System; using System.IO; using System.Runtime.InteropServices;
class Stub {
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    static void Main(string[] args) {
        var file = Environment.GetEnvironmentVariable("HELPER_SEEN");
        if (args.Length == 0 || args[0] != "listen") return;
        var w = GetConsoleWindow();
        File.AppendAllText(file, "started " + (w != IntPtr.Zero && IsWindowVisible(w) ? "visible" : "hidden") + "\n");
        while (Console.In.ReadLine() != null) { }
        File.AppendAllText(file, "ended\n");
    }
}
"@ | Set-Content (Join-Path $work "stub.cs")
    & "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo "/out:$stub" (Join-Path $work "stub.cs") | Out-Host
    $bar = Start-Bar "microphone" @{ HELPER_SEEN = $seenFile } (Join-Path $home2 "highdive-ui.exe")
    [void](WaitWindow $bar "Highdive")
    $started = Await { (Test-Path $seenFile) -and (Get-Content $seenFile -Raw) }
    Check ($started -ne $null) "the bar starts from a folder named 'Zoë 名前 Ünï' and starts its helper there"
    Check ("$(Get-Content $seenFile -ErrorAction SilentlyContinue)" -match "started hidden") "the helper shows no console window"
    Stop-Bar $bar
    Check ($null -ne (Await { (Get-Content $seenFile -Raw) -match "ended" } 5)) "the helper ends with the bar"

    # ---- The program itself.
    $bytes = [IO.File]::ReadAllBytes($Exe)
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    Check ([BitConverter]::ToUInt16($bytes, $pe + 24 + 68) -eq 2) "a window program: Explorer opens no console"
    $version = (Get-Item $Exe).VersionInfo
    Check ($version.ProductName -eq "Highdive" -and $version.FileVersion -match "^\d+\.\d+\.\d+") "version information ($($version.ProductName) $($version.FileVersion))"
    [System.Drawing.Icon]::ExtractAssociatedIcon($Exe).ToBitmap().Save((Join-Path $Shots "exe-icon.png"))

    # ---- Started without a console, as from the Start menu: a failure is shown and logged.
    $env:HIGHDIVE_UI_DRIVER = "file:///C:/no/such/file.qml"
    $log = Join-Path $env:XDG_STATE_HOME "highdive\highdive-ui.log"
    $info = [Diagnostics.ProcessStartInfo]@{ FileName = $Exe; UseShellExecute = $true }
    $bar = [Diagnostics.Process]::Start($info)
    $env:HIGHDIVE_UI_DRIVER = $driver
    $box = Await { [Win]::Windows($bar.Id) | Where-Object { [Win]::Class($_) -eq "#32770" } | Select-Object -First 1 }
    Check ($null -ne $box) "a bar that cannot start says so in a message"
    if ($box) { Start-Sleep -Milliseconds 500; Shot "startup-failure" }
    Check ((Test-Path $log) -and (Get-Content $log -Raw) -match "file\.qml") "and the reason is in the log"
    if (Test-Path $log) { Copy-Item $log (Join-Path $Shots "startup-failure.log") }
    Stop-Bar $bar

    # ---- The real daemon and the real bar, with a stand-in for the agent.
    Remove-Item env:HIGHDIVE_UI_DRIVER
    $env:XDG_CONFIG_HOME = Join-Path $work "fresh"
    # With no config.toml this is a new install, and the setup guide would open over the app that must keep the keyboard.
    New-Item -ItemType Directory -Force (Join-Path $env:XDG_CONFIG_HOME "highdive") | Out-Null
    New-Item -ItemType File (Join-Path $env:XDG_CONFIG_HOME "highdive\config.toml") | Out-Null
    function Running { @(Get-Process highdive, highdive-ui, stand_in_daemon -ErrorAction SilentlyContinue) }
    function The-Bar { Await { Get-Process highdive-ui -ErrorAction SilentlyContinue | Select-Object -First 1 } }
    $log = Join-Path $work "daemon.log"
    function Said([string]$what) { [bool](Await { (Get-Content $log -Raw -ErrorAction SilentlyContinue) -match [regex]::Escape($what) }) }
    function Click-Named([IntPtr]$window, [string]$name) {
        $found = Named $window $name
        if ($found) {
            $at = $found.Current.BoundingRectangle
            Click ([int]($at.X + $at.Width / 2)) ([int]($at.Y + $at.Height / 2))
        }
        return $null -ne $found
    }
    # `highdive type`, as a shortcut would, then the request and Enter.
    function Submit([string]$text) {
        & $cli type
        Check ($LASTEXITCODE -eq 0) "highdive type reaches the bar through the daemon (exit $LASTEXITCODE)"
        Check ([bool](Await { (Front) -eq "Highdive input" })) "and the text box has the keyboard (in front: $(Front))"
        Keys "$text{ENTER}"
    }
    # Hidden: a console of its own would take the keyboard from the app.
    $served = Start-Process $Daemon -ArgumentList ('"' + $Exe + '"') -PassThru -RedirectStandardError $log -WindowStyle Hidden
    $bar = The-Bar
    $w = WaitWindow $bar "Highdive"
    Start-Sleep -Seconds 3

    # Submit from the text box the idle bar opens.
    $r = Rect $w
    Click ([int](($r.L + $r.R) / 2) - 40) ($r.T + 30)
    Keys "hello from the box{ENTER}"
    Check (Said "stand-in: request hello from the box") "a request typed in the box reaches the worker"
    Check ($null -ne (Named $w "Stop")) "the bar shows it working, with Stop"
    Shot "daemon-working" 420
    $reply = WaitWindow $bar "Highdive reply"
    Start-Sleep -Seconds 2
    Shot "daemon-reply" 420
    Check ($reply -ne [IntPtr]::Zero -and (Front) -eq "Test app") "the reply is shown and the app keeps the keyboard (in front: $(Front))"

    # A question, answered on the bar.
    Submit "ask me"
    Check (Said "stand-in: request ask me") "the second request arrives"
    Check ($null -ne (Named $w "Allow")) "the question is on the bar"
    Start-Sleep -Seconds 2
    Shot "daemon-question" 420
    Check ((Click-Named $w "Allow") -and (Said "stand-in: answered True")) "Allow reaches the worker"

    Start-Sleep -Seconds 2
    Submit "long job"
    Check (Said "stand-in: request long job") "the third request arrives"
    Start-Sleep -Seconds 1
    Check ((Click-Named $w "Stop") -and (Said "stand-in: stopped")) "Stop on the bar stops the worker"

    # Highdive started a second time: the running one answers, no second bar.
    $again = Start-Process $cli -PassThru -Wait
    $settings = WaitWindow $bar "Highdive settings"
    Start-Sleep -Seconds 2
    Check ($again.ExitCode -eq 0 -and $settings -ne [IntPtr]::Zero) "a second start opens a window of the running bar (exit $($again.ExitCode))"
    Check (@(Get-Process highdive-ui).Count -eq 1) "and starts no second bar"

    # The daemon dies, as when it crashes or is ended in Task Manager.
    $served.Kill()
    Check ([bool](Await { $bar.HasExited } 10)) "the bar leaves with its daemon"
    Check ([bool](Await { (Running).Count -eq 0 } 10)) "nothing is left running ($((Running).Name -join ', '))"

    # Then the real program, opened as by a double click: it starts again, with its own bar.
    function Start-Highdive {
        Start-Process $cli
        $script:bar = The-Bar
        $script:bar -and [bool](Await { (Window $script:bar "Highdive") -ne [IntPtr]::Zero })
    }
    if (Start-Highdive) {
        Check $true "after that, highdive starts again with a bar"
        $said = & $cli stop
        Check ("$said" -eq "idle") "and its daemon answers ($said)"
        Start-Sleep -Seconds 3
        Shot "daemon-real"

        # The bar alone dies: the daemon says so and ends.
        $bar.Kill()
        $box = Await {
            Get-Process highdive -ErrorAction SilentlyContinue | ForEach-Object { [Win]::Windows($_.Id) } |
                Where-Object { [Win]::Class($_) -eq "#32770" } | Select-Object -First 1
        }
        Check ($null -ne $box) "a bar that dies is reported"
        if ($box) {
            Start-Sleep -Milliseconds 500
            Shot "daemon-bar-died"
            [void][Win]::PostMessageW($box, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        }
        Check ([bool](Await { (Running).Count -eq 0 } 10)) "then nothing is left running ($((Running).Name -join ', '))"

        # Quitting, as by ending Highdive: the bar and every helper go with it.
        Check (Start-Highdive) "and highdive starts once more"
        Get-Process highdive -ErrorAction SilentlyContinue | Stop-Process -Force
        Check ([bool](Await { (Running).Count -eq 0 } 10)) "ending Highdive leaves no process behind ($((Running).Name -join ', '))"
    } else {
        Check $false "after that, highdive starts again with a bar"
    }
} catch {
    Check $false "the test stopped: $_ $($_.ScriptStackTrace)"
    Shot "stopped"
} finally {
    if ($bar) { Stop-Bar $bar }
    Get-Process highdive, highdive-ui, stand_in_daemon -ErrorAction SilentlyContinue | Stop-Process -Force
    if ($app) { Stop-Process $app -Force -ErrorAction SilentlyContinue }
    Copy-Item (Join-Path $work "*.log") $Shots -ErrorAction SilentlyContinue
    Get-ChildItem $work -Filter *.log | ForEach-Object { if ($_.Length) { Write-Host "--- $($_.Name)"; Get-Content $_.FullName -TotalCount 15 -Encoding utf8 | Out-Host } }
}
if ($script:failed) { Write-Host "$($script:failed.Count) failed:"; $script:failed | ForEach-Object { Write-Host "  $_" }; exit 1 }
# Said outright: the step would otherwise end with the last program's exit code.
exit 0
