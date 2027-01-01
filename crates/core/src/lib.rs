// The daemon runs this code, and must survive an error output that nothing reads any more.
#![cfg_attr(not(test), deny(clippy::print_stderr))]
/// A line for whoever reads our error output. The daemon outlives its terminal, journal or starter,
/// so a line that cannot be written is dropped where `eprintln!` would panic.
#[macro_export]
macro_rules! note {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("{line}\n").as_bytes());
    }};
}

#[cfg(any(target_os = "linux", windows))]
mod config;
// The control channel: a Unix socket or a named pipe.
#[cfg(any(target_os = "linux", windows))]
pub mod chats;
#[cfg(any(target_os = "linux", windows))]
mod control;
#[cfg(any(target_os = "linux", windows))]
mod daemon;
#[cfg(any(target_os = "linux", windows))]
pub mod debuglog;
#[cfg(any(target_os = "linux", windows))]
#[cfg_attr(windows, path = "windows/ipc.rs")]
#[cfg_attr(target_os = "linux", path = "linux/ipc.rs")]
mod ipc;
#[cfg(any(target_os = "linux", windows))]
pub use daemon::{WORKER_STACK, run_in, run_with_bar, run_with_speech};
#[cfg(any(target_os = "linux", windows))]
pub mod capture_stats;
#[cfg(target_os = "linux")]
mod desktop_session;
#[cfg(target_os = "linux")]
pub use desktop_session::{Backend, BackendUnavailable, DesktopSession};
#[cfg(any(target_os = "linux", windows))]
mod doctor;
#[cfg(any(target_os = "linux", windows))]
pub use config::{
    Approvals, LiveSettings, MAX_INSTRUCTIONS, POINTER_SPEEDS, Personal, ProviderConsent,
    RequestSettings, Thinking, VoiceSettings, WHISPER_SIZES, change_settings,
    change_subtitle_style, daily_spend_cap_cents, debug_log_on, double_escape, engine_ids,
    engine_name, is_loopback, live_settings, personal_settings, phrases, plan_audio_models,
    plan_consent, provider_consent, put_in_place, reply_place, request_settings, save_chats_on,
    settings_json, sign_in, subtitle_style, voice_settings, while_held,
};
#[cfg(any(target_os = "linux", windows))]
pub use doctor::doctor;
#[cfg(any(target_os = "linux", windows))]
pub mod engine;
#[cfg(any(target_os = "linux", windows))]
pub mod folders;
pub mod timeline;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use control::replace_normal;
#[cfg(any(target_os = "linux", windows))]
pub use control::{
    Channel, Feedback, InputContext, Page, Said, VoiceEvent, answer, answer_at, ask, ask_at,
    composing, connect, context_at, control_path, halt_at, input_context, is_client, open, pause,
    picture_at, publish, say_at, say_from, say_recording, say_recording_at, stop, subscribe,
    task_at, timing, tool_at,
};
#[cfg(windows)]
pub use windows::{
    job::{end_with_highdive, start_apart},
    security::{can_elevate, elevated, was_elevated},
    shell::{open_unelevated, run_elevated},
};
pub mod action;
pub mod appearance;
#[cfg(any(target_os = "linux", windows))]
pub mod budget;
pub mod commands;
pub mod language;
pub mod live;
#[cfg(any(target_os = "linux", windows))]
pub mod memory;
pub mod overlay;
pub mod providers;
#[cfg(any(target_os = "linux", windows))]
pub mod recording;
pub mod risk;
#[cfg(any(target_os = "linux", windows))]
// The same functions over each system's key store.
#[cfg_attr(windows, path = "windows/secret.rs")]
pub mod secret;
#[cfg(any(target_os = "linux", windows))]
pub mod start_key;
pub mod subtitle;
pub mod supervisor;
#[cfg(any(target_os = "linux", windows))]
pub mod task;
