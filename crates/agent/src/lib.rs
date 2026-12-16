//! The agent: fixed tools for a model to call, and the engines that call them.
pub mod agent;
#[cfg(target_os = "linux")]
pub mod codex;
pub mod control;
pub mod desktop;
pub mod engine;
#[cfg(all(test, target_os = "linux"))]
mod fake;
pub mod image;
#[cfg(target_os = "linux")]
pub mod live;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod run;
#[cfg(target_os = "linux")]
pub mod serve;
pub mod spend;
pub mod stream;
pub mod tools;
#[cfg(target_os = "linux")]
pub mod x11;
