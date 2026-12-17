#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod control;
#[cfg(target_os = "linux")]
mod daemon;
#[cfg(target_os = "linux")]
pub use daemon::{run, run_in};
#[cfg(target_os = "linux")]
mod doctor;
#[cfg(target_os = "linux")]
pub use config::{
    Diagnostics, ProviderConsent, VoiceSettings, change_subtitle_style, codex_consent,
    daily_spend_cap_cents, double_escape, engine_name, provider_consent, subtitle_style, teach_me,
    voice_settings,
};
#[cfg(target_os = "linux")]
pub use doctor::doctor;
#[cfg(target_os = "linux")]
pub mod engine;
pub mod timeline;
#[cfg(target_os = "linux")]
pub use control::{
    Said, VoiceEvent, VoiceSession, answer, answer_at, ask, ask_at, halt_at, pause, publish, say,
    say_at, stop, subscribe, timing,
};
pub mod action;
pub mod commands;
pub mod overlay;
pub mod risk;
#[cfg(target_os = "linux")]
pub mod start_key;
pub mod subtitle;
pub mod supervisor;
#[cfg(target_os = "linux")]
pub mod task;
