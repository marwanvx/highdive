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
/// How long it is given to take an input before the pointer goes back.
pub const TAKEN: Duration = Duration::from_millis(30);
/// How long a mouse button the user holds is waited for.
const BUTTON_WAIT: Duration = Duration::from_secs(5);

/// The real pointer while Highdive has it, on systems with only one: where the user had it, and
/// where it was put.
#[derive(Clone, Copy, Debug)]
pub struct Loan {
    home: (i32, i32),
    to: (i32, i32),
    /// How far the user's hand moved while we had it.
    hand: (i32, i32),
    /// A click or a scroll went out, so it goes back even while the user moves it.
    used: bool,
    /// Highdive's own button is down: the moves that follow are a drag.
    dragging: bool,
    moved: Instant,
}

impl Loan {
    /// The loan as the pointer, now at `now`, is about to be moved to `to`. The user's place is the
    /// one from before our first move, unless their hand has taken the pointer somewhere since.
    pub fn moving(before: Option<Self>, now: (i32, i32), to: (i32, i32)) -> Self {
        Self {
            home: before
                .filter(|l| l.to == now || l.dragging)
                .map_or(now, |l| l.home),
            to,
            hand: (0, 0),
            used: false,
            dragging: before.is_some_and(|l| l.dragging),
            moved: Instant::now(),
        }
    }

    pub fn target(&self) -> (i32, i32) {
        self.to
    }

    /// The hand took the pointer to `now` before the input: it is about to be moved back.
    pub fn moved_again(&mut self, now: (i32, i32)) {
        self.hand.0 += now.0 - self.to.0;
        self.hand.1 += now.1 - self.to.1;
        self.moved = Instant::now();
    }

    /// What is left of the time the app gets to notice the pointer.
    pub fn notice(&self, scroll: bool) -> Duration {
        let wait = if scroll { SCROLL_NOTICE } else { NOTICE };
        wait.saturating_sub(self.moved.elapsed())
    }

    pub fn used(&mut self) {
        self.used = true;
    }

    pub fn drag(&mut self) {
        self.dragging = true;
    }

    /// Whether the input about to be sent belongs to a drag of ours, whose button is down.
    pub fn is_drag(&self) -> bool {
        self.dragging
    }

    /// Where the pointer, now at `now`, goes back to: the user's place plus what their hand moved.
    /// None for a hover or a drag after which they moved it: it is theirs where it is.
    pub fn back(&self, now: (i32, i32)) -> Option<(i32, i32)> {
        if self.used {
            Some((
                self.home.0 + self.hand.0 + now.0 - self.to.0,
                self.home.1 + self.hand.1 + now.1 - self.to.1,
            ))
        } else {
            (now == self.to).then_some(self.home)
        }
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

    #[test]
    fn the_pointer_goes_back_where_the_user_had_it_plus_what_their_hand_moved() {
        let mut loan = Loan::moving(None, (10, 10), (500, 300));
        loan.used();
        assert_eq!(loan.back((500, 300)), Some((10, 10)));
        assert_eq!(
            loan.back((503, 298)),
            Some((13, 8)),
            "moved after the click"
        );
        let mut loan = Loan::moving(None, (10, 10), (500, 300));
        loan.moved_again((520, 310));
        loan.used();
        assert_eq!(loan.back((500, 300)), Some((30, 20)), "moved before it");
    }

    #[test]
    fn a_hover_goes_back_only_while_the_user_leaves_it_there() {
        let hover = Loan::moving(None, (10, 10), (500, 300));
        assert_eq!(hover.back((500, 300)), Some((10, 10)));
        assert_eq!(hover.back((501, 300)), None);
        // The next move keeps the user's place, or takes their new one.
        let next = Loan::moving(Some(hover), (500, 300), (600, 400));
        assert_eq!(next.back((600, 400)), Some((10, 10)));
        let next = Loan::moving(Some(hover), (40, 50), (600, 400));
        assert_eq!(next.back((600, 400)), Some((40, 50)));
    }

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
