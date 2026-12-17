//! Typing: key events whenever the keymap can produce the text exactly. Text it cannot produce is
//! refused, never approximated or pasted.
use crate::keymap::{Active, Keymap, Step};
use std::io;

/// Type text under the active layout, resolved now. send injects key steps.
pub fn type_text(
    keymap: &Keymap,
    active: Active,
    text: &str,
    send: &mut dyn FnMut(&[Step]) -> io::Result<()>,
) -> io::Result<()> {
    send(&keymap.plan(text, active)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> (io::Result<()>, usize) {
        let keymap = Keymap::from_names("evdev", "pc105", "us", "", "").unwrap();
        let active = Active {
            switch_group: true,
            ..Default::default()
        };
        let mut sent = 0;
        let r = type_text(&keymap, active, text, &mut |_| {
            sent += 1;
            Ok(())
        });
        (r, sent)
    }

    #[test]
    fn typeable_text_is_sent_once() {
        let (r, sent) = run("hello");
        r.unwrap();
        assert_eq!(sent, 1);
    }

    #[test]
    fn text_the_keymap_cannot_type_is_an_error_not_wrong_text() {
        let (r, sent) = run("日本");
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(sent, 0);
    }
}
