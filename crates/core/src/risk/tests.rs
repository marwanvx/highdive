use super::*;
use crate::action::{Button, Text};
use Risk::*;

fn el(role: &str, name: &str) -> Context {
    Context {
        element: Some(Element {
            role: role.into(),
            name: name.into(),
        }),
        window: None,
    }
}

fn in_window(mut c: Context, app: &str, title: &str, dialog: &str) -> Context {
    c.window = Some(Window {
        id: 1,
        app: app.into(),
        title: title.into(),
        dialog: dialog.into(),
    });
    c
}

const ENTER: &[u32] = &[28];
const CTRL_ENTER: &[u32] = &[29, 28];
const KP_ENTER: &[u32] = &[96];
const DELETE: &[u32] = &[111];
const SHIFT_DELETE: &[u32] = &[42, 111];
const SPACE: &[u32] = &[57];
const CTRL_L: &[u32] = &[29, 38];

fn click() -> InputEvent {
    InputEvent::Click(Button::Left)
}

fn chord(keys: &[u32]) -> InputEvent {
    InputEvent::Chord(keys.to_vec())
}

fn text(t: &str) -> InputEvent {
    InputEvent::Text(Text {
        text: t.into(),
        sensitive: false,
    })
}

fn check(cases: &[(&str, InputEvent, Context)], expected: Risk) {
    for (name, event, ctx) in cases {
        assert_eq!(input_risk(event, ctx), expected, "{name}");
    }
}

#[test]
fn ordinary_input_in_an_attended_task_is_reversible() {
    let unknown = Context::default();
    let search = in_window(el("entry", "Search"), "firefox", "Docs", "");
    check(
        &[
            ("move", InputEvent::Move { x: 1., y: 1. }, unknown.clone()),
            (
                "scroll",
                InputEvent::Scroll { dx: 0, dy: 3 },
                unknown.clone(),
            ),
            ("drag", InputEvent::Drag { x: 1., y: 1. }, unknown.clone()),
            ("click, nothing known", click(), unknown.clone()),
            ("type, nothing known", text("hello"), unknown.clone()),
            ("space, nothing known", chord(SPACE), unknown.clone()),
            ("ctrl+l, nothing known", chord(CTRL_L), unknown.clone()),
            (
                "search in chat",
                chord(ENTER),
                in_window(el("entry", "Search"), "slack", "", ""),
            ),
            (
                "cancel discard",
                click(),
                in_window(el("button", "Cancel"), "editor", "", "Discard changes?"),
            ),
            ("ordinary filename", click(), el("list item", "Send.txt")),
            ("view post", click(), el("button", "View post")),
            ("click next", click(), el("push button", "Next")),
            ("click التالي", click(), el("push button", "التالي")),
            (
                "click inside the message field",
                click(),
                el("entry", "Message"),
            ),
            (
                "type in the message field",
                text("hello"),
                el("entry", "Message"),
            ),
            (
                "postpone is not post",
                click(),
                el("push button", "Postpone"),
            ),
            (
                "sender is not send",
                click(),
                el("push button", "Sender settings"),
            ),
            ("send in a text field name", click(), el("entry", "Send to")),
            ("enter in a search box", chord(ENTER), search.clone()),
            ("ctrl+enter in a search box", chord(CTRL_ENTER), search),
            (
                "space on a neutral button",
                chord(SPACE),
                el("push button", "Attach"),
            ),
            (
                "delete in a rename field",
                chord(DELETE),
                in_window(el("entry", "Name"), "nautilus", "Files", ""),
            ),
            (
                "delete in a text editor",
                chord(DELETE),
                in_window(el("text", ""), "gedit", "notes", ""),
            ),
            (
                "click a forgotten-password link",
                click(),
                el("push button", "Forgot password?"),
            ),
            (
                "hover a password field",
                InputEvent::Move { x: 1., y: 1. },
                el("password text", "Password"),
            ),
        ],
        Reversible,
    );
}

#[test]
fn committing_clicks_need_confirmation_in_english_and_arabic() {
    for name in [
        "Send",
        "Post",
        "Publish",
        "Submit",
        "Overwrite",
        "Replace file",
        "Transfer money",
        "Change password",
        "Update security settings",
        "Change account settings",
        "Install",
        "Run script",
        "تقديم",
        "استبدال",
        "تحويل الأموال",
        "تغيير كلمة المرور",
        "تثبيت",
        "Delete",
        "Buy now",
        "Pay",
        "Place order",
        "Confirm order",
        "Checkout",
        "إرسال",
        "أرسل",
        "نشر",
        "انشر",
        "حذف",
        "احذف",
        "شراء",
        "اشتر الآن",
        "دفع",
        "الدفع",
        "تأكيد الطلب",
    ] {
        for event in [
            click(),
            InputEvent::DoubleClick(Button::Left),
            chord(ENTER),
            chord(SPACE),
        ] {
            assert_eq!(
                input_risk(&event, &el("push button", name)),
                Irreversible,
                "{name}"
            );
        }
    }
}

#[test]
fn commit_keys_in_message_fields_need_confirmation() {
    let chat = |name: &str| el("entry", name);
    for name in [
        "Message",
        "Write a reply",
        "Comment",
        "رسالة",
        "اكتب رسالة",
        "تعليق",
    ] {
        for keys in [ENTER, CTRL_ENTER, KP_ENTER] {
            assert_eq!(
                input_risk(&chord(keys), &chat(name)),
                Irreversible,
                "{name}"
            );
        }
    }
    // The window says it is a chat even when the field has no useful name.
    for (app, title) in [
        ("whatsapp", ""),
        ("org.telegram.desktop", "Telegram"),
        ("thunderbird", "Compose: hi"),
        ("", "محادثة"),
    ] {
        let ctx = in_window(el("entry", "Type here"), app, title, "");
        assert_eq!(
            input_risk(&chord(ENTER), &ctx),
            Irreversible,
            "{app}{title}"
        );
    }
    // A newline typed is Enter pressed.
    assert_eq!(input_risk(&text("hi\n"), &chat("Message")), Irreversible);
    assert_eq!(input_risk(&text("hi\n"), &chat("Search")), Reversible);
    assert_eq!(input_risk(&text("hi"), &chat("Message")), Reversible);
}

#[test]
fn deleting_files_and_discarding_need_confirmation() {
    for (app, event) in [
        ("org.gnome.Nautilus", chord(DELETE)),
        ("dolphin", chord(SHIFT_DELETE)),
        ("الملفات", chord(DELETE)),
    ] {
        let ctx = in_window(el("list item", "report.pdf"), app, "Home", "");
        assert_eq!(input_risk(&event, &ctx), Irreversible, "{app}");
    }
    for dialog in [
        "Discard unsaved changes?",
        "Close without saving?",
        "Your changes will be lost.",
        "تجاهل التغييرات؟",
        "إغلاق بدون حفظ؟",
    ] {
        let ctx = in_window(el("push button", "Close"), "gedit", "Warning", dialog);
        for event in [click(), chord(ENTER), chord(SPACE)] {
            assert_eq!(input_risk(&event, &ctx), Irreversible, "{dialog}");
        }
        let same_without_dialog =
            in_window(el("push button", "Close"), "gedit", "Warning", "Saved.");
        assert_eq!(input_risk(&click(), &same_without_dialog), Reversible);
    }
}

#[test]
fn an_unknown_target_asks_before_enter_or_delete_in_any_app() {
    let unknown = Context::default();
    for keys in [ENTER, CTRL_ENTER, KP_ENTER, DELETE, SHIFT_DELETE] {
        assert_eq!(input_risk(&chord(keys), &unknown), Irreversible, "{keys:?}");
    }
    assert_eq!(input_risk(&text("a\nb"), &unknown), Irreversible);
    // No app list: a chat or file manager nobody named is covered the same way.
    let chat = in_window(el("entry", "Message #general"), "im.riot.Element", "", "");
    assert_eq!(input_risk(&chord(ENTER), &chat), Irreversible);
    let files = in_window(el("list item", "a.txt"), "some-new-file-manager", "", "");
    assert_eq!(input_risk(&chord(DELETE), &files), Irreversible);
    // Fields that only navigate, documents that take new lines, and text being edited stay free.
    for (role, name) in [
        ("entry", "Search"),
        ("entry", "Address and search bar"),
        ("document text", ""),
    ] {
        let ctx = in_window(el(role, name), "any", "", "");
        assert_eq!(input_risk(&chord(ENTER), &ctx), Reversible, "{name}");
    }
    let field = in_window(el("entry", "Name"), "any", "", "");
    assert_eq!(input_risk(&chord(DELETE), &field), Reversible);
}

#[test]
fn credential_and_payment_fields_are_handed_back() {
    for (role, name) in [
        ("password text", ""),
        ("entry", "Password"),
        ("entry", "كلمة المرور"),
        ("entry", "Confirm passcode"),
        ("entry", "PIN"),
        ("entry", "Card number"),
        ("entry", "CVV"),
        ("entry", "Security code"),
        ("entry", "رقم البطاقة"),
        ("entry", "IBAN"),
    ] {
        for event in [
            click(),
            text("x"),
            chord(ENTER),
            chord(CTRL_L),
            InputEvent::DoubleClick(Button::Left),
        ] {
            assert_eq!(input_risk(&event, &el(role, name)), Manual, "{role} {name}");
        }
    }
    // Looking is fine; it is touching the field that is handed back.
    assert_eq!(
        input_risk(
            &InputEvent::Scroll { dx: 0, dy: 1 },
            &el("password text", "")
        ),
        Reversible
    );
}

#[test]
fn terminal_input_cannot_substitute_for_shell_access() {
    for ctx in [
        el("terminal", ""),
        in_window(Context::default(), "gnome-terminal", "", ""),
    ] {
        assert_eq!(input_risk(&text("echo hello"), &ctx), Forbidden);
        assert_eq!(input_risk(&chord(ENTER), &ctx), Forbidden);
    }
}

#[test]
fn every_common_terminal_is_shell_access() {
    for app in [
        "ghostty",
        "com.mitchellh.ghostty",
        "foot",
        "org.gnome.Console",
        "kgx",
        "tilix",
        "terminator",
        "guake",
        "yakuake",
        "lxterminal",
        "qterminal",
        "st",
        "st-256color",
        "rxvt",
        "URxvt",
        "rio",
    ] {
        let ctx = in_window(Context::default(), app, "", "");
        assert_eq!(input_risk(&text("ls"), &ctx), Forbidden, "{app}");
    }
    let editor = in_window(Context::default(), "gedit", "", "");
    assert_eq!(input_risk(&text("ls"), &editor), Reversible);
}

#[test]
fn launcher_chords_are_forbidden_in_any_window() {
    const ALT_F2: &[u32] = &[56, 60];
    const RIGHT_ALT_SPACE: &[u32] = &[100, 57];
    let page = in_window(el("entry", "Search"), "firefox", "Docs", "");
    for ctx in [Context::default(), page] {
        for keys in [ALT_F2, RIGHT_ALT_SPACE] {
            assert_eq!(input_risk(&chord(keys), &ctx), Forbidden, "{keys:?}");
        }
        // F2 and Space alone, and Alt+Tab, are ordinary keys.
        for keys in [&[60][..], SPACE, &[56, 15]] {
            assert_ne!(input_risk(&chord(keys), &ctx), Forbidden, "{keys:?}");
        }
    }
}

#[test]
fn folding_makes_one_spelling_list_enough() {
    assert_eq!(fold("إِرْسَالـ"), "ارسال");
    assert_eq!(words("الدفع، Pay-now"), ["دفع", "pay", "now"]);
    assert!(has_word("SEND", COMMIT));
    assert!(!has_word("Sending", COMMIT));
}
