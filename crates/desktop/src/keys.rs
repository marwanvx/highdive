//! Key logic the same on every system: key names and the double Escape.
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
pub use crate::linux::keys::{Injected, Keys, Press, unavailable, watch, watch_presses};

/// The XKB names of ASCII punctuation, so a key named by its symbol means the same everywhere.
const NAMES: [(&str, char); 35] = [
    ("space", ' '),
    ("exclam", '!'),
    ("quotedbl", '"'),
    ("numbersign", '#'),
    ("dollar", '$'),
    ("percent", '%'),
    ("ampersand", '&'),
    ("apostrophe", '\''),
    ("quoteright", '\''),
    ("parenleft", '('),
    ("parenright", ')'),
    ("asterisk", '*'),
    ("plus", '+'),
    ("comma", ','),
    ("minus", '-'),
    ("period", '.'),
    ("slash", '/'),
    ("colon", ':'),
    ("semicolon", ';'),
    ("less", '<'),
    ("equal", '='),
    ("greater", '>'),
    ("question", '?'),
    ("at", '@'),
    ("bracketleft", '['),
    ("backslash", '\\'),
    ("bracketright", ']'),
    ("asciicircum", '^'),
    ("underscore", '_'),
    ("grave", '`'),
    ("quoteleft", '`'),
    ("braceleft", '{'),
    ("bar", '|'),
    ("braceright", '}'),
    ("asciitilde", '~'),
];

/// The character a standard XKB key name stands for, e.g. `slash` or `bracketleft`.
pub fn key_char(name: &str) -> Option<char> {
    let ascii = NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
    let found = ascii.map(|&(_, c)| c);
    // shortcut: names beyond ASCII punctuation need xkbcommon; extend the table if another system needs one.
    #[cfg(target_os = "linux")]
    let found = found.or_else(|| crate::linux::keymap::named_char(name));
    found
}

/// Spots two Escape presses within `window`. Any other key in between breaks the pair.
pub struct EscapeTwice {
    window: Duration,
    last: Option<Instant>,
}

impl EscapeTwice {
    pub fn new(window: Duration) -> Self {
        Self { window, last: None }
    }

    /// `press`, with the window asked at each Escape; `None` switches the shortcut off.
    pub fn press_if_on(
        &mut self,
        escape: bool,
        at: Instant,
        window: &impl Fn() -> Option<Duration>,
    ) -> bool {
        // Only Escape needs the setting; other keys must not read it.
        if !escape {
            return self.press(false, at);
        }
        let Some(window) = window() else {
            self.last = None;
            return false;
        };
        self.window = window;
        self.press(true, at)
    }

    /// True on the second press.
    pub fn press(&mut self, escape: bool, at: Instant) -> bool {
        if !escape {
            self.last = None;
            return false;
        }
        match self.last.take() {
            Some(first) if at.saturating_duration_since(first) <= self.window => true,
            _ => {
                self.last = Some(at);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_key_names_stand_for_their_characters() {
        assert_eq!(key_char("slash"), Some('/'));
        assert_eq!(key_char("bracketleft"), Some('['));
        assert_eq!(key_char("PERIOD"), Some('.'));
        assert_eq!(key_char("Return"), None);
        assert_eq!(key_char("no_such_key"), None);
    }

    #[test]
    fn every_ascii_punctuation_mark_has_the_name_xkb_gives_it() {
        for c in (' '..='~').filter(|c| !c.is_ascii_alphanumeric()) {
            assert!(NAMES.iter().any(|&(_, named)| named == c), "{c:?}");
        }
        #[cfg(target_os = "linux")]
        for (name, c) in NAMES {
            assert_eq!(crate::linux::keymap::named_char(name), Some(c), "{name}");
        }
    }

    #[test]
    fn two_presses_inside_the_window_stop_and_one_does_not() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut d = EscapeTwice::new(Duration::from_millis(600));
        assert!(!d.press(true, at(0)), "a single Escape closes a menu");
        assert!(d.press(true, at(599)));
        assert!(!d.press(true, at(700)), "the pair was used up");
        assert!(!d.press(true, at(1301)), "too slow");
        assert!(d.press(true, at(1500)));
        assert!(!d.press(true, at(2000)));
        assert!(!d.press(false, at(2100)), "another key breaks the pair");
        assert!(!d.press(true, at(2200)));
    }
}
