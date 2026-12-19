//! How risky one input is, given what it lands on. Typing and clicking within an attended task are
//! reversible; an input that commits (send, delete, pay, ...) needs a confirmation bound to what it
//! lands on, and credential or payment fields are handed back to the user. What an input lands on
//! is trusted metadata from the accessibility tree or window manager, never page text the model read.
use crate::action::{InputEvent, Risk};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Accessible role such as "push button", "entry", "password text".
    pub role: String,
    /// Accessible name or label.
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    pub app: String,
    pub title: String,
    /// The message of a dialog in front, empty when there is none.
    pub dialog: String,
}

/// Missing window identity blocks input. Missing element metadata requires care with commit-like keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub element: Option<Element>,
    pub window: Option<Window>,
}

impl Context {
    /// A window identified by the compositor, even when accessibility metadata is absent.
    pub fn focused(id: u64) -> Self {
        Self {
            window: Some(Window {
                id,
                ..Default::default()
            }),
            element: None,
        }
    }
}

fn has_word(text: &str, list: &[&str]) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| {
        list.iter()
            .any(|candidate| word.eq_ignore_ascii_case(candidate))
    })
}

fn has_phrase(text: &str, list: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    list.iter().any(|phrase| lower.contains(phrase))
}

// The policy vocabulary is English. Don't silently downgrade a localized action or sensitive
// field that uses an uncased script just because its label is no longer in a translation table.
// Only control metadata is checked; this doesn't restrict names or text the user wants to type.
fn has_uncased_letters(label: &str) -> bool {
    label
        .chars()
        .any(|c| c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase())
}

const COMMIT: &[&str] = &[
    "overwrite",
    "install",
    "discard",
    "send",
    "post",
    "publish",
    "submit",
    "delete",
    "buy",
    "pay",
    "purchase",
    "checkout",
];
const COMMIT_PHRASES: &[&str] = &[
    "replace file",
    "replace all files",
    "remove message",
    "remove email",
    "empty trash",
    "move to bin",
    "erase data",
    "delete account",
    "replace existing",
    "move to trash",
    "delete permanently",
    "remove account",
    "transfer money",
    "transfer funds",
    "send money",
    "confirm transfer",
    "bank transfer",
    "run script",
    "run program",
    "execute file",
    "run executable",
    "place order",
    "confirm order",
];
/// Window app ids of terminals; typing into one is shell access.
const TERMINALS: &[&str] = &[
    "terminal",
    "konsole",
    "xterm",
    "alacritty",
    "kitty",
    "wezterm",
    "ptyxis",
    "ghostty",
    "foot",
    "console",
    "kgx",
    "tilix",
    "terminator",
    "guake",
    "yakuake",
    "lxterminal",
    "qterminal",
    "st",
    "rxvt",
    "urxvt",
    "rio",
];
const DISCARD: &[&str] = &[
    "discard",
    "unsaved",
    "without saving",
    "don't save",
    "lose your changes",
    "will be lost",
];
const CREDENTIAL: &[&str] = &["password", "passcode", "passphrase", "one-time", "otp"];
const PAYMENT: &[&str] = &[
    "card number",
    "credit card",
    "debit card",
    "cvv",
    "cvc",
    "security code",
    "expiry",
    "expiration",
    "iban",
];

fn editable(e: &Element) -> bool {
    let role = e.role.to_ascii_lowercase();
    role == "text"
        || [
            "entry",
            "edit",
            "input",
            "textbox",
            "text box",
            "text field",
            "password",
            "document",
            "terminal",
        ]
        .iter()
        .any(|r| role.contains(r))
}

fn commit_named(e: &Element) -> bool {
    if editable(e)
        || matches!(
            e.role.to_ascii_lowercase().as_str(),
            "list item" | "listitem" | "treeitem" | "table cell" | "icon" | "label"
        )
    {
        return false;
    }
    let name = &e.name;
    let label = name.trim().to_ascii_lowercase();
    if [
        "view post",
        "edit post",
        "new post",
        "open post",
        "post details",
        "send options",
        "send settings",
        "install instructions",
    ]
    .contains(&label.as_str())
    {
        return false;
    }
    has_uncased_letters(name)
        || has_word(name, COMMIT)
        || has_phrase(name, COMMIT_PHRASES)
        || matches!(label.as_str(), "replace" | "transfer" | "run anyway")
        || (has_word(
            name,
            &[
                "change", "reset", "save", "edit", "update", "disable", "enable", "manage",
            ],
        ) && has_phrase(
            name,
            &[
                "password",
                "security",
                "account",
                "two-factor",
                "two factor",
                "2-step",
                "2fa",
            ],
        ))
}

/// Enter in a field commits what was typed in it (a chat message, a comment, a form), whatever
/// the app: only a field that navigates (search, address, filter) or a document that takes new
/// lines is safe. An unknown field counts as one that commits; a wrong guess costs one question.
fn submits(ctx: &Context) -> bool {
    ctx.element.as_ref().is_none_or(|e| {
        let role = e.role.to_ascii_lowercase();
        !(role.contains("document")
            || role.contains("terminal")
            || has_word(
                &e.name,
                &["search", "find", "filter", "address", "url", "location"],
            ))
    })
}

pub fn sending(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        !has_uncased_letters(&e.name)
            && has_word(&e.name, &["send"])
            && !has_word(&e.name, &["money", "funds"])
    })
}

fn discarding(ctx: &Context) -> bool {
    if ctx.element.as_ref().is_some_and(|e| {
        matches!(
            e.name.trim().to_ascii_lowercase().as_str(),
            "cancel" | "save" | "keep editing"
        )
    }) {
        return false;
    }
    ctx.window
        .as_ref()
        .is_some_and(|w| has_uncased_letters(&w.dialog) || has_phrase(&w.dialog, DISCARD))
}

fn manual_field(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        let role = e.role.to_ascii_lowercase();
        // Document names are user data, not field labels; terminals have their own policy.
        let field_label = !matches!(role.as_str(), "document" | "document text" | "terminal");
        role.contains("password")
            || (editable(e)
                && ((field_label && has_uncased_letters(&e.name))
                    || has_phrase(&e.name, CREDENTIAL)
                    || has_phrase(&e.name, PAYMENT)
                    || has_word(&e.name, &["pin"])))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Enter,
    CtrlEnter,
    Space,
    Delete,
}

/// Evdev: Enter 28, keypad Enter 96, Space 57, Delete 111, Ctrl 29/97, Shift 42/54.
fn key(codes: &[u32]) -> Option<Key> {
    let (last, mods) = codes.split_last()?;
    let ctrl = matches!(mods, [29 | 97]);
    let shift = matches!(mods, [42 | 54]);
    match last {
        28 | 96 if mods.is_empty() => Some(Key::Enter),
        28 | 96 if ctrl => Some(Key::CtrlEnter),
        57 if mods.is_empty() => Some(Key::Space),
        111 if mods.is_empty() || shift => Some(Key::Delete),
        _ => None,
    }
}

fn key_risk(k: Key, ctx: &Context) -> Risk {
    use Risk::*;
    if discarding(ctx) && k != Key::Delete {
        return Irreversible;
    }
    let element = ctx.element.as_ref();
    let hit = match k {
        Key::Enter | Key::CtrlEnter if element.is_none_or(editable) => submits(ctx),
        Key::Enter | Key::CtrlEnter | Key::Space => element.is_some_and(commit_named),
        // Outside a text field Delete removes the selection: a file, a mail, a message, a slide.
        Key::Delete => !element.is_some_and(editable),
    };
    if hit { Irreversible } else { Reversible }
}

/// Alt+F2 (run a command) and Alt+Space (window menu, launcher on some desktops), evdev codes.
fn launcher(codes: &[u32]) -> bool {
    matches!(codes.split_last(), Some((60 | 57, mods)) if mods.iter().any(|m| matches!(m, 56 | 100)))
}

pub fn input_risk(event: &InputEvent, ctx: &Context) -> Risk {
    use InputEvent::*;
    if matches!(event, Click(_) | DoubleClick(_) | Text(_) | Chord(_)) && manual_field(ctx) {
        return Risk::Manual;
    }
    let terminal = ctx
        .element
        .as_ref()
        .is_some_and(|e| e.role.eq_ignore_ascii_case("terminal"))
        || (ctx.element.is_none()
            && ctx
                .window
                .as_ref()
                .is_some_and(|w| has_word(&w.app, TERMINALS)));
    if terminal && matches!(event, Text(_) | Chord(_)) {
        return Risk::Forbidden;
    }
    if matches!(event, Chord(codes) if launcher(codes)) {
        return Risk::Forbidden;
    }
    match event {
        Move { .. } | Scroll { .. } | Drag { .. } => Risk::Reversible,
        Click(_) | DoubleClick(_) => {
            if discarding(ctx) || ctx.element.as_ref().is_some_and(commit_named) {
                Risk::Irreversible
            } else {
                Risk::Reversible
            }
        }
        Text(t) if t.text.contains(['\n', '\r']) => key_risk(Key::Enter, ctx),
        Text(_) => Risk::Reversible,
        Chord(codes) => key(codes).map_or(Risk::Reversible, |k| key_risk(k, ctx)),
    }
}

#[cfg(test)]
mod tests;
