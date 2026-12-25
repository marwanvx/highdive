//! What `highdive doctor` checks beyond the settings and the daemon. No window titles, user names
//! or paths: people paste this into bug reports.
use super::{control::endpoint, on_sta, version};
use ::windows::{
    Media::SpeechSynthesis::SpeechSynthesizer,
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken},
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION},
    },
};
use highdive_desktop::{KeyWatch, Screen, Win32, elements::Values};
use std::{os::windows::process::CommandExt, process::Stdio};

struct Check {
    name: String,
    result: Result<(), String>,
    fix: &'static str,
}

/// Whether this process runs as administrator.
fn elevated() -> Option<bool> {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: the token is closed once; the structure is as long as the length passed with it.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read.ok()?;
    }
    Some(elevation.TokenIsElevated != 0)
}

fn has_voice(language: &str) -> ::windows::core::Result<bool> {
    Ok(SpeechSynthesizer::AllVoices()?.into_iter().any(|voice| {
        voice.Language().is_ok_and(|tag| {
            tag.to_string_lossy()
                .split('-')
                .next()
                .is_some_and(|primary| primary.eq_ignore_ascii_case(language))
        })
    }))
}

fn ocr(language: &str) -> Result<(), String> {
    std::process::Command::new(highdive_voice::models::tesseract())
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "Tesseract is not installed".to_owned())?;
    let id = highdive_core::language::find(language).map_or("eng", |l| l.tesseract);
    highdive_voice::models::ocr_plan(id)
        .map(drop)
        .ok_or_else(|| "it has no data for your language".into())
}

fn picture(win32: Win32) -> Result<(), String> {
    let monitors = win32.monitors().map_err(|e| e.to_string())?;
    let first = monitors.first().ok_or("Windows reports no monitor")?;
    Screen::new(win32)
        .grab(first)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Sends a key release that no keyboard has, and sees it come by.
fn watching() -> Result<(), String> {
    KeyWatch::start(|| None, |_| {})
        .and_then(|watch| watch.probe())
        .map_err(|e| e.to_string())
}

fn controls(win32: Win32) -> Result<(), String> {
    let front = win32.focused().ok_or("no window is in front")?;
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .and_then(|runtime| runtime.block_on(Values::new(win32).passwords(front)))
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Print the checks and say whether all passed.
pub fn doctor() -> bool {
    let (major, minor, build) = version();
    let language = highdive_core::voice_settings()
        .map(|s| s.language().code)
        .unwrap_or_else(|_| "en".into());
    // SAFETY: only asks.
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    let desktop = Win32::connect();
    let desktop = desktop.as_ref().map_err(ToString::to_string);
    let checks = [
        Check {
            name: "Seeing the screen".into(),
            result: desktop.clone().and_then(|&win32| picture(win32)),
            fix: "Unlock the screen and run this from your own desktop, not from a service.",
        },
        Check {
            name: "Watching for double Escape".into(),
            result: desktop.clone().and_then(|_| watching()),
            fix: "Another program may be blocking keyboard hooks, often security software: allow Highdive in it.",
        },
        Check {
            name: "Reading an app's controls".into(),
            result: desktop.and_then(|&win32| controls(win32)),
            fix: "Without this Highdive works from the picture alone. Restart Windows if it persists.",
        },
        Check {
            name: format!("Windows {major}.{minor} build {build}"),
            result: (build >= 19041)
                .then_some(())
                .ok_or_else(|| "too old".into()),
            fix: "Update to Windows 10 version 2004 or newer.",
        },
        Check {
            name: "Runs with normal rights".into(),
            result: match elevated() {
                Some(false) => Ok(()),
                Some(true) => Err("running as administrator".into()),
                None => Err("Windows did not say".into()),
            },
            fix: "Start Highdive without \"Run as administrator\": everything it opens would have those rights too.",
        },
        Check {
            name: "Audio output".into(),
            result: endpoint(None).map(drop).map_err(|e| e.to_string()),
            fix: "Connect or turn on speakers or headphones in Settings > System > Sound.",
        },
        Check {
            name: format!("A Windows voice for \"{language}\""),
            result: match on_sta(|| has_voice(&language)) {
                Ok(Ok(true)) => Ok(()),
                Ok(Ok(false)) => Err("none installed".into()),
                Ok(Err(e)) => Err(e.message()),
                Err(e) => Err(e.to_string()),
            },
            fix: "Add one in Settings > Time & language > Speech > Manage voices.",
        },
        Check {
            name: "Reading text from the screen (OCR)".into(),
            result: ocr(&language),
            fix: "Install Tesseract (winget install UB-Mannheim.TesseractOCR), then run `highdive setup ocr download` for your language.",
        },
    ];
    println!(
        "INFO  Session: {}",
        if remote {
            "Remote Desktop"
        } else {
            "this computer's screen"
        }
    );
    let mut healthy = true;
    for check in checks {
        match check.result {
            Ok(()) => println!("PASS  {}", check.name),
            Err(why) => {
                healthy = false;
                println!("FAIL  {}: {why}\n      {}", check.name, check.fix);
            }
        }
    }
    healthy
}
