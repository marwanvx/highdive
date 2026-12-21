//! Low-level desktop contracts. Only the executor should dispatch authorized input.
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub capture: bool,
    pub pointer: bool,
    pub buttons: bool,
    pub scroll: bool,
    pub keyboard: bool,
    pub tree: bool,
    pub hotkey: bool,
    /// True only with evidence distinguishing physical from injected events.
    pub physical_input: bool,
}

pub trait Adapter: Send {
    fn capabilities(&self) -> Capabilities;
}

pub trait Capture: Adapter {
    type Frame: Send;
    fn capture(&mut self) -> impl Future<Output = io::Result<Self::Frame>> + Send;
}

pub trait Tree: Adapter {
    type Snapshot: Send;
    fn snapshot(&mut self) -> impl Future<Output = io::Result<Self::Snapshot>> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Pressed,
    Released,
}

pub trait Hotkey: Adapter {
    fn register(&mut self, shortcut: &str) -> impl Future<Output = io::Result<()>> + Send;
    /// Push-to-talk needs both edges, so a held key is distinguishable from a tap.
    fn wait(&mut self) -> impl Future<Output = io::Result<Edge>> + Send;
}

pub use highdive_core::action::{Button, InputEvent};

/// A drag owns the button until the last move. Dropping a cancelled future
/// releases it even when the task can no longer authorize new effects.
pub struct HeldButton(Option<Box<dyn FnOnce() -> io::Result<()> + Send>>);

impl std::fmt::Debug for HeldButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldButton")
    }
}

impl HeldButton {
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
            eprintln!("highdive: could not release the drag button");
        }
    }
}

pub trait Input: Adapter {
    fn dispatch(
        &mut self,
        authorized: highdive_core::action::Authorized,
    ) -> impl Future<Output = io::Result<Option<HeldButton>>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(bool);
    impl Adapter for Fake {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                capture: self.0,
                ..Default::default()
            }
        }
    }
    impl Capture for Fake {
        type Frame = u8;
        async fn capture(&mut self) -> io::Result<u8> {
            self.0
                .then_some(42)
                .ok_or(io::ErrorKind::PermissionDenied.into())
        }
    }

    #[test]
    fn report_tracks_revocation() {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let mut backend = Fake(true);
                assert!(backend.capabilities().capture);
                assert_eq!(backend.capture().await.unwrap(), 42);
                backend.0 = false;
                assert_eq!(backend.capabilities(), Capabilities::default());
                assert_eq!(
                    backend.capture().await.unwrap_err().kind(),
                    io::ErrorKind::PermissionDenied
                );
            });
    }
}
