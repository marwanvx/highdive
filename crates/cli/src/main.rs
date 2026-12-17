#[cfg(target_os = "linux")]
mod ask;
#[cfg(target_os = "linux")]
mod commands;
#[cfg(target_os = "linux")]
mod router;
#[cfg(target_os = "linux")]
use highdive_core::{
    action::{Target, instant_scroll},
    commands::Scroll,
};
use std::{env, process::ExitCode};

fn recognizer() -> highdive_voice::Result<highdive_voice::Recognizer> {
    #[cfg(target_os = "linux")]
    let (language, model) = highdive_core::voice_settings()?;
    #[cfg(not(target_os = "linux"))]
    let (language, model) = (String::from("en"), String::from("medium"));
    highdive_voice::Recognizer::configured(&language, &model)
}

fn main() -> ExitCode {
    if env::args_os().skip(1).eq(["--version"]) {
        println!("highdive {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if env::args_os().skip(1).eq(["daemon"]) {
        if let Err(err) = highdive_core::run(highdive_agent::live::live()) {
            eprintln!("highdive: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    // For a desktop shortcut: the stop hotkey, or the start shortcut pressed again while the agent
    // acts (`highdive stop || <start listening>`). Exit 0: a task was stopped; 1: none was running.
    #[cfg(target_os = "linux")]
    if env::args_os().skip(1).eq(["stop"]) {
        return match highdive_core::stop() {
            Ok(true) => {
                println!("stopped");
                ExitCode::SUCCESS
            }
            Ok(false) => {
                println!("idle");
                ExitCode::FAILURE
            }
            Err(err) => {
                eprintln!("highdive: stop: {err}");
                ExitCode::from(2)
            }
        };
    }
    #[cfg(target_os = "linux")]
    if env::args_os().skip(1).eq(["doctor"]) {
        return if highdive_core::doctor() & highdive_desktop::doctor::check() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(target_os = "linux")]
    for (direction, scroll) in [("down", Scroll::Down), ("up", Scroll::Up)] {
        if env::args_os().skip(1).eq(["debug", "scroll", direction]) {
            if let Err(err) = debug_scroll(scroll) {
                eprintln!("highdive: scroll: {err}");
                return ExitCode::FAILURE;
            }
            return ExitCode::SUCCESS;
        }
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    #[cfg(target_os = "linux")]
    if let [cmd, words @ ..] = args.as_slice()
        && cmd == "ask"
        && !words.is_empty()
    {
        let request: Vec<_> = words.iter().map(|w| w.to_string_lossy()).collect();
        return match ask::run(&request.join(" ")) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(err) => {
                eprintln!("highdive: ask: {err}");
                ExitCode::FAILURE
            }
        };
    }
    let result: highdive_voice::Result<()> = match args.as_slice() {
        [cmd] if cmd == "bench" => highdive_bench::run(),
        [cmd, mode] if cmd == "bench" && mode == "replay" => highdive_bench::run(),
        #[cfg(target_os = "linux")]
        [cmd, mode] if cmd == "setup" && mode == "screen" => setup_screen(),
        #[cfg(target_os = "linux")]
        [cmd] if cmd == "timing" => highdive_core::timing().map_err(Into::into),
        #[cfg(target_os = "linux")]
        [debug, cmd, rest @ ..]
            if debug == "debug" && cmd == "voice-commands" && rest.len() <= 1 =>
        {
            commands::run(rest.first().map(std::path::Path::new))
        }
        #[cfg(target_os = "linux")]
        [debug, cmd, rest @ ..]
            if debug == "debug" && cmd == "elements" && rest.iter().all(|a| a == "--list") =>
        {
            commands::elements(!rest.is_empty())
        }
        [debug, cmd] if debug == "debug" && cmd == "listen" => {
            recognizer().and_then(|mut engine| {
                engine.listen(|r| {
                    println!("{}", r.text);
                    Ok(())
                })
            })
        }
        [debug, cmd, path] if debug == "debug" && cmd == "transcribe" => {
            recognizer().and_then(|mut engine| {
                for result in engine.transcribe(path.as_ref())? {
                    println!("{}", result.text);
                    eprintln!("final decode {:.2?}", result.latency);
                }
                Ok(())
            })
        }
        _ => {
            let linux = if cfg!(target_os = "linux") {
                "daemon | ask <request> | stop | timing | doctor | setup screen | debug scroll down|up | debug voice-commands [wav] | debug elements [--list] | "
            } else {
                ""
            };
            eprintln!(
                "Usage: highdive --version | bench [replay] | {linux}debug transcribe <wav> | debug listen"
            );
            return ExitCode::from(2);
        }
    };
    if let Err(err) = result {
        eprintln!("highdive: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn debug_scroll(direction: Scroll) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let desktop = highdive_desktop::Desktop::start().await?;
    let result = match instant_scroll(Target::Pointer, direction, |action| {
        desktop.dispatch(action)
    }) {
        Ok(dispatch) => dispatch.await,
        Err(_) => Err("pointer scroll blocked".into()),
    };
    let closed = desktop.close().await;
    result?;
    closed?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn setup_screen() -> highdive_voice::Result<()> {
    let monitors = highdive_desktop::portal::setup_screen().await?;
    println!(
        "Granted pointer and keyboard access and {monitors} monitor stream(s) with embedded cursor. Restore token saved."
    );
    Ok(())
}
