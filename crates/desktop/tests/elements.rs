#![cfg(windows)]
//! UI Automation on the real desktop of a throwaway Windows machine, against the test window, WinForms, WPF,
//! Edge and what Windows ships: `cargo build -p highdive-desktop --example testwin`, then
//! `HIGHDIVE_TEST_DESKTOP=1 cargo test -p highdive-desktop --test elements -- --ignored --test-threads=1 --nocapture`.

mod support;

use highdive_core::{
    action::{Action, Button, Context, Effect, ElementOp, InputEvent, Risk, Target, Text, Window},
    budget,
    risk::input_risk,
};
use highdive_desktop::{
    Win32,
    elements::{Element, FieldQuery, Outcome, Values},
};
use std::{
    io::ErrorKind,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use support::{PATIENCE, TestWindow, desktop, wait_until};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = Command::new("taskkill")
            .args(["/t", "/f", "/pid", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.0.wait();
    }
}

fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join("Highdive controls é 窗口");
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn edge(page: &std::path::Path, profile: &str) -> App {
    let edge = [
        std::env::var("ProgramFiles(x86)"),
        std::env::var("ProgramFiles"),
    ]
    .into_iter()
    .flatten()
    .map(|root| PathBuf::from(root).join("Microsoft/Edge/Application/msedge.exe"))
    .find(|p| p.is_file())
    .expect("Edge is on every supported Windows");
    let profile = folder().join(profile);
    App(Command::new(edge)
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--window-size=900,700",
        ])
        .arg(page)
        .spawn()
        .unwrap())
}

/// Runs a script in Windows PowerShell, which has WinForms and WPF on every Windows.
fn script(name: &str, code: &str) -> App {
    run_in("powershell.exe".as_ref(), name, code)
}

fn run_in(powershell: &std::path::Path, name: &str, code: &str) -> App {
    let file = folder().join(name);
    std::fs::write(&file, format!("\u{feff}{code}")).unwrap();
    App(Command::new(powershell)
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(file)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .unwrap())
}

const WINFORMS: &str = r#"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$f = New-Object Windows.Forms.Form
$f.Text = 'Highdive WinForms'
$f.StartPosition = 'Manual'
$f.Location = '40,40'
$f.ClientSize = '420,520'
$y = 10
function Put($c, $name) {
    $c.Location = "10,$script:y"; $c.Width = 380; $script:y += 40
    if ($name) { $c.AccessibleName = $name }
    $f.Controls.Add($c)
    $c
}
$open = Put (New-Object Windows.Forms.Button)
$open.Text = 'Open question'
$open.add_Click({ [Windows.Forms.MessageBox]::Show($f, 'Delete the file rapport été 文件?', 'Confirm', 'YesNo') })
(Put (New-Object Windows.Forms.Button)).Text = 'Send'
(Put (New-Object Windows.Forms.CheckBox)).Text = 'Remember me'
(Put (New-Object Windows.Forms.RadioButton)).Text = 'Express'
$null = Put (New-Object Windows.Forms.TextBox) 'Recipient'
$secret = Put (New-Object Windows.Forms.TextBox) 'Secret'
$secret.UseSystemPasswordChar = $true
$secret.Text = 'hunter2'
$combo = Put (New-Object Windows.Forms.ComboBox) 'Size'
$combo.DropDownStyle = 'DropDownList'
$null = $combo.Items.AddRange(@('Small', 'Medium', 'Large'))
$combo.SelectedIndex = 0
$bar = Put (New-Object Windows.Forms.TrackBar) 'Volume'
$bar.Maximum = 10
$y += 10
[Windows.Forms.Application]::Run($f)
"#;

const WPF: &str = r#"
Add-Type -AssemblyName PresentationFramework
$w = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="Highdive WPF"
        Width="420" Height="420" Left="40" Top="40" WindowStartupLocation="Manual">
  <StackPanel>
    <Button Content="Publish"/>
    <CheckBox Content="Agree"/>
    <TextBox AutomationProperties.Name="Subject"/>
    <PasswordBox AutomationProperties.Name="Pin"/>
    <ComboBox AutomationProperties.Name="Colour" SelectedIndex="0">
      <ComboBoxItem Content="Red"/><ComboBoxItem Content="Green"/>
    </ComboBox>
    <Slider AutomationProperties.Name="Level" Maximum="10"/>
    <TabControl><TabItem Header="First"/><TabItem Header="Second"/></TabControl>
  </StackPanel>
</Window>
'@)
$null = $w.ShowDialog()
"#;

const PAGE: &str = r##"<!doctype html><html lang="de"><meta charset="utf-8"><title>Highdive page</title>
<button>Send</button> <a href="#there">A link</a>
<input aria-label="Recipient" value=""> <input type="password" aria-label="Passcode field" value="hunter2">
<label><input type="checkbox">Remember me</label>
<select aria-label="Size"><option>Small</option><option>Large</option></select>
<textarea aria-label="Body"></textarea>
<p>Read only words</p></html>
"##;

fn window_titled(desktop: &Win32, title: &str) -> u64 {
    wait_until(title, || {
        desktop
            .windows()
            .unwrap()
            .into_iter()
            .find(|w| w.title.contains(title))
            .map(|w| w.id)
    })
}

fn print(elements: &[Element]) {
    for e in elements {
        let r = e.rect;
        println!(
            "  {} {:?} at {},{} {}x{}",
            e.role, e.name, r.x, r.y, r.width, r.height
        );
    }
}

/// The map once it holds what is asked for: a window is shown before all of it is there.
async fn mapped(values: &mut Values, window: u64, has: &[(&str, &str)]) -> Vec<Element> {
    let end = Instant::now() + PATIENCE;
    loop {
        let map = values.map(window).await;
        if let Ok(map) = &map
            && has
                .iter()
                .all(|&(role, name)| map.iter().any(|e| e.role == role && e.name.contains(name)))
        {
            return map.clone();
        }
        if Instant::now() >= end {
            print(map.as_deref().unwrap_or_default());
            panic!("the map never had {has:?}: {map:?}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn find<'a>(map: &'a [Element], role: &str, name: &str) -> &'a Element {
    map.iter()
        .find(|e| e.role == role && e.name.contains(name))
        .unwrap_or_else(|| {
            print(map);
            panic!("no {role} {name:?}")
        })
}

async fn measure(values: &mut Values, window: u64, app: &str) {
    let mut times = Vec::new();
    let mut counts = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        let map = values.map(window).await.unwrap();
        times.push(start.elapsed());
        counts.push(map.len());
    }
    times.sort();
    counts.sort();
    println!(
        "LIST {app}: median {:?}, p95 {:?}, {}..{} elements",
        times[10], times[18], counts[0], counts[19]
    );
}

fn centre(e: &Element) -> (f64, f64) {
    (
        f64::from(e.rect.x + e.rect.width / 2),
        f64::from(e.rect.y + e.rect.height / 2),
    )
}

async fn risk(values: &mut Values, desktop: &Win32, window: u64, element: &Element) -> Risk {
    let target = values.target(window, Some(centre(element))).await;
    println!("  target of {:?}: {target:?}", element.name);
    let dialog = values.dialog(window).await;
    let context = Context {
        element: target,
        window: Some(Window {
            dialog,
            ..desktop.identity(window).unwrap()
        }),
    };
    Action {
        target: Target::Pointer,
        effect: Effect::Input(InputEvent::Click(Button::Left)),
    }
    .risk_in(&context)
}

async fn click(values: &mut Values, element: &Element) -> std::io::Result<()> {
    values
        .operate(element, &InputEvent::Click(Button::Left))
        .await
}

fn words(text: &str) -> ElementOp {
    ElementOp::Replace(Text {
        text: text.into(),
        sensitive: false,
    })
}

fn confirmed(outcome: Outcome) -> Option<String> {
    match outcome {
        Outcome::Confirmed(seen) => seen,
        other => panic!("not confirmed: {other:?}"),
    }
}

/// Sets the control, once more if a slow app did not show it in time: the same value twice changes nothing.
async fn set(values: &mut Values, element: &Element, op: &ElementOp) -> Option<String> {
    if let Outcome::Confirmed(seen) = values.set(element, op).await {
        return seen;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    confirmed(values.set(element, op).await)
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn the_test_window_is_listed_operated_and_read() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let mut window = TestWindow::open(&[]);
    let id = window.id();
    desktop.focus(id).await.unwrap();
    let map = mapped(
        &mut values,
        id,
        &[("button", "Send"), ("listitem", "Item 1")],
    )
    .await;
    print(&map);
    measure(&mut values, id, "Win32 test window").await;

    let password = window.rect("password");
    assert!(
        !map.iter().any(|e| e.rect == password),
        "password fields are not listed"
    );
    let masks = values.passwords(id).await.unwrap();
    assert_eq!(masks.len(), 1, "{masks:?}");
    assert!(
        masks[0].x <= password.x && masks[0].x + masks[0].width >= password.x + password.width,
        "{masks:?} covers {password:?}"
    );
    let target = values
        .target(id, Some(window.center("password")))
        .await
        .unwrap();
    assert_eq!(
        (target.role.as_str(), target.name.as_str()),
        ("password text", "")
    );
    let refused = values
        .at(window.center("password").0, window.center("password").1)
        .await
        .unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::PermissionDenied);

    let send = find(&map, "button", "Send").clone();
    assert_eq!(
        risk(&mut values, &desktop, id, &send).await,
        Risk::Irreversible
    );
    assert!(values.operability(&send).await.activate);
    let since = window.mark();
    click(&mut values, &send).await.unwrap();
    window.wait(since, "Send pressed", |e| {
        e["kind"] == "command" && e["control"] == "send"
    });

    let edit = window.rect("edit");
    let field = map
        .iter()
        .find(|e| {
            e.role == "textbox" && e.rect.y == edit.y - 1
                || e.role == "textbox" && e.rect.y == edit.y
        })
        .unwrap_or_else(|| panic!("no edit at {edit:?}"))
        .clone();
    let how = values.operability(&field).await;
    assert!(how.edit && how.replace, "{how:?}");
    let text = "Grüße مرحبا 窗口 🦊\nsecond line";
    let seen = confirmed(values.set(&field, &words(text)).await).unwrap();
    assert_eq!(seen.replace("\r\n", "\n").replace('\r', "\n"), text);

    click(&mut values, &field).await.unwrap();
    window.command("state");
    let sample = values
        .focused(Some(id), FieldQuery::Before)
        .await
        .unwrap()
        .expect("the focused field");
    assert_eq!(
        sample.text.replace("\r\n", "\n"),
        seen.replace("\r\n", "\n")
    );
    let target = sample.target.expect("a whole value of a plain field");
    assert!(target.is(field.handle.as_ref().unwrap()));
    let again = values
        .focused(Some(id), FieldQuery::After(Some(&target)))
        .await
        .unwrap();
    assert!(again.is_some());
    assert_eq!(
        values.at(centre(&field).0, centre(&field).1).await.unwrap(),
        Some(sample.text)
    );

    // A control that is not what the map showed is never operated.
    let renamed = Element {
        name: "Delete".into(),
        ..send.clone()
    };
    let since = window.mark();
    let refused = click(&mut values, &renamed).await.unwrap_err();
    println!("changed: {refused}");
    let moved = Element {
        rect: highdive_desktop::capture::filter::Rect {
            x: send.rect.x + 7,
            ..send.rect
        },
        ..send.clone()
    };
    click(&mut values, &moved).await.unwrap_err();
    assert!(window.command("disable"));
    assert!(!values.operability(&send).await.any(), "disabled");
    assert!(click(&mut values, &send).await.is_err());
    assert!(window.command("enable"));
    assert!(
        !window.events(since).iter().any(|e| e["kind"] == "command"),
        "nothing was pressed"
    );
    drop(window);
    let gone = click(&mut values, &send).await.unwrap_err();
    println!("vanished: {gone}");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn winforms_controls_are_set_and_a_dialog_does_not_block() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let _app = script("winforms.ps1", WINFORMS);
    let id = window_titled(&desktop, "Highdive WinForms");
    desktop.focus(id).await.unwrap();
    let map = mapped(
        &mut values,
        id,
        &[
            ("button", "Send"),
            ("combobox", "Size"),
            ("textbox", "Recipient"),
            ("checkbox", "Remember"),
            ("radio", "Express"),
            ("slider", "Volume"),
        ],
    )
    .await;
    print(&map);
    measure(&mut values, id, "WinForms").await;
    assert!(!map.iter().any(|e| e.name == "Secret"), "no password field");
    assert_eq!(values.passwords(id).await.unwrap().len(), 1);

    let send = find(&map, "button", "Send");
    assert_eq!(
        risk(&mut values, &desktop, id, send).await,
        Risk::Irreversible
    );
    let recipient = find(&map, "textbox", "Recipient");
    values.listen().await;
    click(&mut values, recipient).await.unwrap();
    values.listen().await;
    assert_eq!(
        confirmed(values.set(recipient, &words("Ada Ünï")).await).as_deref(),
        Some("Ada Ünï")
    );
    let heard = values.heard(true).await;
    println!("heard: {heard:?}");
    assert!(heard.is_some_and(|h| h.contains("Recipient")));
    let tick = find(&map, "checkbox", "Remember");
    assert!(values.operability(tick).await.activate);
    click(&mut values, tick).await.unwrap();
    let radio = find(&map, "radio", "Express");
    click(&mut values, radio).await.unwrap();
    let size = find(&map, "combobox", "Size");
    println!("combo: {:?}", values.operability(size).await);
    assert!(values.operability(size).await.choose);
    let large = ElementOp::Choose(Text {
        text: "Large".into(),
        sensitive: false,
    });
    assert_eq!(
        confirmed(values.set(size, &large).await).as_deref(),
        Some("Large")
    );
    let none = ElementOp::Choose(Text {
        text: "Huge".into(),
        sensitive: false,
    });
    assert!(matches!(values.set(size, &none).await, Outcome::NotSent(_)));
    let volume = find(&map, "slider", "Volume");
    assert!(values.operability(volume).await.number);
    // A track bar of this toolkit reports how far along it is, in percent, and takes a number in the same unit.
    assert_eq!(
        confirmed(values.set(volume, &ElementOp::Number(70.)).await).as_deref(),
        Some("70")
    );
    let too_far = values.set(volume, &ElementOp::Number(700.)).await;
    println!("slider to 700: {too_far:?}");
    assert!(
        matches!(&too_far, Outcome::NotSent(why) if why.kind() == ErrorKind::InvalidInput),
        "{too_far:?}"
    );

    let open = find(&map, "button", "Open question");
    let start = Instant::now();
    let clicked = click(&mut values, open).await;
    println!(
        "invoke that opens a dialog returned in {:?}: {clicked:?}",
        start.elapsed()
    );
    clicked.unwrap();
    assert!(start.elapsed() < budget::scaled(Duration::from_secs(2)));
    let dialog = window_titled_front(&desktop, id);
    let message = values.dialog(dialog).await;
    println!("dialog: {message:?}");
    assert!(message.contains("rapport été 文件"), "{message:?}");
    let asked = mapped(&mut values, dialog, &[("button", "Yes")]).await;
    let yes = find(&asked, "button", "Yes");
    let target = values.target(dialog, Some(centre(yes))).await.unwrap();
    println!("{target:?}");
    assert!(target.structure.in_dialog && target.structure.alert);
    assert!(target.structure.default);
    assert_eq!(
        risk(&mut values, &desktop, dialog, yes).await,
        Risk::Irreversible
    );
    // The window behind its dialog takes nothing.
    assert!(!values.operability(send).await.activate);
    let no = find(&asked, "button", "No");
    click(&mut values, no).await.unwrap();
}

fn window_titled_front(desktop: &Win32, window: u64) -> u64 {
    wait_until("the dialog", || {
        desktop.focused().filter(|&front| front != window)
    })
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn wpf_controls_are_set() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let _app = script("wpf.ps1", WPF);
    let id = window_titled(&desktop, "Highdive WPF");
    // A window that is still loading takes no messages yet, and is refused as hung.
    let end = Instant::now() + PATIENCE;
    while let Err(why) = desktop.focus(id).await {
        assert!(Instant::now() < end, "{why}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let map = mapped(
        &mut values,
        id,
        &[
            ("button", "Publish"),
            ("combobox", "Colour"),
            ("tab", "Second"),
        ],
    )
    .await;
    print(&map);
    measure(&mut values, id, "WPF").await;
    assert!(!map.iter().any(|e| e.name == "Pin"));
    assert_eq!(values.passwords(id).await.unwrap().len(), 1);
    let publish = find(&map, "button", "Publish");
    assert_eq!(
        risk(&mut values, &desktop, id, publish).await,
        Risk::Irreversible
    );
    let subject = find(&map, "textbox", "Subject");
    set(&mut values, subject, &words("Über uns")).await;
    // Its text box, unlike that of WinForms, has a text pattern.
    click(&mut values, subject).await.unwrap();
    set(&mut values, subject, &ElementOp::SelectText).await;
    assert_eq!(
        values.selected_text(id).await,
        Some(("Über uns".to_owned(), false))
    );
    let colour = find(&map, "combobox", "Colour");
    let green = ElementOp::Choose(Text {
        text: "Green".into(),
        sensitive: false,
    });
    set(&mut values, colour, &green).await;
    let level = find(&map, "slider", "Level");
    set(&mut values, level, &ElementOp::Number(4.)).await;
    let second = find(&map, "tab", "Second");
    assert!(values.operability(second).await.select);
    set(&mut values, second, &ElementOp::Select).await;
}

/// The field xterm.js, the terminal of VS Code and other editors, takes its keys through.
const XTERM: &str = r#"<!doctype html><meta charset="utf-8"><title>Highdive shell page</title>
<textarea class="xterm-helper-textarea" aria-label="Terminal 1, bash" autofocus></textarea>"#;

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_terminal_inside_a_page_is_known_as_one() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let page = folder().join("shell.html");
    std::fs::write(&page, XTERM).unwrap();
    let _app = edge(&page, "xterm");
    let id = window_titled(&desktop, "Highdive shell page");
    desktop.focus(id).await.unwrap();
    let end = Instant::now() + PATIENCE;
    let target = loop {
        let target = values.target(id, None).await;
        if target.as_ref().is_some_and(|t| t.role == "terminal") {
            break target;
        }
        assert!(
            Instant::now() < end,
            "not a terminal: {target:?}\n{}",
            powershell(FOCUS)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    // Keys go to a shell, and what the field holds is not the screen: nothing is read back from it.
    let ctx = Context {
        window: desktop.identity(id),
        element: target,
    };
    let typed = InputEvent::Text(Text {
        text: "ls".into(),
        sensitive: false,
    });
    assert_eq!(input_risk(&typed, &ctx), Risk::Irreversible);
    let sample = values.focused(Some(id), FieldQuery::Before).await.unwrap();
    assert!(sample.is_none_or(|s| s.target.is_none()));
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_page_in_edge_is_listed_with_its_passwords_masked() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let page = folder().join("page.html");
    std::fs::write(&page, PAGE).unwrap();
    let _app = edge(&page, "edge");
    let id = window_titled(&desktop, "Highdive page");
    desktop.focus(id).await.unwrap();
    let start = Instant::now();
    // A browser builds a page's tree only once asked. The first list waits for it as long as it may; a browser
    // that has just started can take longer still.
    let mut lists = 1;
    let mut first = values.map(id).await.unwrap();
    println!("first list after {:?}:", start.elapsed());
    print(&first);
    while !first.iter().any(|e| e.name == "Send") {
        assert!(start.elapsed() < budget::scaled(Duration::from_secs(3)));
        first = values.map(id).await.unwrap();
        lists += 1;
    }
    println!("the page in list {lists}, after {:?}", start.elapsed());
    let map = mapped(
        &mut values,
        id,
        &[
            ("button", "Send"),
            ("textbox", "Recipient"),
            ("textbox", "Body"),
        ],
    )
    .await;
    println!("the page's controls after {:?}", start.elapsed());
    print(&map);
    measure(&mut values, id, "Edge").await;
    assert!(!map.iter().any(|e| e.name.contains("Passcode")));
    let masks = values.passwords(id).await.unwrap();
    assert_eq!(masks.len(), 1, "{masks:?}");
    let send = find(&map, "button", "Send");
    assert_eq!(
        risk(&mut values, &desktop, id, send).await,
        Risk::Irreversible
    );
    // In a web page nothing is pressed for the user: the pointer goes there.
    assert!(!values.operability(send).await.activate);
    let recipient = find(&map, "textbox", "Recipient");
    assert_eq!(
        confirmed(values.set(recipient, &words("Zoë")).await).as_deref(),
        Some("Zoë")
    );
    click(&mut values, recipient).await.unwrap();
    values.listen().await;
    let body = find(&map, "textbox", "Body");
    click(&mut values, body).await.unwrap();
    let heard = values.heard(false).await;
    println!("heard: {heard:?}");
    assert!(heard.is_some_and(|h| h.contains("Body")));
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn what_windows_ships_is_listed() {
    let desktop = desktop();
    let mut values = Values::new(desktop);

    let file = folder().join("notes é.txt");
    std::fs::write(&file, "first line\r\nsecond").unwrap();
    {
        let _app = App(Command::new("notepad.exe").arg(&file).spawn().unwrap());
        let id = window_titled(&desktop, "notes é");
        desktop.focus(id).await.unwrap();
        let map = mapped(&mut values, id, &[("textbox", "")]).await;
        println!("Notepad:");
        print(&map);
        measure(&mut values, id, "Notepad").await;
        let editor = map
            .iter()
            .max_by_key(|e| {
                i64::from(e.rect.width) * i64::from(e.rect.height) * i64::from(e.role == "textbox")
            })
            .unwrap();
        click(&mut values, editor).await.unwrap();
        let sample = values
            .focused(Some(id), FieldQuery::Before)
            .await
            .unwrap()
            .expect("the editor");
        assert!(sample.text.starts_with("first line"), "{:?}", sample.text);
        assert!(sample.target.is_some() && sample.edit.is_some());
        let classic = Command::new("taskkill")
            .args(["/f", "/im", "Notepad.exe"])
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .status();
        let _ = classic;
    }

    {
        Command::new("explorer.exe")
            .arg("ms-settings:")
            .status()
            .unwrap();
        let id = window_titled(&desktop, "Settings");
        desktop.focus(id).await.unwrap();
        let map = mapped(&mut values, id, &[("listitem", "")]).await;
        println!("Settings:");
        print(&map);
        measure(&mut values, id, "Settings (WinUI)").await;
        let _ = Command::new("taskkill")
            .args(["/f", "/im", "SystemSettings.exe"])
            .status();
    }

    // Started by the shell, so that it gets a console window and handles of its own.
    let _app = script(
        "console.ps1",
        "Start-Process conhost.exe 'cmd.exe /k title Highdive console' -Wait",
    );
    let id = window_titled(&desktop, "Highdive console");
    desktop.focus(id).await.unwrap();
    let start = Instant::now();
    let map = values.map(id).await.unwrap();
    println!("console: {} elements in {:?}", map.len(), start.elapsed());
    print(&map);
    let target = values
        .target(id, None)
        .await
        .expect("the console takes the keys");
    assert_eq!(target.role, "terminal");
    let sample = values.focused(Some(id), FieldQuery::Before).await.unwrap();
    assert!(
        sample.is_none_or(|s| s.target.is_none()),
        "no proof from a console"
    );
}

fn threads_and_handles() -> (usize, u32, usize) {
    use windows::Win32::System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount},
    };
    // SAFETY: the structures say their own sizes, and the snapshot is closed by its owner.
    unsafe {
        let snapshot =
            windows::core::Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap());
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut threads = 0;
        let mut more = Thread32First(*snapshot, &mut entry);
        while more.is_ok() {
            threads += usize::from(entry.th32OwnerProcessID == GetCurrentProcessId());
            more = Thread32Next(*snapshot, &mut entry);
        }
        let mut handles = 0;
        GetProcessHandleCount(GetCurrentProcess(), &mut handles).unwrap();
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        assert!(
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut memory,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
            .as_bool()
        );
        (threads, handles, memory.WorkingSetSize / 1024)
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "takes over the screen"]
async fn a_frozen_app_ends_in_time_and_piles_nothing_up() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let mut frozen = TestWindow::open(&["--title", "Highdive frozen"]);
    let other = TestWindow::open(&["--title", "Highdive other", "--at", "720", "40"]);
    let (stuck, mut fine) = (frozen.id(), other.id());
    mapped(&mut values, stuck, &[("button", "Send")]).await;
    mapped(&mut values, fine, &[("button", "Send")]).await;
    let limit = budget::scaled(Duration::from_secs(2));

    // Takes no messages at all.
    assert!(frozen.command("freeze"));
    let before = threads_and_handles();
    let mut slowest = Duration::ZERO;
    for _ in 0..50 {
        let start = Instant::now();
        let refused = values.map(stuck).await.unwrap_err();
        slowest = slowest.max(start.elapsed());
        assert_eq!(refused.kind(), ErrorKind::TimedOut, "{refused}");
        assert!(values.target(stuck, None).await.is_none());
    }
    let after = threads_and_handles();
    println!("frozen: slowest refusal {slowest:?}; threads, handles, KiB {before:?} -> {after:?}");
    assert!(slowest < limit);
    assert!(after.0 <= before.0 + 2 && after.1 <= before.1 + 30);
    let start = Instant::now();
    assert!(!values.map(fine).await.unwrap().is_empty());
    println!("the next app at once: {:?}", start.elapsed());
    assert!(start.elapsed() < limit);
    frozen.command("thaw");

    // Takes messages, and hangs once it is asked about its controls. The app used beside it is Notepad: the test
    // window writes down every message it gets, which this process then holds on to and would count as growth.
    let file = folder().join("measure.txt");
    std::fs::write(&file, "kept").unwrap();
    let _notepad = App(Command::new("notepad.exe").arg(&file).spawn().unwrap());
    fine = window_titled(&desktop, "measure");
    desktop.focus(fine).await.unwrap();
    for _ in 0..50 {
        values.map(fine).await.unwrap();
    }
    let early = threads_and_handles();
    for _ in 0..200 {
        values.map(fine).await.unwrap();
    }
    let late = threads_and_handles();
    println!("200 lists of a live app: threads, handles, KiB {early:?} -> {late:?}");
    assert!(late.1 <= early.1 + 30 && late.2 <= early.2 + 20_000);

    let before = threads_and_handles();
    let mut slowest = Duration::ZERO;
    let mut timer = 0;
    for _ in 0..50 {
        assert!(frozen.command("deaf"));
        let start = Instant::now();
        // Stop is a future beside this one: it must keep running while the app is asked.
        let ticking = async {
            loop {
                tokio::time::sleep(Duration::from_millis(20)).await;
                timer += 1;
            }
        };
        let answer = tokio::select! {
            answer = values.map(stuck) => answer,
            () = ticking => unreachable!(),
        };
        slowest = slowest.max(start.elapsed());
        let refused = answer.unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::TimedOut, "{refused}");
        let start = Instant::now();
        assert!(!values.map(fine).await.unwrap().is_empty(), "the next app");
        assert!(start.elapsed() < limit, "{:?}", start.elapsed());
        let since = frozen.mark();
        frozen.send("thaw");
        frozen.wait(since, "the thaw", |e| e["command"] == "thaw");
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let after = threads_and_handles();
    println!(
        "deaf: slowest {slowest:?}, {timer} ticks; threads, handles, KiB {before:?} -> {after:?}"
    );
    assert!(slowest < budget::scaled(Duration::from_secs(4)));
    assert!(timer > 50, "the runtime was never blocked");
    assert!(after.0 <= before.0 + 8 && after.1 <= before.1 + 200 && after.2 <= before.2 + 40_000);
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn stop_before_an_effect_leaves_the_app_untouched() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let mut window = TestWindow::open(&["--title", "Highdive stop"]);
    let id = window.id();
    let map = mapped(&mut values, id, &[("button", "Send")]).await;
    let send = find(&map, "button", "Send").clone();
    let edit = window.rect("edit");
    let field = map
        .iter()
        .find(|e| e.role == "textbox" && (e.rect.y - edit.y).abs() <= 1)
        .unwrap()
        .clone();
    let pressed = |e: &serde_json::Value| e["kind"] == "command" && e["control"] == "send";
    let since = window.mark();

    // The app hangs while the control is checked, which is when Stop comes: the future is dropped.
    for write in [false, true] {
        assert!(window.command("deaf"));
        let stopped = tokio::time::timeout(Duration::from_millis(300), async {
            if write {
                values.set(&field, &words("too late")).await;
            } else {
                let _ = click(&mut values, &send).await;
            }
        })
        .await;
        assert!(stopped.is_err(), "the app was asked and did not answer yet");
        let thawed = window.mark();
        window.send("thaw");
        window.wait(thawed, "the thaw", |e| e["command"] == "thaw");
        // Runs after what was left behind.
        values.map(id).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !window.events(since).iter().any(pressed),
        "clicked after Stop"
    );
    let held = values.at(centre(&field).0, centre(&field).1).await.unwrap();
    assert!(
        !held.unwrap_or_default().contains("too late"),
        "written after Stop"
    );

    // Without Stop the same click lands.
    click(&mut values, &send).await.unwrap();
    window.wait(since, "Send pressed", pressed);
}

/// A window this heavy may be too busy to list in time: what matters is that each try ends, and says which.
async fn lists(values: &mut Values, window: u64, app: &str) {
    for _ in 0..5 {
        let start = Instant::now();
        let listed = values.map(window).await.map(|map| map.len());
        println!("LIST {app}: {listed:?} in {:?}", start.elapsed());
        assert!(start.elapsed() < budget::scaled(Duration::from_secs(8)));
    }
}

/// Times ten searches for password fields, which every picture waits for.
async fn search(
    values: &mut Values,
    window: u64,
    app: &str,
) -> Vec<highdive_desktop::capture::filter::Rect> {
    let mut times = Vec::new();
    let mut masks = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        // Too busy to answer in time is an answer too: then the picture goes without masks.
        match values.passwords(window).await {
            Ok(found) => masks = found,
            Err(why) => assert_eq!(why.kind(), std::io::ErrorKind::TimedOut, "{why}"),
        }
        times.push(start.elapsed());
        assert!(start.elapsed() < budget::scaled(Duration::from_secs(8)));
    }
    times.sort();
    println!(
        "PASSWORDS {app}: median {:?}, max {:?}, {} found",
        times[5],
        times[9],
        masks.len()
    );
    masks
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn heavy_windows_are_searched_for_passwords_in_time() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    for rows in [1_000, 5_000, 20_000] {
        let page = folder().join(format!("heavy{rows}.html"));
        let row =
            |i| format!("<div><a href=#x>Link {i}</a> <button>Button {i}</button> text</div>");
        let body: String = (0..rows).map(row).collect();
        let secret = "<input type=password value=hunter2>";
        let html =
            format!("<!doctype html><title>Highdive heavy {rows}</title>{secret}{body}{secret}");
        std::fs::write(&page, html).unwrap();
        let _app = edge(&page, &format!("heavy{rows}"));
        let id = window_titled(&desktop, &format!("Highdive heavy {rows}"));
        desktop.focus(id).await.unwrap();
        // Asking turns the browser's accessibility on; the whole tree of a long page takes it a while to build.
        let _ = values.map(id).await;
        let start = Instant::now();
        // No answer in time is not the field yet.
        while values
            .passwords(id)
            .await
            .map_or(true, |found| found.is_empty())
            && start.elapsed() < budget::scaled(Duration::from_secs(40))
        {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        println!(
            "Edge showed the field of {rows} rows after {:?}",
            start.elapsed()
        );
        let masks = search(&mut values, id, &format!("Edge, {rows} rows")).await;
        // Longer pages may not be searched within the limit on every machine.
        assert!(rows > 1_000 || !masks.is_empty(), "the field in view");
        lists(&mut values, id, &format!("Edge, {rows} rows")).await;
    }

    let big = folder().join("manyfiles");
    std::fs::create_dir_all(&big).unwrap();
    for i in 0..5_000 {
        std::fs::write(big.join(format!("file {i}.txt")), "x").unwrap();
    }
    Command::new("explorer.exe").arg(&big).status().unwrap();
    let id = window_titled(&desktop, "manyfiles");
    desktop.focus(id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    search(&mut values, id, "Explorer, 5000 files").await;
    lists(&mut values, id, "Explorer, 5000 files").await;
    let _close = script(
        "close.ps1",
        "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }",
    );

    let code = PathBuf::from("C:/Program Files/Microsoft VS Code/Code.exe");
    if code.is_file() {
        let _app = App(Command::new(code)
            .arg(format!(
                "--user-data-dir={}",
                folder().join("code").display()
            ))
            .arg(folder())
            .spawn()
            .unwrap());
        let id = window_titled(&desktop, "Visual Studio Code");
        desktop.focus(id).await.unwrap();
        tokio::time::sleep(Duration::from_secs(8)).await;
        search(&mut values, id, "VS Code").await;
    } else {
        println!("PASSWORDS VS Code: not installed here");
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
}

fn powershell(code: &str) -> String {
    let done = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", code])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8_lossy(&done.stdout).into_owned()
}

fn press(keys: &str) {
    powershell(&format!(
        "Add-Type -AssemblyName System.Windows.Forms; [Windows.Forms.SendKeys]::SendWait('{keys}')"
    ));
}

/// The focused control and what it is in, as UI Automation names them: what a failure is judged by.
const FOCUS: &str = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$walk = [Windows.Automation.TreeWalker]::ControlViewWalker
$e = [Windows.Automation.AutomationElement]::FocusedElement
while ($e -and $e -ne [Windows.Automation.AutomationElement]::RootElement) {
    $c = $e.Current
    "  $($c.ControlType.ProgrammaticName) id=$($c.AutomationId) class=$($c.ClassName) framework=$($c.FrameworkId) name=$($c.Name)"
    $e = $walk.GetParent($e)
}
"#;

/// The window of a class whose title holds `title`, brought to the front. The machine may have others open.
async fn window_of(desktop: &Win32, class: &str, title: &str) -> u64 {
    let id = wait_until(title, || {
        desktop
            .windows()
            .unwrap()
            .into_iter()
            .find(|w| {
                w.title.contains(title) && desktop.identity(w.id).is_some_and(|i| i.class == class)
            })
            .map(|w| w.id)
    });
    desktop.focus(id).await.unwrap();
    id
}

/// Whether Enter and typing on what has the keyboard are asked about.
async fn asks(values: &mut Values, desktop: &Win32, window: u64, what: &str) -> [bool; 2] {
    // The keyboard moves some time after the key that moves it.
    let end = Instant::now() + PATIENCE;
    let element = loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let element = values.target(window, None).await;
        if element.as_ref().is_some_and(|e| e.role == "textbox") || Instant::now() >= end {
            break element;
        }
    };
    let ctx = Context {
        window: desktop.identity(window),
        element,
    };
    println!(
        "{what}: {:?} {:?}\n{}",
        ctx.window,
        ctx.element,
        powershell(FOCUS)
    );
    [
        InputEvent::Chord(vec![28]),
        InputEvent::Text(Text {
            text: "C:\\Windows".into(),
            sensitive: false,
        }),
    ]
    .map(|event| input_risk(&event, &ctx) == Risk::Irreversible)
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn what_is_typed_into_a_run_box_or_an_address_bar_asks_first() {
    let desktop = desktop();
    let mut values = Values::new(desktop);
    let mut found = Vec::new();

    // The dialog that Run in the menu of the Start button opens, which explorer.exe hosts.
    powershell("(New-Object -ComObject Shell.Application).FileRun()");
    let run = window_of(&desktop, "#32770", "Run").await;
    found.push((
        "Run",
        asks(&mut values, &desktop, run, "Run").await,
        [true, true],
    ));
    press("{ESC}");

    let _explorer = App(Command::new("explorer.exe").arg(folder()).spawn().unwrap());
    let explorer = window_of(&desktop, "CabinetWClass", "Highdive controls").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    press("%d");
    let address = asks(&mut values, &desktop, explorer, "address bar").await;
    found.push(("address bar", address, [true, true]));
    press("{ESC}{ESC}^e");
    let search = asks(&mut values, &desktop, explorer, "Explorer search").await;
    found.push(("Explorer search", search, [false, false]));
    powershell(
        "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }",
    );

    // Under another name: a dialog of powershell.exe itself counts as a terminal's.
    let host = folder().join("dialogs.exe");
    let system = std::env::var("SystemRoot").unwrap();
    std::fs::copy(
        PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        &host,
    )
    .unwrap();
    for kind in ["OpenFileDialog", "SaveFileDialog"] {
        let _dialog = run_in(
            &host,
            "dialog.ps1",
            &format!(
                "Add-Type -AssemblyName System.Windows.Forms\n$d = New-Object Windows.Forms.{kind}\n\
                 $d.Title = 'Highdive {kind}'\n$null = $d.ShowDialog()"
            ),
        );
        let dialog = window_of(&desktop, "#32770", kind).await;
        let name = asks(&mut values, &desktop, dialog, kind).await;
        found.push((kind, name, [false, false]));
        // The dialog's own address bar runs what is typed there, as Explorer's does.
        press("%d");
        let address = asks(&mut values, &desktop, dialog, "dialog address bar").await;
        found.push(("dialog address bar", address, [true, true]));
    }

    let _manager = App(Command::new("taskmgr.exe").spawn().unwrap());
    window_of(&desktop, "TaskManagerWindow", "Task Manager").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    powershell(
        r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$a = [Windows.Automation.AutomationElement]
$window = $a::RootElement.FindFirst('Children', (New-Object Windows.Automation.PropertyCondition($a::ClassNameProperty, 'TaskManagerWindow')))
$button = $window.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition($a::NameProperty, 'Run new task')))
$button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
"#,
    );
    let task = window_of(&desktop, "#32770", "Create new task").await;
    found.push((
        "Run new task",
        asks(&mut values, &desktop, task, "Run new task").await,
        [true, true],
    ));
    press("{ESC}");

    for (what, asked, wanted) in &found {
        println!("{what}: Enter and typing ask {asked:?}, wanted {wanted:?}");
    }
    assert!(found.iter().all(|(_, asked, wanted)| asked == wanted));
}
