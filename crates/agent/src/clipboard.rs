//! Only text crosses the pipe. Clipboard contents never become command arguments.

#[cfg(target_os = "linux")]
pub use crate::linux::clipboard::access;

/// A long page is about this much text; the rest is cut, not refused.
pub(crate) const MAX_READ: usize = 16 * 1024;

/// The text, or its start when it is longer than `MAX_READ`, cut between two characters.
pub(crate) fn shown(mut bytes: Vec<u8>) -> String {
    if bytes.len() <= MAX_READ {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    bytes.truncate(MAX_READ);
    let whole = bytes.utf8_chunks().next().map_or("", |c| c.valid());
    format!("{whole}\n[Cut here: the clipboard holds more. Copy a smaller part to read the rest.]")
}

#[test]
fn long_text_is_cut_between_characters_not_refused() {
    assert_eq!(shown("خلدون".into()), "خلدون");
    // Two bytes a letter after one of one byte: the limit falls inside a letter.
    let long = shown(format!("a{}", "خ".repeat(MAX_READ)).into_bytes());
    assert!(long.starts_with("aخ") && long.contains("خ\n[Cut here"));
    assert!(!long.contains('\u{fffd}'));
}
