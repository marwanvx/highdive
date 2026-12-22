//! `Values::set` against real toolkits, on throwaway windows. The application's own report of a
//! change is what counts: nothing may be "confirmed" that the application did not see.
//!
//! One toolkit per private session:
//! `env HIGHDIVE_TEST_XVFB=1 QT_QPA_PLATFORM=xcb GDK_BACKEND=x11 xvfb-run -n N dbus-run-session -- \
//!   cargo test -p highdive-desktop --test set gtk3 -- --ignored --nocapture`
//! with fresh XDG dirs and no `WAYLAND_DISPLAY`.
#![cfg(target_os = "linux")]
use highdive_core::action::{ElementOp, InputEvent, Text};
use highdive_desktop::{
    capture::filter::Rect,
    elements::{Element, Handle, Outcome, atspi},
};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, OwnedVariant};

const MIXED: &str = "h\u{e9} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{1f98a}";

struct App {
    child: Child,
    dir: tempfile::TempDir,
    bus: Connection,
    values: atspi::Values,
    nodes: Vec<(u32, String, String, String)>,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn get<T>(bus: &Connection, app: &str, path: &str, method: &str) -> Option<T>
where
    T: for<'a> serde::Deserialize<'a> + zbus::zvariant::Type,
{
    let reply = bus.call_method(
        Some(app),
        path,
        Some("org.a11y.atspi.Accessible"),
        method,
        &(),
    );
    reply.await.ok()?.body().deserialize().ok()
}

async fn name(bus: &Connection, app: &str, path: &str) -> String {
    let body = ("org.a11y.atspi.Accessible", "Name");
    let reply = bus.call_method(
        Some(app),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &body,
    );
    let Ok(reply) = reply.await else {
        return String::new();
    };
    let value: Option<OwnedVariant> = reply.body().deserialize().ok();
    value
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_default()
}

async fn tree(bus: &Connection) -> Vec<(u32, String, String, String)> {
    let root = (
        "org.a11y.atspi.Registry".to_owned(),
        "/org/a11y/atspi/accessible/root".to_owned(),
    );
    let (mut queue, mut found) = (vec![root], vec![]);
    while let Some((app, path)) = queue.pop() {
        let role = get(bus, &app, &path, "GetRole").await.unwrap_or(0);
        let label = name(bus, &app, &path).await;
        let children: Vec<(String, OwnedObjectPath)> = get(bus, &app, &path, "GetChildren")
            .await
            .unwrap_or_default();
        queue.extend(
            children
                .into_iter()
                .rev()
                .take(200)
                .map(|(a, p)| (a, p.to_string())),
        );
        found.push((role, label, app, path));
    }
    found
}

async fn start(mut command: Command, dir: tempfile::TempDir) -> App {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
    let session = Connection::session().await.unwrap();
    for switch in ["IsEnabled", "ScreenReaderEnabled"] {
        session
            .call_method(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &("org.a11y.Status", switch, zbus::Variant::from(true)),
            )
            .await
            .unwrap();
    }
    let log = std::fs::File::create(dir.path().join("log")).unwrap();
    let child = command.stdout(log).stderr(Stdio::null()).spawn().unwrap();
    let bus = atspi::connect().await.unwrap();
    let mut app = App {
        child,
        dir,
        bus,
        values: atspi::Values::default(),
        nodes: vec![],
    };
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        app.nodes = tree(&app.bus).await;
        if app.nodes.iter().any(|n| n.1 == "Name") {
            tokio::time::sleep(Duration::from_millis(500)).await;
            app.nodes = tree(&app.bus).await;
            return app;
        }
    }
    panic!("the window never appeared on the accessibility bus");
}

impl App {
    /// The `nth` element with this role and name, as the element map would hand it out.
    fn element(&self, role: &'static str, label: &str, nth: usize) -> Element {
        let codes: &[u32] = match role {
            "textbox" => &[61, 79],
            "slider" => &[51],
            "spinbutton" => &[52],
            "combobox" => &[11],
            "tab" => &[37],
            "listitem" => &[32],
            "button" => &[43, 62],
            _ => &[],
        };
        let found = self
            .nodes
            .iter()
            .filter(|n| codes.contains(&n.0) && n.1 == label)
            .nth(nth);
        let (_, _, app, path) = found.unwrap_or_else(|| panic!("no {role} {label}"));
        Element {
            role,
            name: label.into(),
            rect: Rect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
            handle: Some(Handle::new(app.clone(), path.clone())),
        }
    }

    /// What the application itself last reported.
    async fn seen(&self, key: &str) -> Option<String> {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let mut log = std::fs::read_to_string(self.dir.path().join("log")).unwrap_or_default();
        // A browser's page reports through its title.
        for (_, title, ..) in tree(&self.bus).await.iter().filter(|n| n.0 == 23) {
            log.extend(
                title
                    .split(" - ")
                    .next()
                    .unwrap_or("")
                    .split(';')
                    .flat_map(|s| [s, "\n"]),
            );
        }
        let prefix = format!("{key} ");
        log.lines()
            .rev()
            .find_map(|l| l.strip_prefix(&prefix))
            .map(str::to_owned)
    }

    async fn set(&mut self, what: &str, element: Element, op: ElementOp) -> &'static str {
        let started = Instant::now();
        let outcome = self.values.set(&element, &op).await;
        let took = started.elapsed();
        let (kind, detail) = match outcome {
            Outcome::NotSent(why) => ("not sent", why.to_string()),
            Outcome::Unknown(seen) => ("unknown", format!("{seen:?}")),
            Outcome::Confirmed(seen) => ("confirmed", format!("{seen:?}")),
        };
        println!(
            "{what:28} {kind:10} {:6.1} ms  {detail}",
            took.as_secs_f64() * 1e3
        );
        kind
    }
}

fn text(text: &str) -> Text {
    Text {
        text: text.into(),
        sensitive: false,
    }
}

/// Every operation on one toolkit's window; returns the outcome of each, in order.
async fn exercise(
    app: &mut App,
    list_item: (&str, &str),
    far: (&'static str, &str),
) -> Vec<&'static str> {
    let mut got = vec![];
    let field = app.element("textbox", "Name", 0);
    let k = app
        .set("replace", field.clone(), ElementOp::Replace(text(MIXED)))
        .await;
    if k == "confirmed" {
        assert_eq!(app.seen("Name").await.as_deref(), Some(MIXED));
    }
    got.push(k);
    for (what, range) in [("select all text", None), ("select range", Some((1, 3)))] {
        got.push(
            app.set(what, field.clone(), ElementOp::SelectText(range))
                .await,
        );
    }
    let locked = app.element("textbox", "Readonly", 0);
    let k = app
        .set("replace read-only", locked, ElementOp::Replace(text("x")))
        .await;
    assert_eq!(k, "not sent");
    assert_eq!(app.seen("Readonly").await, None);
    for (label, role, value) in [("Volume", "slider", 33.), ("Count", "spinbutton", 4.)] {
        let element = app.element(role, label, 0);
        let k = app
            .set(label, element.clone(), ElementOp::Number(value))
            .await;
        if k == "confirmed" {
            assert_eq!(app.seen(label).await, Some(value.to_string()));
        }
        got.push(k);
        let k = app
            .set("out of range", element, ElementOp::Number(1000.))
            .await;
        assert_eq!(k, "not sent");
    }
    let combo = app
        .nodes
        .iter()
        .find(|n| n.0 == 11)
        .map(|n| n.1.clone())
        .unwrap();
    let combo = app.element("combobox", &combo, 0);
    let k = app
        .set(
            "choose in combo box",
            combo,
            ElementOp::Choose(text("Blue")),
        )
        .await;
    if k == "confirmed" {
        assert_eq!(app.seen("Color").await.as_deref(), Some("Blue"));
    }
    got.push(k);
    let tab = app.element("tab", "Second", 0);
    let k = app.set("select tab", tab, ElementOp::Select).await;
    if k == "confirmed" {
        assert_eq!(app.seen("Tab").await.as_deref(), Some("1"));
    }
    got.push(k);
    let item = app.element("listitem", list_item.0, usize::from(list_item.0.is_empty()));
    let k = app.set("select list item", item, ElementOp::Select).await;
    if k == "confirmed" {
        let (key, value) = list_item.1.split_once(' ').unwrap();
        assert_eq!(app.seen(key).await.as_deref(), Some(value));
    }
    got.push(k);
    let far = app.element(far.0, far.1, 0);
    got.push(app.set("reveal", far, ElementOp::Reveal).await);
    got
}

/// The older caret insert, for comparison with `replace`.
async fn insert(app: &mut App) {
    let field = app.element("textbox", "Name", 0);
    app.set(
        "empty the field",
        field.clone(),
        ElementOp::Replace(text("")),
    )
    .await;
    let done = app
        .values
        .operate(&field, &InputEvent::Text(text(MIXED)))
        .await;
    done.unwrap();
    assert_eq!(app.seen("Name").await.as_deref(), Some(MIXED));
}

async fn script(toolkit: &str) -> App {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/set/{toolkit}.py"));
    let mut command = Command::new("/usr/bin/python3");
    command.arg(path);
    start(command, dir).await
}

#[tokio::test]
#[ignore = "opens a window, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn gtk3() {
    let mut app = script("gtk3").await;
    let got = exercise(&mut app, ("", "Row 1"), ("button", "item 45")).await;
    insert(&mut app).await;
    let yes = "confirmed";
    assert_eq!(got, [yes, yes, yes, yes, yes, yes, yes, yes, yes]);
}

#[tokio::test]
#[ignore = "opens a window, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn gtk4() {
    let mut app = script("gtk4").await;
    let got = exercise(&mut app, ("", "Row 1"), ("button", "item 45")).await;
    insert(&mut app).await;
    let [yes, no] = ["confirmed", "not sent"];
    // No combo box selection, and neither ScrollTo nor a focus that scrolls.
    assert_eq!(got, [yes, yes, yes, yes, yes, no, yes, yes, no]);
}

#[tokio::test]
#[ignore = "opens a window, needs g++ and Qt 6 headers, run only inside a dedicated session"]
async fn qt() {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/set/qt.cpp");
    let binary = dir.path().join("set-qt");
    let flags = Command::new("pkg-config")
        .args(["--cflags", "--libs", "Qt6Widgets"])
        .output()
        .unwrap();
    let built = Command::new("g++")
        .arg("-fPIC")
        .arg(source)
        .arg("-o")
        .arg(&binary)
        .args(String::from_utf8(flags.stdout).unwrap().split_whitespace())
        .status()
        .unwrap();
    assert!(built.success());
    let mut app = start(Command::new(binary), dir).await;
    let got = exercise(&mut app, ("item 1", "Row 1"), ("listitem", "item 45")).await;
    insert(&mut app).await;
    let units = MIXED.encode_utf16().count().to_string();
    assert_eq!(app.seen("NameLength").await, Some(units));
    let [yes, no] = ["confirmed", "not sent"];
    // As GTK4: the combo box popup has its own selection, which does not change the box.
    assert_eq!(got, [yes, yes, yes, yes, yes, no, yes, yes, no]);
}

#[tokio::test]
#[ignore = "opens a browser, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn chrome() {
    let dir = tempfile::tempdir().unwrap();
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/set/page.html");
    let mut command = Command::new("google-chrome");
    command
        .arg(format!(
            "--user-data-dir={}",
            dir.path().join("p").display()
        ))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--force-renderer-accessibility",
            "--disable-gpu",
            "--password-store=basic",
            "--window-size=700,800",
        ])
        .arg(format!("file://{}", page.display()))
        .env("ACCESSIBILITY_ENABLED", "1");
    let mut app = start(command, dir).await;
    let got = exercise(
        &mut app,
        ("Banana", "Fruits Banana"),
        ("button", "far button"),
    )
    .await;
    let [yes, no] = ["confirmed", "not sent"];
    // No EditableText (select all and type instead), no selecting through a closed combo box, and
    // tabs and list items go to the pointer: selecting one reaches it under a cover.
    assert_eq!(got, [no, yes, yes, yes, yes, no, no, no, yes]);
}

/// A person could not operate what is under a dialog, popover, overlay or disabled parent, so
/// neither may the accessibility interfaces: the pointer is left to do what a person would.
#[tokio::test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn covered() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/set/cover.py");
    for (toolkit, scene) in [
        ("gtk3", "base"),
        ("gtk3", "overlay"),
        ("gtk3", "popover"),
        ("gtk3", "disabled"),
        ("gtk4", "base"),
        ("gtk4", "overlay"),
        ("gtk4", "dialog"),
        ("gtk4", "disabled"),
    ] {
        let mut command = Command::new("/usr/bin/python3");
        command.arg(&fixture).args([toolkit, scene]);
        let mut app = start(command, tempfile::tempdir().unwrap()).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        for (role, label) in [
            ("button", "Under"),
            ("textbox", "Name"),
            ("spinbutton", "Count"),
        ] {
            let element = app.element(role, label, 0);
            let started = Instant::now();
            let how = app.values.operability(&element).await;
            println!(
                "{toolkit} {scene:8} {label:5} {:6.1} ms",
                started.elapsed().as_secs_f64() * 1e3
            );
            let offered = how.activate || how.edit || how.number;
            assert_eq!(
                offered,
                scene == "base",
                "{toolkit} {scene} {label}: {how:?}"
            );
            if scene != "base" {
                let click = InputEvent::Click(highdive_core::action::Button::Left);
                assert!(app.values.operate(&element, &click).await.is_err());
                let typed = InputEvent::Text(text("zz"));
                assert!(app.values.operate(&element, &typed).await.is_err());
                let k = app.set("number", element, ElementOp::Number(5.)).await;
                assert_eq!(k, "not sent");
            }
        }
        for key in ["Under", "Name", "Count"] {
            assert_eq!(
                app.seen(key).await,
                None,
                "{toolkit} {scene}: {key} changed"
            );
        }
    }
}
