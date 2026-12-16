//! Typing: key events whenever the keymap can produce the text exactly, otherwise a clipboard paste
//! for ordinary text only. Sensitive text is never pasted.
use crate::keymap::{Active, Keymap, Modifier, Step};
use highdive_core::action::Text;
use std::io;

pub trait Clipboard {
    /// The user's clipboard text, None when empty. Err when the content cannot be read back, so
    /// it could not be restored.
    fn read(&mut self) -> io::Result<Option<String>>;
    fn write(&mut self, text: Option<&str>) -> io::Result<()>;
    /// Changes whenever any client takes ownership of the selection.
    fn owner(&mut self) -> io::Result<u64>;
}

/// Put text on the clipboard, paste, and give the user's content back, but only while our text is
/// still the selection: a value the user copied meanwhile is never overwritten.
fn paste(
    clip: &mut dyn Clipboard,
    text: &str,
    send_paste: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let before = clip.read()?;
    clip.write(Some(text))?;
    let ours = clip.owner()?;
    let pasted = send_paste();
    // shortcut: the owner check and the restore are not atomic, a copy in between is lost.
    if clip.owner()? == ours {
        clip.write(before.as_deref())?;
    }
    pasted
}

/// Type text under the active layout, resolved now. send injects key steps.
pub fn type_text(
    keymap: &Keymap,
    active: Active,
    text: &Text,
    clipboard: Option<&mut dyn Clipboard>,
    send: &mut dyn FnMut(&[Step]) -> io::Result<()>,
) -> io::Result<()> {
    let why = match keymap.plan(&text.text, active) {
        Ok(steps) => return send(&steps),
        Err(e) if e.kind() == io::ErrorKind::Unsupported => e,
        Err(e) => return Err(e),
    };
    if text.sensitive {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("sensitive text is never pasted: {why}"),
        ));
    }
    let clip = clipboard.ok_or(why)?;
    let keys = keymap.shortcut(&[Modifier::Ctrl], 'v', active)?;
    let key = |code, down| Step::Key { code, down };
    let steps: Vec<Step> = keys
        .iter()
        .map(|&c| key(c, true))
        .chain(keys.iter().rev().map(|&c| key(c, false)))
        .collect();
    paste(clip, &text.text, || send(&steps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct State {
        value: Option<String>,
        owner: u64,
        unreadable: bool,
        writes: usize,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<State>>);

    impl Fake {
        fn user_copies(&self, value: &str) {
            let mut s = self.0.borrow_mut();
            s.value = Some(value.into());
            s.owner += 1;
        }
    }

    impl Clipboard for Fake {
        fn read(&mut self) -> io::Result<Option<String>> {
            let s = self.0.borrow();
            if s.unreadable {
                Err(io::ErrorKind::InvalidData.into())
            } else {
                Ok(s.value.clone())
            }
        }
        fn write(&mut self, text: Option<&str>) -> io::Result<()> {
            let mut s = self.0.borrow_mut();
            s.value = text.map(Into::into);
            s.owner += 1;
            s.writes += 1;
            Ok(())
        }
        fn owner(&mut self) -> io::Result<u64> {
            Ok(self.0.borrow().owner)
        }
    }

    fn text(t: &str, sensitive: bool) -> Text {
        Text {
            text: t.into(),
            sensitive,
        }
    }

    fn run(
        t: &Text,
        clip: &Fake,
        mut on_send: impl FnMut(&[Step]),
    ) -> (io::Result<()>, Vec<Vec<Step>>) {
        let keymap = Keymap::from_names("evdev", "pc105", "us", "", "").unwrap();
        let active = Active {
            switch_group: true,
            ..Default::default()
        };
        let mut sent = vec![];
        let mut c = clip.clone();
        let r = type_text(&keymap, active, t, Some(&mut c), &mut |s| {
            sent.push(s.to_vec());
            on_send(s);
            Ok(())
        });
        (r, sent)
    }

    #[test]
    fn typeable_text_never_touches_the_clipboard() {
        let clip = Fake::default();
        clip.user_copies("mine");
        for sensitive in [false, true] {
            let (r, sent) = run(&text("hello", sensitive), &clip, |_| {});
            r.unwrap();
            assert_eq!(sent.len(), 1);
        }
        assert_eq!(clip.0.borrow().writes, 0);
    }

    #[test]
    fn sensitive_text_is_refused_not_pasted() {
        let clip = Fake::default();
        let (r, sent) = run(&text("пароль", true), &clip, |_| {});
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(sent.is_empty());
        assert_eq!(clip.0.borrow().writes, 0);
    }

    #[test]
    fn fallback_pastes_then_restores_the_users_clipboard() {
        let clip = Fake::default();
        clip.user_copies("mine");
        let during = RefCell::new(None);
        let (r, sent) = run(&text("日本", false), &clip, |_| {
            *during.borrow_mut() = clip.0.borrow().value.clone()
        });
        r.unwrap();
        assert_eq!(during.into_inner().as_deref(), Some("日本"));
        // Ctrl down, V down, V up, Ctrl up.
        assert_eq!(sent[0].len(), 4);
        assert_eq!(clip.0.borrow().value.as_deref(), Some("mine"));
        // An empty clipboard is restored to empty.
        let empty = Fake::default();
        run(&text("日本", false), &empty, |_| {}).0.unwrap();
        assert_eq!(empty.0.borrow().value, None);
    }

    #[test]
    fn never_overwrites_a_value_copied_meanwhile() {
        let clip = Fake::default();
        clip.user_copies("old");
        let (r, _) = run(&text("日本", false), &clip, |_| {
            clip.user_copies("copied during paste")
        });
        r.unwrap();
        assert_eq!(
            clip.0.borrow().value.as_deref(),
            Some("copied during paste")
        );
    }

    #[test]
    fn unrestorable_clipboard_blocks_the_fallback() {
        let clip = Fake::default();
        clip.0.borrow_mut().unreadable = true;
        let (r, sent) = run(&text("日本", false), &clip, |_| {});
        assert!(r.is_err());
        assert!(sent.is_empty());
        assert_eq!(clip.0.borrow().writes, 0);
    }

    #[test]
    fn no_clipboard_means_an_error_not_wrong_text() {
        let keymap = Keymap::from_names("evdev", "pc105", "us", "", "").unwrap();
        let r = type_text(
            &keymap,
            Active::default(),
            &text("日本", false),
            None,
            &mut |_| Ok(()),
        );
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Unsupported);
    }
}
