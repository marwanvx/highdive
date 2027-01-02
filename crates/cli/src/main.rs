#[cfg(target_os = "linux")]
mod apps;
mod ask;
mod commands;
mod live;
mod router;
mod setup;
mod update;
#[cfg(windows)]
mod windows;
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

/// Starts loading a model that is not loaded yet.
type Warm = Box<dyn Fn() + Send + Sync>;

/// The engine and the talk shortcut from the config. Live, a local model loads when first needed.
fn recognizer(
    live: bool,
) -> highdive_voice::Result<(highdive_voice::Recognizer, Option<String>, Warm)> {
    let settings = highdive_core::voice_settings()?;
    if live && settings.model.is_empty() {
        return Err("choose a speech model in Settings → Voice and microphone".into());
    }
    let language = settings.language().code;
    if settings.model == "deepgram-flux" {
        if !live {
            return Err("Deepgram Flux only accepts live speech".into());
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
            highdive_voice::Recognizer::deepgram_flux(key, &language)?,
            settings.talk_hotkey,
            // Before the first words, and only for a press: noise must not bring up a password dialog.
            Box::new(|| {
                std::thread::spawn(|| highdive_core::secret::unlock("deepgram"));
            }),
        ));
    }
    if settings.model == "astra" {
        // No transcript: the daemon sends the recording to the AI model, and refuses one that
        // cannot hear.
        if !live {
            return Err("speaking to the AI model directly only accepts live speech".into());
        }
        return Ok((
            highdive_voice::Recognizer::recording(),
            settings.talk_hotkey,
            Box::new(|| {}),
        ));
    }
    // Said when listening starts, not at the first words: the engine of this setting is gone.
    if matches!(settings.model.as_str(), "tiny" | "small" | "medium") {
        return Err(highdive_voice::RETIRED.into());
    }
    let (model, whisper, gguf) = (settings.model, settings.whisper_model, settings.gguf_model);
    let load = move || highdive_voice::Recognizer::local(&model, &whisper, &gguf, &language);
    if !live {
        return Ok((load()?, settings.talk_hotkey, Box::new(|| {})));
    }
    let (engine, warm) = highdive_voice::Recognizer::deferred(move || {
        // As a failure to start: the bar says why and restarts the listener once.
        load().inspect_err(|e| {
            report(e.to_string());
            std::process::exit(1);
        })
    });
    Ok((engine, settings.talk_hotkey, Box::new(warm)))
}

/// A listener failure, on the bar and in the log.
fn report(message: String) {
    highdive_core::note!("highdive: {message}");
    highdive_core::Feedback::default().send(highdive_core::VoiceEvent::SpeechError { message });
}

/// Bind the talk key: a stream of presses (true) and releases (false), None when the session is
/// lost. The desktop may refuse it.
fn talk_keys(
    hotkey: Option<String>,
) -> highdive_voice::Result<Option<std::sync::mpsc::Receiver<Option<bool>>>> {
    let Some(shortcut) = hotkey else {
        return Ok(None);
    };
    #[cfg(target_os = "linux")]
    let keys = match highdive_desktop::hotkey::push_to_talk(
        highdive_desktop::hotkey::PortalHotkey::new(),
        shortcut,
    ) {
        Ok(keys) => keys,
        // The user's own choice is no fault to show at every start.
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            highdive_core::note!("highdive: no push-to-talk key: {err}");
            return Ok(None);
        }
        Err(err) => {
            return Err(format!(
                "push-to-talk key unavailable ({err}); check it in Settings → Keyboard shortcuts"
            )
            .into());
        }
    };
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
            format!(
                "push-to-talk key unavailable ({err}); change it in Settings → Keyboard shortcuts"
            )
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
    if let Err(e) = highdive_desktop::doctor::opened() {
        core::note!("highdive: it would open again at the next login: {e}");
    }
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
    #[cfg(windows)]
    core::replace_normal()?;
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
    highdive_core::debuglog::record_panics();
    highdive_core::chats::enable();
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
        highdive_voice::models::remove_old_ocr_data();
        if let Err(err) = highdive_core::run_with_speech(highdive_agent::live::live(), reply) {
            highdive_core::note!("highdive: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    // For the Windows uninstaller, when the user has it remove their data too.
    #[cfg(windows)]
    if args.as_slice() == ["forget-keys"] {
        return match highdive_core::secret::forget_all() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("highdive: forget-keys: {err}");
                ExitCode::FAILURE
            }
        };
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
        let bar = args.len() == 2;
        return match commands::run(None, bar) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                // The bar's user sees no console: every reason goes to the bar.
                report(e.to_string());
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
                for id in &models.ids {
                    println!("{id}");
                }
                // The settings page shows this beside the list.
                if let Some(note) = models.note() {
                    eprintln!("highdive: models: {note}");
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
            if cmd == "setup"
                && mode == "update"
                && action == "check"
                && (rest.is_empty() || rest == ["--json"]) =>
        {
            update::check(!rest.is_empty())
        }
        [cmd, mode, action] if cmd == "setup" && mode == "update" && action == "download" => {
            update::download(json)
        }
        [cmd, mode, action] if cmd == "setup" && mode == "update" && action == "install" => {
            update::install(json)
        }
        // The bar starts this just before it quits, after an update.
        #[cfg(target_os = "linux")]
        [cmd, mode, action] if cmd == "setup" && mode == "update" && action == "relaunch" => {
            Err(update::relaunch().into())
        }
        [cmd, mode, action, size]
            if cmd == "setup" && mode == "whisper" && action == "download" =>
        {
            setup::whisper_download(size.to_str().unwrap_or_default(), json)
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
        [cmd, mode] if cmd == "setup" && mode == "live-check" => live::check(),
        [cmd, mode] if cmd == "setup" && mode == "voice" => setup::try_model(None),
        [cmd, mode, action, kind, model]
            if cmd == "setup" && mode == "voice" && action == "try" =>
        {
            match model.to_str() {
                Some(model) => setup::try_model(Some((kind.to_str().unwrap_or_default(), model))),
                None => Err(highdive_voice::SpeechError::ModelPath.into()),
            }
        }
        [cmd, mode, action, rest @ ..]
            if cmd == "setup"
                && mode == "voice"
                && action == "found"
                && (rest.is_empty() || rest == ["--json"]) =>
        {
            setup::found(!rest.is_empty())
        }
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
        // The settings window adds its progress flag to every setup command.
        [cmd, mode, rest @ ..]
            if cmd == "setup"
                && mode == "screen"
                && rest.iter().all(|a| a == "--json-progress") =>
        {
            setup_screen()
        }
        [debug, cmd, rest @ ..] if debug == "debug" && cmd == "log" && rest.len() <= 1 => {
            debug_log(rest.first().and_then(|a| a.to_str()))
        }
        [cmd, mode] if cmd == "setup" && mode == "codex" => {
            highdive_core::sign_in(highdive_core::engine::Program::Codex).map_err(Into::into)
        }
        [cmd, mode] if cmd == "setup" && mode == "claude" => {
            highdive_core::sign_in(highdive_core::engine::Program::Claude).map_err(Into::into)
        }
        [cmd, mode] if cmd == "setup" && mode == "antigravity" => {
            highdive_core::sign_in(highdive_core::engine::Program::Antigravity).map_err(Into::into)
        }
        #[cfg(target_os = "linux")]
        [cmd, mode] if cmd == "setup" && mode == "extension" => {
            highdive_desktop::doctor::turn_on_extension()
                .map(|done| println!("{done}"))
                .map_err(Into::into)
        }
        #[cfg(target_os = "linux")]
        [cmd, mode, rest @ ..] if cmd == "setup" && mode == "controls" => match rest {
            [] => setup_controls(None),
            [on] if *on == "on" => setup_controls(Some(true)),
            [off] if *off == "off" => setup_controls(Some(false)),
            _ => Err("setup controls takes on, off or nothing".into()),
        },
        [cmd] if cmd == "timing" => highdive_core::timing().map_err(|e| why(e).into()),
        [debug, cmd, rest @ ..]
            if debug == "debug" && cmd == "voice-commands" && rest.len() <= 1 =>
        {
            commands::run(rest.first().map(std::path::Path::new), false)
        }
        #[cfg(target_os = "linux")]
        [debug, cmd, rest @ ..]
            if debug == "debug" && cmd == "elements" && rest.iter().all(|a| a == "--list") =>
        {
            commands::elements(!rest.is_empty())
        }
        [debug, cmd] if debug == "debug" && cmd == "listen" => {
            recognizer(true).and_then(|(mut engine, hotkey, _)| {
                let (tx, controls) = std::sync::mpsc::channel();
                let _ = tx.send(highdive_voice::Control::Open(true));
                if let Some(keys) = talk_keys(hotkey)? {
                    std::thread::spawn(move || {
                        for edge in keys {
                            let control = edge.map_or(
                                highdive_voice::Control::Lost,
                                highdive_voice::Control::Key,
                            );
                            let _ = tx.send(control);
                        }
                    });
                }
                engine.listen(controls, |r| {
                    if r.talk_timed_out {
                        println!("(time limit reached, release and press again to retry)");
                    } else if r.incomplete {
                        println!("(audio lost, please repeat)");
                    } else if let Some(recording) = r.recording {
                        println!("({recording:?})");
                    } else {
                        println!("{}", r.text);
                    }
                    Ok(())
                })
            })
        }
        [debug, cmd, path] if debug == "debug" && cmd == "transcribe" => recognizer(false)
            .and_then(|(mut engine, ..)| {
                for result in engine.transcribe(path.as_ref())? {
                    println!("{}", result.text);
                    eprintln!("final decode {:.2?}", result.latency);
                }
                Ok(())
            }),
        _ => {
            let own = if cfg!(target_os = "linux") {
                "doctor --gnome-bridge | setup codex | setup claude | setup antigravity | setup extension | setup screen | setup controls [on|off] | debug elements [--list] | "
            } else if cfg!(windows) {
                "forget-keys | "
            } else {
                ""
            };
            eprintln!(
                "Usage: highdive --version | daemon | ask <request> | stop | settings | models | type | timing | doctor | memory [clear] | bench [replay] | bench --apps [options] | setup voice | setup voice languages [--json] | setup voice found [--json] | setup voice try <whisper|gguf> <model> | setup voice download <parakeet|engine|tts> [language] | setup whisper download <size> | setup live-check | {own}listen | debug log [on|off|path] | debug voice-commands [wav] | debug transcribe <wav> | debug listen"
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

/// `debug log`: say whether it is on and where, or turn it on or off.
fn debug_log(action: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let folder = highdive_core::debuglog::folder()?;
    match action {
        Some(on @ ("on" | "off")) => {
            let on = (on == "on").to_string();
            highdive_core::change_settings(&[("debug_log".into(), on)])?;
        }
        Some("path") => {
            println!("{}", folder.display());
            return Ok(());
        }
        None => {}
        Some(_) => return Err("debug log takes on, off, path or nothing".into()),
    }
    let on = highdive_core::debug_log_on();
    println!(
        "The debug log is {}. Its files are debug-YYYY-MM-DD.jsonl in {}",
        if on { "on" } else { "off" },
        folder.display()
    );
    Ok(())
}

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

/// Exit 0: opened; 1: the bar is not running; 2: no daemon.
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

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn setup_controls(set: Option<bool>) -> highdive_voice::Result<()> {
    let on = highdive_desktop::elements::atspi::apps_list_controls(set).await?;
    if set.is_some_and(|wanted| wanted != on) {
        return Err("your desktop did not keep the change".into());
    }
    println!("{}", if on { "on" } else { "off" });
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
