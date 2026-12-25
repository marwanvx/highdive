#[cfg(target_os = "linux")]
mod apps;
mod ask;
mod commands;
mod router;
mod setup;
#[cfg(windows)]
mod windows;
use highdive_core::{
    action::{Target, instant_scroll},
    commands::Scroll,
};
use highdive_voice::speech::reply;
use std::{env, io, process::ExitCode};

/// An error in words: a Windows pipe that is not there says only that a file was not found.
fn why(error: io::Error) -> String {
    let absent = matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    );
    if cfg!(windows) && absent {
        "the daemon is not running: start it with `highdive daemon`".into()
    } else {
        error.to_string()
    }
}

/// The engine and the push-to-talk shortcut from the config (`None`: hands-free).
fn recognizer(live: bool) -> highdive_voice::Result<(highdive_voice::Recognizer, Option<String>)> {
    let settings = highdive_core::voice_settings()?;
    if live && settings.model.is_empty() {
        return Err("choose a speech model in Settings → Voice".into());
    }
    let language = settings.language().code;
    if settings.model == "deepgram-flux" {
        if language != "en" {
            return Err(format!(
                "Deepgram Flux listens in English only, but the voice language is '{language}'. Choose another speech model in Settings → Voice, or set the language to English."
            )
            .into());
        }
        if !live || settings.talk_hotkey.is_none() {
            return Err("Deepgram Flux only accepts live push-to-talk speech".into());
        }
        let key = || -> highdive_voice::Result<String> {
            let current = highdive_core::voice_settings()?;
            if current.model != "deepgram-flux" {
                return Err(highdive_voice::SpeechError::Consent.into());
            }
            highdive_core::secret::find("deepgram")
                .map_err(|_| highdive_voice::SpeechError::Keyring)?
                .ok_or_else(|| highdive_voice::SpeechError::MissingKey.into())
        };
        if !highdive_core::secret::has("deepgram")
            .map_err(|_| highdive_voice::SpeechError::Keyring)?
        {
            return Err(highdive_voice::SpeechError::MissingKey.into());
        }
        return Ok((
            highdive_voice::Recognizer::deepgram_flux(key)?,
            settings.talk_hotkey,
        ));
    }
    if settings.model == "whisper" {
        return Ok((
            highdive_voice::Recognizer::whisper(&settings.whisper_model, &language)?,
            settings.talk_hotkey,
        ));
    }
    Ok((
        highdive_voice::Recognizer::configured(&settings.model, &language)?,
        settings.talk_hotkey,
    ))
}

/// Bind the push-to-talk key: a stream of presses (true) and releases (false), None when the
/// session is lost. The desktop may refuse it, so fail before listening, and never fall back to an
/// open microphone the user did not choose.
fn talk_keys(
    hotkey: Option<String>,
) -> highdive_voice::Result<Option<std::sync::mpsc::Receiver<Option<bool>>>> {
    let Some(shortcut) = hotkey else {
        return Ok(None);
    };
    #[cfg(target_os = "linux")]
    let keys = highdive_desktop::hotkey::push_to_talk(
        highdive_desktop::hotkey::PortalHotkey::new(),
        shortcut,
    )
    .map_err(|err| {
        format!("push-to-talk key unavailable ({err}); check the shortcut in Settings → Voice")
    })?;
    // The start key pressed while the agent acts is a stop and never starts listening.
    #[cfg(target_os = "linux")]
    return Ok(Some(highdive_core::start_key::start_key(keys)));
    #[cfg(windows)]
    {
        let (edges, keys) = std::sync::mpsc::channel();
        windows::hold_key(&shortcut, move |edge| {
            let _ = edges.send(edge);
        })
        .map_err(|err| {
            format!("push-to-talk key unavailable ({err}); change the shortcut in Settings → Voice")
        })?;
        Ok(Some(highdive_core::start_key::start_key(keys)))
    }
}

fn open_text_box() {
    match highdive_core::open(highdive_core::Page::Text) {
        Ok(true) => {}
        Ok(false) => highdive_core::note!("highdive: the bar is not running (start highdive-ui)"),
        Err(err) => highdive_core::note!("highdive: could not open the text box: {err}"),
    }
}

/// On Windows the refusal goes to the bar: this helper has no console anyone sees.
#[cfg(windows)]
fn type_key(shortcut: String) {
    if let Err(err) = windows::hold_key(&shortcut, |edge| {
        if edge == Some(true) {
            open_text_box();
        }
    }) {
        let message =
            format!("type shortcut unavailable ({err}); `highdive type` still opens the text box");
        highdive_core::note!("highdive: {message}");
        highdive_core::Feedback::default().send(highdive_core::VoiceEvent::SpeechError { message });
    }
}

/// Bind the key that opens the text box from idle. Failure is a notice, not an error: listening still
/// works and `highdive type` does the same thing from any shortcut the desktop offers.
#[cfg(target_os = "linux")]
fn type_key(shortcut: String) {
    match highdive_desktop::hotkey::push_to_talk(
        highdive_desktop::hotkey::PortalHotkey::type_box(),
        shortcut,
    ) {
        Ok(keys) => commands::open_text_on_press(keys, open_text_box),
        Err(err) => {
            let notice = format!(
                "type shortcut unavailable ({err}); `highdive type` still opens the text box"
            );
            highdive_core::note!("highdive: {notice}");
        }
    }
}

/// A private pipe ties a helper's lifetime to the bar even if Qt crashes.
fn end_with_the_bar() -> ! {
    let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8; 1]);
    std::process::exit(0);
}

fn launch() -> std::io::Result<()> {
    use highdive_core as core;
    use std::{io::ErrorKind, process::Command};
    #[cfg(target_os = "linux")]
    if env::var_os("DISPLAY").is_none() {
        return Err(std::io::Error::other(
            "Highdive needs an X11 or XWayland display. Use highdive daemon for background operation.",
        ));
    }
    // No provider yet, or a paid one that the cap would refuse.
    let setup = core::engine_name()?.is_empty()
        || core::provider_consent()?
            .is_some_and(|chosen| !chosen.base_url.as_deref().is_some_and(core::is_loopback))
            && core::daily_spend_cap_cents().is_ok_and(|cap| cap == 0);
    let name = format!("highdive-ui{}", env::consts::EXE_SUFFIX);
    let mut bar = Command::new(env::current_exe()?.with_file_name(name));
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
        // The daemon is there without its bar: become the bar, or where that cannot be, start it.
        #[cfg(target_os = "linux")]
        Ok(false) => Err(std::os::unix::process::CommandExt::exec(&mut bar)),
        #[cfg(windows)]
        Ok(false) => bar.spawn().map(drop),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            core::run_with_bar(highdive_agent::live::live(), reply, bar)
        }
        Err(e) => Err(e),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    #[cfg(windows)]
    {
        // Started by the daemon: releases what it held should it be killed.
        if args.as_slice() == ["release-guard"] {
            highdive_desktop::release_guard();
            return ExitCode::SUCCESS;
        }
        if args.is_empty() && windows::alone_in_its_console() {
            // Should that fail, running in the console is better than not running.
            if env::current_exe()
                .and_then(|me| windows::start_in_background(&me))
                .is_ok()
            {
                return ExitCode::SUCCESS;
            }
        }
        if args.as_slice() == [windows::BACKGROUND] {
            match windows::watch() {
                Ok(true) => return ExitCode::SUCCESS,
                Ok(false) => return ExitCode::FAILURE,
                // Running unwatched is better than not running.
                Err(_) => {}
            }
        }
        if args.as_slice() == [windows::BACKGROUND] || args.as_slice() == [windows::RUN] {
            return match launch() {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    // The bar stopping is the one error that comes after Highdive has started.
                    windows::alert(&if err.kind() == io::ErrorKind::ConnectionAborted {
                        err.to_string()
                    } else {
                        format!("Highdive could not start: {err}")
                    });
                    ExitCode::from(windows::TOLD)
                }
            };
        }
    }
    if args.is_empty() {
        return match launch() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                highdive_core::note!("highdive: {err}");
                ExitCode::FAILURE
            }
        };
    }
    if args.as_slice() == ["--version"] {
        println!("highdive {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.as_slice() == ["daemon"] {
        if let Err(err) = highdive_core::run_with_speech(highdive_agent::live::live(), reply) {
            highdive_core::note!("highdive: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    // For a desktop shortcut: the stop hotkey, or the start shortcut pressed again while the agent
    // acts (`highdive stop || <start listening>`). Exit 0: a task was stopped; 1: none was running.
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
                eprintln!("highdive: stop: {}", why(err));
                ExitCode::from(2)
            }
        };
    }
    // Opens the settings page on the running bar, for a launcher or a shell.
    if args.as_slice() == ["settings"] {
        return open(highdive_core::Page::Settings);
    }
    if args.as_slice() == ["type"] {
        return open(highdive_core::Page::Text);
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["doctor", "--gnome-bridge"] {
        return if highdive_desktop::doctor::gnome_bridge() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["doctor"] {
        return if highdive_core::doctor() & highdive_desktop::doctor::check() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(windows)]
    if args.as_slice() == ["doctor"] {
        return if highdive_core::doctor() & highdive_agent::doctor() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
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
    if let [cmd, apps, rest @ ..] = args.as_slice()
        && cmd == "bench"
        && apps == "--apps"
    {
        return apps::run_apps(rest);
    }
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
    if args.first().is_some_and(|a| a == "memory")
        && (args.len() == 1 || args.len() == 2 && args[1] == "clear")
    {
        return match memory(args.len() == 2) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("highdive: memory: {err}");
                ExitCode::FAILURE
            }
        };
    }
    // The bar's own helper: holds the text-box shortcut until the bar's pipe closes.
    if args.as_slice() == ["type-key"] {
        match highdive_core::voice_settings() {
            Ok(settings) => type_key(settings.type_hotkey),
            Err(err) => eprintln!("highdive: {err}"),
        }
        end_with_the_bar();
    }
    if args.as_slice() == ["listen"] || args.as_slice() == ["listen", "--bar"] {
        if args.len() == 2 {
            std::thread::spawn(|| end_with_the_bar());
        }
        return match commands::run(None) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                let message = e
                    .downcast_ref::<highdive_voice::SpeechError>()
                    .map(ToString::to_string)
                    // On Windows nobody sees this helper's console: a refused talk key too is the bar's.
                    .or_else(|| cfg!(windows).then(|| e.to_string()));
                if let Some(message) = message {
                    highdive_core::Feedback::default()
                        .send(highdive_core::VoiceEvent::SpeechError { message });
                }
                highdive_core::note!("highdive: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.len() == 1 && args[0] == "models" {
        let listed = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(highdive_agent::live::models()));
        return match listed {
            Ok(models) => {
                for id in models.ids {
                    println!("{id}");
                }
                // The settings page shows this beside the list.
                if models.unknown {
                    eprintln!(
                        "highdive: models: The provider does not say which of these can see pictures and use tools."
                    );
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("highdive: models: {err}");
                ExitCode::FAILURE
            }
        };
    }
    // The settings page follows a download through this.
    let json =
        args.first().is_some_and(|a| a == "setup") && args.iter().any(|a| a == "--json-progress");
    let args: Vec<_> = args
        .into_iter()
        .filter(|a| !(json && a == "--json-progress"))
        .collect();
    let result: highdive_voice::Result<()> = match args.as_slice() {
        [cmd, mode, action, rest @ ..]
            if cmd == "setup" && mode == "ocr" && action == "download" && rest.len() <= 1 =>
        {
            setup::ocr(rest.first().and_then(|l| l.to_str()), json)
        }
        [cmd, mode] if cmd == "setup" && mode == "library" => setup::library(json),
        [cmd, mode, action, size]
            if cmd == "setup" && mode == "whisper" && action == "download" =>
        {
            setup::whisper(size.to_str().unwrap_or_default(), json)
        }
        [cmd, mode, action, rest @ ..]
            if cmd == "setup"
                && mode == "voice"
                && action == "languages"
                && (rest.is_empty() || rest == ["--json"]) =>
        {
            setup::languages(!rest.is_empty())
        }
        [cmd] if cmd == "bench" => highdive_bench::run(),
        [cmd, mode] if cmd == "bench" && mode == "replay" => highdive_bench::run(),
        [cmd, mode] if cmd == "setup" && mode == "voice" => highdive_bench::recommend::run(),
        [cmd, mode, action, model, rest @ ..]
            if cmd == "setup" && mode == "voice" && action == "download" && rest.len() <= 1 =>
        {
            setup::download(
                model.to_str().unwrap_or_default(),
                rest.first().and_then(|l| l.to_str()),
                json,
            )
        }
        #[cfg(target_os = "linux")]
        [cmd, mode] if cmd == "setup" && mode == "screen" => setup_screen(),
        [cmd] if cmd == "timing" => highdive_core::timing().map_err(|e| why(e).into()),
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
            recognizer(true).and_then(|(mut engine, hotkey)| {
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
        [debug, cmd, path] if debug == "debug" && cmd == "transcribe" => recognizer(false)
            .and_then(|(mut engine, _)| {
                for result in engine.transcribe(path.as_ref())? {
                    println!("{}", result.text);
                    eprintln!("final decode {:.2?}", result.latency);
                }
                Ok(())
            }),
        _ => {
            let linux = if cfg!(target_os = "linux") {
                "doctor --gnome-bridge | setup screen | debug scroll down|up | debug elements [--list] | "
            } else {
                "debug scroll down|up | "
            };
            eprintln!(
                "Usage: highdive --version | daemon | ask <request> | stop | settings | models | type | timing | doctor | memory [clear] | bench [replay] | bench --apps [options] | setup voice | setup voice languages [--json] | setup voice download <tiny|small|medium|tts> [language] | setup whisper download <size> | setup ocr download [language] | setup library | {linux}listen | debug voice-commands [wav] | debug transcribe <wav> | debug listen"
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

/// `highdive memory` lists what is remembered; `highdive memory clear` deletes all of it.
fn memory(clear: bool) -> io::Result<()> {
    let store = highdive_core::memory::Store::user()?;
    if clear {
        store.clear()?;
        println!("deleted all memories");
        return Ok(());
    }
    let memories = store.list()?;
    if memories.is_empty() {
        println!("nothing is remembered");
    }
    for m in memories {
        // A text edited into the file by hand must not drive the terminal.
        let text: String = m.text.chars().filter(|c| !c.is_control()).collect();
        println!("{}\t{text}", m.id);
    }
    Ok(())
}

/// Ask the bar to open one of its windows (`highdive settings`, `highdive type`). Exit 0: opened; 1: the bar is not running; 2: no daemon.
fn open(page: highdive_core::Page) -> ExitCode {
    match highdive_core::open(page) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("highdive: the bar is not running (start highdive-ui)");
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("highdive: {}", why(err));
            ExitCode::from(2)
        }
    }
}

#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn debug_scroll(direction: Scroll) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match instant_scroll(Target::Pointer, direction, windows::scroll) {
        Ok(dispatch) => Ok(dispatch.await?),
        Err(_) => Err("pointer scroll blocked".into()),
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
async fn setup_screen() -> highdive_voice::Result<()> {
    let monitors = highdive_desktop::portal::setup_screen().await?;
    println!(
        "Granted pointer and keyboard access and {monitors} monitor stream(s). Restore token saved."
    );
    Ok(())
}
