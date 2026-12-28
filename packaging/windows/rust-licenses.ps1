# The licence texts of every Rust library linked into the Windows programs, from the sources Cargo
# built them from. A library without a licence file must offer Apache-2.0, whose text is then given;
# the ones below ship no file but are not Apache-2.0, so their text is kept beside this script.
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$keptTexts = @{ 'sonora-aec3' = '..\licenses\sonora-aec3-BSD-3-Clause.txt'
    'openh264' = '..\licenses\openh264-rs-BSD-2-Clause.txt'
    'openh264-sys2' = '..\licenses\openh264-rs-BSD-2-Clause.txt' }
$meta = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json -Depth 64
$packages = @{}
$meta.packages | ForEach-Object { $packages[$_.id] = $_ }
$nodes = @{}
$meta.resolve.nodes | ForEach-Object { $nodes[$_.id] = $_ }

# Normal dependencies only: build tools and procedural macros do not end up in the programs.
$seen = @{}
$queue = [Collections.Generic.Queue[string]]::new()
$meta.packages | Where-Object name -in 'highdive-cli', 'highdive-ui' | ForEach-Object { $queue.Enqueue($_.id) }
while ($queue.Count) {
    $id = $queue.Dequeue()
    if ($seen[$id] -or ($packages[$id].targets.kind -contains 'proc-macro')) { continue }
    $seen[$id] = $true
    foreach ($dep in $nodes[$id].deps) {
        if ($dep.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($dep.pkg) }
    }
}
$libraries = $seen.Keys | ForEach-Object { $packages[$_] } | Where-Object source | Sort-Object name, version

$texts = [ordered]@{}
$list = foreach ($library in $libraries) {
    $label = "$($library.name) $($library.version)"
    $folder = Split-Path $library.manifest_path
    $files = @(Get-ChildItem $folder -File | Where-Object Name -match '^(licen[cs]e|copying|copyright|notice|unlicense)') +
        @(Get-ChildItem (Join-Path $folder 'LICENSES') -File -ErrorAction SilentlyContinue)
    $contents = @($files | Sort-Object Name | ForEach-Object { (Get-Content $_.FullName -Raw).Replace("`r", '').Trim() })
    if (-not $contents) {
        $name = $library.name
        if ($keptTexts.ContainsKey($name)) {
            $contents = @((Get-Content (Join-Path $PSScriptRoot $keptTexts[$name]) -Raw).Replace("`r", '').Trim())
        } elseif ($library.license -notmatch 'Apache-2\.0') {
            throw "$label ships no licence file and is $($library.license): add its text by hand"
        } else {
            $contents = @((Get-Content "$PSScriptRoot\..\..\LICENSE" -Raw).Replace("`r", '').Trim())
        }
    }
    foreach ($text in $contents) { $texts[$text] = @($texts[$text]) + $label }
    "$label | $($library.license) | $($library.authors -join ', ') | $($library.repository)"
}
$rule = '=' * 100
$body = @(
    'Rust libraries in Highdive, with the Rust standard library (MIT or Apache-2.0, https://github.com/rust-lang/rust).'
    'name version | licence | authors | source'
    ''
    $list
    foreach ($text in $texts.Keys) { '', $rule, "For: $(($texts[$text] | Where-Object { $_ }) -join ', ')", $rule, '', $text }
)
Set-Content $Out $body -Encoding utf8
Write-Host "licences of $($libraries.Count) Rust libraries, $($texts.Count) distinct texts"
