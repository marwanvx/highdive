//! Operating one element through its accessibility interfaces, so the pointer never moves: the
//! default click-like action for a click, focus and the caret for text. Everything is decided from
//! what the object exposes now (interfaces, actions, state); nothing depends on which app it is.
use super::value::{TEXT, text_property};
use super::*;
use crate::elements::Operability;
use highdive_core::action::{Button, InputEvent};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tokio::time::timeout;

const ACTION: &str = "org.a11y.atspi.Action";
const EDITABLE_TEXT: &str = "org.a11y.atspi.EditableText";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ENABLED: u32 = 1 << 8;
const SENSITIVE: u32 = 1 << 24;
const EDITABLE: u32 = 1 << 7;
const DEFUNCT_OR_STALE: u32 = (1 << 6) | (1 << 27);
/// Second state word: ATSPI_STATE_READ_ONLY (43). Some toolkits keep EDITABLE on such a field and
/// write into it when asked.
const READ_ONLY: u32 = 1 << 11;
const VALUE: &str = "org.a11y.atspi.Value";
const SELECTION: &str = "org.a11y.atspi.Selection";
/// Names toolkits give the action a click triggers. Anything else (a context menu, a release half
/// of a press) is not a click, and the element is left to the pointer.
const CLICK_LIKE: [&str; 11] = [
    "click",
    "press",
    "activate",
    "toggle",
    "check",
    "uncheck",
    "select",
    "jump",
    "open",
    "invoke",
    "dodefault",
];
/// A lookup or action must not hold the task: the same budget as a text read.
const ACT_BUDGET: Duration = Duration::from_millis(500);

fn click_like(name: &str) -> bool {
    CLICK_LIKE.contains(&name.to_ascii_lowercase().as_str())
}

/// The index of the action that a click would run, by each action's own name: in the list, some
/// toolkits translate the names or leave them empty.
async fn named_click(
    bus: &Connection,
    app: &str,
    path: &str,
    count: usize,
) -> zbus::Result<Option<i32>> {
    for index in 0..count.min(16) as i32 {
        let name: String = call!(bus, app, path, "Action", "GetName", &(index,));
        if click_like(&name) {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

struct Exposed {
    states: u32,
    read_only: bool,
    text: bool,
    value: bool,
    selection: bool,
    click: Option<i32>,
    editable_text: bool,
    /// Enabled up to its window and, outside a web page, not covered: see `cover`. Set by `check`.
    reachable: bool,
    /// Inside a web page, where nothing is operated by a click-like action.
    web: bool,
}

async fn exposed(bus: &Connection, app: &str, path: &str) -> zbus::Result<Exposed> {
    let interfaces: Vec<String> = call!(bus, app, path, "Accessible", "GetInterfaces", &());
    let has = |name: &str| interfaces.iter().any(|i| i == name);
    let states: Vec<u32> = call!(bus, app, path, "Accessible", "GetState", &());
    let click = if has(ACTION) {
        let actions: Vec<(String, String, String)> =
            call!(bus, app, path, "Action", "GetActions", &());
        let listed = actions.iter().position(|(name, ..)| click_like(name));
        match listed.and_then(|i| i32::try_from(i).ok()) {
            None => named_click(bus, app, path, actions.len()).await?,
            listed => listed,
        }
    } else {
        None
    };
    Ok(Exposed {
        states: states.first().copied().unwrap_or(0),
        read_only: states.get(1).is_some_and(|s| s & READ_ONLY != 0),
        text: has(TEXT),
        value: has(VALUE),
        selection: has(SELECTION),
        click,
        editable_text: has(EDITABLE_TEXT) && has(TEXT) && has(COMPONENT),
        reachable: false,
        web: false,
    })
}

impl Exposed {
    fn live(&self) -> bool {
        self.states & SHOWING_AND_VISIBLE == SHOWING_AND_VISIBLE
            && self.states & DEFUNCT_OR_STALE == 0
    }

    fn editable(&self) -> bool {
        self.live()
            && self.reachable
            && self.editable_text
            && self.states & EDITABLE != 0
            && !self.read_only
    }

    fn enabled(&self) -> bool {
        self.states & (ENABLED | SENSITIVE) != 0 && !self.read_only
    }

    fn clickable(&self) -> Option<i32> {
        self.click.filter(|_| {
            self.live() && self.reachable && !self.web && self.states & (ENABLED | SENSITIVE) != 0
        })
    }

    fn operability(&self) -> Operability {
        Operability {
            activate: self.clickable().is_some(),
            edit: self.editable(),
            replace: self.editable(),
            number: self.live() && self.reachable && self.value && self.enabled(),
            select_text: self.live() && self.text,
            // These two depend on the role and the parent: see `set`.
            select: false,
            choose: false,
        }
    }
}

/// The element must still be what the map showed: a stale id never reaches a different object.
async fn check(bus: &Connection, handle: &Handle, element: &Element) -> io::Result<Exposed> {
    let (app, path) = (handle.app.as_str(), handle.object.as_str());
    let (exposed, name, role) = tokio::join!(
        exposed(bus, app, path),
        accessible_name(bus, app, path),
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetRole", &())) },
    );
    let (mut exposed, name, role): (Exposed, String, u32) = (
        exposed.map_err(io::Error::other)?,
        name.map_err(io::Error::other)?,
        role.map_err(io::Error::other)?,
    );
    let same_role = INTERACTIVE
        .iter()
        .any(|(r, label)| *r == role && *label == element.role);
    if !exposed.live() || !same_role || !element.still_named(&clean(&name)) {
        return Err(io::Error::other(
            "the element changed since the map: look again",
        ));
    }
    let reach = cover::reach(bus, app, path).await;
    exposed.reachable = !matches!(reach, cover::Reach::No);
    exposed.web = matches!(reach, cover::Reach::Web);
    Ok(exposed)
}

impl Values {
    /// How this element can be operated without the pointer right now; nothing when it cannot be
    /// read in time, so the caller falls back to the pointer.
    pub async fn operability(&mut self, element: &Element) -> Operability {
        let Some(handle) = &element.handle else {
            return Operability::default();
        };
        let found = timeout(ACT_BUDGET, async {
            let bus = self.bus().await?;
            let exposed = check(&bus, handle, element).await?;
            let mut how = exposed.operability();
            how.select = set::selectable(&bus, handle, element, &exposed).await;
            how.choose = set::choosable(element, &exposed);
            Ok(how)
        })
        .await;
        self.settle(found.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())))
            .unwrap_or_default()
    }

    /// Perform an authorized click or text insert on the element. A left click on a text field
    /// focuses it, on anything else it does the default click-like action. Text goes in at the
    /// caret, replacing a selection, like typing would.
    pub async fn operate(&mut self, element: &Element, event: &InputEvent) -> io::Result<()> {
        let handle = element
            .handle
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
        let sent = AtomicBool::new(false);
        let done = timeout(ACT_BUDGET, async {
            let bus = self.bus().await?;
            let exposed = check(&bus, handle, element).await?;
            let (app, path) = (handle.app.as_str(), handle.object.as_str());
            match event {
                InputEvent::Click(Button::Left) if exposed.editable() => {
                    focus(&bus, app, path).await
                }
                InputEvent::Click(Button::Left) => {
                    let index = exposed
                        .clickable()
                        .ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
                    sent.store(true, Relaxed);
                    let done: bool = async {
                        zbus::Result::Ok(call!(bus, app, path, "Action", "DoAction", &(index,)))
                    }
                    .await
                    .map_err(refusal)?;
                    done.then_some(())
                        .ok_or_else(|| io::ErrorKind::Unsupported.into())
                }
                InputEvent::Text(text) if exposed.editable() => {
                    insert(&bus, app, path, &text.text, &sent).await
                }
                _ => Err(io::Error::from(io::ErrorKind::Unsupported)),
            }
        })
        .await;
        let late = done.is_err();
        match self.settle(done.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))) {
            // It may have landed (a button that opens a dialog answers when that closes): an error
            // would have it done a second time.
            Err(_) if late && sent.load(Relaxed) => Ok(()),
            done => done,
        }
    }
}

mod cover;
mod set;

/// An app may offer an action and then not support it: nothing happened, so the pointer may do it.
fn refusal(e: zbus::Error) -> io::Error {
    use zbus::fdo::Error::{NotSupported, UnknownMethod};
    match fdo(e) {
        NotSupported(_) | UnknownMethod(_) => io::ErrorKind::Unsupported.into(),
        e => io::Error::other(e),
    }
}

async fn focus(bus: &Connection, app: &str, path: &str) -> io::Result<()> {
    let done: bool =
        async { zbus::Result::Ok(call!(bus, app, path, "Component", "GrabFocus", &())) }
            .await
            .map_err(refusal)?;
    done.then_some(())
        .ok_or_else(|| io::ErrorKind::Unsupported.into())
}

async fn is_qt(bus: &Connection, app: &str) -> bool {
    let name = async {
        let value: zbus::OwnedVariant = bus
            .call_method(
                Some(app),
                "/org/a11y/atspi/accessible/root",
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.a11y.atspi.Application", "ToolkitName"),
            )
            .await?
            .body()
            .deserialize()?;
        String::try_from(value)
    };
    name.await.is_ok_and(|name| name == "Qt")
}

async fn insert(
    bus: &Connection,
    app: &str,
    path: &str,
    text: &str,
    sent: &AtomicBool,
) -> io::Result<()> {
    let at = async {
        let selections: i32 = call!(bus, app, path, "Text", "GetNSelections", &());
        let mut at = text_property(bus, app, path, "CaretOffset").await?;
        if selections == 1 {
            let (start, end): (i32, i32) = call!(bus, app, path, "Text", "GetSelection", &(0i32,));
            if end > start {
                let cut: bool = call!(bus, app, path, "EditableText", "DeleteText", &(start, end));
                if !cut {
                    return Ok(None);
                }
                at = start;
            }
        } else if selections > 1 {
            return Ok(None);
        }
        zbus::Result::Ok(Some(at))
    }
    .await
    .map_err(io::Error::other)?
    .ok_or_else(|| io::Error::other("the selection could not be replaced"))?;
    // GTK3 counts this in bytes, and cuts non-English text short when given characters. Qt resizes
    // its UTF-16 string to it, so bytes would add junk units after non-English text.
    let units = if !text.is_ascii() && is_qt(bus, app).await {
        text.encode_utf16().count()
    } else {
        text.len()
    };
    let length = i32::try_from(units).map_err(io::Error::other)?;
    sent.store(true, Relaxed);
    let done: bool = async {
        zbus::Result::Ok(call!(
            bus,
            app,
            path,
            "EditableText",
            "InsertText",
            &(at, text, length)
        ))
    }
    .await
    .map_err(io::Error::other)?;
    done.then_some(())
        .ok_or_else(|| io::Error::other("the field refused the text"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_core::action::Text;
    use std::{
        os::unix::net::UnixStream,
        sync::{Arc, Mutex},
    };
    use zbus::{connection::Builder, interface};

    const APP: &str = ":1.7";
    const SHOWN: u32 = SHOWING_AND_VISIBLE;

    struct Object {
        role: u32,
        name: &'static str,
        states: u32,
        interfaces: Vec<&'static str>,
        actions: Vec<&'static str>,
        text: String,
        caret: i32,
        selection: Option<(i32, i32)>,
        accepts: bool,
        slow: bool,
        log: Vec<String>,
    }

    type Shared = Arc<Mutex<Object>>;

    struct Accessible(Shared);
    #[interface(name = "org.a11y.atspi.Accessible")]
    impl Accessible {
        #[zbus(property)]
        fn name(&self) -> String {
            self.0.lock().unwrap().name.into()
        }
        fn get_role(&self) -> u32 {
            self.0.lock().unwrap().role
        }
        fn get_state(&self) -> Vec<u32> {
            vec![self.0.lock().unwrap().states, 0]
        }
        #[zbus(property)]
        fn parent(&self) -> (String, zbus::OwnedObjectPath) {
            let none = zbus::OwnedObjectPath::try_from("/org/a11y/atspi/null").unwrap();
            (APP.into(), none)
        }
        fn get_interfaces(&self) -> Vec<String> {
            let o = self.0.lock().unwrap();
            o.interfaces
                .iter()
                .map(|i| format!("org.a11y.atspi.{i}"))
                .collect()
        }
    }

    struct Action(Shared);
    #[interface(name = "org.a11y.atspi.Action")]
    impl Action {
        fn get_actions(&self) -> Vec<(String, String, String)> {
            let o = self.0.lock().unwrap();
            o.actions
                .iter()
                .map(|a| ((*a).to_owned(), String::new(), String::new()))
                .collect()
        }
        fn get_name(&self, index: i32) -> String {
            let o = self.0.lock().unwrap();
            let name = o.actions[index as usize];
            // As GTK 3 does in Portuguese: only the list is translated.
            if name == "Clicar" { "click" } else { name }.to_owned()
        }
        async fn do_action(&self, index: i32) -> bool {
            let (accepts, slow) = {
                let mut o = self.0.lock().unwrap();
                o.log.push(format!("do_action {index}"));
                (o.accepts, o.slow)
            };
            if slow {
                tokio::time::sleep(ACT_BUDGET * 2).await;
            }
            accepts
        }
    }

    struct Component(Shared);
    #[interface(name = "org.a11y.atspi.Component")]
    impl Component {
        fn get_extents(&self, _coords: u32) -> (i32, i32, i32, i32) {
            (0, 0, 10, 10)
        }
        fn get_accessible_at_point(
            &self,
            _x: i32,
            _y: i32,
            _coords: u32,
        ) -> (String, zbus::OwnedObjectPath) {
            (APP.into(), zbus::OwnedObjectPath::try_from("/o").unwrap())
        }
        fn grab_focus(&self) -> bool {
            let mut o = self.0.lock().unwrap();
            o.log.push("grab_focus".into());
            o.accepts
        }
    }

    struct TextI(Shared);
    #[interface(name = "org.a11y.atspi.Text")]
    impl TextI {
        #[zbus(property)]
        fn caret_offset(&self) -> i32 {
            self.0.lock().unwrap().caret
        }
        fn get_n_selections(&self) -> i32 {
            i32::from(self.0.lock().unwrap().selection.is_some())
        }
        #[zbus(out_args("start_offset", "end_offset"))]
        fn get_selection(&self, _n: i32) -> (i32, i32) {
            self.0.lock().unwrap().selection.unwrap_or((-1, -1))
        }
    }

    struct Editable(Shared);
    #[interface(name = "org.a11y.atspi.EditableText")]
    impl Editable {
        fn insert_text(&self, position: i32, text: String, length: i32) -> bool {
            let mut o = self.0.lock().unwrap();
            assert_eq!(length as usize, text.len());
            let at = o
                .text
                .char_indices()
                .nth(position as usize)
                .map_or(o.text.len(), |(i, _)| i);
            o.text.insert_str(at, &text);
            o.log.push(format!("insert {position} {text}"));
            o.accepts
        }
        fn delete_text(&self, start: i32, end: i32) -> bool {
            let mut o = self.0.lock().unwrap();
            let kept: String = o
                .text
                .chars()
                .enumerate()
                .filter(|(i, _)| (*i as i32) < start || (*i as i32) >= end)
                .map(|(_, c)| c)
                .collect();
            o.text = kept;
            o.log.push(format!("delete {start} {end}"));
            true
        }
    }

    fn object(role: u32, name: &'static str, states: u32, interfaces: &[&'static str]) -> Shared {
        Arc::new(Mutex::new(Object {
            role,
            name,
            states,
            interfaces: interfaces.to_vec(),
            actions: vec![],
            text: String::new(),
            caret: 0,
            selection: None,
            accepts: true,
            slow: false,
            log: vec![],
        }))
    }

    async fn values(shared: &Shared) -> Values {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at("/o", Accessible(shared.clone()))
            .serve_at("/o", Action(shared.clone()))
            .serve_at("/o", Component(shared.clone()))
            .serve_at("/o", TextI(shared.clone()))
            .serve_at("/o", Editable(shared.clone()));
        let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        std::mem::forget(server.unwrap());
        Values::over(client.unwrap())
    }

    fn element(role: &'static str, name: &str) -> Element {
        Element {
            role,
            name: name.into(),
            rect: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            borrowed: false,
            handle: Some(Handle {
                app: APP.into(),
                object: "/o".into(),
            }),
        }
    }

    const BUTTON: &[&str] = &["Accessible", "Component", "Action"];
    const FIELD: &[&str] = &["Accessible", "Component", "Text", "EditableText"];
    fn log(o: &Shared) -> Vec<String> {
        std::mem::take(&mut o.lock().unwrap().log)
    }

    #[tokio::test]
    async fn what_an_element_exposes_decides_how_it_can_be_operated() {
        let button = element("button", "Save");
        let press = |o: &Shared| o.lock().unwrap().actions = vec!["click"];
        for (states, interfaces, actions, want) in [
            (SHOWN | ENABLED, BUTTON, vec!["click"], (true, false)),
            (
                SHOWN | SENSITIVE,
                BUTTON,
                vec!["SetFocus", "Press"],
                (true, false),
            ),
            (SHOWN | ENABLED, BUTTON, vec!["Clicar"], (true, false)),
            (
                SHOWN | ENABLED,
                BUTTON,
                vec!["release", "showMenu"],
                (false, false),
            ),
            (SHOWN, BUTTON, vec!["click"], (false, false)),
            (SHOWN | ENABLED, &["Accessible"][..], vec![], (false, false)),
            (ENABLED, BUTTON, vec!["click"], (false, false)),
            (
                SHOWN | ENABLED | (1 << 6),
                BUTTON,
                vec!["click"],
                (false, false),
            ),
        ] {
            let o = object(43, "Save", states, interfaces);
            o.lock().unwrap().actions = actions;
            let how = values(&o).await.operability(&button).await;
            assert_eq!((how.activate, how.edit), want, "{states:#x} {interfaces:?}");
        }
        let o = object(43, "Save", SHOWN | ENABLED, BUTTON);
        press(&o);
        let mut v = values(&o).await;
        // No handle, no accessibility: the pointer's job.
        let mut bare = button.clone();
        bare.handle = None;
        assert!(!v.operability(&bare).await.any());
        // Not what the map showed any more: a different name or role is never operated.
        assert!(!v.operability(&element("button", "Delete")).await.any());
        assert!(!v.operability(&element("link", "Save")).await.any());
        let field = object(61, "Search", SHOWN | ENABLED | EDITABLE, FIELD);
        let how = values(&field)
            .await
            .operability(&element("textbox", "Search"))
            .await;
        assert!(how.edit && !how.activate);
        let read_only = object(61, "Search", SHOWN | ENABLED, FIELD);
        assert!(
            !values(&read_only)
                .await
                .operability(&element("textbox", "Search"))
                .await
                .edit
        );
    }

    #[tokio::test]
    async fn a_click_presses_or_focuses_and_never_anything_else() {
        let click = InputEvent::Click(Button::Left);
        let o = object(43, "Save", SHOWN | ENABLED, BUTTON);
        o.lock().unwrap().actions = vec!["showMenu", "press"];
        let mut v = values(&o).await;
        v.operate(&element("button", "Save"), &click).await.unwrap();
        assert_eq!(
            log(&o),
            ["do_action 1"],
            "the click-like action, not the first one"
        );
        // The app answers only when the dialog it opened closes: pressed once, and no error.
        o.lock().unwrap().slow = true;
        v.operate(&element("button", "Save"), &click).await.unwrap();
        assert_eq!(log(&o), ["do_action 1"]);
        o.lock().unwrap().slow = false;
        let mut v = values(&o).await;
        // A button that refuses, a stale element and a click that is not a plain left click.
        o.lock().unwrap().accepts = false;
        assert!(v.operate(&element("button", "Save"), &click).await.is_err());
        o.lock().unwrap().accepts = true;
        log(&o);
        // An error drops the connection (the next call reconnects in production).
        let mut v = values(&o).await;
        assert!(v.operate(&element("button", "Gone"), &click).await.is_err());
        for other in [
            InputEvent::Click(Button::Right),
            InputEvent::DoubleClick(Button::Left),
            InputEvent::Move { x: 1., y: 1. },
        ] {
            let mut v = values(&o).await;
            let why = v
                .operate(&element("button", "Save"), &other)
                .await
                .unwrap_err();
            assert_eq!(why.kind(), io::ErrorKind::Unsupported);
        }
        assert!(log(&o).is_empty(), "nothing else was done to it");
        // A text field is focused by a click, not activated.
        let field = object(61, "Search", SHOWN | ENABLED | EDITABLE, FIELD);
        field.lock().unwrap().actions = vec!["activate"];
        values(&field)
            .await
            .operate(&element("textbox", "Search"), &click)
            .await
            .unwrap();
        assert_eq!(log(&field), ["grab_focus"]);
    }

    #[tokio::test]
    async fn text_goes_in_at_the_caret_replacing_a_selection_like_typing() {
        let said = |t: &str| {
            InputEvent::Text(Text {
                text: t.into(),
                sensitive: false,
            })
        };
        let field = object(61, "Search", SHOWN | ENABLED | EDITABLE, FIELD);
        let search = element("textbox", "Search");
        {
            let mut f = field.lock().unwrap();
            f.text = "héllo".into();
            f.caret = 2;
        }
        let mut v = values(&field).await;
        v.operate(&search, &said("🦊x")).await.unwrap();
        assert_eq!(
            field.lock().unwrap().text,
            "hé🦊xllo",
            "by characters, not bytes"
        );
        assert_eq!(log(&field), ["insert 2 🦊x"]);
        field.lock().unwrap().selection = Some((1, 3));
        field.lock().unwrap().text = "hello".into();
        v.operate(&search, &said("A")).await.unwrap();
        assert_eq!(field.lock().unwrap().text, "hAlo");
        assert_eq!(log(&field), ["delete 1 3", "insert 1 A"]);
        // A field that refuses the text says so; read-only and stale ones are never written.
        field.lock().unwrap().accepts = false;
        assert!(v.operate(&search, &said("B")).await.is_err());
        log(&field);
        let button = object(43, "Save", SHOWN | ENABLED, BUTTON);
        assert!(
            values(&button)
                .await
                .operate(&element("button", "Save"), &said("B"))
                .await
                .is_err()
        );
        let read_only = object(61, "Search", SHOWN | ENABLED, FIELD);
        assert!(
            values(&read_only)
                .await
                .operate(&search, &said("B"))
                .await
                .is_err()
        );
        assert!(log(&read_only).is_empty() && log(&button).is_empty());
    }
}

#[test]
fn an_action_the_app_does_not_support_is_left_to_the_pointer() {
    use zbus::fdo::Error;
    let kind = |e| refusal(zbus::Error::FDO(Box::new(e))).kind();
    assert_eq!(
        kind(Error::NotSupported("".into())),
        io::ErrorKind::Unsupported
    );
    // It may have happened: never done a second time.
    assert_eq!(kind(Error::NoReply("".into())), io::ErrorKind::Other);
}
