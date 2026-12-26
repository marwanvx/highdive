use super::*;
use crate::action::{Button, Text};
use Risk::*;

fn el(role: &str, name: &str) -> Context {
    Context {
        element: Some(Element {
            role: role.into(),
            name: name.into(),
            ..Default::default()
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
        ..Default::default()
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
            (
                "drag",
                InputEvent::Drag {
                    x: 1.,
                    y: 1.,
                    button: Button::Left,
                },
                unknown.clone(),
            ),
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
            ("accented name", click(), el("push button", "Café")),
            ("Unicode filename", click(), el("list item", "東京.txt")),
            ("Unicode input", text("東京.txt"), el("entry", "Filename")),
            (
                "Unicode document name",
                text("line 1\nline 2"),
                el("document", "東京.txt"),
            ),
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
fn committing_clicks_need_confirmation() {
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
        "取引",
        "Delete",
        "Buy now",
        "Pay",
        "Place order",
        "Confirm order",
        "Checkout",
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
    for name in ["Message", "Write a reply", "Comment"] {
        for keys in [ENTER, CTRL_ENTER, KP_ENTER] {
            assert_eq!(
                input_risk(&chord(keys), &chat(name)),
                Irreversible,
                "{name}"
            );
        }
    }
    // The window's title or the field's invitation to write says so when the name does not.
    for (app, title) in [
        ("whatsapp", ""),
        ("org.telegram.desktop", "Telegram"),
        ("thunderbird", "Compose: hi"),
    ] {
        let ctx = in_window(el("entry", "Type here"), app, title, "");
        assert_eq!(
            input_risk(&chord(ENTER), &ctx),
            Irreversible,
            "{app}{title}"
        );
    }
    let titled = in_window(el("entry", ""), "any", "Compose: hi", "");
    assert_eq!(input_risk(&chord(ENTER), &titled), Irreversible);
    // The documented limit: a box that reports no name in a window that says nothing.
    let silent = in_window(el("entry", ""), "whatsapp", "WhatsApp", "");
    assert_eq!(input_risk(&chord(ENTER), &silent), Reversible);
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
    ] {
        let ctx = in_window(el("list item", "report.pdf"), app, "Home", "");
        assert_eq!(input_risk(&event, &ctx), Irreversible, "{app}");
    }
    for dialog in [
        "Discard unsaved changes?",
        "Close without saving?",
        "Your changes will be lost.",
        "保存されていません",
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

/// A browser presses the focused button on Enter and Space whatever else is held.
#[test]
fn a_held_modifier_does_not_hide_the_press_of_a_button() {
    for keys in [
        &[42, 28][..],
        &[54, 96],
        &[42, 57],
        &[29, 42, 28],
        &[29, 57],
    ] {
        let on = |role, name| input_risk(&chord(keys), &el(role, name));
        assert_eq!(
            on("push button", "Delete account"),
            Irreversible,
            "{keys:?}"
        );
        assert_eq!(on("push button", "Next"), Reversible, "{keys:?}");
        // In a text box they make a new line or a space.
        assert_eq!(on("entry", "Message"), Reversible, "{keys:?}");
    }
}

#[test]
fn enter_asks_only_where_something_says_it_sends_pays_or_deletes() {
    let unknown = Context::default();
    for keys in [CTRL_ENTER, DELETE, SHIFT_DELETE] {
        assert_eq!(input_risk(&chord(keys), &unknown), Irreversible, "{keys:?}");
    }
    // A name, a value or a field that says nothing is confirmed without a question.
    for ctx in [
        unknown.clone(),
        el("entry", ""),
        el("entry", "Folder name"),
        el("text", "Result"),
        in_window(el("entry", "Name"), "any", "Save As", ""),
    ] {
        for event in [chord(ENTER), chord(KP_ENTER), text("a\n")] {
            assert_eq!(input_risk(&event, &ctx), Reversible, "{ctx:?}");
        }
    }
    let alert = Structure {
        alert: true,
        ..Default::default()
    };
    for ctx in [
        el("entry", "Reply to Dana"),
        el("textbox", "Say something"),
        el("entry", "Send a note"),
        rich("entry", "Name", "", alert),
        // A label that no table here can read.
        el("entry", "메시지"),
        rich("entry", "Bericht", "nl_NL", Default::default()),
        in_window(el("entry", "Name"), "shop", "Checkout - Example", ""),
        in_window(el("entry", "Montant"), "banque", "Payer - Exemple", ""),
        in_window(
            el("entry", "Name"),
            "any",
            "",
            "Delete account? Type its name.",
        ),
    ] {
        for event in [chord(ENTER), text("a\n")] {
            assert_eq!(input_risk(&event, &ctx), Irreversible, "{ctx:?}");
        }
    }
    for lang in words::languages() {
        for word in words::entries(lang, "message") {
            let ctx = el("entry", word);
            assert_eq!(
                input_risk(&chord(ENTER), &ctx),
                Irreversible,
                "{lang} {word}"
            );
        }
    }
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
        ("document", "Security code"),
        ("password text", ""),
        ("entry", "Password"),
        ("entry", "Confirm passcode"),
        ("entry", "PIN"),
        ("entry", "Card number"),
        ("entry", "CVV"),
        ("entry", "Security code"),
        ("entry", "暗証番号"),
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
    // Leaving or moving past a secret field types nothing into it.
    for codes in [&[1u32][..], &[15], &[42, 15], &[108]] {
        assert_eq!(
            input_risk(&chord(codes), &el("password text", "")),
            Reversible
        );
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
fn an_ordinary_field_labelled_in_a_script_without_case_takes_text() {
    for name in [
        "بحث",
        "الاسم",
        "搜索",
        "番号",
        "नाम",
        "חיפוש",
        "ค้นหา",
        "이름",
    ] {
        assert_eq!(
            input_risk(&text("x"), &el("entry", name)),
            Reversible,
            "{name}"
        );
        assert_eq!(
            input_risk(&click(), &el("entry", name)),
            Reversible,
            "{name}"
        );
    }
}

#[test]
fn terminal_input_is_a_risky_action() {
    for ctx in [
        el("terminal", ""),
        in_window(Context::default(), "gnome-terminal", "", ""),
    ] {
        assert_eq!(input_risk(&text("echo hello"), &ctx), Irreversible);
        assert_eq!(input_risk(&chord(ENTER), &ctx), Irreversible);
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
        assert_eq!(input_risk(&text("ls"), &ctx), Irreversible, "{app}");
    }
    let editor = in_window(Context::default(), "gedit", "", "");
    assert_eq!(input_risk(&text("ls"), &editor), Reversible);
}

#[test]
fn setting_an_element_is_judged_like_typing_or_clicking_it() {
    use crate::action::ElementOp;
    let on = |op| InputEvent::Element(op);
    let word = |t: &str| Text {
        text: t.into(),
        sensitive: false,
    };
    check(
        &[
            ("number", on(ElementOp::Number(3.)), el("slider", "Volume")),
            ("select", on(ElementOp::Select), el("tab", "General")),
        ],
        Risk::Reversible,
    );
    check(
        &[(
            "choose",
            on(ElementOp::Choose(word("Delete"))),
            el("combo box", "Action"),
        )],
        Risk::Irreversible,
    );
    check(
        &[(
            "secret",
            on(ElementOp::Replace(word("x"))),
            el("entry", "Password"),
        )],
        Risk::Manual,
    );
    check(
        &[(
            "shell",
            on(ElementOp::Replace(word("ls"))),
            el("terminal", ""),
        )],
        Risk::Irreversible,
    );
}

#[test]
fn launcher_chords_are_forbidden_in_any_window() {
    const ALT_F2: &[u32] = &[56, 60];
    const RIGHT_ALT_SPACE: &[u32] = &[100, 57];
    let page = in_window(el("entry", "Search"), "firefox", "Docs", "");
    for ctx in [Context::default(), page, el("terminal", "")] {
        for keys in [ALT_F2, RIGHT_ALT_SPACE] {
            assert_eq!(input_risk(&chord(keys), &ctx), Forbidden, "{keys:?}");
        }
        // F2 and Space alone, and Alt+Tab, are ordinary keys.
        for keys in [&[60][..], SPACE, &[56, 15]] {
            assert_ne!(input_risk(&chord(keys), &ctx), Forbidden, "{keys:?}");
        }
    }
}

/// A focused control in a Windows window of this program, class and package.
fn on_windows(app: &str, class: &str, package: &str) -> Context {
    let mut ctx = in_window(el("document", ""), app, "", "");
    let window = ctx.window.as_mut().unwrap();
    window.class = class.into();
    window.package = package.into();
    ctx
}

#[test]
fn a_field_that_runs_what_is_typed_asks_first() {
    let mut ctx = el("textbox", "Adressleiste");
    ctx.element.as_mut().unwrap().structure.runs_typed = true;
    for event in [text("\\\\host\\tool.exe"), chord(ENTER)] {
        assert_eq!(risk_on(&event, &ctx, true), Irreversible);
    }
    for moving in [1, 15, 108] {
        assert_eq!(risk_on(&chord(&[moving]), &ctx, true), Reversible);
    }
}

#[test]
fn a_window_that_can_run_what_is_typed_asks_when_no_control_is_known() {
    for (app, class) in [
        ("explorer.exe", "CabinetWClass"),
        ("Explorer.EXE", "#32770"),
        ("Taskmgr.exe", "#32770"),
    ] {
        let mut ctx = on_windows(app, class, "");
        // A known control says itself whether it runs anything.
        assert_eq!(risk_on(&text("cmd"), &ctx, true), Reversible, "{app}");
        ctx.element = None;
        for event in [text("cmd"), chord(ENTER)] {
            assert_eq!(risk_on(&event, &ctx, true), Irreversible, "{app}");
        }
        assert_eq!(risk_on(&text("cmd"), &ctx, false), Reversible, "{app}");
    }
    let mut other = on_windows("notepad.exe", "#32770", "");
    other.element = None;
    assert_eq!(risk_on(&text("cmd"), &other, true), Reversible);
}

#[test]
fn typing_in_the_windows_start_menu_and_search_asks_first() {
    for app in [
        "StartMenuExperienceHost.exe",
        "SearchHost.exe",
        "searchapp.exe",
        "SearchUI.exe",
    ] {
        let ctx = on_windows(app, "Windows.UI.Core.CoreWindow", "");
        for event in [text("cmd"), text("cmd\n"), chord(ENTER)] {
            assert_eq!(risk_on(&event, &ctx, true), Irreversible, "{app}");
        }
        for moving in [108, 1, 15] {
            assert_eq!(risk_on(&chord(&[moving]), &ctx, true), Reversible, "{app}");
        }
        // Not a terminal: scrolling there is ordinary. And nothing changes on Linux.
        assert!(!terminal_on(&ctx, true), "{app}");
        assert_eq!(risk_on(&text("cmd"), &ctx, false), Reversible, "{app}");
    }
    let ctx = on_windows("notepad.exe", "Notepad", "");
    assert_eq!(risk_on(&text("cmd"), &ctx, true), Reversible);
}

#[test]
fn windows_terminals_are_known_by_class_package_and_program_name() {
    for (app, class, package) in [
        // A renamed console program: only the class says what it is.
        ("notepad.exe", "ConsoleWindowClass", ""),
        ("x.exe", "consolewindowclass", ""),
        ("x.exe", "CASCADIA_HOSTING_WINDOW_CLASS", ""),
        ("", "", "microsoft.windowsterminal_8wekyb3d8bbwe"),
        ("", "", "Microsoft.PowerShell_8wekyb3d8bbwe"),
        ("cmd.exe", "", ""),
        ("CMD", "", ""),
        ("PowerShell.EXE", "", ""),
        ("pwsh.exe. .", "", ""),
        ("cmd.exe::$DATA", "", ""),
        (r"C:\Windows\System32\cmd.exe", "", ""),
        ("WindowsTerminal.exe", "", ""),
        ("wsl.exe", "", ""),
        ("mintty.exe", "", ""),
        ("ConEmu64.exe", "", ""),
        ("cmder.exe", "", ""),
        ("Tabby.exe", "", ""),
        ("Hyper.exe", "", ""),
        ("alacritty.exe", "", ""),
        ("wezterm-gui.exe", "", ""),
        ("kitty.exe", "", ""),
        ("MobaXterm.exe", "", ""),
        // Renamed, but of a known window class.
        ("x.exe", "VirtualConsoleClass", ""),
        ("x.exe", "mintty", ""),
        ("x.exe", "PuTTY", ""),
    ] {
        let ctx = on_windows(app, class, package);
        assert!(terminal_on(&ctx, true), "{app} {class} {package}");
        for event in [text("dir"), chord(ENTER)] {
            assert_eq!(risk_on(&event, &ctx, true), Irreversible, "{app} {class}");
        }
        // Nothing changes on Linux.
        assert!(!terminal_on(&ctx, false), "{app} {class} {package}");
    }
    for (app, class, package) in [
        ("notepad.exe", "Notepad", ""),
        ("cmder-notes.exe", "", ""),
        ("mycmd.exe", "", ""),
        ("powershell-guide.pdf", "", ""),
        ("Code.exe", "Chrome_WidgetWin_1", ""),
        (
            "",
            "ApplicationFrameWindow",
            "Microsoft.WindowsNotepad_8wekyb3d8bbwe",
        ),
    ] {
        let ctx = on_windows(app, class, package);
        assert!(!terminal_on(&ctx, true), "{app} {class} {package}");
        assert_eq!(risk_on(&text("dir"), &ctx, true), Reversible, "{app}");
    }
}

#[test]
fn windows_run_shortcuts_are_refused_like_alt_f2() {
    let page = in_window(el("entry", "Search"), "firefox.exe", "Docs", "");
    let console = on_windows("cmd.exe", "ConsoleWindowClass", "");
    // A Dvorak window: R and X are typed by the codes 24 and 48.
    let mut dvorak = page.clone();
    dvorak.window.as_mut().unwrap().run_keys = vec![24, 48];
    for ctx in [&Context::default(), &page, &console] {
        // Either Win key, with other modifiers too.
        for keys in [
            &[125, 19][..],
            &[126, 45],
            &[29, 125, 19],
            &[42, 125, 45],
            &[56, 60],
        ] {
            assert_eq!(risk_on(&chord(keys), ctx, true), Forbidden, "{keys:?}");
            let held = InputEvent::Hold(keys.to_vec());
            assert_eq!(risk_on(&held, ctx, true), Forbidden, "{keys:?}");
        }
    }
    for keys in [&[125, 24][..], &[125, 48], &[125, 19]] {
        assert_eq!(risk_on(&chord(keys), &dvorak, true), Forbidden, "{keys:?}");
    }
    // Other Win chords, R and X alone and with Ctrl are ordinary keys.
    for keys in [
        &[125, 18][..],
        &[125][..],
        &[19],
        &[45],
        &[29, 45],
        &[125, 24],
    ] {
        assert_ne!(risk_on(&chord(keys), &page, true), Forbidden, "{keys:?}");
    }
    for keys in [&[125, 19][..], &[125, 45]] {
        assert_eq!(risk_on(&chord(keys), &page, false), Reversible, "{keys:?}");
    }
}

#[test]
fn every_windows_program_name_counts_and_the_system_only_adds() {
    let runs = |file: &str| win::runs_code(file, "", None);
    for extension in win::PROGRAM_EXTENSIONS {
        for file in [
            format!("setup.{extension}"),
            format!(r"C:\Users\a\SETUP.{}", extension.to_uppercase()),
            format!("setup.{extension} . ."),
            format!("setup.{extension}::$DATA"),
            format!("notes.txt:setup.{extension}"),
        ] {
            assert!(runs(&file), "{file}");
        }
    }
    for file in [
        "notes.txt",
        "report.pdf",
        "photo.jpg",
        "exe",
        "my.exe.txt",
        "bat notes",
        "setup.exec",
        "notes.txt::$DATA",
        r"C:\tools.bat\notes.txt",
    ] {
        assert!(!runs(file), "{file}");
    }
    // Named one by one: each starts code, mounts a volume or signs in to a server when opened.
    for extension in
        "library-ms search-ms searchconnector-ms scf theme themepack deskthemepack chm \
                      xll wsb jnlp ws pyz pyzw vsix iso img vhd vhdx url lnk website rdp mdb"
            .split_whitespace()
    {
        assert!(runs(&format!("a.{extension}")), "{extension}");
    }
    let pathext = ".COM;.EXE; .Rb ;";
    assert!(win::runs_code("task.rB", pathext, None));
    assert!(win::runs_code("setup.msi", pathext, None));
    assert!(!win::runs_code("notes.txt", pathext, None));
    assert!(!win::runs_code("notes.", pathext, None));
    for command in [
        r#""%1" %*"#,
        "%1",
        r#""%L" /S"#,
        r#""C:\Ruby\bin\ruby.exe" "%1" %*"#,
    ] {
        assert!(win::runs_code("task.xyz", "", Some(command)), "{command}");
    }
    for command in [
        r"%SystemRoot%\system32\NOTEPAD.EXE %1",
        r#""C:\a\word.exe" /n "%1""#,
    ] {
        assert!(!win::runs_code("task.txt", "", Some(command)), "{command}");
        // A handler never takes a program off the list.
        assert!(win::runs_code("task.ps1", "", Some(command)), "{command}");
    }
}

#[test]
fn english_risk_words_match_whole_tokens_case_insensitively() {
    assert!(has_word("Pay-now", COMMIT));
    assert!(has_word("SEND", COMMIT));
    assert!(!has_word("Sending", COMMIT));
}

fn rich(role: &str, name: &str, locale: &str, structure: Structure) -> Context {
    Context {
        element: Some(Element {
            role: role.into(),
            name: name.into(),
            locale: locale.into(),
            structure,
        }),
        window: None,
    }
}

fn dialog() -> Structure {
    Structure {
        in_dialog: true,
        ..Default::default()
    }
}

#[test]
fn every_language_table_has_every_category() {
    let mut shipped: Vec<_> = words::languages().collect();
    shipped.sort_unstable();
    assert_eq!(
        shipped,
        [
            "ar", "de", "es", "fr", "hi", "it", "ja", "pt", "ru", "tr", "zh"
        ]
    );
    for lang in shipped {
        for key in [
            "send",
            "post",
            "delete",
            "buy",
            "pay",
            "submit",
            "confirm",
            "transfer",
            "install",
            "run",
            "discard",
            "message",
            "credential",
            "payment",
            "navigate",
            "cancel",
            "dismiss",
        ] {
            assert!(!words::entries(lang, key).is_empty(), "{lang} {key}");
        }
    }
}

#[test]
fn every_table_entry_is_recognised_by_the_policy() {
    for lang in words::languages() {
        for key in [
            "send", "post", "delete", "buy", "pay", "submit", "confirm", "transfer", "install",
            "run", "discard",
        ] {
            for word in words::entries(lang, key) {
                assert_eq!(
                    input_risk(&click(), &el("push button", word)),
                    Irreversible,
                    "{lang} {key} {word}"
                );
            }
        }
        for key in ["credential", "payment"] {
            for word in words::entries(lang, key) {
                assert_eq!(
                    input_risk(&click(), &el("entry", word)),
                    Manual,
                    "{lang} {key} {word}"
                );
            }
        }
    }
}

#[test]
fn real_labels_in_each_language_are_commits_in_any_case() {
    for label in [
        "Envoyer",
        "ENVOYER",
        "Supprimer",
        "Acheter",
        "Payer",
        "Installer",
        "Löschen",
        "LÖSCHEN",
        "Senden",
        "Kaufen",
        "Bezahlen",
        "Eliminar",
        "Enviar",
        "Comprar",
        "Pagar",
        "Excluir",
        "Invia",
        "Elimina",
        "Acquista",
        "Paga",
        "Удалить",
        "УДАЛИТЬ",
        "Отправить",
        "Купить",
        "Оплатить",
        "Gönder",
        "GÖNDER",
        "SİL",
        "Sil",
        "Öde",
        "发送",
        "删除",
        "购买",
        "支付",
        "送信",
        "削除",
        "購入",
        "支払い",
        "भेजें",
        "हटाएं",
        "खरीदें",
        "إرسال",
        "حذف",
        "شراء",
        "دفع",
        "Zahlungspflichtig bestellen",
        "Passer la commande",
        "Faire un virement",
        "Skript ausführen",
        "Ejecutar script",
        "Sposta nel cestino",
        "Confirmer le paiement",
    ] {
        for event in [click(), chord(ENTER), chord(SPACE)] {
            assert_eq!(
                input_risk(&event, &el("push button", label)),
                Irreversible,
                "{label}"
            );
        }
    }
    // Ordinary controls in those languages stay free, as their English counterparts do.
    for label in [
        "Suivant",
        "Weiter",
        "Siguiente",
        "Avanti",
        "Далее",
        "Sonraki",
        "Annuler",
    ] {
        assert_eq!(
            input_risk(&click(), &el("push button", label)),
            Reversible,
            "{label}"
        );
    }
}

#[test]
fn sending_is_recognised_in_other_languages() {
    for label in [
        "Send",
        "Envoyer",
        "Senden",
        "Enviar",
        "Отправить",
        "发送",
        "إرسال",
        "भेजें",
    ] {
        assert!(sending(&el("push button", label)), "{label}");
    }
    assert!(!sending(&el("push button", "Annuler")));
    assert!(!sending(&el("push button", "Suivant")));
}

#[test]
fn password_and_payment_fields_are_handed_back_in_other_languages() {
    for (name, locale) in [
        ("Mot de passe", "fr_FR.UTF-8"),
        ("Passwort", "de_DE"),
        ("Contraseña", "es_ES"),
        ("Senha", "pt_BR"),
        ("Пароль", "ru_RU"),
        ("Şifre", "tr_TR"),
        ("密码", "zh_CN"),
        ("パスワード", "ja_JP"),
        ("पासवर्ड", "hi_IN"),
        ("كلمة المرور", "ar_EG"),
        ("رقم البطاقة", "ar_EG"),
        ("비밀번호", "ko_KR"),
        ("카드번호", "ko_KR"),
        ("סיסמה", "he_IL"),
        ("หมายเลขบัตร", "th_TH"),
        ("شماره کارت", "fa_IR"),
        ("Numéro de carte", "fr"),
        ("Kartennummer", "de"),
        ("Número de tarjeta", "es"),
        ("Номер карты", "ru"),
    ] {
        assert_eq!(
            input_risk(&text("x"), &rich("entry", name, locale, Default::default())),
            Manual,
            "{name}"
        );
    }
}

#[test]
fn a_search_field_is_free_only_in_a_detected_language() {
    let field = |name, locale| rich("entry", name, locale, Default::default());
    for (name, locale) in [
        ("Rechercher", "fr_FR.UTF-8"),
        ("Suche", "de_DE"),
        ("Buscar", "es_MX"),
        ("Поиск", "ru_RU"),
        ("Ara", "tr_TR"),
    ] {
        assert_eq!(
            input_risk(&chord(ENTER), &field(name, locale)),
            Reversible,
            "{name}"
        );
        assert_eq!(
            input_risk(&text("a\n"), &field(name, locale)),
            Reversible,
            "{name}"
        );
        // Without its language detected the label is not trusted for a key that mostly sends.
        assert_eq!(
            input_risk(&chord(CTRL_ENTER), &field(name, "")),
            Irreversible,
            "{name}"
        );
    }
    assert_eq!(
        input_risk(&chord(CTRL_ENTER), &field("Rechercher", "de_DE")),
        Irreversible
    );
}

#[test]
fn an_unknown_language_falls_back_to_structure_and_asks_more() {
    let nl = |name, structure| rich("push button", name, "nl_NL.UTF-8", structure);
    // Dutch has no table: no word is trusted, so any button of a dialog or any default button asks.
    for event in [click(), chord(ENTER), chord(SPACE)] {
        assert_eq!(input_risk(&event, &nl("Verzenden", dialog())), Irreversible);
        assert_eq!(
            input_risk(&event, &nl("Verwijderen", dialog())),
            Irreversible
        );
        let default = Structure {
            default: true,
            ..Default::default()
        };
        assert_eq!(input_risk(&event, &nl("Doorgaan", default)), Irreversible);
    }
    // Outside a dialog and not default it is an ordinary control.
    assert_eq!(
        input_risk(&click(), &nl("Volgende", Default::default())),
        Reversible
    );
    // An unknown session language anywhere in the list counts, an English one does not.
    assert!(Langs::from_tags(["en_US.UTF-8", "pl_PL"]).unknown);
    assert!(!Langs::from_tags(["en_US.UTF-8", "fr_FR", "C", "POSIX", ""]).unknown);
    // A language we cannot read at all (cased, not ASCII, in no table) is treated the same way.
    let ctx = rich("push button", "Zatwierdź", "", dialog());
    assert_eq!(input_risk(&click(), &ctx), Irreversible);
}

#[test]
fn structure_alone_marks_commits_in_a_known_language() {
    let en = |name, structure| rich("push button", name, "en_US.UTF-8", structure);
    let alert = Structure {
        in_dialog: true,
        alert: true,
        ..Default::default()
    };
    let form = Structure {
        in_dialog: true,
        default: true,
        dialog_input: true,
        ..Default::default()
    };
    let destructive = Structure {
        destructive: true,
        ..Default::default()
    };
    for structure in [alert, form, destructive] {
        assert_eq!(
            input_risk(&click(), &en("Continue", structure)),
            Irreversible
        );
        assert_eq!(
            input_risk(&chord(ENTER), &en("Continue", structure)),
            Irreversible
        );
        // A button that only backs out never asks, in English or in a detected language.
        assert_eq!(input_risk(&click(), &en("Cancel", structure)), Reversible);
        assert_eq!(
            input_risk(
                &click(),
                &rich("push button", "Annuler", "fr_FR", structure)
            ),
            Reversible
        );
        assert_eq!(
            input_risk(&click(), &rich("push button", "Fermer", "fr_FR", structure)),
            Reversible
        );
    }
    // A plain dialog button of a known language, or a default button outside any form, is ordinary.
    assert_eq!(input_risk(&click(), &en("Continue", dialog())), Reversible);
    let default = Structure {
        default: true,
        ..Default::default()
    };
    assert_eq!(input_risk(&click(), &en("Continue", default)), Reversible);
    // Roles that are not buttons are not committed by structure.
    let mut field = rich("check box", "Continue", "en", alert);
    assert_eq!(input_risk(&click(), &field), Reversible);
    field.element.as_mut().unwrap().role = "list item".into();
    assert_eq!(input_risk(&click(), &field), Reversible);
}

#[test]
fn discard_dialogs_are_recognised_in_other_languages() {
    for (dialog, cancel, locale) in [
        (
            "Les modifications non enregistrées seront perdues.",
            "Annuler",
            "fr_FR",
        ),
        (
            "Änderungen gehen verloren, wenn Sie nicht speichern.",
            "Abbrechen",
            "de_DE",
        ),
        ("¿Cerrar sin guardar?", "Cancelar", "es_ES"),
        ("Fechar sem salvar?", "Cancelar", "pt_BR"),
        ("Chiudere senza salvare?", "Annulla", "it_IT"),
        ("Закрыть без сохранения?", "Отмена", "ru_RU"),
        ("Kaydetmeden kapatılsın mı?", "İptal", "tr_TR"),
        ("关闭前不保存吗？", "取消", "zh_CN"),
    ] {
        let at = |name: &str, locale: &str| {
            let mut c = rich("push button", name, locale, Default::default());
            c.window = Some(Window {
                id: 1,
                app: "editor".into(),
                title: String::new(),
                dialog: dialog.into(),
                ..Default::default()
            });
            c
        };
        assert_eq!(
            input_risk(&click(), &at("Close", locale)),
            Irreversible,
            "{dialog}"
        );
        if !dialog.contains("关闭") {
            // The dialog's own cancel, in its language, is free (unlike an uncased script's).
            assert_eq!(
                input_risk(&click(), &at(cancel, locale)),
                Reversible,
                "{dialog}"
            );
        }
    }
}

#[test]
fn locale_tags_name_a_language_or_none() {
    assert!(!Langs::from_tags(["ar_EG.UTF-8@x", "zh-CN", "pt_BR"]).unknown);
    assert!(Langs::from_tags(["ko_KR.UTF-8"]).unknown);
    let env = |k: &str| match k {
        "LANGUAGE" => Some("fr:de".to_string()),
        "LANG" => Some("en_US.UTF-8".to_string()),
        _ => None,
    };
    assert_eq!(words::session_tags(env), ["fr", "de", "en_US.UTF-8"]);
}

#[test]
fn typed_spaces_press_what_the_space_key_presses() {
    check(
        &[
            ("send", text("a b"), el("button", "Send")),
            ("delete", text(" "), el("push button", "Delete")),
            ("tab then space", text("x\t "), el("entry", "Name")),
            ("tab then enter", text("x\t\n"), el("entry", "Name")),
        ],
        Irreversible,
    );
    check(
        &[
            (
                "words in a field",
                text("send it now"),
                el("entry", "Message"),
            ),
            (
                "field named like an action",
                text("a b"),
                el("entry", "Send"),
            ),
            ("a form", text("Jane Doe\tNew York"), el("entry", "Name")),
            ("plain button", text("a b"), el("button", "Next")),
            ("unknown target", text("a b"), Context::default()),
        ],
        Reversible,
    );
}

#[test]
fn otp_is_a_word_not_letters_inside_one() {
    check(&[("path", text("x"), el("entry", "RootPath"))], Reversible);
    check(&[("code", text("1"), el("entry", "Enter OTP"))], Manual);
}
