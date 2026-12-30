//! The commands as a Windows user runs them, against a daemon with folders of its own.
#![cfg(windows)]

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Output, Stdio},
};
use tempfile::TempDir;

fn cli(home: &TempDir, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_highdive"));
    cmd.args(args);
    for var in [
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        let dir = home.path().join(var);
        std::fs::create_dir_all(&dir).unwrap();
        cmd.env(var, dir);
    }
    cmd.stdin(Stdio::null());
    cmd
}

fn run(home: &TempDir, args: &[&str]) -> (Option<i32>, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = cli(home, args).output().unwrap();
    let text = String::from_utf8(stdout).unwrap() + &String::from_utf8(stderr).unwrap();
    eprintln!("highdive {args:?} -> {:?}\n{text}", status.code());
    (status.code(), text)
}

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(home: &TempDir) -> Daemon {
    let mut daemon = Daemon(
        cli(home, &["daemon"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
    // Shown when a test fails, and read so that the daemon never blocks on a full pipe.
    std::thread::spawn(move || {
        lines
            .map_while(Result::ok)
            .for_each(|line| eprintln!("daemon: {line}"))
    });
    daemon
}

/// A folder name with a space and two scripts, as a user's own may have.
fn home() -> TempDir {
    tempfile::Builder::new()
        .prefix("Zoë خلدون ")
        .tempdir()
        .unwrap()
}

#[test]
fn the_commands_reach_the_daemon_and_say_plainly_when_they_cannot() {
    let home = home();
    for args in [
        &["stop"][..],
        &["settings"],
        &["type"],
        &["timing"],
        &["ask", "open Notepad"],
    ] {
        let (code, text) = run(&home, args);
        assert_ne!(code, Some(0), "{args:?}");
        assert!(
            text.contains("the daemon is not running"),
            "{args:?}: {text}"
        );
    }
    let daemon = start(&home);
    let (code, text) = run(&home, &["daemon"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("already running"), "{text}");
    assert_eq!(run(&home, &["stop"]), (Some(1), "idle\n".into()));
    let (code, text) = run(&home, &["settings"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("the bar is not running"), "{text}");
    assert_eq!(run(&home, &["timing"]).0, Some(0));
    // Nothing is configured, so no model is asked: the reason comes back.
    let (code, text) = run(&home, &["ask", "افتح المفكرة"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("provider"), "{text}");
    drop(daemon);
    // Ended by force, it leaves nothing that keeps the next one from starting.
    drop(start(&home));
}

#[test]
fn doctor_reports_without_names() {
    let home = home();
    let (_, text) = run(&home, &["doctor"]);
    // Past the test harness's capture, so that a passing run still shows the report.
    writeln!(std::io::stderr(), "{text}").unwrap();
    for expected in [
        "Config valid",
        "Daemon running",
        "Windows 10.0 build",
        "Runs with normal rights",
        "Audio output",
        "Windows voice",
        "INFO  Session",
        "Seeing the screen",
        "Watching for double Escape",
        "Reading an app's controls",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let user = std::env::var("USERNAME").unwrap();
    assert!(!text.contains(&user), "{text}");
}

/// A console of its own, set to an old code page: what is typed and what is shown stay Unicode.
#[test]
fn arguments_and_output_are_unicode_in_an_old_console() {
    let home = home();
    let shown = home.path().join("screen.txt");
    // A script file, started in a console of its own: nothing of this test's pipes is inherited.
    let script = home.path().join("run.ps1");
    let body = format!(
        "chcp 437 > $null
& '{}' setup voice download tts 'خلدون'
$ui = $Host.UI.RawUI
$area = New-Object Management.Automation.Host.Rectangle 0, 0, ($ui.BufferSize.Width - 1), $ui.CursorPosition.Y
[IO.File]::WriteAllText('{}', -join ($ui.GetBufferContents($area) | ForEach-Object Character))
",
        env!("CARGO_BIN_EXE_highdive"),
        shown.display()
    );
    // The mark tells Windows PowerShell that the file is UTF-8.
    std::fs::write(&script, format!("\u{feff}{body}")).unwrap();
    let start = format!(
        "Start-Process powershell -Wait -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','\"{}\"'",
        script.display()
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &start])
        .env("XDG_CONFIG_HOME", home.path())
        .status()
        .unwrap();
    assert!(status.success());
    let text = std::fs::read_to_string(shown).unwrap();
    assert!(text.contains("unknown language 'خلدون'"), "{text}");
}

/// The speech engine is fetched by the command a user runs, the saved settings choose it, and a
/// failure to listen reaches the bar. The runner has no microphone. Downloads, so it runs where the
/// voice engines are tested.
#[test]
#[ignore = "downloads the speech engine"]
fn listening_uses_the_voice_settings_and_tells_the_bar_why_it_cannot() {
    let home = home();
    let runtime = home.path().join("XDG_RUNTIME_DIR");
    // SAFETY: the one test of its run, so nothing else reads the environment.
    unsafe { std::env::set_var("XDG_RUNTIME_DIR", &runtime) };
    let config = home.path().join("XDG_CONFIG_HOME").join("highdive");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("config.toml"),
        "voice_model = 'whisper'\nwhisper_model = 'tiny'\n",
    )
    .unwrap();
    let (code, text) = run(&home, &["setup", "whisper", "download", "tiny"]);
    assert_eq!(code, Some(0), "{text}");
    let clip = concat!(
        env!("CARGO_MANIFEST_DIR"),
        r"\..\voice\tests\fixtures\en0.wav"
    );
    let (code, text) = run(&home, &["debug", "transcribe", clip]);
    assert_eq!(code, Some(0), "{text}");
    // The smallest quantized model can mishear the first word; the rest shows it read the clip.
    assert!(text.to_lowercase().contains("down"), "{text}");

    let _daemon = start(&home);
    let (seen, events) = std::sync::mpsc::channel();
    std::thread::spawn(move || highdive_core::subscribe(|event| seen.send(event).is_ok()));
    // The subscription is in place before the client that reports to it starts.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let (code, text) = run(&home, &["listen"]);
    assert_eq!(code, Some(1), "{text}");
    let said = std::iter::from_fn(|| events.recv_timeout(std::time::Duration::from_secs(10)).ok())
        .find_map(|event| match event {
            highdive_core::VoiceEvent::SpeechError { message } => Some(message),
            _ => None,
        });
    // None at all, or one that Windows' privacy settings refuse: the runner's settings decide.
    assert!(
        said.as_deref().is_some_and(|m| m.contains("microphone")),
        "{said:?}: {text}"
    );
}

/// Held by a test that looks for console windows or opens one, as they share the screen.
static SCREEN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The visible console windows, the old ones and Windows Terminal's.
fn consoles() -> std::collections::HashSet<isize> {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, IsWindowVisible},
        },
        core::BOOL,
    };
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        let mut class = [0u16; 64];
        // SAFETY: `list` is the set this function was given, alive for the whole enumeration.
        let (length, shown) = unsafe {
            (
                GetClassNameW(window, &mut class),
                IsWindowVisible(window).as_bool(),
            )
        };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if shown && ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&&*class) {
            // SAFETY: as above.
            unsafe { &mut *(list.0 as *mut std::collections::HashSet<isize>) }
                .insert(window.0 as isize);
        }
        true.into()
    }
    let mut found = std::collections::HashSet::new();
    // SAFETY: the callback gets the set's address and runs only during the call.
    unsafe { EnumWindows(Some(add), LPARAM(&raw mut found as isize)) }.unwrap();
    found
}

fn new_consoles_during(work: impl FnOnce()) -> usize {
    use std::sync::atomic::{AtomicBool, Ordering};
    let before = consoles();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            let mut new = std::collections::HashSet::new();
            while !done.load(Ordering::Relaxed) {
                new.extend(consoles().difference(&before).copied());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            new.len()
        });
        work();
        std::thread::sleep(std::time::Duration::from_secs(1));
        done.store(true, Ordering::Relaxed);
        watch.join().unwrap()
    })
}

/// The bar, a window program, starts `highdive` with no window; nothing that then starts may show
/// one: the daemon, and the commands Settings runs with the programs they run.
#[test]
fn nothing_started_for_the_window_program_opens_a_console() {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};
    let _screen = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    // The control: the watcher sees a console when one does appear.
    assert_ne!(
        new_consoles_during(|| {
            Command::new("cmd")
                .args(["/d", "/c", "ping -n 3 127.0.0.1"])
                .creation_flags(CREATE_NEW_CONSOLE.0)
                .status()
                .unwrap();
        }),
        0,
        "this desktop shows no console windows, so the rest proves nothing"
    );
    let home = home();
    let seen = new_consoles_during(|| {
        let mut command = cli(&home, &["daemon"]);
        command
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut daemon = Daemon(command.spawn().unwrap());
        let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
        for args in [
            &["setup", "voice", "languages", "--json"][..],
            &["doctor"],
            &["ask", "open Notepad"],
            &["models"],
        ] {
            let mut command = cli(&home, args);
            command.creation_flags(CREATE_NO_WINDOW.0).output().unwrap();
        }
    });
    assert_eq!(seen, 0, "a console window appeared");
}

/// A copy of Highdive in a folder of its own, with a program that stays standing in for the bar.
fn installed(home: &tempfile::TempDir) -> std::path::PathBuf {
    let folder = home.path().join("Highdive Zoë");
    std::fs::create_dir(&folder).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_highdive"), folder.join("highdive.exe")).unwrap();
    let system = std::env::var("SystemRoot").unwrap();
    std::fs::copy(
        format!(r"{system}\System32\notepad.exe"),
        folder.join("highdive-ui.exe"),
    )
    .unwrap();
    // A copy of a Windows program finds its words only with its language file beside it.
    std::fs::create_dir(folder.join("en-US")).unwrap();
    std::fs::copy(
        format!(r"{system}\System32\en-US\notepad.exe.mui"),
        folder.join(r"en-US\highdive-ui.exe.mui"),
    )
    .unwrap();
    folder
}

fn installed_command(home: &tempfile::TempDir, folder: &std::path::Path) -> Command {
    let mut command = Command::new(folder.join("highdive.exe"));
    for (name, value) in cli(home, &[]).get_envs() {
        command.env(name, value.unwrap());
    }
    command
}

/// End the processes of this copy whose name matches, as Task Manager would.
fn end(folder: &std::path::Path, name: &str, only: &str) {
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"Name='{name}'\" | Where-Object {{ $_.ExecutablePath -like '{}*' -and $_.CommandLine -like '*{only}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force }}",
        folder.display()
    );
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .unwrap();
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !done() {
        assert!(std::time::Instant::now() < limit, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// A double click on `highdive.exe` gives it a console; Highdive leaves it at once and runs on
/// without one.
#[test]
fn a_double_click_leaves_no_console_window_behind() {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;
    let _screen = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    let home = home();
    let folder = installed(&home);
    // The machine opens consoles of its own: one of ours is titled with the program it was made for.
    let ours = || -> Vec<String> {
        let titles = consoles().into_iter().map(title);
        titles
            .filter(|title| title.contains("Highdive Zoë"))
            .collect()
    };
    let system = std::env::var("SystemRoot").unwrap();
    let ping = folder.join("ping.exe");
    std::fs::copy(format!(r"{system}\System32\ping.exe"), &ping).unwrap();
    let mut control = Command::new(ping)
        .args(["-n", "3", "127.0.0.1"])
        .creation_flags(CREATE_NEW_CONSOLE.0)
        .spawn()
        .unwrap();
    until("a console that does stay is not seen", || {
        !ours().is_empty()
    });
    control.wait().unwrap();
    until("the control's console stayed", || ours().is_empty());
    let mut started = installed_command(&home, &folder)
        .creation_flags(CREATE_NEW_CONSOLE.0)
        .spawn()
        .unwrap();
    assert!(started.wait().unwrap().success());
    std::thread::sleep(std::time::Duration::from_secs(3));
    let left = ours();
    // It runs on: its own daemon answers.
    let stopped = run(&home, &["stop"]);
    end(&folder, "highdive.exe", "");
    end(&folder, "highdive-ui.exe", "");
    assert_eq!(stopped, (Some(1), "idle\n".into()));
    assert!(left.is_empty(), "a console window stayed: {left:?}");
}

fn title(window: isize) -> String {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetWindowTextW};
    let mut text = [0u16; 512];
    // SAFETY: the call writes no more than the buffer it is given.
    let length = unsafe { GetWindowTextW(HWND(window as *mut _), &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

/// The words of the message box the process shows, which is then closed.
fn message_of(process: u32) -> String {
    use windows::{
        Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                FindWindowExW, GetDlgItemTextW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
            },
        },
        core::w,
    };
    let mut words = String::new();
    until("no message was shown", || {
        let mut after = None;
        // SAFETY: the calls take window handles, which may be stale, and buffers of ours.
        unsafe {
            while let Ok(window) = FindWindowExW(None, after, w!("#32770"), w!("Highdive")) {
                let mut owner = 0;
                GetWindowThreadProcessId(window, Some(&mut owner));
                if owner == process {
                    let mut text = [0u16; 1024];
                    // 0xFFFF is where a message box keeps its text.
                    let length = GetDlgItemTextW(window, 0xFFFF, &mut text);
                    // The window can be found before its words are in it.
                    if length == 0 {
                        return false;
                    }
                    words = String::from_utf16_lossy(&text[..length as usize]);
                    PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
                    return true;
                }
                after = Some(window);
            }
        }
        false
    });
    words
}

/// With no console, a crash of Highdive or of its bar would otherwise be a silent disappearance.
#[test]
fn a_crash_is_said_on_screen() {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;
    let home = home();
    let folder = installed(&home);
    for (name, only, said) in [
        (
            "highdive.exe",
            "--run-watched",
            "Highdive stopped unexpectedly",
        ),
        ("highdive-ui.exe", "", "bar stopped unexpectedly"),
    ] {
        let mut watcher = installed_command(&home, &folder)
            .arg("--background")
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap();
        until("Highdive did not start", || {
            run(&home, &["stop"]).0 == Some(1)
        });
        end(&folder, name, only);
        // The crash of the daemon is told by the watcher, the end of the bar by the daemon.
        let teller = if only.is_empty() {
            let mut pid = 0;
            until("no daemon", || {
                pid = child_of(watcher.id());
                pid != 0
            });
            pid
        } else {
            watcher.id()
        };
        let words = message_of(teller);
        assert!(words.contains(said), "{words}");
        assert!(!words.contains("could not start"), "{words}");
        assert!(!watcher.wait().unwrap().success());
    }
    end(&folder, "highdive-ui.exe", "");
}

fn child_of(parent: u32) -> u32 {
    let script = format!(
        "(Get-CimInstance Win32_Process -Filter \"Name='highdive.exe' and ParentProcessId={parent}\").ProcessId"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}
