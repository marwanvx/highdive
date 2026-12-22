//! Whether the task is getting anywhere. There is no fixed action count: a long task keeps going
//! while the screen, the focused window or the results change.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Model turns in a row that showed nothing new. In the recorded runs, work that went on to
/// succeed had at most 4 such turns in a row (three rejected scrolls and a look).
const IDLE_TURNS: u32 = 8;
/// The same calls again with no change on screen. The recorded runs never repeated one more than
/// twice and still got somewhere.
const SAME_AGAIN: u32 = 3;

#[derive(Default)]
pub(crate) struct Progress {
    /// The last full view, and the window it showed.
    pub(super) frame: Option<(Option<u64>, Image)>,
    moved: bool,
    results: HashSet<u64>,
    calls: u64,
    idle: u32,
    again: u32,
}

fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl Progress {
    /// A full view the model gets or would get. True when it differs from the one before.
    pub(super) fn saw(&mut self, window: Option<u64>, image: &Image) -> bool {
        let same = self
            .frame
            .as_ref()
            .is_some_and(|(w, old)| *w == window && old == image);
        if !same {
            self.moved = true;
            self.frame = Some((window, image.clone()));
        }
        !same
    }

    /// One model turn: `calls` is what it asked for, `results` what succeeded and said something,
    /// `acted` whether any of it was more than looking. Looking again is only idle, not repeating.
    pub(crate) fn turn(&mut self, calls: &str, results: &[&str], acted: bool) -> bool {
        let moved = std::mem::take(&mut self.moved);
        let mut news = false;
        for text in results {
            news |= self.results.insert(hash(text));
        }
        let calls = hash(calls);
        self.again = if acted && !moved && calls == self.calls {
            self.again + 1
        } else {
            0
        };
        self.calls = calls;
        self.idle = if moved || news { 0 } else { self.idle + 1 };
        self.idle >= IDLE_TURNS || self.again >= SAME_AGAIN
    }
}
