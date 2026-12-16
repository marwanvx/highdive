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
    for (direction, dy) in [("down", 3), ("up", -3)] {
        if env::args_os().skip(1).eq(["debug", "scroll", direction]) {
            if let Err(err) = debug_scroll(dy) {
                eprintln!("sahm: scroll: {err}");
                return ExitCode::FAILURE;
            }
            return ExitCode::SUCCESS;
        }
    }
    eprintln!("Usage: sahm --version | daemon | doctor | debug scroll down|up");
    ExitCode::from(2)
}

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn debug_scroll(dy: i32) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let desktop = sahm_desktop::Desktop::start().await?;
    let result = desktop.scroll(0, dy).await;
    let closed = desktop.close().await;
    result?;
    closed?;
    Ok(())
}
