cargo build --locked -p highdive-desktop --example testwin
if ($LASTEXITCODE) { exit 1 }
$env:HIGHDIVE_TASK = 'notepad,suite_files,terminal,shortcuts,administrator_window'
cargo test --locked -p highdive-cli --test windows_task -- --ignored --nocapture whole_tasks
exit $LASTEXITCODE
