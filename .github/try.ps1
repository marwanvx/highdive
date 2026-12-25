cargo build --locked -p highdive-desktop --example testwin
cargo test --locked --no-run -p highdive-desktop --test windows --test windows_input
$raw = 0; $real = 0; $drag = 0
foreach ($n in 1..60) {
    cargo test --locked -q -p highdive-desktop --test windows buttons_wheels -- --ignored --test-threads=1
    if ($LASTEXITCODE) { $raw++ }
    cargo test --locked -q -p highdive-desktop --test windows_input clicks_follow -- --ignored --test-threads=1
    if ($LASTEXITCODE) { $real++ }
}
$env:HIGHDIVE_TASK = 'stop_while_dragging'
foreach ($n in 1..8) {
    cargo test --locked -q -p highdive-cli --test windows_task -- --ignored
    if ($LASTEXITCODE) { $drag++ }
}
"RESULT raw $raw of 60 failed, real path $real of 60 failed, whole-task drags $drag of 8 failed"
exit ($raw + $real + $drag)
