//! Low-level desktop contracts. Only the executor should dispatch authorized input.
use std::io;

pub trait Capture: Send {
    type Frame: Send;
    fn capture(&mut self) -> impl Future<Output = io::Result<Self::Frame>> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Pressed,
    Released,
}

pub trait Hotkey: Send {
    fn register(&mut self, shortcut: &str) -> impl Future<Output = io::Result<()>> + Send;
    /// Push-to-talk needs both edges, so a held key is distinguishable from a tap.
    fn wait(&mut self) -> impl Future<Output = io::Result<Edge>> + Send;
}

pub use highdive_core::action::{Button, InputEvent};

/// A drag owns the button until the last move, and held keys stay down until released.
/// Dropping a cancelled future releases them even when the task can no longer authorize new effects.
pub struct HeldButton(Option<Box<dyn FnOnce() -> io::Result<()> + Send>>);

impl std::fmt::Debug for HeldButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldButton")
    }
}

impl HeldButton {
    // Called by each system's input, which not every system has yet.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn new(release: impl FnOnce() -> io::Result<()> + Send + 'static) -> Self {
        Self(Some(Box::new(release)))
    }

    pub fn release(mut self) -> io::Result<()> {
        self.0.take().expect("held button")()
    }
}

impl Drop for HeldButton {
    fn drop(&mut self) {
        if let Some(release) = self.0.take()
            && release().is_err()
        {
            highdive_core::note!("highdive: could not release a held button or key");
        }
    }
}

pub trait Input: Send {
    fn dispatch(
        &mut self,
        authorized: highdive_core::action::Authorized,
    ) -> impl Future<Output = io::Result<Option<HeldButton>>> + Send;
}
