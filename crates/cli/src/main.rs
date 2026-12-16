use std::{env, process::ExitCode};

fn main() -> ExitCode {
    if env::args_os().skip(1).eq(["--version"]) {
        println!("sahm {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if env::args_os().skip(1).eq(["daemon"]) {
        if let Err(err) = sahm_core::run() {
            eprintln!("sahm: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if env::args_os().skip(1).eq(["doctor"]) {
        return if sahm_core::doctor() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    eprintln!("Usage: sahm --version | daemon | doctor");
    ExitCode::from(2)
}
