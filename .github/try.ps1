cargo build --locked -p highdive-desktop --example testwin
if ($LASTEXITCODE) { exit 1 }
cargo test --locked -p highdive-cli --test windows_task -- --ignored --nocapture
exit $LASTEXITCODE
