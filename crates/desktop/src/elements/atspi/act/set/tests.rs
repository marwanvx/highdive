use super::*;
use highdive_core::action::Text;
use std::{
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
};
use zbus::{connection::Builder, interface};

const APP: &str = ":1.7";
const ON: u32 = SHOWING_AND_VISIBLE | ENABLED;
/// "Hello, world" in Hebrew, then an emoji outside the basic plane.
const MIXED: &str = "h\u{e9} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{1f98a}";

#[derive(Clone, Copy, PartialEq)]
enum Toolkit {
    Works,
    /// Answers no and does nothing.
    Refuses,
    /// Answers yes and does nothing.
    Lies,
    /// Never answers a change.
    Hangs,
}

/// An element `/o` in a container `/p` in a window `/w`, and everything done to them.
struct State {
    role: u32,
    states: [u32; 2],
    interfaces: Vec<&'static str>,
    parent_selects: bool,
    how: Toolkit,
    text: String,
    utf16: bool,
    selection: Option<(i32, i32)>,
    value: f64,
    selected: usize,
    top: i32,
    /// What the window's hit test answers, the role and states around the element, and a sibling
    /// drawn after it.
    hit: &'static str,
    around: Option<(u32, u32)>,
    sibling: bool,
    log: Vec<String>,
}

type Shared = Arc<Mutex<State>>;

impl State {
    /// Whether a change is applied, and what the toolkit answers.
    fn take(&mut self, what: String) -> (bool, bool) {
        self.log.push(what);
        (self.how == Toolkit::Works, self.how != Toolkit::Refuses)
    }
}

async fn hang(s: &Shared) {
    if s.lock().unwrap().how == Toolkit::Hangs {
        s.lock().unwrap().log.push("hung".into());
        std::future::pending::<()>().await;
    }
}

struct Accessible(Shared, &'static str);
#[interface(name = "org.a11y.atspi.Accessible")]
impl Accessible {
    #[zbus(property)]
    fn name(&self) -> String {
        match self.1 {
            "/o" => "Field",
            "/i0" => "Red",
            "/i1" => "\u{5db}\u{5d7}\u{5d5}\u{5dc}",
            _ => "",
        }
        .into()
    }
    #[zbus(property)]
    fn parent(&self) -> (String, OwnedObjectPath) {
        let up = match self.1 {
            "/o" => "/p",
            "/p" => "/w",
            _ => "/org/a11y/atspi/null",
        };
        (APP.into(), OwnedObjectPath::try_from(up).unwrap())
    }
    fn get_role(&self) -> u32 {
        match self.1 {
            "/o" => self.0.lock().unwrap().role,
            "/w" => FRAME,
            _ => self.0.lock().unwrap().around.map_or(39, |(role, _)| role),
        }
    }
    fn get_state(&self) -> Vec<u32> {
        let s = self.0.lock().unwrap();
        let mut states = s.states;
        if let (false, Some((_, around))) = (self.1 == "/o", s.around) {
            states[0] = around;
        }
        if s.selected == 1 {
            states[0] |= SELECTED;
        }
        states.to_vec()
    }
    fn get_interfaces(&self) -> Vec<String> {
        let s = self.0.lock().unwrap();
        let list = match self.1 {
            "/o" => s.interfaces.clone(),
            "/p" if s.parent_selects => vec!["Selection"],
            _ => vec![],
        };
        list.iter().map(|i| format!("org.a11y.atspi.{i}")).collect()
    }
    fn get_index_in_parent(&self) -> i32 {
        1
    }
    fn get_children(&self) -> Vec<(String, OwnedObjectPath)> {
        let of = |p: &str| (APP.to_owned(), OwnedObjectPath::try_from(p).unwrap());
        match self.1 {
            "/o" => vec![of("/i0"), of("/i1")],
            "/p" if self.0.lock().unwrap().sibling => vec![of("/o"), of("/i0")],
            _ => vec![],
        }
    }
}

struct Component(Shared, &'static str);
#[interface(name = "org.a11y.atspi.Component")]
impl Component {
    fn get_accessible_at_point(&self, _x: i32, _y: i32, _coords: u32) -> (String, OwnedObjectPath) {
        let at = match self.1 {
            "/w" => self.0.lock().unwrap().hit,
            _ => "/org/a11y/atspi/null",
        };
        (APP.into(), OwnedObjectPath::try_from(at).unwrap())
    }
    fn get_extents(&self, _coords: u32) -> Extents {
        match self.1 {
            "/o" => (10, self.0.lock().unwrap().top, 50, 10),
            _ => (0, 0, 200, 100),
        }
    }
    async fn scroll_to(&self, _kind: u32) -> bool {
        hang(&self.0).await;
        let mut s = self.0.lock().unwrap();
        let (apply, answer) = s.take("scroll".into());
        if apply {
            s.top = 40;
        }
        answer
    }
    fn grab_focus(&self) -> bool {
        self.0.lock().unwrap().take("focus".into()).1
    }
}

struct TextI(Shared);
#[interface(name = "org.a11y.atspi.Text")]
impl TextI {
    #[zbus(property)]
    fn character_count(&self) -> i32 {
        let s = self.0.lock().unwrap();
        if s.utf16 {
            s.text.encode_utf16().count() as i32
        } else {
            s.text.chars().count() as i32
        }
    }
    #[zbus(property)]
    fn caret_offset(&self) -> i32 {
        0
    }
    fn get_text(&self, _start: i32, _end: i32) -> String {
        self.0.lock().unwrap().text.clone()
    }
    fn get_n_selections(&self) -> i32 {
        i32::from(self.0.lock().unwrap().selection.is_some())
    }
    #[zbus(out_args("start_offset", "end_offset"))]
    fn get_selection(&self, _n: i32) -> (i32, i32) {
        self.0.lock().unwrap().selection.unwrap_or((-1, -1))
    }
    fn set_selection(&self, _n: i32, start: i32, end: i32) -> bool {
        let mut s = self.0.lock().unwrap();
        // Like a toolkit that only changes a selection which exists.
        if s.selection.is_none() {
            return false;
        }
        let (apply, answer) = s.take(format!("set_selection {start} {end}"));
        if apply {
            s.selection = Some((start, end));
        }
        answer
    }
    fn add_selection(&self, start: i32, end: i32) -> bool {
        let mut s = self.0.lock().unwrap();
        let (apply, answer) = s.take(format!("add_selection {start} {end}"));
        if apply {
            s.selection = Some((start, end));
        }
        answer
    }
}

struct Editable(Shared);
#[interface(name = "org.a11y.atspi.EditableText")]
impl Editable {
    async fn set_text_contents(&self, text: String) -> bool {
        hang(&self.0).await;
        let mut s = self.0.lock().unwrap();
        let (apply, answer) = s.take(format!("set_text {text}"));
        if apply {
            s.text = text;
        }
        answer
    }
}

struct Value(Shared);
#[interface(name = "org.a11y.atspi.Value")]
impl Value {
    #[zbus(property)]
    fn minimum_value(&self) -> f64 {
        0.
    }
    #[zbus(property)]
    fn maximum_value(&self) -> f64 {
        100.
    }
    #[zbus(property)]
    fn current_value(&self) -> f64 {
        self.0.lock().unwrap().value
    }
    #[zbus(property)]
    fn set_current_value(&mut self, value: f64) {
        let mut s = self.0.lock().unwrap();
        if s.take(format!("value {value}")).0 {
            s.value = value;
        }
    }
}

struct Selection(Shared, &'static str);
#[interface(name = "org.a11y.atspi.Selection")]
impl Selection {
    fn select_child(&self, index: i32) -> bool {
        let mut s = self.0.lock().unwrap();
        let (apply, answer) = s.take(format!("select {} {index}", self.1));
        if apply {
            s.selected = usize::try_from(index).unwrap();
        }
        answer
    }
    fn get_selected_child(&self, _n: i32) -> (String, OwnedObjectPath) {
        let item = format!("/i{}", self.0.lock().unwrap().selected);
        (APP.into(), OwnedObjectPath::try_from(item).unwrap())
    }
}

struct ActionI(Shared);
#[interface(name = "org.a11y.atspi.Action")]
impl ActionI {
    #[zbus(property, name = "NActions")]
    fn n_actions(&self) -> i32 {
        2
    }
    fn get_name(&self, index: i32) -> String {
        ["showContextMenu", "select"][usize::try_from(index).unwrap()].into()
    }
    /// Localized names left empty.
    fn get_actions(&self) -> Vec<(String, String, String)> {
        vec![Default::default(), Default::default()]
    }
    fn do_action(&self, index: i32) -> bool {
        let mut s = self.0.lock().unwrap();
        let (apply, answer) = s.take(format!("action {index}"));
        if apply {
            s.selected = 1;
        }
        answer
    }
}

fn state(role: u32, states: u32, interfaces: &[&'static str], how: Toolkit) -> Shared {
    Arc::new(Mutex::new(State {
        role,
        states: [states, 0],
        interfaces: interfaces.to_vec(),
        parent_selects: true,
        how,
        text: "old".into(),
        utf16: false,
        selection: None,
        value: 1.,
        selected: 0,
        top: 500,
        hit: "/o",
        around: None,
        sibling: false,
        log: vec![],
    }))
}

fn field(how: Toolkit) -> Shared {
    let interfaces = ["Component", "Text", "EditableText"];
    state(61, ON | EDITABLE, &interfaces, how)
}

fn slider(how: Toolkit) -> Shared {
    state(51, ON, &["Component", "Value"], how)
}

fn tab(how: Toolkit) -> Shared {
    state(37, ON, &["Component"], how)
}

async fn values(s: &Shared) -> Values {
    let (a, b) = UnixStream::pair().unwrap();
    let mut server = Builder::unix_stream(a).p2p().server(zbus::Guid::generate());
    for path in ["/o", "/p", "/w", "/i0", "/i1"] {
        server = server
            .serve_at(path, Accessible(s.clone(), path))
            .serve_at(path, Component(s.clone(), path));
    }
    for path in ["/o", "/p"] {
        server = server.serve_at(path, Selection(s.clone(), path));
    }
    let server = server
        .serve_at("/o", TextI(s.clone()))
        .serve_at("/o", Editable(s.clone()))
        .serve_at("/o", Value(s.clone()))
        .serve_at("/o", ActionI(s.clone()));
    let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
    std::mem::forget(server.unwrap());
    Values::over(client.unwrap())
}

fn element(role: &'static str) -> Element {
    Element {
        role,
        name: "Field".into(),
        rect: Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        },
        handle: Some(Handle::new(APP, "/o")),
    }
}

fn replace_with(text: &str) -> ElementOp {
    ElementOp::Replace(Text {
        text: text.into(),
        sensitive: false,
    })
}

fn choose_item(name: &str) -> ElementOp {
    ElementOp::Choose(Text {
        text: name.into(),
        sensitive: false,
    })
}

async fn run(s: &Shared, role: &'static str, op: ElementOp) -> (Outcome, Vec<String>) {
    let outcome = values(s).await.set(&element(role), &op).await;
    let log = std::mem::take(&mut s.lock().unwrap().log);
    (outcome, log)
}

fn shape(o: &Outcome) -> (&'static str, Option<&str>) {
    match o {
        Outcome::NotSent(_) => ("not sent", None),
        Outcome::Unknown(seen) => ("unknown", seen.as_deref()),
        Outcome::Confirmed(seen) => ("confirmed", seen.as_deref()),
    }
}

#[tokio::test]
async fn a_value_is_replaced_and_read_back() {
    let f = field(Toolkit::Works);
    let (done, log) = run(&f, "textbox", replace_with(MIXED)).await;
    assert_eq!(shape(&done), ("confirmed", Some(MIXED)));
    assert_eq!(log, [format!("set_text {MIXED}")]);
    for (how, want) in [
        (Toolkit::Refuses, ("not sent", None)),
        (Toolkit::Lies, ("unknown", Some("old"))),
        (Toolkit::Hangs, ("unknown", None)),
    ] {
        let f = field(how);
        let (done, _) = run(&f, "textbox", replace_with("new")).await;
        assert_eq!(shape(&done), want);
    }
}

#[tokio::test]
async fn read_only_private_stale_and_unsupported_elements_are_never_written() {
    let read_only = field(Toolkit::Works);
    read_only.lock().unwrap().states[1] = READ_ONLY;
    let not_editable = state(
        61,
        ON,
        &["Component", "Text", "EditableText"],
        Toolkit::Works,
    );
    // The password role never matches a mapped text field, so it is stale by definition.
    let secret = field(Toolkit::Works);
    secret.lock().unwrap().role = 40;
    let hidden = field(Toolkit::Works);
    hidden.lock().unwrap().states[0] = ENABLED | EDITABLE;
    let text_only = state(61, ON | EDITABLE, &["Component", "Text"], Toolkit::Works);
    for s in [read_only, not_editable, secret, hidden, text_only] {
        let (done, log) = run(&s, "textbox", replace_with("x")).await;
        assert_eq!(shape(&done).0, "not sent");
        assert!(log.is_empty());
    }
    let secret = field(Toolkit::Works);
    secret.lock().unwrap().role = 40;
    let (done, log) = run(&secret, "textbox", ElementOp::SelectText(None)).await;
    assert_eq!((shape(&done).0, log.len()), ("not sent", 0));
    // No handle: the keyboard's job.
    let mut bare = element("textbox");
    bare.handle = None;
    let done = values(&field(Toolkit::Works))
        .await
        .set(&bare, &replace_with("x"))
        .await;
    assert_eq!(shape(&done).0, "not sent");
}

#[tokio::test]
async fn a_number_is_bounded_and_read_back() {
    let s = slider(Toolkit::Works);
    let (done, log) = run(&s, "slider", ElementOp::Number(70.)).await;
    assert_eq!(shape(&done), ("confirmed", Some("70")));
    assert_eq!(log, ["value 70"]);
    for wrong in [-1., 101., f64::NAN, f64::INFINITY] {
        let (done, log) = run(&s, "slider", ElementOp::Number(wrong)).await;
        assert_eq!((shape(&done).0, log.len()), ("not sent", 0), "{wrong}");
    }
    let (done, _) = run(&slider(Toolkit::Lies), "slider", ElementOp::Number(70.)).await;
    assert_eq!(shape(&done), ("unknown", Some("1")));
    let read_only = slider(Toolkit::Works);
    read_only.lock().unwrap().states[1] = READ_ONLY;
    let (done, _) = run(&read_only, "slider", ElementOp::Number(70.)).await;
    assert_eq!(shape(&done).0, "not sent");
}

#[tokio::test]
async fn text_is_selected_in_the_toolkits_own_offsets() {
    for (utf16, end) in [(false, 9), (true, 10)] {
        let f = field(Toolkit::Works);
        {
            let mut s = f.lock().unwrap();
            s.text = MIXED.into();
            s.utf16 = utf16;
        }
        let (done, log) = run(&f, "textbox", ElementOp::SelectText(None)).await;
        assert_eq!(shape(&done).0, "confirmed");
        assert_eq!(log, [format!("add_selection 0 {end}")]);
        // The last two characters: a space and one outside the basic plane.
        let (done, log) = run(&f, "textbox", ElementOp::SelectText(Some((7, 9)))).await;
        assert_eq!(shape(&done).0, "confirmed");
        assert_eq!(log, [format!("set_selection 7 {end}")]);
    }
    let f = field(Toolkit::Works);
    for wrong in [(0, 4), (2, 2), (3, 1)] {
        let (done, log) = run(&f, "textbox", ElementOp::SelectText(Some(wrong))).await;
        assert_eq!((shape(&done).0, log.len()), ("not sent", 0), "{wrong:?}");
    }
    let (done, _) = run(
        &field(Toolkit::Refuses),
        "textbox",
        ElementOp::SelectText(None),
    )
    .await;
    assert_eq!(shape(&done).0, "not sent");
    let (done, _) = run(
        &field(Toolkit::Lies),
        "textbox",
        ElementOp::SelectText(None),
    )
    .await;
    assert_eq!(shape(&done).0, "unknown");
}

#[tokio::test]
async fn an_item_is_selected_through_its_parent_or_its_own_action() {
    let t = tab(Toolkit::Works);
    let (done, log) = run(&t, "tab", ElementOp::Select).await;
    assert_eq!(
        (shape(&done).0, log),
        ("confirmed", vec!["select /p 1".into()])
    );
    // Already selected: nothing is sent, a toggle would undo it.
    let (done, log) = run(&t, "tab", ElementOp::Select).await;
    assert_eq!((shape(&done).0, log.len()), ("confirmed", 0));
    // No selecting parent: the action found by its name.
    let own = tab(Toolkit::Works);
    {
        let mut s = own.lock().unwrap();
        s.parent_selects = false;
        s.interfaces = vec!["Component", "Action"];
    }
    let (done, log) = run(&own, "tab", ElementOp::Select).await;
    assert_eq!(
        (shape(&done).0, log),
        ("confirmed", vec!["action 1".into()])
    );
    for (how, want) in [(Toolkit::Refuses, "not sent"), (Toolkit::Lies, "unknown")] {
        let (done, _) = run(&tab(how), "tab", ElementOp::Select).await;
        assert_eq!(shape(&done).0, want);
    }
    let neither = tab(Toolkit::Works);
    neither.lock().unwrap().parent_selects = false;
    let (done, _) = run(&neither, "tab", ElementOp::Select).await;
    assert_eq!(shape(&done).0, "not sent");
    assert!(
        !values(&neither)
            .await
            .operability(&element("tab"))
            .await
            .select
    );
    assert!(values(&t).await.operability(&element("tab")).await.select);
}

#[tokio::test]
async fn a_combo_box_that_selects_for_itself_takes_an_item_by_name() {
    let combo = state(11, ON, &["Component", "Selection"], Toolkit::Works);
    let hebrew = "\u{5db}\u{5d7}\u{5d5}\u{5dc}";
    let (done, log) = run(&combo, "combobox", choose_item(hebrew)).await;
    assert_eq!(shape(&done), ("confirmed", Some(hebrew)));
    assert_eq!(log, ["select /o 1"]);
    let (done, log) = run(&combo, "combobox", choose_item("Pink")).await;
    assert_eq!((shape(&done).0, log.len()), ("not sent", 0));
    // The popup's selection is not the box's: without its own it is not offered.
    let closed = state(11, ON, &["Component", "Action"], Toolkit::Works);
    let (done, log) = run(&closed, "combobox", choose_item("Red")).await;
    assert_eq!((shape(&done).0, log.len()), ("not sent", 0));
    let lies = state(11, ON, &["Component", "Selection"], Toolkit::Lies);
    let (done, _) = run(&lies, "combobox", choose_item(hebrew)).await;
    assert_eq!(shape(&done), ("unknown", Some("Red")));
}

#[tokio::test]
async fn an_element_is_brought_into_view_even_when_no_longer_showing() {
    let away = tab(Toolkit::Works);
    away.lock().unwrap().states[0] = VISIBLE | ENABLED;
    let (done, log) = run(&away, "tab", ElementOp::Reveal).await;
    assert_eq!((shape(&done).0, log), ("confirmed", vec!["scroll".into()]));
    let (done, log) = run(&away, "tab", ElementOp::Reveal).await;
    assert_eq!((shape(&done).0, log.len()), ("confirmed", 0));
    for (how, want) in [
        (Toolkit::Refuses, "not sent"),
        (Toolkit::Lies, "unknown"),
        (Toolkit::Hangs, "unknown"),
    ] {
        let (done, _) = run(&tab(how), "tab", ElementOp::Reveal).await;
        assert_eq!(shape(&done).0, want);
    }
}

#[test]
fn the_future_can_cross_threads() {
    fn send(_: impl Send) {}
    let (mut v, e) = (Values::default(), element("tab"));
    send(v.set(&e, &ElementOp::Select));
}

#[tokio::test]
async fn a_covered_or_disabled_element_is_left_to_the_pointer() {
    type Spoil = fn(&mut State);
    let cases: [(&str, Spoil); 4] = [
        ("under a dialog", |s| s.hit = "/i1"),
        ("no hit answer", |s| s.hit = "/org/a11y/atspi/null"),
        ("under a later sibling", |s| s.sibling = true),
        ("in a disabled container", |s| {
            s.around = Some((39, SHOWING_AND_VISIBLE))
        }),
    ];
    for (what, spoil) in cases {
        for (s, role, op) in [
            (field(Toolkit::Works), "textbox", replace_with("new")),
            (slider(Toolkit::Works), "slider", ElementOp::Number(5.)),
            (tab(Toolkit::Works), "tab", ElementOp::Select),
        ] {
            spoil(&mut s.lock().unwrap());
            s.lock().unwrap().top = 40;
            let how = values(&s).await.operability(&element(role)).await;
            assert!(!how.edit && !how.number && !how.select, "{what}: {how:?}");
            let (done, log) = run(&s, role, op).await;
            assert_eq!(shape(&done).0, "not sent", "{what}");
            assert!(log.is_empty(), "{what}: {log:?}");
        }
    }
    // A sibling that lies elsewhere is in nobody's way (its box ends at y 100, the field is at 500).
    let f = field(Toolkit::Works);
    f.lock().unwrap().sibling = true;
    assert!(values(&f).await.operability(&element("textbox")).await.edit);
}

#[tokio::test]
async fn a_web_page_keeps_values_and_gives_up_click_like_actions() {
    // Covers are not looked for there: the hit test answers something else.
    let web = |s: &Shared| {
        let mut s = s.lock().unwrap();
        s.around = Some((95, ON));
        s.hit = "/i1";
    };
    let s = slider(Toolkit::Works);
    web(&s);
    let (done, _) = run(&s, "slider", ElementOp::Number(5.)).await;
    assert_eq!(shape(&done).0, "confirmed");
    let button = state(43, ON, &["Component", "Action"], Toolkit::Works);
    web(&button);
    assert!(
        !values(&button)
            .await
            .operability(&element("button"))
            .await
            .activate
    );
    let s = tab(Toolkit::Works);
    web(&s);
    assert!(!values(&s).await.operability(&element("tab")).await.select);
    let (done, log) = run(&s, "tab", ElementOp::Select).await;
    assert_eq!((shape(&done).0, log.len()), ("not sent", 0));
    // A disabled page is still left alone.
    let s = slider(Toolkit::Works);
    s.lock().unwrap().around = Some((95, SHOWING_AND_VISIBLE));
    let (done, log) = run(&s, "slider", ElementOp::Number(5.)).await;
    assert_eq!((shape(&done).0, log.len()), ("not sent", 0));
}
