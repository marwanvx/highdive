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

pub trait Hotkey: Adapter {
    fn register(&mut self, shortcut: &str) -> impl Future<Output = io::Result<()>> + Send;
    fn wait(&mut self) -> impl Future<Output = io::Result<()>> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent<'a> {
    /// Global logical coordinates.
    Move {
        x: f64,
        y: f64,
    },
    Click(Button),
    DoubleClick(Button),
    /// Wheel notches, positive right and down.
    Scroll {
        dx: i32,
        dy: i32,
    },
    /// Physical evdev key codes, pressed in order and released in reverse.
    Chord(&'a [u32]),
}

pub trait Input: Adapter {
    fn dispatch(&mut self, event: InputEvent<'_>) -> impl Future<Output = io::Result<()>> + Send;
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
