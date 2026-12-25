//! How typed text is paced and judged, as plain logic over what the field reads back.

use std::time::Duration;

/// Between two characters typed into a field that cannot be read back. Measured with `tests/windows_input.rs` on
/// Windows Server 2025: of 30 times 500 mixed characters none was lost at 2 ms in a test window, Notepad, Edge,
/// Windows Terminal or the classic console, nor of 5 times 500 at 0 or 1 ms. It stays at 2 ms as room for the
/// Windows 11 apps that are reported to drop characters and could not be measured.
pub const PAUSE: Duration = Duration::from_millis(2);
/// Characters sent at once into a field that can be read back; the next go when these have arrived.
pub const GROUP: usize = 32;

/// What a field shows of the text typed into it so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    Complete,
    /// The field holds something else of at least that length: the application rewrote it.
    Changed,
    /// Characters are missing, about this many.
    Short(usize),
    /// The field is as it was.
    Nothing,
}

impl Arrival {
    /// Whether the application seems to have rewritten what it got, as autocorrect does ("(c)" to "©"), rather
    /// than lost it. `typed` is how many characters were sent.
    pub fn rewritten(self, typed: usize) -> bool {
        match self {
            Self::Changed => true,
            // A replacement or two take a few characters; something of the text must be there.
            Self::Short(missing) => missing <= 3 + typed / 16 && missing < typed,
            Self::Complete | Self::Nothing => false,
        }
    }
}

/// `before` and `now` are the field's content, `typed` what was sent since `before`. White space is left
/// out of the comparison: editors indent by themselves and write line ends their own way.
pub fn arrival(before: &str, now: &str, typed: &str) -> Arrival {
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (old, new, typed) = (squash(before), squash(now), squash(typed));
    if typed.is_empty() || (new.contains(&typed) && now != before) {
        return Arrival::Complete;
    }
    if now == before {
        return Arrival::Nothing;
    }
    let gained = new.chars().count().saturating_sub(old.chars().count());
    match typed.chars().count().saturating_sub(gained) {
        0 => Arrival::Changed,
        missing => Arrival::Short(missing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_field_shows_is_judged_against_what_was_sent() {
        use Arrival::*;
        assert_eq!(arrival("", "héllo 🙂", "héllo 🙂"), Complete);
        assert_eq!(arrival("ab", "ahib", "hi"), Complete, "typed in the middle");
        assert_eq!(
            arrival("selected", "new", "new"),
            Complete,
            "over a selection"
        );
        assert_eq!(arrival("", "if x:\r\n    y", "if x:\ny"), Complete);
        assert_eq!(arrival("", "helo", "hello"), Short(1));
        assert_eq!(arrival("abc", "abc", "d"), Nothing);
        assert_eq!(arrival("abc", "abc", "abc"), Nothing, "it was there before");
        assert_eq!(arrival("", "(555) 123", "555123"), Changed);
        assert_eq!(arrival("abc", "abc", " "), Complete);
    }

    #[test]
    fn a_rewrite_is_told_from_lost_text() {
        use Arrival::*;
        assert!(arrival("", "© 2026", "(c) 2026").rewritten(8));
        assert!(arrival("", "©", "(c)").rewritten(3));
        assert!(arrival("", "Hello", "hello").rewritten(5));
        assert!(!arrival("", "abc", &"x".repeat(32)).rewritten(32));
        assert!(!Short(3).rewritten(3), "nothing of it is there");
        assert!(!Short(6).rewritten(32));
        assert!(!Nothing.rewritten(5) && !Complete.rewritten(5));
    }
}
