use super::*;
use crate::{fake::*, tools::parse};
use highdive_core::action::{Button, Text};

fn run(tools: &mut Tools<Fake>, name: &str, args: &str) -> ToolResult {
    let call = parse(name, args).unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(tools.run("1", call))
}

fn events(s: &Shared) -> Vec<InputEvent> {
    std::mem::take(&mut *s.events.lock().unwrap())
}

#[test]
fn screenshot_and_zoom_show_pixels_without_input() {
    let (mut t, s) = tools(true);
    assert!(
        !run(&mut t, "zoom", r#"{"region":{"x":0,"y":0,"w":10,"h":10}}"#).ok,
        "zoom needs a screenshot first"
    );
    let shot = run(&mut t, "screenshot", "{}");
    assert!(shot.ok);
    assert_eq!(
        (
            shot.image.as_ref().unwrap().width,
            shot.image.as_ref().unwrap().height
        ),
        (1280, 720)
    );
    let zoom = run(&mut t, "zoom", r#"{"region":{"x":10,"y":20,"w":4,"h":2}}"#);
    let crop = zoom.image.unwrap();
    assert_eq!((crop.width, crop.height), (4, 2));
    // First pixel of the crop is pixel (10, 20) of the frame.
    assert_eq!(crop.bgr[..3], [10, 20, 7]);
    assert!(
        !run(
            &mut t,
            "zoom",
            r#"{"region":{"x":5000,"y":0,"w":10,"h":10}}"#
        )
        .ok
    );
    assert!(events(&s).is_empty());
    assert_eq!(*s.approvals.lock().unwrap(), 0, "looking needs no approval");
}

#[test]
fn pointer_tools_map_model_pixels_to_logical_points() {
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "{}");
    // Model (100, 60) is logical (100 + 100 / 2, 50 + 60 / 2).
    let (x, y) = (150., 80.);
    assert!(run(&mut t, "move", r#"{"at":{"x":100,"y":60}}"#).ok);
    assert_eq!(events(&s), [InputEvent::Move { x, y }]);
    assert!(run(&mut t, "click", r#"{"at":{"x":100,"y":60}}"#).ok);
    assert_eq!(
        events(&s),
        [InputEvent::Move { x, y }, InputEvent::Click(Button::Left)]
    );
    run(
        &mut t,
        "click",
        r#"{"at":{"x":100,"y":60},"button":"right"}"#,
    );
    assert_eq!(events(&s)[1], InputEvent::Click(Button::Right));
    run(
        &mut t,
        "click",
        r#"{"at":{"x":100,"y":60},"button":"double"}"#,
    );
    assert_eq!(events(&s)[1], InputEvent::DoubleClick(Button::Left));
    assert!(
        run(
            &mut t,
            "drag",
            r#"{"from":{"x":100,"y":60},"to":{"x":300,"y":200}}"#
        )
        .ok
    );
    assert_eq!(
        events(&s),
        [
            InputEvent::Move { x, y },
            InputEvent::Drag { x: 250., y: 150. }
        ]
    );
}

fn context(role: &str, name: &str) -> highdive_core::action::Context {
    highdive_core::action::Context {
        element: Some(highdive_core::action::Element {
            role: role.into(),
            name: name.into(),
        }),
        window: None,
    }
}

#[test]
fn ordinary_input_needs_no_approval_but_commits_do_and_a_refusal_stops_them() {
    let (mut t, s) = tools(false);
    run(&mut t, "screenshot", "{}");
    for (name, args) in [
        ("click", r#"{"at":{"x":1,"y":1}}"#),
        ("type_text", r#"{"text":"hi"}"#),
        ("press_keys", r#"{"keys":["ctrl","l"]}"#),
        ("scroll", r#"{"direction":"down"}"#),
    ] {
        assert!(run(&mut t, name, args).ok, "{name}");
    }
    assert_eq!(events(&s).len(), 2 + 1 + 1 + 2);
    assert_eq!(*s.approvals.lock().unwrap(), 0);

    // Clicking Send is put to the trusted prompt; refused, it never reaches the desktop.
    *s.context.lock().unwrap() = context("push button", "Send");
    let r = run(&mut t, "click", r#"{"at":{"x":1,"y":1}}"#);
    assert!(!r.ok && r.text.contains("did not approve"), "{}", r.text);
    assert_eq!(
        events(&s),
        [InputEvent::Move { x: 100.5, y: 50.5 }],
        "only the move ran"
    );
    // So is Enter when nothing is known about the target.
    *s.context.lock().unwrap() = Default::default();
    assert!(!run(&mut t, "press_keys", r#"{"keys":["enter"]}"#).ok);
    assert!(events(&s).is_empty());
    assert_eq!(*s.approvals.lock().unwrap(), 2);
    // A password field is handed back to the user, never asked about.
    *s.context.lock().unwrap() = context("password text", "كلمة المرور");
    let r = run(&mut t, "type_text", r#"{"text":"secret"}"#);
    assert!(!r.ok && r.text.contains("for the user"), "{}", r.text);
    assert!(events(&s).is_empty());
    assert_eq!(*s.approvals.lock().unwrap(), 2);

    // Approved, the same click goes through.
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "{}");
    *s.context.lock().unwrap() = context("push button", "إرسال");
    assert!(run(&mut t, "click", r#"{"at":{"x":1,"y":1}}"#).ok);
    assert_eq!(
        *s.approvals.lock().unwrap(),
        1,
        "the move needed none, the click one"
    );
}

#[test]
fn keyboard_tools_type_text_and_resolve_chords() {
    let (mut t, s) = tools(true);
    assert!(run(&mut t, "type_text", r#"{"text":"héllo","sensitive":true}"#).ok);
    assert_eq!(
        events(&s),
        [InputEvent::Text(Text {
            text: "héllo".into(),
            sensitive: true
        })]
    );
    assert!(run(&mut t, "type_text", r#"{"text":"x"}"#).ok);
    assert!(matches!(&events(&s)[0], InputEvent::Text(x) if !x.sensitive));
    assert!(run(&mut t, "press_keys", r#"{"keys":["Ctrl","L"]}"#).ok);
    assert_eq!(events(&s), [InputEvent::Chord(vec![29, 38])]);
    assert!(run(&mut t, "press_keys", r#"{"keys":["ctrl","shift","tab"]}"#).ok);
    assert_eq!(events(&s), [InputEvent::Chord(vec![29, 42, 15])]);
    for bad in [
        r#"["l","ctrl"]"#,
        r#"["ctrl","ctrl"]"#,
        r#"["ctrl","z"]"#,
        r#"["hyperspace"]"#,
        r#"["a","l"]"#,
    ] {
        let r = run(&mut t, "press_keys", &format!(r#"{{"keys":{bad}}}"#));
        assert!(!r.ok, "{bad}");
    }
    assert!(events(&s).is_empty());
}

#[test]
fn scroll_defaults_to_the_focused_window_centre() {
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "{}");
    assert!(run(&mut t, "scroll", r#"{"direction":"down"}"#).ok);
    assert_eq!(
        events(&s),
        [
            InputEvent::Move { x: 420., y: 230. },
            InputEvent::Scroll { dx: 0, dy: 3 }
        ]
    );
    run(
        &mut t,
        "scroll",
        r#"{"direction":"left","amount":2,"at":{"x":0,"y":0}}"#,
    );
    assert_eq!(
        events(&s),
        [
            InputEvent::Move { x: 100., y: 50. },
            InputEvent::Scroll { dx: -2, dy: 0 }
        ]
    );
    run(&mut t, "scroll", r#"{"direction":"up","amount":1}"#);
    assert_eq!(events(&s)[1], InputEvent::Scroll { dx: 0, dy: -1 });
}

#[test]
fn stale_outside_and_element_targets_are_refused() {
    let (mut t, s) = tools(true);
    assert!(
        !run(&mut t, "click", r#"{"at":{"x":5,"y":5}}"#).ok,
        "no screenshot yet"
    );
    run(&mut t, "screenshot", "{}");
    assert!(
        !run(&mut t, "click", r#"{"at":{"x":1280,"y":5}}"#).ok,
        "outside the image"
    );
    assert!(
        !run(&mut t, "click", r#"{"element":"e1"}"#).ok,
        "no element map"
    );
    // The window moved after the screenshot: the old point no longer means the same place.
    s.layout.lock().unwrap().replace(vec![window(900.)]);
    let r = run(&mut t, "click", r#"{"at":{"x":100,"y":60}}"#);
    assert!(!r.ok && r.text.contains("Stale"), "{}", r.text);
    assert!(events(&s).is_empty());
    // A new screenshot makes points valid again.
    run(&mut t, "screenshot", "{}");
    assert!(run(&mut t, "click", r#"{"at":{"x":100,"y":60}}"#).ok);
}

#[test]
fn read_text_returns_the_value_under_the_region_centre_and_says_when_there_is_none() {
    let (mut t, s) = tools(true);
    let region = r#"{"region":{"x":90,"y":50,"w":20,"h":20}}"#;
    assert!(
        !run(&mut t, "read_text", region).ok,
        "needs a screenshot first"
    );
    run(&mut t, "screenshot", "{}");
    let r = run(&mut t, "read_text", region);
    assert!(r.ok && r.text.contains("no text"), "{}", r.text);
    *s.under.lock().unwrap() = Some("Total: 42".into());
    let r = run(&mut t, "read_text", region);
    assert!(r.ok && r.text.contains("Total: 42"), "{}", r.text);
    // The centre (100, 60) of the model image is logical (150, 80).
    assert_eq!(*s.asked.lock().unwrap(), Some((150., 80.)));
    assert!(
        !run(&mut t, "read_text", r#"{"element":"3"}"#).ok,
        "no element map yet"
    );
    assert!(events(&s).is_empty(), "reading sends no input");
}

#[test]
fn tools_outside_this_slice_say_so() {
    let (mut t, s) = tools(true);
    assert!(!run(&mut t, "open_url", r#"{"url":"https://example.com"}"#).ok);
    assert!(events(&s).is_empty());
}

#[test]
fn an_action_that_changes_nothing_is_reported_never_success() {
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "{}");
    *s.inert.lock().unwrap() = true;
    for (name, args) in [
        ("click", r#"{"at":{"x":100,"y":60}}"#),
        ("scroll", r#"{"direction":"down"}"#),
        (
            "drag",
            r#"{"from":{"x":100,"y":60},"to":{"x":300,"y":200}}"#,
        ),
    ] {
        let r = run(&mut t, name, args);
        assert!(
            !r.ok && r.text.contains("no visible change"),
            "{name}: {}",
            r.text
        );
    }
    // Moving, and a shortcut that shows nothing, are not failures.
    assert!(run(&mut t, "move", r#"{"at":{"x":100,"y":60}}"#).ok);
    let keys = run(&mut t, "press_keys", r#"{"keys":["ctrl","l"]}"#);
    assert!(keys.ok && keys.text.contains("no visible change"));
    *s.inert.lock().unwrap() = false;
    let r = run(&mut t, "click", r#"{"at":{"x":100,"y":60}}"#);
    assert!(r.ok && r.text == "clicked", "{}", r.text);
}

#[test]
fn typing_is_read_back_and_dropped_characters_are_never_success() {
    let (mut t, s) = tools(true);
    *s.field.lock().unwrap() = Some(String::new());
    *s.lose.lock().unwrap() = vec![1, 3];
    let r = run(&mut t, "type_text", r#"{"text":"hello world"}"#);
    assert!(!r.ok, "{}", r.text);
    assert!(
        r.text.contains("did not arrive intact") && r.text.contains("hlo world"),
        "{}",
        r.text
    );
    assert!(r.text.contains("11 characters"), "{}", r.text);
    // The same text arriving whole is success, and an unchanged field counts as lost text.
    *s.lose.lock().unwrap() = vec![];
    *s.field.lock().unwrap() = Some("a".into());
    let r = run(&mut t, "type_text", r#"{"text":"hello world"}"#);
    assert!(r.ok && r.text.contains("holds the text"), "{}", r.text);
    *s.lose.lock().unwrap() = (0..11).collect();
    assert!(!run(&mut t, "type_text", r#"{"text":"hello world"}"#).ok);
}

#[test]
fn secrets_and_unreadable_fields_are_not_read_back() {
    let (mut t, s) = tools(true);
    *s.field.lock().unwrap() = Some(String::new());
    *s.lose.lock().unwrap() = vec![0];
    let r = run(
        &mut t,
        "type_text",
        r#"{"text":"hunter2","sensitive":true}"#,
    );
    assert!(r.ok && r.text.contains("not readable"), "{}", r.text);
    let r = run(&mut t, "type_text", r#"{"text":"a\nb"}"#);
    assert!(r.ok && r.text.contains("not readable"), "{}", r.text);
    // No accessible value: the frame is the only evidence.
    *s.field.lock().unwrap() = None;
    assert!(run(&mut t, "type_text", r#"{"text":"hi"}"#).ok);
    *s.inert.lock().unwrap() = true;
    let r = run(&mut t, "type_text", r#"{"text":"hi"}"#);
    assert!(!r.ok && r.text.contains("no visible change"), "{}", r.text);
}
