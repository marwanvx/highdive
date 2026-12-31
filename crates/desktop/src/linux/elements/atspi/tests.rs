use super::*;
use crate::elements::{FieldQuery, FieldTarget};
use std::os::unix::net::UnixStream;
use zbus::{connection::Builder, interface};

const APP: &str = ":1.7";
const SELECTED: usize = crate::elements::SELECTED_CHARS;
const SHOWN: u32 = SHOWING_AND_VISIBLE;

#[derive(Clone)]
struct Node {
    role: u32,
    states: u32,
    name: &'static str,
    extents: Extents,
    children: &'static [&'static str],
    parent: &'static str,
    text: Option<&'static str>,
    selection: Option<(i32, i32)>,
    locale: &'static str,
    default: bool,
    destructive: bool,
    xterm: bool,
    tip: &'static str,
    labelled_by: &'static str,
    sleepy: bool,
}

fn node(role: u32, name: &'static str, extents: Extents) -> Node {
    Node {
        role,
        states: SHOWN,
        name,
        extents,
        children: &[],
        parent: "/win",
        text: None,
        selection: None,
        locale: "",
        default: false,
        destructive: false,
        xterm: false,
        tip: "",
        labelled_by: "",
        sleepy: false,
    }
}

struct Accessible(Node, std::sync::OnceLock<Instant>);
#[interface(name = "org.a11y.atspi.Accessible")]
impl Accessible {
    #[zbus(property)]
    fn name(&self) -> String {
        self.0.name.into()
    }
    #[zbus(property)]
    fn description(&self) -> String {
        self.0.tip.into()
    }
    fn get_relation_set(&self) -> Vec<(u32, Objects)> {
        let label = OwnedObjectPath::try_from(self.0.labelled_by);
        label.map_or_else(|_| vec![], |l| vec![(2, vec![(APP.into(), l)])])
    }
    #[zbus(property)]
    fn parent(&self) -> (String, OwnedObjectPath) {
        (
            APP.into(),
            OwnedObjectPath::try_from(self.0.parent).unwrap(),
        )
    }
    fn get_role(&self) -> u32 {
        self.0.role
    }
    fn get_role_name(&self) -> String {
        format!("role{}", self.0.role)
    }
    fn get_state(&self) -> Vec<u32> {
        vec![self.0.states, u32::from(self.0.default) << 7]
    }
    fn get_locale(&self) -> zbus::fdo::Result<String> {
        match self.0.locale {
            "" => Err(zbus::fdo::Error::UnknownMethod("old toolkit".into())),
            locale => Ok(locale.into()),
        }
    }
    fn get_attributes(&self) -> HashMap<String, String> {
        self.1.get_or_init(Instant::now);
        [
            (self.0.destructive, "destructive-action"),
            (self.0.xterm, "xterm-helper-textarea"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, class)| ("class".to_owned(), class.to_owned()))
        .collect()
    }
    fn get_children(&self) -> Objects {
        // Like Chromium: nothing until asked for attributes, and the page a little after the toolbar.
        let children = match (self.0.sleepy, self.1.get()) {
            (true, None) => &[NULL][..],
            (true, Some(asked)) if asked.elapsed() < Duration::from_millis(25) => {
                &self.0.children[..1]
            }
            _ => self.0.children,
        };
        children
            .iter()
            .map(|p| (APP.to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
            .collect()
    }
}

struct Text(&'static str, Option<(i32, i32)>);
#[interface(name = "org.a11y.atspi.Text")]
impl Text {
    #[zbus(property)]
    fn character_count(&self) -> i32 {
        self.0.chars().count() as i32
    }
    #[zbus(property)]
    fn caret_offset(&self) -> i32 {
        self.0.chars().count() as i32
    }
    fn get_n_selections(&self) -> i32 {
        i32::from(self.1.is_some())
    }
    #[zbus(out_args("start_offset", "end_offset"))]
    fn get_selection(&self, _selection_num: i32) -> (i32, i32) {
        self.1.unwrap_or((-1, -1))
    }
    fn get_text(&self, start: i32, end: i32) -> String {
        self.0
            .chars()
            .skip(start as usize)
            .take((end - start) as usize)
            .collect()
    }
}

/// The last: a window, which is also asked where it is on the screen.
struct Component(Extents, Duration, bool);
#[interface(name = "org.a11y.atspi.Component")]
impl Component {
    async fn get_extents(&self, coordinates: u32) -> Extents {
        if !self.1.is_zero() {
            tokio::time::sleep(self.1).await;
        }
        assert!(
            self.2 || coordinates == WINDOW_COORDS,
            "positions must be window-relative"
        );
        self.0
    }
}

/// What a toolkit with Collection answers, whatever the rule: used to prove the walker re-checks.
/// Only a search without links is obeyed.
struct Collection(Vec<(&'static str, &'static str)>);
#[interface(name = "org.a11y.atspi.Collection")]
impl Collection {
    #[allow(clippy::type_complexity)]
    fn get_matches(
        &self,
        rule: (
            Vec<i32>,
            i32,
            HashMap<String, String>,
            i32,
            Vec<i32>,
            i32,
            Vec<String>,
            i32,
            bool,
        ),
        _sort: u32,
        count: i32,
        _traverse: bool,
    ) -> Objects {
        let links = rule.4[88 / 32] & 1 << (88 % 32) != 0;
        self.0
            .iter()
            .filter(|(_, p)| links || !p.starts_with("/link"))
            .take(count as usize)
            .map(|(a, p)| ((*a).to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
            .collect()
    }
}

async fn bus(
    nodes: &[(&'static str, Node)],
    collection: Option<Vec<(&'static str, &'static str)>>,
) -> Connection {
    bus_with_bounds_delay(nodes, collection, Duration::ZERO).await
}

async fn bus_with_bounds_delay(
    nodes: &[(&'static str, Node)],
    collection: Option<Vec<(&'static str, &'static str)>>,
    bounds_delay: Duration,
) -> Connection {
    let (a, b) = UnixStream::pair().unwrap();
    let mut server = Builder::unix_stream(a).p2p().server(zbus::Guid::generate());
    for (path, n) in nodes {
        server = server
            .serve_at(*path, Accessible(n.clone(), Default::default()))
            .serve_at(*path, Component(n.extents, bounds_delay, n.role == FRAME));
        if let Some(text) = n.text {
            server = server.serve_at(*path, Text(text, n.selection));
        }
    }
    if let Some(found) = collection {
        server = server.serve_at("/win", Collection(found));
    }
    let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
    std::mem::forget(server.unwrap());
    client.unwrap()
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn window(children: &'static [&'static str]) -> (&'static str, Node) {
    (
        "/win",
        Node {
            role: FRAME,
            states: SHOWN,
            name: "",
            extents: (0, 0, 400, 300),
            children,
            parent: "/win",
            text: None,
            selection: None,
            locale: "",
            default: false,
            destructive: false,
            xterm: false,
            tip: "",
            labelled_by: "",
            sleepy: false,
        },
    )
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[tokio::test]
async fn a_row_is_named_by_the_labels_inside_it() {
    let row = |role, name, children| Node {
        children,
        ..node(role, name, (0, 0, 100, 20))
    };
    let nodes = [
        window(&["/row", "/all"]),
        ("/row", row(32, "", &["/box"])),
        (
            "/box",
            row(39, "", &["/icon", "/dot", "/name", "/count", "/remove"]),
        ),
        ("/icon", row(27, "folder", &[])),
        ("/dot", row(116, "\u{2022} ", &[])),
        ("/name", row(29, "Archive", &[])),
        ("/count", row(29, "12", &[])),
        ("/remove", row(43, "Remove", &[])),
        ("/all", node(43, "Archive all", (0, 40, 100, 20))),
    ];
    let bus = bus(&nodes, Some(vec![(APP, "/row"), (APP, "/all")])).await;
    let (elements, _) = walk(&bus, APP, "/win", soon()).await.unwrap();
    assert_eq!(elements[0].name, "Archive\n12");
    let mut map = crate::elements::Elements::default();
    map.replace(elements);
    let id = map.named("Archive", false, true).unwrap();
    assert_eq!(
        map.centre(id).unwrap().1,
        10.,
        "the row, not \"Archive all\""
    );
}

#[tokio::test]
async fn a_control_without_a_name_is_called_what_a_person_would_call_it() {
    let at = |role, x, y, width| node(role, "", (x, y, width, 20));
    let inside = |parent, n| Node { parent, ..n };
    let label = |name, x, y| node(29, name, (x, y, 40, 20));
    let tip = |tip, n| Node { tip, ..n };
    let nodes = [
        window(&[]),
        ("/save", tip("Save\nShortcut key: Ctrl+S", at(43, 0, 0, 20))),
        // A row: "Hue", a slider in a box of its own, and its number.
        (
            "/row",
            Node {
                children: &["/hue", "/box", "/number"],
                ..at(39, 0, 40, 300)
            },
        ),
        ("/hue", inside("/row", label("Hue:", 0, 40))),
        (
            "/box",
            inside(
                "/row",
                Node {
                    children: &["/slider"],
                    ..at(39, 40, 40, 100)
                },
            ),
        ),
        ("/slider", inside("/box", at(51, 40, 40, 100))),
        ("/number", inside("/row", at(79, 140, 40, 40))),
        // The label before the button is the button's, and one far above is nobody's.
        (
            "/bar",
            Node {
                children: &["/zoom", "/out", "/size", "/title", "/page"],
                ..at(39, 0, 80, 300)
            },
        ),
        ("/zoom", inside("/bar", label("Zoom", 0, 80))),
        ("/out", inside("/bar", tip("Zoom out", at(43, 40, 80, 20)))),
        ("/size", inside("/bar", at(11, 60, 80, 40))),
        ("/title", inside("/bar", label("Notes", 0, 100))),
        ("/page", inside("/bar", node(61, "", (0, 180, 300, 100)))),
        // The app says which label is whose, wherever that is.
        (
            "/linked",
            Node {
                labelled_by: "/zoom",
                ..at(79, 200, 0, 40)
            },
        ),
        // A label outside the tree that has only a text; what is typed in a field is no label.
        (
            "/fill",
            Node {
                labelled_by: "/hidden",
                ..at(35, 100, 120, 100)
            },
        ),
        (
            "/hidden",
            Node {
                states: 0,
                text: Some("Fill Shape"),
                ..node(0, "", (0, 0, 0, 0))
            },
        ),
        (
            "/odd",
            Node {
                labelled_by: "/typed",
                ..at(35, 200, 120, 100)
            },
        ),
        (
            "/typed",
            Node {
                text: Some("hunter2"),
                ..at(40, 0, 0, 20)
            },
        ),
        // The words inside a menu item are its name.
        (
            "/item",
            Node {
                children: &["/words"],
                ..at(35, 0, 120, 100)
            },
        ),
        (
            "/words",
            inside("/item", label("Fill Shape and more", 0, 120)),
        ),
    ];
    let listed = [
        "/save", "/slider", "/number", "/out", "/size", "/page", "/linked", "/fill", "/odd",
        "/item",
    ];
    let found = listed.map(|path| (APP, path)).to_vec();
    let bus = bus(&nodes, Some(found)).await;
    let (elements, complete) = walk(&bus, APP, "/win", soon()).await.unwrap();
    assert!(complete);
    let names: Vec<_> = elements.iter().map(|e| (e.role, e.name.as_str())).collect();
    assert_eq!(
        names,
        [
            ("button", "Save"),
            ("slider", "Hue"),
            ("textbox", "Hue"),
            ("button", "Zoom out"),
            ("combobox", ""),
            ("textbox", ""),
            ("textbox", "Zoom"),
            ("menuitem", "Fill Shape"),
            ("menuitem", ""),
            ("menuitem", "Fill Shape and more"),
        ]
    );
    assert!(
        elements[0].borrowed && elements[0].still_named("") && !elements[0].still_named("Open")
    );
}

#[tokio::test]
async fn a_browser_that_waits_to_be_asked_is_read_with_its_page() {
    let (path, sleeping) = window(&["/back", "/search"]);
    let nodes = [
        (
            ROOT,
            Node {
                children: &["/win"],
                ..node(75, "", (0, 0, 0, 0))
            },
        ),
        (
            path,
            Node {
                sleepy: true,
                ..sleeping
            },
        ),
        ("/back", node(43, "Back", (0, 0, 20, 20))),
        ("/search", node(79, "Search", (0, 40, 100, 20))),
    ];
    let bus = bus(&nodes, None).await;
    let top = top(true);
    let left_alone = app_windows(&bus, APP, 10, false).await.unwrap();
    assert!(map(&bus, &left_alone, &top).await.unwrap().0.is_empty());
    let asked = app_windows(&bus, APP, 10, true).await.unwrap();
    assert!(asked[0].woken);
    let (elements, complete) = map(&bus, &asked, &top).await.unwrap();
    let names: Vec<_> = elements.iter().map(|e| e.name.as_str()).collect();
    assert_eq!((names, complete), (vec!["Back", "Search"], true));
    assert!(!app_windows(&bus, APP, 10, true).await.unwrap()[0].woken);
}

#[tokio::test]
async fn collection_results_are_rechecked_for_state_size_role_and_owner() {
    let mut hidden = node(43, "Hidden", (1, 1, 5, 5));
    hidden.states = 0;
    let nodes = [
        window(&[]),
        ("/ok", node(43, "Save\nnow", (10, 20, 30, 40))),
        ("/hidden", hidden),
        ("/off", node(43, "Off", (5000, 0, 10, 10))),
        ("/empty", node(43, "Empty", (1, 1, 0, 0))),
        ("/label", node(29, "Label", (1, 1, 5, 5))),
        ("/pw", node(40, "Secret", (1, 1, 5, 5))),
    ];
    let found = vec![
        (APP, "/ok"),
        (APP, "/hidden"),
        (APP, "/off"),
        (APP, "/empty"),
        (APP, "/label"),
        (APP, "/pw"),
        (":1.99", "/ok"),
    ];
    let bus = bus(&nodes, Some(found)).await;
    let (elements, complete) = walk(&bus, APP, "/win", soon()).await.unwrap();
    assert!(complete);
    assert_eq!(
        elements,
        [Element {
            role: "button",
            name: "Save\nnow".into(),
            rect: rect(10, 20, 30, 40),
            borrowed: false,
            handle: Some(Handle {
                app: APP.into(),
                object: "/ok".into()
            }),
        }]
    );
}

#[tokio::test]
async fn a_button_after_more_links_than_one_search_returns_is_still_found() {
    let paths: Vec<&'static str> = (0..80)
        .map(|i| &*Box::leak(format!("/link{i}").into_boxed_str()))
        .collect();
    let mut nodes = vec![window(&[])];
    nodes.extend(
        paths
            .iter()
            .map(|p| (*p, node(88, "Section", (0, 0, 9, 9)))),
    );
    nodes.push(("/export", node(43, "Export", (20, 20, 80, 30))));
    let found = nodes[1..].iter().map(|(p, _)| (APP, *p)).collect();
    let bus = bus(&nodes, Some(found)).await;
    let (elements, complete) = walk(&bus, APP, "/win", soon()).await.unwrap();
    assert!(!complete, "links are missing");
    assert_eq!(elements.len(), MATCH_COUNT as usize + 1);
    assert_eq!(elements.last().unwrap().name, "Export");
}

#[tokio::test]
async fn toolkits_without_collection_are_walked_and_hidden_subtrees_pruned() {
    let mut hidden = node(39, "", (0, 0, 100, 100));
    hidden.states = 0;
    hidden.children = &["/behind"];
    let mut panel = node(39, "", (0, 0, 400, 300));
    panel.children = &["/save", "/pw", "/hidden", "/link"];
    let nodes = [
        window(&["/panel"]),
        ("/panel", panel),
        ("/save", node(43, "Save", (20, 20, 380, 34))),
        ("/pw", node(40, "Password", (20, 60, 380, 34))),
        ("/hidden", hidden),
        ("/behind", node(43, "Behind", (0, 0, 10, 10))),
        ("/link", node(88, "Docs", (20, 100, 380, 34))),
    ];
    let bus = bus(&nodes, None).await;
    let (elements, complete) = walk(&bus, APP, "/win", soon()).await.unwrap();
    assert!(complete);
    let names: Vec<_> = elements.iter().map(|e| (e.role, e.name.as_str())).collect();
    assert_eq!(names, [("button", "Save"), ("link", "Docs")]);
}

#[tokio::test]
async fn waiting_for_window_bounds_consumes_the_walk_budget() {
    let nodes = [
        window(&["/save"]),
        ("/save", node(43, "Save", (1, 1, 5, 5))),
    ];
    let bus =
        bus_with_bounds_delay(&nodes, Some(vec![(APP, "/save")]), Duration::from_secs(2)).await;
    let (elements, complete) = tokio::time::timeout(
        Duration::from_secs(1),
        walk(&bus, APP, "/win", Instant::now() + BUDGET),
    )
    .await
    .expect("a slow bounds reply must not hold the map past the deadline")
    .unwrap();
    assert!(elements.is_empty() && !complete);
}

#[tokio::test]
async fn a_tree_too_deep_for_the_budget_still_gives_what_was_found() {
    let mut endless = node(39, "", (0, 0, 400, 300));
    endless.children = &["/panel"];
    let nodes = [
        window(&["/save", "/panel"]),
        ("/save", node(43, "Save", (1, 1, 5, 5))),
        ("/panel", endless),
    ];
    let bus = bus(&nodes, None).await;
    let (elements, complete) = walk(&bus, APP, "/win", Instant::now() + BUDGET)
        .await
        .unwrap();
    assert_eq!(elements.len(), 1);
    assert!(!complete);
}

#[tokio::test]
async fn an_expired_deadline_returns_what_it_has_and_says_so() {
    let nodes = [
        window(&["/save"]),
        ("/save", node(43, "Save", (1, 1, 5, 5))),
    ];
    let bus = bus(&nodes, None).await;
    let (elements, complete) = walk(&bus, APP, "/win", Instant::now()).await.unwrap();
    assert!(elements.is_empty() && !complete);
}

fn win(app: &str, size: (i32, i32), screen: (i32, i32), active: bool) -> Win {
    Win {
        app: app.into(),
        path: "/win".into(),
        pid: 10,
        size,
        screen,
        active,
        woken: false,
    }
}

fn top(focused: bool) -> Toplevel {
    Toplevel {
        pid: Some(10),
        frame: rect(90, 40, 420, 320),
        client: rect(100, 50, 400, 300),
        focused,
    }
}

#[tokio::test]
async fn the_window_origin_is_added_exactly_once() {
    let nodes = [
        window(&["/save"]),
        ("/save", node(43, "Save", (20, 20, 380, 34))),
    ];
    let bus = bus(&nodes, None).await;
    let wins = [win(APP, (400, 300), (0, 0), true)];
    let (elements, _) = map(&bus, &wins, &top(true)).await.unwrap();
    assert_eq!(elements[0].rect, rect(120, 70, 380, 34));
    // A window whose size the window system does not recognise is not positioned by guesswork.
    let wins = [win(APP, (800, 600), (0, 0), true)];
    assert!(map(&bus, &wins, &top(true)).await.is_err());
}

#[test]
fn the_focused_window_is_read_back_even_if_its_toolkit_never_says_active() {
    let silent = [win(":1.5", (400, 300), (100, 50), false)];
    assert!(value::focused_window(&silent, &top(true)).is_some());
    let other = [
        win(":1.5", (400, 300), (100, 50), false),
        win(":1.6", (900, 700), (0, 0), true),
    ];
    assert!(value::focused_window(&other, &top(true)).is_none());
}

#[test]
fn locate_ignores_an_unavailable_screen_position() {
    let unknown = win("unknown", (400, 300), (i32::MIN, i32::MIN), false);
    let placed = win("placed", (400, 300), (100, 50), false);
    assert_eq!(
        locate(&[unknown, placed], &top(false)).unwrap().app,
        "placed"
    );
}

#[test]
fn locate_needs_one_unambiguous_window_of_the_right_process() {
    let a = win("a", (400, 300), (100, 50), false);
    let b = win("b", (400, 300), (0, 0), true);
    let t = top(true);
    // Same size, told apart by where the toolkit says it is.
    assert_eq!(locate(&[a.clone(), b.clone()], &t).unwrap().app, "a");
    // Toolkit has no screen position (GTK4): the active window wins for the focused top-level only.
    let c = win("c", (400, 300), (0, 0), false);
    assert_eq!(locate(&[c.clone(), b.clone()], &t).unwrap().app, "b");
    assert!(locate(&[c.clone(), b.clone()], &top(false)).is_none());
    assert!(locate(&[b.clone(), win("d", (400, 300), (0, 0), true)], &t).is_none());
    // Another process or another size never matches.
    let mut other = a.clone();
    other.pid = 11;
    assert!(locate(&[other], &t).is_none());
    assert!(locate(&[win("e", (1000, 700), (100, 50), true)], &t).is_none());
    // Frame size matches too, for toolkits that report the decorated window.
    assert_eq!(origin(&t, (420, 320)), Some((90, 40)));
    assert_eq!(origin(&t, (402, 298)), Some((100, 50)));
}

fn field(text: &'static str, extents: Extents, states: u32) -> Node {
    Node {
        role: 79,
        states: SHOWN | states,
        text: Some(text),
        selection: None,
        ..node(79, "", extents)
    }
}

const FOCUSED_EDITABLE: u32 = value::FOCUSED | value::EDITABLE;

#[tokio::test]
async fn the_focused_editable_field_is_read_and_a_password_field_never_is() {
    let nodes = [
        window(&["/other", "/field"]),
        (
            "/other",
            field("not focused", (0, 0, 50, 20), value::EDITABLE),
        ),
        ("/field", field("hello", (0, 30, 50, 20), FOCUSED_EDITABLE)),
    ];
    let bus = bus(&nodes, None).await;
    let read = value::focused_in(&bus, APP, "/win").await.unwrap();
    assert_eq!(read.as_deref(), Some("hello"));

    let mut secret = field("hunter2", (0, 30, 50, 20), FOCUSED_EDITABLE);
    secret.role = 40;
    let bus = self::bus(&[window(&["/pw"]), ("/pw", secret)], None).await;
    for at in [None, Some((10, 35))] {
        let target = value::target_in(&bus, APP, "/win", at)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.role, "password text");
        assert!(target.name.is_empty());
    }
    assert_eq!(value::focused_in(&bus, APP, "/win").await.unwrap(), None);
    let empty = self::bus(&[window(&[])], None).await;
    assert_eq!(value::focused_in(&empty, APP, "/win").await.unwrap(), None);
}

#[tokio::test]
async fn the_control_with_the_keyboard_is_named_and_a_password_field_gives_nothing() {
    let named = async |nodes: &[(&'static str, Node)], collection| {
        let bus = bus(nodes, collection).await;
        let control = user::control(&bus, APP, "/win").await.unwrap();
        control.map(|c| format!("{} {}", c.role, c.name))
    };
    // A focused panel around the focused field: the innermost control wins.
    let mut panel = node(39, "Panel", (0, 0, 400, 300));
    panel.states |= value::FOCUSED;
    panel.children = &["/to"];
    let mut to = field("", (0, 0, 50, 20), value::FOCUSED);
    to.name = "To\n";
    let nodes = [window(&["/panel"]), ("/panel", panel), ("/to", to)];
    assert_eq!(named(&nodes, None).await.as_deref(), Some("textbox To"));
    // Collection answers for a page too big to walk: nothing is walked then.
    let found = Some(vec![(APP, "/to")]);
    assert_eq!(named(&nodes, found).await.as_deref(), Some("textbox To"));

    let mut secret = field("hunter2", (0, 30, 50, 20), FOCUSED_EDITABLE);
    (secret.role, secret.name) = (40, "Vault key");
    let nodes = [window(&["/pw"]), ("/pw", secret)];
    assert_eq!(named(&nodes, None).await, None);
    let nodes = [window(&["/label"]), ("/label", node(29, "x", (0, 0, 9, 9)))];
    assert_eq!(named(&nodes, None).await, None, "nothing has the keyboard");
}

#[tokio::test]
async fn the_selection_is_read_where_the_keyboard_is_and_never_from_a_password_field() {
    let read = async |nodes: &[(&'static str, Node)]| {
        let bus = bus(nodes, None).await;
        user::selected_in(&bus, APP, "/win").await
    };
    let selected = |mut node: Node, range| {
        node.selection = Some(range);
        node
    };
    let typed = selected(field("déjà 🦊 vu", (0, 0, 50, 20), value::FOCUSED), (5, 9));
    let nodes = [window(&["/to"]), ("/to", typed.clone())];
    assert_eq!(read(&nodes).await, Some(("🦊 vu".to_owned(), false)));

    let mut password = typed.clone();
    password.role = 40;
    assert_eq!(read(&[window(&["/pw"]), ("/pw", password)]).await, None);
    let mut unfocused = typed.clone();
    unfocused.states = SHOWN;
    assert_eq!(read(&[window(&["/to"]), ("/to", unfocused)]).await, None);

    // A web page as Chrome exposes it: the page and a paragraph hold a mark for each child, and
    // the text around a link is there twice.
    let page = |states, range| {
        let mut page = field("\u{fffc}\u{fffc}\u{fffc}", (0, 0, 400, 300), states);
        (page.role, page.children, page.selection) = (95, &["/p", "/q", "/pw"], range);
        page
    };
    let part = |role, text, range| {
        let mut part = selected(field(text, (0, 0, 9, 9), 0), range);
        part.role = role;
        part
    };
    let mut p = part(73, "see \u{fffc} now", (0, 9));
    p.children = &["/see", "/link", "/now"];
    let nodes = [
        window(&["/page"]),
        ("/page", page(value::FOCUSED, Some((0, 3)))),
        ("/p", p),
        ("/see", part(116, "see ", (0, 4))),
        ("/link", part(88, "the docs", (0, 8))),
        ("/now", part(116, " now", (0, 4))),
        ("/q", part(73, "then stop", (0, 4))),
        ("/pw", part(40, "hunter2", (0, 7))),
    ];
    let found = read(&nodes).await.unwrap().0;
    assert_eq!(found, "see the docs now\nthen");
    // Nothing selected in the page: it is not walked.
    let mut quiet = nodes.clone();
    quiet[1].1 = page(value::FOCUSED, None);
    assert_eq!(read(&quiet).await, None);

    // A view that holds no text of its own, as a document viewer's.
    let mut view = node(95, "", (0, 0, 400, 300));
    view.states |= value::FOCUSED;
    view.children = &["/q"];
    let nodes = [
        window(&["/view"]),
        ("/view", view),
        ("/q", part(73, "then stop", (5, 9))),
    ];
    assert_eq!(read(&nodes).await.unwrap().0, "stop");

    let long: &'static str = "x".repeat(SELECTED + 500).leak();
    let long = selected(field(long, (0, 0, 9, 9), value::FOCUSED), (0, 1400));
    let (text, _) = read(&[window(&["/to"]), ("/to", long)]).await.unwrap();
    assert_eq!(text.len(), SELECTED + 1, "one more than is sent");
}

#[tokio::test]
async fn a_control_reports_its_language_and_its_dangers_without_its_label() {
    let mut dialog = node(16, "", (0, 0, 400, 300));
    dialog.children = &["/entry", "/ok"];
    let mut ok = node(43, "Continuer", (10, 10, 60, 20));
    (ok.locale, ok.default, ok.destructive) = ("fr_FR.UTF-8", true, true);
    let nodes = [
        window(&["/dlg"]),
        ("/dlg", dialog),
        ("/entry", field("", (10, 40, 100, 20), value::EDITABLE)),
        ("/ok", ok),
    ];
    let bus = bus(&nodes, None).await;
    let hit = value::target_in(&bus, APP, "/win", Some((20, 15)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (hit.role.as_str(), hit.name.as_str()),
        ("button", "Continuer")
    );
    assert_eq!(hit.locale, "fr_FR.UTF-8");
    let s = hit.structure;
    assert!(s.destructive && !s.alert);

    // A toolkit without GetLocale or GetAttributes reads as unset, not as an error; an
    // alert window is found through the focused control.
    let mut alert = window(&["/ok"]);
    alert.1.role = 2;
    let mut ok = node(43, "Weiter", (10, 10, 60, 20));
    ok.states |= value::FOCUSED;
    let bus = self::bus(&[alert, ("/ok", ok)], None).await;
    let hit = value::target_in(&bus, APP, "/win", None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hit.locale, "");
    let s = hit.structure;
    assert!(s.alert && !s.destructive);

    // The terminal of VS Code is a text field to accessibility: only its class tells.
    let mut shell = field("", (10, 10, 60, 20), value::EDITABLE | value::FOCUSED);
    shell.xterm = true;
    let bus = self::bus(&[window(&["/sh"]), ("/sh", shell)], None).await;
    let hit = value::target_in(&bus, APP, "/win", None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hit.role, "terminal");
}

#[tokio::test]
async fn text_at_a_point_is_the_smallest_text_element_there_and_nothing_outside() {
    let mut panel = field("whole panel", (0, 0, 400, 300), 0);
    panel.children = &["/label"];
    let nodes = [
        window(&["/panel"]),
        ("/panel", panel),
        ("/label", field("Total 5", (10, 10, 100, 20), 0)),
    ];
    let bus = bus(&nodes, None).await;
    let at = |x, y| value::text_in(&bus, APP, "/win", value::Coords::Window, (x, y));
    assert_eq!(at(20, 15).await.unwrap().as_deref(), Some("Total 5"));
    assert_eq!(at(200, 200).await.unwrap().as_deref(), Some("whole panel"));
    assert_eq!(at(500, 500).await.unwrap(), None);
    // A password field under the point is never read, and the element behind it does not stand in.
    let mut secret = field("hunter2", (10, 10, 100, 20), 0);
    secret.role = 40;
    let mut panel = field("whole panel", (0, 0, 400, 300), 0);
    panel.children = &["/pw"];
    let bus = self::bus(
        &[window(&["/panel"]), ("/panel", panel), ("/pw", secret)],
        None,
    )
    .await;
    let read = value::text_in(&bus, APP, "/win", value::Coords::Window, (20, 15)).await;
    assert_eq!(read.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
}

#[tokio::test]
async fn a_long_text_is_read_around_the_caret_not_whole() {
    let long: &'static str = Box::leak(format!("{}END", "a".repeat(40_000)).into_boxed_str());
    let bus = bus(
        &[
            window(&["/doc"]),
            ("/doc", field(long, (0, 0, 9, 9), FOCUSED_EDITABLE)),
        ],
        None,
    )
    .await;
    let read = value::focused_in(&bus, APP, "/win").await.unwrap().unwrap();
    assert!(read.ends_with("END") && read.len() <= value::WHOLE as usize);
}

#[tokio::test]
async fn scoped_native_plaintext_uses_unicode_selection_and_rejects_ambiguous_or_partial_values() {
    let node = |text| {
        field(
            text,
            (0, 0, 40, 40),
            SHOWN | value::FOCUSED | value::EDITABLE,
        )
    };
    let id = FieldTarget::new(1, 1, APP.into(), "/win".into(), "/text".into());
    let mut selected = node("α🦊Ω");
    selected.selection = Some((1, 2));
    let peer = bus(&[window(&["/text"]), ("/text", selected)], None).await;
    let sample = value::read_field(&peer, APP, "/text", Some(id.clone()), FieldQuery::Before)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sample.edit, Some(2..6));
    assert!(sample.target.as_ref() == Some(&id));
    assert_eq!(&sample.text[2..6], "🦊");
    assert_eq!(
        value::scoped_path(&peer, APP, "/win").await,
        Some(("/text".into(), true))
    );

    let peer = bus(
        &[
            window(&["/text", "/other"]),
            ("/text", node("α")),
            ("/other", node("Ω")),
        ],
        None,
    )
    .await;
    assert_eq!(
        value::scoped_path(&peer, APP, "/win").await,
        Some(("/text".into(), false))
    );

    let peer = bus(&[window(&["/text"]), ("/text", node("α🦊Ω"))], None).await;
    let at_caret = value::read_field(&peer, APP, "/text", Some(id.clone()), FieldQuery::Before)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(at_caret.edit, Some(8..8));
    let post = value::read_field(
        &peer,
        APP,
        "/text",
        Some(id.clone()),
        FieldQuery::After(Some(&id)),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(post.target.as_ref() == Some(&id) && post.edit.is_none());
    assert_eq!(post.text, "α🦊Ω");

    let oversized = Box::leak("x".repeat(value::WHOLE as usize + 1).into_boxed_str());
    let peer = bus(&[window(&["/text"]), ("/text", node(oversized))], None).await;
    assert!(
        value::read_field(
            &peer,
            APP,
            "/text",
            Some(id.clone()),
            FieldQuery::After(Some(&id))
        )
        .await
        .unwrap()
        .is_none()
    );
}

/// A registry with two applications; the second never answers for its windows.
struct Apps;
#[interface(name = "org.a11y.atspi.Accessible")]
impl Apps {
    fn get_role(&self) -> u32 {
        FRAME
    }
    fn get_state(&self) -> Vec<u32> {
        vec![SHOWN, 0]
    }
    async fn get_children(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> Vec<(String, OwnedObjectPath)> {
        let children = |apps: &[&str], path: &str| {
            apps.iter()
                .map(|a| (a.to_string(), OwnedObjectPath::try_from(path).unwrap()))
                .collect()
        };
        match header.destination().map(ToString::to_string).as_deref() {
            Some(REGISTRY) => children(&[APP, ":1.8"], ROOT),
            Some(APP) => children(&[APP], "/win"),
            _ => std::future::pending().await,
        }
    }
}

struct Daemon;
#[interface(name = "org.freedesktop.DBus")]
impl Daemon {
    #[zbus(name = "GetConnectionUnixProcessID")]
    fn pid(&self, name: &str) -> u32 {
        if name == APP { 7 } else { 8 }
    }
}

struct AnyExtents;
#[interface(name = "org.a11y.atspi.Component")]
impl AnyExtents {
    fn get_extents(&self, _coordinates: u32) -> Extents {
        (0, 0, 400, 300)
    }
}

#[tokio::test]
async fn a_hung_application_hides_only_itself() {
    let (a, b) = UnixStream::pair().unwrap();
    let server = Builder::unix_stream(a)
        .p2p()
        .server(zbus::Guid::generate())
        .serve_at(ROOT, Apps)
        .serve_at("/win", Apps)
        .serve_at("/win", AnyExtents)
        .serve_at("/org/freedesktop/DBus", Daemon);
    let (_server, bus) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
    let bus = bus.unwrap();
    let limit = Duration::from_secs(1);
    let (found, silent) =
        tokio::time::timeout(Duration::from_secs(10), listed(&bus, None, Some(limit)))
            .await
            .expect("one hung application must not hold the list")
            .unwrap();
    assert_eq!(found.iter().map(|w| w.pid).collect::<Vec<_>>(), [7]);
    assert_eq!(silent, [8]);
    // The application the caller needs is waited for past that limit.
    assert!(
        tokio::time::timeout(Duration::from_millis(200), listed(&bus, Some(8), None))
            .await
            .is_err()
    );
    // And no other is asked: the hung one costs a caller that wants the first nothing.
    let (found, silent) =
        tokio::time::timeout(Duration::from_secs(10), listed(&bus, Some(7), None))
            .await
            .expect("the hung application is not asked")
            .unwrap();
    assert_eq!((found.len(), silent.len()), (1, 0));
}

/// What an application sends when the focus or a text changes.
fn event(member: &'static str, path: &'static str, detail: &str, on: i32) -> zbus::Message {
    zbus::Message::signal(path, "org.a11y.atspi.Event.Object", member)
        .sender(APP)
        .build(&(
            detail,
            on,
            0,
            zbus::Variant::from("secret"),
            HashMap::<String, zbus::Variant>::new(),
        ))
        .unwrap()
}

#[tokio::test]
async fn an_input_is_answered_with_what_the_application_announced() {
    let focused = |role, name, parent, more| {
        let mut n = node(role, name, (0, 0, 9, 9));
        (n.states, n.parent) = (SHOWN | value::FOCUSED | more, parent);
        n
    };
    let nodes = [
        window(&[]),
        ("/field", focused(61, "Name", "/dialog", value::EDITABLE)),
        ("/pw", focused(40, "Pin", "/dialog", value::EDITABLE)),
        ("/item", focused(32, "", "/popup", 0)),
        ("/popup", node(43, "Powers", (0, 0, 9, 9))),
        ("/dialog", node(DIALOG, "New Folder", (0, 0, 9, 9))),
        ("/left", node(61, "Left", (0, 0, 9, 9))),
    ];
    let bus = bus(&nodes, None).await;
    let focus = |path| event("StateChanged", path, "focused", 1);
    let text = |path| event("TextChanged", path, "insert", 0);
    let field = "role61 \"Name\" in role16 \"New Folder\"";
    let popup = "a role32 without a name in role43 \"Powers\"";
    for (said, typing, want) in [
        (
            vec![focus("/field")],
            false,
            Some(format!("the keyboard is now on {field}")),
        ),
        (
            vec![focus("/field"), text("/field")],
            true,
            Some(format!("it went into {field}")),
        ),
        // A field that never says it changed is not proof that nothing arrived.
        (vec![focus("/field")], true, None),
        // The popup a click opened took the typing.
        (
            vec![focus("/item"), text("/field")],
            true,
            Some(format!(
                "but no text field reported receiving it: the keyboard is on {popup}"
            )),
        ),
        (
            vec![focus("/pw"), text("/pw")],
            true,
            Some("it went into a password field".into()),
        ),
        // No longer focused, or never announced: nothing to say.
        (vec![focus("/left")], false, None),
        (
            vec![event("StateChanged", "/field", "focused", 0)],
            false,
            None,
        ),
        (vec![text("/field")], true, None),
    ] {
        let heard = heard::Heard::with(&said);
        assert_eq!(heard.answer(&bus, typing).await, want);
    }
}
