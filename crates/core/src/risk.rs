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
    "overwrite",
    "install",
    "discard",
    "تثبيت",
    "ثبت",
    "استبدال",
    "تقديم",
    "قدم",
    "مسح",
    "ازاله",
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
    "replace file",
    "replace all files",
    "remove message",
    "remove email",
    "empty trash",
    "move to bin",
    "erase data",
    "delete account",
    "حذف الحساب",
    "الكتابه فوق",
    "نقل الي المهملات",
    "تحويل اموال",
    "تحويل نقود",
    "تحويل مالي",
    "تحويل المبلغ",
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
    "تحويل المال",
    "تحويل الاموال",
    "تاكيد التحويل",
    "تحويل مبلغ",
    "تشغيل برنامج",
    "تشغيل نص برمجي",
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
    "رساله",
    "محادثه",
    "تعليق",
    "رد",
    "واتساب",
    "تيليجرام",
    "دردشه",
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
    if editable(e)
        || matches!(
            fold(&e.role).as_str(),
            "list item" | "listitem" | "treeitem" | "table cell" | "icon" | "label"
        )
    {
        return false;
    }
    let name = &e.name;
    let label = fold(name.trim());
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
    has_word(name, COMMIT)
        || has_phrase(name, COMMIT_PHRASES)
        || matches!(
            label.as_str(),
            "replace" | "transfer" | "تحويل" | "تجاهل" | "run anyway"
        )
        || (has_word(
            name,
            &[
                "change",
                "reset",
                "save",
                "edit",
                "update",
                "disable",
                "enable",
                "manage",
                "تغيير",
                "تعديل",
                "حفظ",
                "تحديث",
                "تعطيل",
                "تفعيل",
                "تعيين",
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
                "المصادقه",
                "2fa",
                "كلمه المرور",
                "كلمه السر",
                "الامان",
                "الحساب",
            ],
        ))
}

fn composing(ctx: &Context) -> bool {
    if ctx.element.as_ref().is_some_and(|e| {
        has_word(
            &e.name,
            &["search", "بحث", "filter", "address", "subject", "موضوع"],
        )
    }) {
        return false;
    }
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

pub fn sending(ctx: &Context) -> bool {
    ctx.element.as_ref().is_some_and(|e| {
        has_word(&e.name, &["send", "ارسال", "ارسل"])
            && !has_word(&e.name, &["money", "funds", "اموال", "مال"])
    }) || (ctx.element.as_ref().is_none_or(editable) && composing(ctx))
}

fn file_manager(ctx: &Context) -> bool {
    ctx.window
        .as_ref()
        .is_some_and(|w| has_word(&w.app, FILE_MANAGERS))
}

fn discarding(ctx: &Context) -> bool {
    if ctx.element.as_ref().is_some_and(|e| {
        matches!(
            fold(e.name.trim()).as_str(),
            "cancel" | "save" | "keep editing" | "الغاء" | "حفظ"
        )
    }) {
        return false;
    }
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
    let element = ctx.element.as_ref();
    let hit = match k {
        Key::Enter | Key::CtrlEnter if element.is_none_or(editable) => composing(ctx),
        Key::Enter | Key::CtrlEnter | Key::Space => element.is_some_and(commit_named),
        Key::Delete => {
            !element.is_some_and(editable)
                && (file_manager(ctx)
                    || ctx.window.as_ref().is_some_and(|w| {
                        has_word(
                            &w.app,
                            &[
                                "thunderbird",
                                "mail",
                                "outlook",
                                "evolution",
                                "telegram",
                                "whatsapp",
                            ],
                        )
                    })
                    || element
                        .is_some_and(|e| has_word(&e.name, &["email", "message", "رساله", "بريد"])))
        }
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
