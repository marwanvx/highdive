# Builds the Windows downloads in target\package: the portable zip and, from the same files, the
# installer, each with its SHA-256 file. Needs the MSVC build tools, Inno Setup 6 and Qt, with qmake
# and windeployqt on PATH. CI runs it (windows-package.yml); it downloads the speech engines once, to
# see which runtime files they need.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = (Resolve-Path "$PSScriptRoot\..\..").Path
Set-Location $repo
$out = Join-Path $repo 'target\package'
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item $out -ItemType Directory | Out-Null

$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
function Latest([string]$pattern) {
    Get-ChildItem $pattern -Directory | Sort-Object { [version]($_.FullName -replace '^.*\\(\d+\.\d+\.\d+)\\.*$', '$1') } |
        Select-Object -Last 1 -ExpandProperty FullName
}
$redist = Latest "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT"
$dumpbin = Join-Path (Latest "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64") 'dumpbin.exe'

# No paths of the building machine or its user inside the programs, and the same bytes from the same
# sources as far as the compilers allow. The line tables stay in the .pdb, which is not shipped.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$repo=highdive " +
    '-Clink-arg=/Brepro -Clink-arg=/PDBALTPATH:%_PDB%'
$env:CFLAGS = $env:CXXFLAGS = "/Brepro /d1trimfile:$cargoHome\ /d1trimfile:$repo\"
$env:CARGO_PROFILE_RELEASE_LTO = 'thin'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
$env:CARGO_PROFILE_RELEASE_DEBUG = 'line-tables-only'
$env:CARGO_PROFILE_RELEASE_STRIP = 'none'
cargo build --locked --release -p highdive-cli -p highdive-ui
# On its own with the C runtime inside: run from inside an unextracted zip it must still say what is wrong.
cargo rustc --locked --release -p highdive-cli --features launcher --bin start-highdive -- -C target-feature=+crt-static
$release = Join-Path $repo 'target\release'

$version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -eq 'highdive-cli' | ForEach-Object version
$name = "Highdive-$version-windows-x64"
$stage = Join-Path $out $name
New-Item $stage -ItemType Directory | Out-Null
Copy-Item "$release\highdive.exe", "$release\highdive-ui.exe" $stage
Copy-Item "$release\start-highdive.exe" (Join-Path $stage 'Start Highdive.exe')

# Qt: what the bar imports, without what it never uses: translations (the interface is English),
# the software OpenGL and shader compiler DLLs (Qt Quick draws with Direct3D or in software here).
# Nor the plugins for debugging QML, touch over the network (TUIO), networking and picture files: the
# bar shows no pictures and talks to nothing but the daemon.
windeployqt --release --qmldir crates\ui --dir $stage --no-translations --no-opengl-sw `
    --no-system-d3d-compiler --no-compiler-runtime `
    --skip-plugin-types qmltooling,generic,tls,networkinformation,imageformats,iconengines `
    (Join-Path $stage 'highdive-ui.exe') | Out-Host
# Type descriptions for editors.
Get-ChildItem $stage -Recurse -Filter *.qmltypes | Remove-Item

# The speech engines, which a user downloads later, load the Visual C++ runtime from our folder.
$engines = Join-Path $out 'engines'
$env:XDG_DATA_HOME = $env:XDG_CACHE_HOME = $engines
& "$release\highdive.exe" setup library | Out-Host
& "$release\highdive.exe" setup whisper download tiny | Out-Host
Remove-Item env:XDG_DATA_HOME, env:XDG_CACHE_HOME

# Every imported DLL is in the folder or part of Windows; the Visual C++ runtime is brought along.
function Imports([string]$file) {
    & $dumpbin /nologo /dependents $file | ForEach-Object { if ($_ -match '^\s+(\S+\.dll)\s*$') { $Matches[1] } }
}
$queue = [Collections.Generic.Queue[string]]::new()
$engineFiles = @(Get-ChildItem $engines -Recurse -Include *.dll, *.exe)
if (-not ($engineFiles.Name -contains 'moonshine.dll' -and $engineFiles.Name -contains 'whisper-cli.exe')) {
    throw "the speech engines were not downloaded: $($engineFiles.Name -join ', ')"
}
Get-ChildItem $stage -Recurse -Include *.dll, *.exe | ForEach-Object { $queue.Enqueue($_.FullName) }
$engineFiles | ForEach-Object { $queue.Enqueue($_.FullName) }
$missing = @()
while ($queue.Count) {
    $file = $queue.Dequeue()
    foreach ($dll in Imports $file) {
        if (Test-Path (Join-Path $stage $dll)) { continue }
        if ($file.StartsWith($engines) -and (Test-Path (Join-Path (Split-Path $file) $dll))) { continue }
        if (Test-Path (Join-Path $redist $dll)) {
            Copy-Item (Join-Path $redist $dll) $stage
            Write-Host "runtime: $dll, for $(Split-Path $file -Leaf)"
            $queue.Enqueue((Join-Path $stage $dll))
        } elseif ($dll -match '^(api|ext)-ms-') {
        } elseif ($dll -match '^(msvcp|vcruntime|concrt|vccorlib)' -or -not (Test-Path "$env:SystemRoot\System32\$dll")) {
            $missing += "$dll, for $(Split-Path $file -Leaf)"
        }
    }
}
if ($missing) { throw "not in the folder and not part of Windows: $($missing -join '; ')" }
Remove-Item $engines -Recurse -Force

# Every Qt library is one that a program or a plugin imports, directly or through another.
$needed = @{}
Get-ChildItem $stage -Recurse -Include *.exe, *.dll | Where-Object Name -notlike 'Qt6*' | ForEach-Object { $queue.Enqueue($_.FullName) }
while ($queue.Count) {
    foreach ($dll in Imports $queue.Dequeue()) {
        if (-not $needed[$dll] -and (Test-Path (Join-Path $stage $dll))) {
            $needed[$dll] = $true
            $queue.Enqueue((Join-Path $stage $dll))
        }
    }
}
$idle = @(Get-ChildItem $stage -Filter Qt6*.dll | Where-Object { -not $needed[$_.Name] })
if ($idle) { throw "nothing uses $($idle.Name -join ', ')" }

# Words.
$crlf = { param($from, $to, $with) $text = Get-Content $from -Raw
    foreach ($key in $with.Keys) { $text = $text.Replace($key, $with[$key]) }
    Set-Content $to ($text -replace "`r?`n", "`r`n") -NoNewline -Encoding utf8BOM }
$qt = qmake -query QT_VERSION
& $crlf packaging\windows\README.txt "$stage\README.txt" @{ '@VERSION@' = $version }
$licenses = New-Item "$stage\licenses" -ItemType Directory
Copy-Item LICENSE-APACHE "$licenses\Highdive-Apache-2.0.txt"
Copy-Item LICENSE-MIT "$licenses\Highdive-MIT.txt"
Copy-Item packaging\windows\licenses\LGPL-3.0.txt, packaging\windows\licenses\GPL-3.0.txt $licenses
& $crlf packaging\windows\licenses\Qt-and-runtime.txt "$licenses\Qt-and-runtime.txt" @{
    '@QTSERIES@' = ($qt -replace '\.\d+$'); '@QT@' = $qt }
$qtRoot = qmake -query QT_INSTALL_PREFIX
foreach ($module in 'qtbase', 'qtdeclarative') {
    Copy-Item "$qtRoot\sbom\$module-$qt.spdx" "$licenses\Qt-$module.spdx"
}
& "$PSScriptRoot\rust-licenses.ps1" -Out "$licenses\Rust-libraries.txt"

# What must not be in the programs.
$leaks = @($env:USERPROFILE, $repo, $cargoHome | ForEach-Object { $_; $_.Replace('\', '/') })
foreach ($program in Get-ChildItem $stage -Filter *.exe) {
    $bytes = [IO.File]::ReadAllBytes($program.FullName)
    $texts = [Text.Encoding]::Latin1.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes)
    foreach ($leak in $leaks + 'HIGHDIVE_UI_DRIVER', 'HIGHDIVE_UI_CAPTURABLE') {
        foreach ($text in $texts) {
            $at = $text.IndexOf($leak, [StringComparison]::OrdinalIgnoreCase)
            if ($at -ge 0) {
                $around = $text.Substring($at, [Math]::Min(160, $text.Length - $at)) -replace '[^ -~]', ' '
                throw "$($program.Name) holds '$leak': $around"
            }
        }
    }
    foreach ($word in 'PerMonitorV2', 'longPathAware', '>UTF-8<', 'asInvoker', '8e0f7a12') {
        if (-not $texts[0].Contains($word)) { throw "$($program.Name) has no '$word' in its manifest" }
    }
}

# Sorted, with the commit's time on every entry: the same files give the same zip.
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$stamp = [DateTimeOffset]::FromUnixTimeSeconds([long](git log -1 --format=%ct))
$zipPath = Join-Path $out "$name.zip"
$zip = [IO.Compression.ZipFile]::Open($zipPath, 'Create')
try {
    $files = Get-ChildItem $stage -Recurse -File | ForEach-Object { $_.FullName }
    [Array]::Sort($files, [StringComparer]::Ordinal)
    foreach ($file in $files) {
        $entry = $zip.CreateEntry("$name/" + $file.Substring($stage.Length + 1).Replace('\', '/'), 'SmallestSize')
        $entry.LastWriteTime = $stamp
        $to = $entry.Open()
        $from = [IO.File]::OpenRead($file)
        try { $from.CopyTo($to) } finally { $from.Dispose(); $to.Dispose() }
    }
} finally { $zip.Dispose() }
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp "/DVersion=$version" "/DNumbers=$($version -replace '[-+].*$')" `
    "/DStage=$stage" "/O$out" packaging\windows\installer.iss | Out-Host
foreach ($file in "$name.zip", "$name-setup.exe") {
    "$((Get-FileHash (Join-Path $out $file) -Algorithm SHA256).Hash.ToLower())  $file" | Set-Content (Join-Path $out "$file.sha256")
}

$all = Get-ChildItem $stage -Recurse -File
Write-Host ("installer {0:n1} MB" -f ((Get-Item (Join-Path $out "$name-setup.exe")).Length / 1MB))
Write-Host ("zip {0:n1} MB, unpacked {1:n1} MB in {2} files" -f ((Get-Item $zipPath).Length / 1MB), (($all | Measure-Object Length -Sum).Sum / 1MB), $all.Count)
$all | Sort-Object Length -Descending | ForEach-Object { '{0,9:n0} KB  {1}' -f ($_.Length / 1KB), $_.FullName.Substring($stage.Length + 1) }
