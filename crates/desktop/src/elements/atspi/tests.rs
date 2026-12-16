use super::*;
use std::os::unix::net::UnixStream;
use zbus::{connection::Builder, interface};

const APP: &str = ":1.7";
const SHOWN: u32 = SHOWING_AND_VISIBLE;

#[derive(Clone)]
struct Node {
    role: u32,
    states: u32,
    name: &'static str,
    extents: Extents,
    children: &'static [&'static str],
}

fn node(role: u32, name: &'static str, extents: Extents) -> Node {
    Node {
        role,
        states: SHOWN,
        name,
        extents,
        children: &[],
    }
}

struct Accessible(Node);
#[interface(name = "org.a11y.atspi.Accessible")]
impl Accessible {
    #[zbus(property)]
    fn name(&self) -> String {
        self.0.name.into()
    }
    fn get_role(&self) -> u32 {
        self.0.role
    }
    fn get_state(&self) -> Vec<u32> {
        vec![self.0.states, 0]
    }
    fn get_children(&self) -> Objects {
        self.0
            .children
            .iter()
            .map(|p| (APP.to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
            .collect()
    }
}

struct Component(Extents);
#[interface(name = "org.a11y.atspi.Component")]
impl Component {
    fn get_extents(&self, coordinates: u32) -> Extents {
        assert_eq!(
            coordinates, WINDOW_COORDS,
            "positions must be window-relative"
        );
        self.0
    }
}

/// What a toolkit with Collection answers, whatever the rule: used to prove the walker re-checks.
struct Collection(Vec<(&'static str, &'static str)>);
#[interface(name = "org.a11y.atspi.Collection")]
impl Collection {
    #[allow(clippy::type_complexity)]
    fn get_matches(
        &self,
        _rule: (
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
        _count: i32,
        _traverse: bool,
    ) -> Objects {
        self.0
            .iter()
            .map(|(a, p)| ((*a).to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
            .collect()
    }
}

async fn bus(
    nodes: &[(&'static str, Node)],
    collection: Option<Vec<(&'static str, &'static str)>>,
) -> Connection {
    let (a, b) = UnixStream::pair().unwrap();
    let mut server = Builder::unix_stream(a).p2p().server(zbus::Guid::generate());
    for (path, n) in nodes {
        server = server
            .serve_at(*path, Accessible(n.clone()))
            .serve_at(*path, Component(n.extents));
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
            name: "Savenow".into(),
            rect: rect(10, 20, 30, 40)
        }]
    );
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
