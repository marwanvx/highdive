//! The agent: fixed tools for a model to call, and the engines that call them.
// The runtime needs a desktop backend, which only exists on Linux.
#[cfg(target_os = "linux")]
pub mod agent;
#[cfg(target_os = "linux")]
mod clipboard;
#[cfg(target_os = "linux")]
pub mod control;
#[cfg(target_os = "linux")]
pub mod desktop;
#[cfg(target_os = "linux")]
pub mod engine;
#[cfg(all(test, target_os = "linux"))]
mod fake;
#[cfg(target_os = "linux")]
pub mod host;
#[cfg(target_os = "linux")]
pub mod image;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub mod live;
#[cfg(target_os = "linux")]
pub mod ocr;
#[cfg(target_os = "linux")]
pub mod open;
#[cfg(target_os = "linux")]
pub mod run;
#[cfg(target_os = "linux")]
pub mod serve;
pub mod spend;
#[cfg(target_os = "linux")]
pub mod stream;
#[cfg(target_os = "linux")]
pub mod suite;
pub mod supervisor;
#[cfg(target_os = "linux")]
pub mod tools;
#[cfg(target_os = "linux")]
pub use linux::{portal, x11};
