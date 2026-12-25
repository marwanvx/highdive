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

/// The PC scan code of an evdev key code, and whether it takes the extended prefix. Up to 88 the two are the same;
/// the keys added to the keyboard later have an extended code.
pub fn scan_code(code: u32) -> Option<(u16, bool)> {
    let extended = match code {
        1..=68 | 70..=83 | 86..=88 => return Some((code as u16, false)),
        69 => 0x45,  // Num Lock: without the prefix its code is Pause
        96 => 0x1c,  // keypad Enter
        97 => 0x1d,  // right Ctrl
        98 => 0x35,  // keypad /
        99 => 0x37,  // Print Screen
        100 => 0x38, // right Alt
        102 => 0x47, // Home
        103 => 0x48, // Up
        104 => 0x49, // Page Up
        105 => 0x4b, // Left
        106 => 0x4d, // Right
        107 => 0x4f, // End
        108 => 0x50, // Down
        109 => 0x51, // Page Down
        110 => 0x52, // Insert
        111 => 0x53, // Delete
        125 => 0x5b, // left Windows key
        126 => 0x5c, // right Windows key
        127 => 0x5d, // Menu
        _ => return None,
    };
    Some((extended, true))
}

/// The evdev key of a PC scan code, the other way round from [`scan_code`].
pub fn evdev(scan: u16, extended: bool) -> Option<u32> {
    (1..128).find(|&code| scan_code(code) == Some((scan, extended)))
}

/// A global shortcut as the settings write it, e.g. `Super+Alt+Space`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows or Super key.
    pub logo: bool,
    pub key: ShortcutKey,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShortcutKey {
    #[default]
    Space,
    Enter,
    Escape,
    Tab,
    Function(u8),
    /// The key that types this character.
    Char(char),
}

impl Shortcut {
    /// None for a name no key has.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let name = parts.pop()?.to_ascii_lowercase();
        let mut shortcut = Self::default();
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => shortcut.ctrl = true,
                "alt" => shortcut.alt = true,
                "shift" => shortcut.shift = true,
                "super" | "meta" | "win" | "logo" => shortcut.logo = true,
                _ => return None,
            }
        }
        let mut chars = name.chars();
        shortcut.key = match name.as_str() {
            "space" => ShortcutKey::Space,
            "return" | "enter" => ShortcutKey::Enter,
            "esc" | "escape" => ShortcutKey::Escape,
            "tab" => ShortcutKey::Tab,
            _ => match (chars.next()?, chars.as_str()) {
                ('f', number) if !number.is_empty() => {
                    ShortcutKey::Function(number.parse().ok().filter(|n| (1..=24).contains(n))?)
                }
                (c, "") => ShortcutKey::Char(c),
                _ => ShortcutKey::Char(key_char(&name)?),
            },
        };
        Some(shortcut)
    }
}

/// One key stroke of typed text, where a system takes characters directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    /// An evdev key: line breaks and tabs are keys to applications, not characters.
    Key(u32),
    /// One UTF-16 code unit.
    Unit(u16),
}

/// None for text with other control characters, which no key types.
pub fn strokes(text: &str) -> Option<Vec<Stroke>> {
    let mut strokes = Vec::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => strokes.push(Stroke::Key(28)),
            '\t' => strokes.push(Stroke::Key(15)),
            c if c.is_control() => return None,
            c => strokes.extend(c.encode_utf16(&mut [0; 2]).iter().map(|&u| Stroke::Unit(u))),
        }
    }
    Some(strokes)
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
    fn keys_added_later_take_the_extended_scan_code() {
        assert_eq!(scan_code(30), Some((0x1e, false)));
        assert_eq!(scan_code(88), Some((0x58, false)));
        assert_eq!(scan_code(105), Some((0x4b, true)), "Left, not keypad 4");
        assert_eq!(scan_code(97), Some((0x1d, true)), "right Ctrl");
        assert_eq!(scan_code(69), Some((0x45, true)), "Num Lock, not Pause");
        for code in (1..128).filter(|&code| scan_code(code).is_some()) {
            let (scan, extended) = scan_code(code).unwrap();
            assert_eq!(evdev(scan, extended), Some(code));
        }
        assert_eq!(scan_code(0), None);
        assert_eq!(scan_code(84), None);
        assert_eq!(scan_code(200), None);
    }

    #[test]
    fn shortcuts_are_read_as_the_settings_write_them() {
        let talk = Shortcut::parse("Super+Alt+Space").unwrap();
        assert!(talk.logo && talk.alt && !talk.ctrl && !talk.shift);
        assert_eq!(talk.key, ShortcutKey::Space);
        let key = |text| Shortcut::parse(text).map(|s| s.key);
        assert_eq!(key("F9"), Some(ShortcutKey::Function(9)));
        assert_eq!(key("Ctrl+f"), Some(ShortcutKey::Char('f')));
        assert_eq!(key("Ctrl+slash"), Some(ShortcutKey::Char('/')));
        assert_eq!(key("Ctrl+Alt+Return"), Some(ShortcutKey::Enter));
        assert_eq!(key("F25"), None);
        assert_eq!(key("Hyper+a"), None);
        assert_eq!(key("Ctrl+"), None);
    }

    #[test]
    fn text_becomes_characters_and_the_two_keys() {
        use Stroke::{Key, Unit};
        assert_eq!(
            strokes("a\n\t\u{1f642}"),
            Some(vec![Unit(97), Key(28), Key(15), Unit(0xd83d), Unit(0xde42)])
        );
        assert_eq!(strokes("a\u{7}"), None);
        assert_eq!(strokes("a\r"), None);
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
