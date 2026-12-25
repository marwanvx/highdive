//! How typed text is paced and judged, as plain logic over what the field reads back.

use std::time::Duration;

/// Between two characters typed into a field that cannot be read back. Chosen from the measurement in
/// `tests/windows_input.rs`.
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
}
