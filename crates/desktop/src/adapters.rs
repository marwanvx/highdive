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
use std::time::{Duration, Instant};

/// How long an app is given to notice the pointer before a click, and before a scroll, which Chrome
/// can count twice when it comes sooner than about 45 ms.
const NOTICE: Duration = Duration::from_millis(15);
const SCROLL_NOTICE: Duration = Duration::from_millis(100);
/// How long it is given to take an input before the pointer may leave.
pub const TAKEN: Duration = Duration::from_millis(30);
/// How long a mouse button the user holds is waited for.
const BUTTON_WAIT: Duration = Duration::from_secs(5);

/// Where a step of ours has put the one real pointer.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    to: (i32, i32),
    /// Highdive's own button is down: the moves that follow are a drag.
    dragging: bool,
    moved: Instant,
}

impl Aim {
    pub fn moving(before: Option<Self>, to: (i32, i32)) -> Self {
        Self {
            to,
            dragging: before.is_some_and(|aim| aim.dragging),
            moved: Instant::now(),
        }
    }

    pub fn target(&self) -> (i32, i32) {
        self.to
    }

    /// The hand took the pointer away before the input: it is about to be moved back.
    pub fn moved_again(&mut self) {
        self.moved = Instant::now();
    }

    /// What is left of the time the app gets to notice the pointer.
    pub fn notice(&self, scroll: bool) -> Duration {
        let wait = if scroll { SCROLL_NOTICE } else { NOTICE };
        wait.saturating_sub(self.moved.elapsed())
    }

    pub fn drag(&mut self) {
        self.dragging = true;
    }

    /// Whether the input about to be sent belongs to a drag of ours, whose button is down.
    pub fn is_drag(&self) -> bool {
        self.dragging
    }
}

/// Waits for the user to let go of the mouse, so that our click is not part of what they do with it.
/// Dropping the future stops the wait.
pub async fn released(mut held: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let end = Instant::now() + BUTTON_WAIT;
    while held()? {
        if Instant::now() >= end {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "a mouse button is being held down, so nothing was sent: release it first",
            ));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_held_button_is_waited_for() {
        let mut asked = 0;
        released(|| {
            asked += 1;
            Ok(asked < 3)
        })
        .await
        .unwrap();
        assert_eq!(asked, 3);
    }
}
