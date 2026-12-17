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

/// Lowercase, Arabic letter variants folded and diacritics removed, so one list covers spellings.
fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{064B}'..='\u{065F}' | '\u{0640}'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn words(s: &str) -> Vec<String> {
    let folded = fold(s);
    let mut out: Vec<String> = vec![];
    for w in folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        // The Arabic article is a prefix: "الدفع" is "دفع".
        out.push(
            w.strip_prefix("ال")
                .filter(|r| r.chars().count() > 2)
                .unwrap_or(w)
                .into(),
        );
    }
    out
}

fn has_word(text: &str, list: &[&str]) -> bool {
    let found = words(text);
    list.iter().any(|w| found.iter().any(|f| f == w))
}

fn has_phrase(text: &str, list: &[&str]) -> bool {
    let folded = fold(text);
    list.iter().any(|p| folded.contains(&fold(p)))
}

const COMMIT: &[&str] = &[
    "send",
    "post",
    "publish",
    "submit",
    "delete",
    "buy",
    "pay",
    "purchase",
    "checkout",
    "ارسال",
    "ارسل",
    "انشر",
    "نشر",
    "حذف",
    "احذف",
    "شراء",
    "اشتر",
    "اشتري",
    "دفع",
    "ادفع",
    "ادفعي",
];
const COMMIT_PHRASES: &[&str] = &[
    "place order",
    "confirm order",
    "تاكيد الطلب",
    "اتمام الشراء",
];
const COMPOSE: &[&str] = &[
    "message",
    "chat",
    "compose",
    "reply",
    "comment",
    "messenger",
    "whatsapp",
    "telegram",
    "signal",
    "slack",
    "discord",
    "thunderbird",
    "رساله",
    "محادثه",
    "تعليق",
    "رد",
    "واتساب",
    "تيليجرام",
    "اكتب",
];
const FILE_MANAGERS: &[&str] = &[
    "nautilus",
    "files",
    "dolphin",
    "thunar",
    "nemo",
    "caja",
    "pcmanfm",
    "ملفات",
];
const DISCARD: &[&str] = &[
    "discard",
    "unsaved",
    "without saving",
    "don't save",
    "lose your changes",
    "will be lost",
    "تجاهل",
    "غير محفوظ",
    "بدون حفظ",
    "سيتم فقدان",
    "فقدان التغييرات",
];
const CREDENTIAL: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "one-time",
    "otp",
    "كلمه المرور",
    "كلمه السر",
    "رمز التحقق",
    "الرقم السري",
];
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
    "رقم البطاقه",
    "بطاقه الائتمان",
    "بطاقه الدفع",
    "رمز الامان",
    "تاريخ الانتهاء",
];

fn editable(e: &Element) -> bool {
    let role = fold(&e.role);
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
    !editable(e) && (has_word(&e.name, COMMIT) || has_phrase(&e.name, COMMIT_PHRASES))
}

fn composing(ctx: &Context) -> bool {
    let window = ctx
        .window
        .as_ref()
        .is_some_and(|w| has_word(&format!("{} {}", w.app, w.title), COMPOSE));
    window
        || ctx
            .element
            .as_ref()
            .is_some_and(|e| has_word(&e.name, COMPOSE))
}

fn file_manager(ctx: &Context) -> bool {
    ctx.window
        .as_ref()
        .is_some_and(|w| has_word(&w.app, FILE_MANAGERS))
}

fn discarding(ctx: &Context) -> bool {
    ctx.window
        .as_ref()
        .is_some_and(|w| has_phrase(&w.dialog, DISCARD))
}

fn manual_field(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        fold(&e.role).contains("password")
            || (editable(e)
                && (has_phrase(&e.name, CREDENTIAL)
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
    let Some(e) = &ctx.element else {
        // Nothing known about the target: a key that can commit must be confirmed.
        return if k == Key::Space {
            Reversible
        } else {
            Irreversible
        };
    };
    let hit = match k {
        Key::Enter | Key::CtrlEnter if editable(e) => composing(ctx),
        Key::Enter | Key::CtrlEnter | Key::Space => commit_named(e),
        Key::Delete => !editable(e) && file_manager(ctx),
    };
    if hit { Irreversible } else { Reversible }
}

pub fn input_risk(event: &InputEvent, ctx: &Context) -> Risk {
    use InputEvent::*;
    if matches!(event, Click(_) | DoubleClick(_) | Text(_) | Chord(_)) && manual_field(ctx) {
        return Risk::Manual;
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
