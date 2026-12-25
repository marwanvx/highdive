$failed = 0
cargo test --locked --no-run -p highdive-core --test config_transactions
foreach ($n in 1..60) {
    cargo test --locked -q -p highdive-core --test config_transactions
    if ($LASTEXITCODE) { $failed++ }
}
"settings test: $failed of 60 failed"
exit $failed
