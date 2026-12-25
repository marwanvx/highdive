cargo build --locked -p highdive-desktop --example testwin
if ($LASTEXITCODE) { exit 1 }
$env:HIGHDIVE_TYPING_RUNS = 40
cargo test --locked -p highdive-desktop --test windows_input mixed_text -- --ignored --test-threads=1 --nocapture
$typing = $LASTEXITCODE
cargo test --locked -p highdive-desktop --test elements -- --ignored --test-threads=1 --nocapture
if ($typing -or $LASTEXITCODE) { exit 1 }
