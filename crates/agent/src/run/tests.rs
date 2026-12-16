use super::*;
use crate::tools::parse;
use highdive_desktop::coords::{Layout, ModelPoint, Rect, Stream};
use std::{
    io,
    sync::{Arc, Mutex},
};

/// A 640x360 logical window at (100, 50) shown to the model as 1280x720.
fn window(x: f64) -> Stream {
    Stream::new(Rect::new(x, 50., 640., 360.), (1280, 720)).unwrap()
}

#[derive(Clone, Default)]
struct Shared {
    layout: Arc<Mutex<Layout>>,
    events: Arc<Mutex<Vec<InputEvent>>>,
    approvals: Arc<Mutex<u32>>,
}

struct Fake {
    shared: Shared,
    shown: Option<u64>,
}

impl Desktop for Fake {
    async fn frame(&mut self) -> io::Result<Image> {
        let mut layout = self.shared.layout.lock().unwrap();
        layout.replace(vec![window(100.)]);
        self.shown = Some(layout.generation());
        let bgr = (0..720u32)
            .flat_map(|y| (0..1280u32).flat_map(move |x| [x as u8, y as u8, 7]))
            .collect();
        Ok(Image {
            width: 1280,
            height: 720,
            bgr,
        })
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let shown = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let layout = self.shared.layout.lock().unwrap();
        Ok(layout.to_logical(&ModelPoint::new(shown, 0, x, y))?)
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        // evdev: l is 38, a is 30.
        match c {
            'l' => Ok(38),
            'a' => Ok(30),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<()> {
        let Effect::Input(event) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.events.lock().unwrap().push(event);
        Ok(())
    }
}

fn tools(approve: bool) -> (Tools<Fake>, Shared) {
    let shared = Shared::default();
    let counted = shared.approvals.clone();
    let desktop = Fake {
        shared: shared.clone(),
        shown: None,
    };
    let tools = Tools::new(desktop, move |_| {
        *counted.lock().unwrap() += 1;
        approve
    });
    (tools, shared)
}

fn run(tools: &mut Tools<Fake>, name: &str, args: &str) -> ToolResult {
    let call = parse(name, args).unwrap();
    tokio::runtime::Builder::new_current_thread()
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

#[test]
fn every_effect_goes_through_the_executor_and_a_refusal_stops_it() {
    let (mut t, s) = tools(false);
    run(&mut t, "screenshot", "{}");
    let r = run(&mut t, "click", r#"{"at":{"x":1,"y":1}}"#);
    assert!(!r.ok && r.text.contains("did not approve"), "{}", r.text);
    assert!(!run(&mut t, "type_text", r#"{"text":"hi"}"#).ok);
    assert!(!run(&mut t, "press_keys", r#"{"keys":["enter"]}"#).ok);
    assert!(!run(&mut t, "scroll", r#"{"direction":"down"}"#).ok);
    assert!(
        events(&s).is_empty(),
        "nothing reaches the desktop unapproved"
    );
    // The first effect of each call was put to the trusted prompt.
    assert_eq!(*s.approvals.lock().unwrap(), 4);
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "{}");
    run(&mut t, "click", r#"{"at":{"x":1,"y":1}}"#);
    assert_eq!(
        *s.approvals.lock().unwrap(),
        2,
        "move and click are separate effects"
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
fn tools_outside_this_slice_say_so() {
    let (mut t, s) = tools(true);
    assert!(!run(&mut t, "open_url", r#"{"url":"https://example.com"}"#).ok);
    assert!(events(&s).is_empty());
}
