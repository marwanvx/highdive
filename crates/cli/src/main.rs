#[cfg(target_os = "linux")]
mod ask;
#[cfg(target_os = "linux")]
mod commands;
#[cfg(target_os = "linux")]
mod router;
#[cfg(target_os = "linux")]
mod tasks;
#[cfg(target_os = "linux")]
use highdive_core::{
    action::{Target, instant_scroll},
    commands::Scroll,
};
use std::{env, process::ExitCode};

/// The engine and the push-to-talk shortcut from the config (`None`: hands-free).
fn recognizer() -> highdive_voice::Result<(highdive_voice::Recognizer, Option<String>)> {
    #[cfg(target_os = "linux")]
    let settings = highdive_core::voice_settings()?;
    #[cfg(target_os = "linux")]
    let (model, hotkey) = (settings.model, settings.talk_hotkey);
    #[cfg(not(target_os = "linux"))]
    let (model, hotkey) = (String::from("medium"), None);
    Ok((highdive_voice::Recognizer::configured(&model)?, hotkey))
}

/// Bind the push-to-talk key. The desktop may refuse it, so fail before listening.
fn talk_keys(
    hotkey: Option<String>,
) -> highdive_voice::Result<Option<std::sync::mpsc::Receiver<bool>>> {
    #[cfg(target_os = "linux")]
    if let Some(shortcut) = hotkey {
        return highdive_desktop::hotkey::push_to_talk(
            highdive_desktop::hotkey::PortalHotkey::new(),
            shortcut,
        )
        // The start key pressed while the agent acts is a stop and never starts listening.
        .map(|keys| Some(highdive_core::start_key::start_key(keys)))
        .map_err(|err| {
            format!("push-to-talk key unavailable ({err}); set voice_activation = \"hands-free\"")
                .into()
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = hotkey;
    Ok(None)
}

/// Bind the key that opens the text box from idle. Failure is a notice, not an error: listening still
/// works and `highdive type` does the same thing from any shortcut the desktop offers.
#[cfg(target_os = "linux")]
fn type_key(shortcut: String) {
    match highdive_desktop::hotkey::push_to_talk(
        highdive_desktop::hotkey::PortalHotkey::type_box(),
        shortcut,
    ) {
        Ok(keys) => commands::open_text_on_press(keys, || {
            match highdive_core::open(highdive_core::Page::Text) {
                Ok(true) => {}
                Ok(false) => eprintln!("highdive: the bar is not running (start highdive-ui)"),
                Err(err) => eprintln!("highdive: could not open the text box: {err}"),
            }
        }),
        Err(err) => {
            let notice = format!(
                "type shortcut unavailable ({err}); `highdive type` still opens the text box"
            );
            eprintln!("highdive: {notice}");
        }
    }
}

#[cfg(target_os = "linux")]
fn launch() -> std::io::Result<()> {
    use highdive_core as core;
    use std::{io::ErrorKind, os::unix::process::CommandExt, process::Command};
    if env::var_os("DISPLAY").is_none() {
        return Err(std::io::Error::other(
            "Highdive needs an X11 or XWayland display. Use highdive daemon for background operation.",
        ));
    }
    let setup = if core::engine_name()? == "codex" {
        core::codex_consent()?.is_none()
    } else {
        core::provider_consent()?.is_none() || core::daily_spend_cap_cents()? == 0
    };
    let mut bar = Command::new(env::current_exe()?.with_file_name("highdive-ui"));
    if setup {
        bar.arg("--setup");
    }
    let page = if setup {
        core::Page::Settings
    } else {
        core::Page::Text
    };
    match core::open(page) {
        Ok(true) => Ok(()),
        Ok(false) => Err(bar.exec()),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            core::run_with_bar(
                highdive_agent::live::live(),
                highdive_voice::speech::reply,
                bar,
            )
        }
        Err(e) => Err(e),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    // The window mode is capture-only. Do not submit an ordinary request to an
    // already-running monitor daemon, whose environment can differ from this process's.
    #[cfg(target_os = "linux")]
    if args.as_slice() != ["stop"] && args.as_slice() != ["--version"] {
        use highdive_desktop::capture_experiment::CaptureExperiment;
        match CaptureExperiment::selected() {
            Ok(CaptureExperiment::Window)
                if !matches!(args.as_slice(), [debug, cmd, rest @ ..]
                if debug == "debug" && cmd == "capture-source" && rest.len() <= 1) =>
            {
                eprintln!(
                    "highdive: Window capture is a read-only experiment. Use highdive debug capture-source or unset HIGHDIVE_EXPERIMENT_CAPTURE."
                );
                return ExitCode::from(2);
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!("highdive: {err}");
                return ExitCode::from(2);
            }
        }
    }
    #[cfg(target_os = "linux")]
    if args.is_empty() {
        return match launch() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("highdive: {err}");
                ExitCode::FAILURE
            }
        };
    }
    if args.as_slice() == ["--version"] {
        println!("highdive {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["daemon"] {
        if let Err(err) = highdive_core::run_with_speech(
            highdive_agent::live::live(),
            highdive_voice::speech::reply,
        ) {
            eprintln!("highdive: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    // For a desktop shortcut: the stop hotkey, or the start shortcut pressed again while the agent
    // acts (`highdive stop || <start listening>`). Exit 0: a task was stopped; 1: none was running.
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["stop"] {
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
    // Opens the settings page on the running bar, for a launcher or a shell.
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["settings"] {
        return open(highdive_core::Page::Settings);
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["type"] {
        return open(highdive_core::Page::Text);
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["doctor"] {
        return if highdive_core::doctor() & highdive_desktop::doctor::check() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(target_os = "linux")]
    for (direction, scroll) in [("down", Scroll::Down), ("up", Scroll::Up)] {
        if args.as_slice() == ["debug", "scroll", direction] {
            if let Err(err) = debug_scroll(scroll) {
                eprintln!("highdive: scroll: {err}");
                return ExitCode::FAILURE;
            }
            return ExitCode::SUCCESS;
        }
    }
    #[cfg(target_os = "linux")]
    if let [cmd, tasks, rest @ ..] = args.as_slice()
        && cmd == "bench"
        && tasks == "--tasks"
    {
        return tasks::run_tasks(rest);
    }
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
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["listen"] || args.as_slice() == ["listen", "--bar"] {
        if args.len() == 2 {
            // A private pipe ties microphone lifetime to the bar even if Qt crashes.
            std::thread::spawn(|| {
                let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8; 1]);
                std::process::exit(0);
            });
        }
        return match commands::run(None) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("highdive: {e}");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(target_os = "linux")]
    if args.len() == 1 && args[0] == "models" {
        let listed = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(highdive_agent::live::models()));
        return match listed {
            Ok(ids) => {
                for id in ids {
                    println!("{id}");
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("highdive: models: {err}");
                ExitCode::FAILURE
            }
        };
    }
    let result: highdive_voice::Result<()> = match args.as_slice() {
        [cmd, mode, action] if cmd == "setup" && mode == "ocr" && action == "download" => {
            highdive_voice::models::download_ocr()
        }
        [cmd] if cmd == "bench" => highdive_bench::run(),
        [cmd, mode] if cmd == "bench" && mode == "replay" => highdive_bench::run(),
        [cmd, mode] if cmd == "setup" && mode == "voice" => highdive_bench::recommend::run(),
        [cmd, mode, action, model] if cmd == "setup" && mode == "voice" && action == "download" => {
            let name = model.to_str().unwrap_or_default();
            highdive_voice::models::download(name, |file| eprintln!("downloading {file}"))
                .map(|n| println!("{n} file(s) downloaded and checked against their SHA-256"))
        }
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
        #[cfg(target_os = "linux")]
        [debug, cmd, rest @ ..]
            if debug == "debug" && cmd == "capture-source" && rest.len() <= 1 =>
        {
            debug_capture_source(rest.first())
        }
        [debug, cmd] if debug == "debug" && cmd == "listen" => {
            recognizer().and_then(|(mut engine, hotkey)| {
                engine.listen(talk_keys(hotkey)?, |r| {
                    if r.talk_timed_out {
                        println!("(time limit reached, release and press again to retry)");
                    } else if r.incomplete {
                        println!("(audio lost, please repeat)");
                    } else {
                        println!("{}", r.text);
                    }
                    Ok(())
                })
            })
        }
        [debug, cmd, path] if debug == "debug" && cmd == "transcribe" => {
            recognizer().and_then(|(mut engine, _)| {
                for result in engine.transcribe(path.as_ref())? {
                    println!("{}", result.text);
                    eprintln!("final decode {:.2?}", result.latency);
                }
                Ok(())
            })
        }
        _ => {
            let linux = if cfg!(target_os = "linux") {
                "daemon | listen | ask <request> | stop | settings | models | type | timing | doctor | setup screen | debug scroll down|up | debug voice-commands [wav] | debug elements [--list] | debug capture-source [frames] | "
            } else {
                ""
            };
            eprintln!(
                "Usage: highdive --version | bench [replay] | setup ocr download | setup voice [download tiny|medium|tts] | {linux}debug transcribe <wav> | debug listen"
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

/// Ask the bar to open one of its windows (`highdive settings`, `highdive type`). Exit 0: opened; 1: the bar is not running; 2: no daemon.
#[cfg(target_os = "linux")]
fn open(page: highdive_core::Page) -> ExitCode {
    match highdive_core::open(page) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("highdive: the bar is not running (start highdive-ui)");
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("highdive: {err}");
            ExitCode::from(2)
        }
    }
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
async fn debug_capture_source(count: Option<&std::ffi::OsString>) -> highdive_voice::Result<()> {
    use highdive_desktop::{
        capture_experiment::CaptureExperiment,
        portal::{CaptureSource, PROBE_INTERVAL, probe_capture},
    };
    const MODES: &str = "Set HIGHDIVE_EXPERIMENT_CAPTURE=window, =latest, or =demand (the last two compare the monitor).";
    if env::var_os("HIGHDIVE_EXPERIMENT_CAPTURE").is_none() {
        return Err(MODES.into());
    }
    let mode = CaptureExperiment::selected()?;
    let (source, label) = match mode {
        CaptureExperiment::Window => (CaptureSource::Window, "window"),
        CaptureExperiment::Latest => (CaptureSource::Monitor, "latest"),
        CaptureExperiment::Demand => (CaptureSource::Monitor, "demand"),
    };
    if env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err("The capture-source probe needs an isolated Wayland session.".into());
    }
    let frames = match count {
        Some(value) => value
            .to_str()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| (1..=120).contains(value))
            .ok_or("Use 1 to 120 capture samples.")?,
        None => 30,
    };
    eprintln!(
        "Select the disposable test {} in the desktop chooser. This command reports numbers only; it will not save or upload images.",
        source.name()
    );
    let sample = probe_capture(source, mode, frames).await?;
    let ms = |value: Option<std::time::Duration>| match value {
        Some(value) => format!("{:.3}", value.as_secs_f64() * 1000.),
        None => "unavailable".to_string(),
    };
    let tally = sample.producer;
    println!(
        "mode={label} source={} buffer={}x{} requested={} frames={} interval_ms={} connect_to_first_ms={} p95_age_ms={} p95_request_wait_ms={} sampled_bgrx_bytes={} elapsed_ms={} process_cpu_ms={} dequeued={} skipped={} invalid={} import_errors={} owned_frames={} owned_bytes={} late_discarded={}",
        source.name(),
        sample.dimensions.0,
        sample.dimensions.1,
        sample.requested,
        sample.frames,
        PROBE_INTERVAL.as_millis(),
        ms(sample.first_wait),
        ms(sample.p95_frame_age),
        ms(sample.p95_request_wait),
        sample.sampled_bgrx_bytes,
        ms(Some(sample.elapsed)),
        ms(Some(sample.process_cpu)),
        tally.dequeued,
        tally.skipped,
        tally.invalid,
        tally.import_errors,
        tally.owned_frames,
        tally.owned_bytes,
        tally.late_discarded,
    );
    if let Some(err) = sample.failure {
        return Err(format!(
            "Capture stopped after {} of {} fresh frames: {err}",
            sample.frames, sample.requested
        )
        .into());
    }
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
