//! How risky one input is, given what it lands on. Typing and clicking within an attended task are
//! reversible; an input that commits (send, delete, pay, ...) needs a confirmation bound to what it
//! lands on, and credential or payment fields are handed back to the user. What an input lands on
//! is trusted metadata from the accessibility tree or window manager, never page text the model read.
use crate::action::{Button, ElementOp, InputEvent, Risk};
use words::Langs;

pub mod win;
mod words;

/// What the toolkit says about a control besides its label, so the policy can act without
/// knowing the language. Every flag is best effort: a toolkit that exposes nothing reads as false.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Structure {
    /// The toolkit marks it the default (primary) action of its window.
    pub default: bool,
    /// The toolkit hints that it is destructive (a style class or attribute).
    pub destructive: bool,
    /// It sits inside a dialog, alert or file chooser.
    pub in_dialog: bool,
    /// That container is an alert (a question the app wants answered).
    pub alert: bool,
    /// That container has editable fields: its buttons submit a form.
    pub dialog_input: bool,
    /// What is typed into it is run on Enter: a run box or an address bar.
    pub runs_typed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Accessible role such as "push button", "entry", "password text".
    pub role: String,
    /// Accessible name or label.
    pub name: String,
    /// The language the toolkit reports for it (AT-SPI GetLocale, a POSIX or BCP 47 tag); empty
    /// when unknown. The session's locale is read as well.
    pub locale: String,
    pub structure: Structure,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    pub app: String,
    pub title: String,
    /// The message of a dialog in front, empty when there is none.
    pub dialog: String,
    /// The window class, which Windows reports; empty elsewhere.
    pub class: String,
    /// The package family name of a packaged Windows app; empty otherwise.
    pub package: String,
    /// The codes that type R and X in this window's layout, for Win+R and Win+X.
    pub run_keys: Vec<u32>,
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

// English words live here and are always checked; other languages are data (risk/words.toml).
// Don't silently downgrade a localized action or sensitive field that uses an uncased script just
// because its label is not in a table. Only control metadata is checked; this doesn't restrict
// names or text the user wants to type.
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
/// Names of the fields where Enter sends what was written.
const MESSAGE: &[&str] = &[
    "message", "messages", "reply", "comment", "compose", "chat", "dm", "tweet",
];
const MESSAGE_PHRASES: &[&str] = &[
    "say something",
    "what's happening",
    "on your mind",
    "type here",
    "type a",
    "write a",
    "write something",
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
/// English, then the caseless scripts with no table yet: Korean, Hebrew, Thai, Persian.
const CREDENTIAL: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "one-time",
    "비밀번호",
    "인증번호",
    "סיסמה",
    "סיסמא",
    "קוד אימות",
    "รหัสผ่าน",
    "รหัสยืนยัน",
    "رمز عبور",
    "گذرواژه",
    "کلمه عبور",
];
const PAYMENT: &[&str] = &[
    "카드 번호",
    "카드번호",
    "신용카드",
    "유효기간",
    "מספר כרטיס",
    "כרטיס אשראי",
    "หมายเลขบัตร",
    "บัตรเครดิต",
    "شماره کارت",
    "تاریخ انقضا",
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

/// Labels of buttons that only back out; the structural rules do not apply to them.
const DISMISS: &[&str] = &[
    "cancel", "close", "no", "not now", "later", "back", "dismiss",
];

/// Language-free: what the control is and where it sits. A button of an alert, a destructive one,
/// or the default button of a dialog with editable fields (a form submit) commits. When the
/// language is not covered by a table, or the label is not plain ASCII, no word can be trusted, so
/// any default button or button inside a dialog commits. A recognised dismissal never does.
fn structural(e: &Element, langs: &Langs) -> bool {
    let role = e.role.to_ascii_lowercase();
    let s = &e.structure;
    let button = role.contains("button")
        && !["radio", "toggle", "check"]
            .iter()
            .any(|r| role.contains(r));
    let label = e.name.trim().to_lowercase();
    if !button || DISMISS.contains(&label.as_str()) || langs.dismisses(&e.name) {
        return false;
    }
    let untrusted = langs.unknown || e.name.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    s.destructive
        || s.alert
        || (s.default && s.dialog_input)
        || (untrusted && (s.in_dialog || s.default))
}

fn commit_named(e: &Element, langs: &Langs) -> bool {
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
        || words::commit(name)
        || structural(e, langs)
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

/// Whether Enter could submit here at all, whatever the app: a field that navigates (search,
/// address, filter) or a document that takes new lines never does. Ctrl+Enter, which is mostly
/// pressed to send, asks everywhere else.
fn submits(ctx: &Context, langs: &Langs) -> bool {
    ctx.element.as_ref().is_none_or(|e| {
        let role = e.role.to_ascii_lowercase();
        !(role.contains("document")
            || role.contains("terminal")
            || langs.navigates(&e.name)
            || has_word(
                &e.name,
                &["search", "find", "filter", "address", "url", "location"],
            ))
    })
}

/// Whether anything says that Enter in this field sends, pays or deletes. Enter mostly confirms a
/// name or a value, so a field that shows no such sign is not a question: asking there taught
/// people to say yes unread. An unlabelled message box is therefore not caught.
fn commits(ctx: &Context, langs: &Langs) -> bool {
    let named = |text: &str| {
        has_word(text, COMMIT) || has_phrase(text, COMMIT_PHRASES) || words::commit(text)
    };
    ctx.window.as_ref().is_some_and(|w| {
        named(&w.dialog)
            || has_word(&w.title, &["checkout", "payment", "pay", "billing"])
            || has_word(&w.title, MESSAGE)
            || words::pays(&w.title)
    }) || ctx.element.as_ref().is_some_and(|e| {
        e.structure.alert
            || named(&e.name)
            || has_word(&e.name, MESSAGE)
            || has_phrase(&e.name, MESSAGE_PHRASES)
            || words::contains(&e.name, "message")
            // A label nobody here can read may name a message box.
            || (!e.name.trim().is_empty()
                && (langs.unknown || (has_uncased_letters(&e.name) && !langs.known())))
    })
}

pub fn sending(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        (!has_uncased_letters(&e.name)
            && has_word(&e.name, &["send"])
            && !has_word(&e.name, &["money", "funds"]))
            || (words::sends(&e.name) && !words::transfers(&e.name))
    })
}

fn discarding(ctx: &Context, langs: &Langs) -> bool {
    let name = ctx.element.as_ref().map_or("", |e| e.name.as_str());
    if matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "cancel" | "save" | "keep editing"
    ) {
        return false;
    }
    ctx.window.as_ref().is_some_and(|w| {
        // A cancel in the dialog's own language stays free, except in a script the policy always
        // distrusts: there the dialog text alone already makes every button a question.
        if !has_uncased_letters(&w.dialog) && langs.cancels(name) {
            return false;
        }
        has_uncased_letters(&w.dialog)
            || has_phrase(&w.dialog, DISCARD)
            || words::contains(&w.dialog, "discard")
    })
}

fn manual_field(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        let role = e.role.to_ascii_lowercase();
        role.contains("password")
            || (editable(e)
                && (has_phrase(&e.name, CREDENTIAL)
                    || has_phrase(&e.name, PAYMENT)
                    || words::contains(&e.name, "credential")
                    || words::contains(&e.name, "payment")
                    || has_word(&e.name, &["pin", "otp"])))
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

fn key_risk(k: Key, ctx: &Context, langs: &Langs) -> Risk {
    use Risk::*;
    if discarding(ctx, langs) && k != Key::Delete {
        return Irreversible;
    }
    let element = ctx.element.as_ref();
    let hit = match k {
        Key::Enter if element.is_none_or(editable) => submits(ctx, langs) && commits(ctx, langs),
        Key::CtrlEnter if element.is_none_or(editable) => submits(ctx, langs),
        Key::Enter | Key::CtrlEnter | Key::Space => element.is_some_and(|e| commit_named(e, langs)),
        // Outside a text field Delete removes the selection: a file, a mail, a message, a slide.
        Key::Delete => !element.is_some_and(editable),
    };
    if hit { Irreversible } else { Reversible }
}

/// Escape, Tab and cursor keys type nothing into a secret field, so they never hand back.
/// Evdev: Esc 1, Tab 15, Home 102, Up 103, PgUp 104, Left 105, Right 106, End 107, Down 108, PgDn 109.
fn navigation(codes: &[u32]) -> bool {
    matches!(codes.split_last(), Some((1 | 15 | 102..=109, mods)) if mods.iter().all(|m| matches!(m, 42 | 54)))
}

/// Alt+F2 (run a command) and Alt+Space (window menu, launcher on some desktops), evdev codes;
/// on Windows also Win+R and Win+X.
fn launcher(codes: &[u32], ctx: &Context, windows: bool) -> bool {
    let layout = ctx.window.as_ref().map_or(&[][..], |w| &w.run_keys);
    matches!(codes.split_last(), Some((60 | 57, mods)) if mods.iter().any(|m| matches!(m, 56 | 100)))
        || (windows && win::run_chord(codes, layout))
}

/// Typed line breaks and spaces are the Enter and Space keys to whatever has the focus.
fn typed_risk(text: &str, ctx: &Context, langs: &Langs) -> Risk {
    // A tab moves the focus first, so a space or line break right after it presses something that
    // has not been seen. shortcut: only right after the tab; text that tabs to a button, types
    // letters and then a space is not caught, revisit if fields report where Tab leads.
    let blind = text
        .split('\t')
        .skip(1)
        .any(|after| after.starts_with([' ', '\n', '\r']));
    let enter =
        text.contains(['\n', '\r']) && key_risk(Key::Enter, ctx, langs) == Risk::Irreversible;
    let space = text.contains(' ')
        && ctx.element.as_ref().is_some_and(|e| !editable(e))
        && key_risk(Key::Space, ctx, langs) == Risk::Irreversible;
    if blind || enter || space {
        Risk::Irreversible
    } else {
        Risk::Reversible
    }
}

/// Typing here goes to a shell. The window speaks only when no element is reported, except that
/// Windows controls never say "terminal", so there a terminal window is enough.
pub fn in_terminal(ctx: &Context) -> bool {
    terminal_on(ctx, cfg!(windows))
}

fn terminal_on(ctx: &Context, windows: bool) -> bool {
    (windows && ctx.window.as_ref().is_some_and(win::terminal))
        || ctx
            .element
            .as_ref()
            .is_some_and(|e| e.role.eq_ignore_ascii_case("terminal"))
        || (ctx.element.is_none()
            && ctx
                .window
                .as_ref()
                .is_some_and(|w| has_word(&w.app, TERMINALS)))
}

pub fn input_risk(event: &InputEvent, ctx: &Context) -> Risk {
    risk_on(event, ctx, cfg!(windows))
}

/// `input_risk` with the system given, so that any system can test the Windows rules.
fn risk_on(event: &InputEvent, ctx: &Context, windows: bool) -> Risk {
    use InputEvent::*;
    let langs = Langs::of(ctx.element.as_ref().map_or("", |e| e.locale.as_str()));
    let writes = matches!(event, Element(op) if !matches!(op, ElementOp::Reveal));
    if (writes
        || matches!(
            event,
            Click(_) | DoubleClick(_) | Text(_) | Chord(_) | Hold(_)
        ))
        && !matches!(event, Chord(codes) | Hold(codes) if navigation(codes))
        && manual_field(ctx)
    {
        return Risk::Manual;
    }
    let runs_typed = windows && ctx.window.as_ref().is_some_and(win::launcher_window)
        || match &ctx.element {
            Some(element) => element.structure.runs_typed,
            None => windows && ctx.window.as_ref().is_some_and(win::may_run_typed),
        };
    // In the Start menu, a run box or an address bar, moving about and Escape run nothing.
    let moving = matches!(event, Chord(codes) | Hold(codes) if navigation(codes));
    if (runs_typed && !moving || terminal_on(ctx, windows))
        && matches!(
            event,
            Text(_) | Chord(_) | Hold(_) | Element(ElementOp::Replace(_))
        )
        && !matches!(event, Chord(codes) | Hold(codes) if launcher(codes, ctx, windows))
    {
        return Risk::Irreversible;
    }
    if matches!(event, Chord(codes) | Hold(codes) if launcher(codes, ctx, windows)) {
        return Risk::Forbidden;
    }
    match event {
        Move { .. } | Scroll { .. } | Drag { .. } => Risk::Reversible,
        Click(_) | DoubleClick(_) => {
            if discarding(ctx, &langs)
                || ctx
                    .element
                    .as_ref()
                    .is_some_and(|e| commit_named(e, &langs))
            {
                Risk::Irreversible
            } else {
                Risk::Reversible
            }
        }
        Text(t) => typed_risk(&t.text, ctx, &langs),
        // A new value with a line break may submit, like typing one.
        Element(ElementOp::Replace(t)) if t.text.contains(['\n', '\r']) => {
            key_risk(Key::Enter, ctx, &langs)
        }
        // Selecting is a click on the thing selected; a chosen item is judged by its own name.
        Element(ElementOp::Select) => risk_on(&Click(Button::Left), ctx, windows),
        Element(ElementOp::Choose(item)) => {
            let mut chosen = ctx.clone();
            if let Some(e) = &mut chosen.element {
                e.name.clone_from(&item.text);
                e.role = "menu item".into();
            }
            risk_on(&Click(Button::Left), &chosen, windows)
        }
        Element(_) => Risk::Reversible,
        Chord(codes) | Hold(codes) => {
            key(codes).map_or(Risk::Reversible, |k| key_risk(k, ctx, &langs))
        }
    }
}

#[cfg(test)]
mod tests;
