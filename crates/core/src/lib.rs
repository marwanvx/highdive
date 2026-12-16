#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod control;
#[cfg(target_os = "linux")]
mod daemon;
#[cfg(target_os = "linux")]
pub use daemon::run;
#[cfg(target_os = "linux")]
mod doctor;
#[cfg(target_os = "linux")]
pub use config::{Diagnostics, codex_consent, daily_spend_cap_cents, voice_settings};
#[cfg(target_os = "linux")]
pub use doctor::doctor;
#[cfg(target_os = "linux")]
pub mod engine;
pub mod timeline;
#[cfg(target_os = "linux")]
pub use control::{VoiceEvent, VoiceSession, publish, subscribe, timing};
pub mod action;
pub mod commands;
pub mod risk;
