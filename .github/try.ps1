# Are the daemon's tests less sure with the accept loop of #145? The same tests, with it and without.
$PSNativeCommandUseErrorActionPreference = $false
$loop = 'crates/core/src/control.rs'
$with = Get-Content $loop -Raw
$without = $with -replace '(?s)let \(stream, pid\) = tokio::select! \{.*?\n        \};', 'let (stream, pid) = listener.accept().await?;'
if ($with -eq $without) { throw 'nothing replaced' }
function Measure-Tests([string]$name) {
    cargo test --locked -p highdive-agent --lib --no-run 2>&1 | Select-Object -Last 2
    $bad = 0
    foreach ($i in 1..9) {
        $said = cargo test --locked -p highdive-agent --lib 2>&1
        if ($LASTEXITCODE) { $bad++; "  $name run $i : " + (($said | Select-String '^    \w.*::' | Select-Object -Unique) -join ', ') }
    }
    "RESULT $name : $bad of 9 runs failed"
}
Measure-Tests 'with'
Set-Content $loop $without -NoNewline
Measure-Tests 'without'
Set-Content $loop $with -NoNewline
Measure-Tests 'with again'
