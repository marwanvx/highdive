use std::{env, process::ExitCode};

fn main() -> ExitCode {
    if env::args_os().skip(1).eq(["--version"]) {
        println!("sahm {}", env!("CARGO_PKG_VERSION"));
        ExitCode::SUCCESS
    } else {
        eprintln!("Usage: sahm --version");
        ExitCode::from(2)
    }
}
