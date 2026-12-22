#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod control;
#[cfg(target_os = "linux")]
mod daemon;
#[cfg(target_os = "linux")]
pub use daemon::{WORKER_STACK, run, run_in, run_with_bar, run_with_speech};
#[cfg(target_os = "linux")]
pub mod capture_stats;
#[cfg(target_os = "linux")]
mod desktop_session;
#[cfg(target_os = "linux")]
pub use desktop_session::{Backend, BackendUnavailable, DesktopSession};
#[cfg(target_os = "linux")]
mod doctor;
#[cfg(target_os = "linux")]
pub use config::{
    Approvals, POINTER_SPEEDS, ProviderConsent, RequestSettings, Speed, VoiceSettings,
    WHISPER_SIZES, approvals, change_settings, change_subtitle_style, codex_consent,
    daily_spend_cap_cents, double_escape, engine_name, is_loopback, phrases, pointer_glide,
    provider_consent, request_settings, settings_json, speed, subtitle_style, teach_me, tiers,
    voice_settings,
};
#[cfg(target_os = "linux")]
pub use doctor::doctor;
#[cfg(target_os = "linux")]
pub mod engine;
pub mod timeline;
#[cfg(target_os = "linux")]
pub use control::{
    Feedback, InputContext, Page, Said, VoiceEvent, answer, answer_at, ask, ask_at, halt_at,
    input_context, is_client, open, pause, publish, say, say_at, say_from, stop, subscribe, timing,
};
pub mod action;
pub mod appearance;
#[cfg(target_os = "linux")]
pub mod budget;
pub mod commands;
pub mod language;
pub mod overlay;
pub mod risk;
#[cfg(target_os = "linux")]
pub mod secret;
#[cfg(target_os = "linux")]
pub mod start_key;
pub mod subtitle;
pub mod supervisor;
#[cfg(target_os = "linux")]
pub mod task;
