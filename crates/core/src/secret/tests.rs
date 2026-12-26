use super::*;
use std::{
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
};
use zbus::{connection::Builder, interface};

/// An in-memory Secret Service: items with their attributes, and a keyring that can be locked.
#[derive(Default)]
struct Store {
    items: Vec<(HashMap<String, String>, Vec<u8>)>,
    /// Every call that reached the service, to see that a key is read only when asked for.
    calls: Vec<&'static str>,
    locked: bool,
    /// The user closes the password dialog.
    refuses: bool,
}

type Shared = Arc<Mutex<Store>>;

struct Fake(Shared);
struct Collection(Shared);
struct Item(Shared, usize);
struct Prompt(Shared);

fn path(p: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(p).unwrap()
}

fn item_path(i: usize) -> OwnedObjectPath {
    path(&format!("{ROOT}/collection/default/{i}"))
}

#[interface(name = "org.freedesktop.Secret.Service")]
impl Fake {
    fn open_session(
        &self,
        algorithm: String,
        _input: Variant<'_>,
    ) -> zbus::fdo::Result<(Variant<'_>, OwnedObjectPath)> {
        self.0.lock().unwrap().calls.push("OpenSession");
        if algorithm != "plain" {
            return Err(zbus::fdo::Error::NotSupported(algorithm));
        }
        Ok((Variant::new(""), path("/org/freedesktop/secrets/session/1")))
    }
    fn read_alias(&self, name: String) -> OwnedObjectPath {
        path(if name == "default" {
            "/org/freedesktop/secrets/collection/default"
        } else {
            "/"
        })
    }
    fn unlock(&self, objects: Vec<OwnedObjectPath>) -> (Vec<OwnedObjectPath>, OwnedObjectPath) {
        // A locked keyring wants the user's password: a prompt object, not an answer.
        if self.0.lock().unwrap().locked {
            (vec![], path("/org/freedesktop/secrets/prompt/1"))
        } else {
            (objects, path("/"))
        }
    }
    fn search_items(
        &self,
        attributes: HashMap<String, String>,
    ) -> (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) {
        let store = self.0.lock().unwrap();
        let hits: Vec<_> = (0..store.items.len())
            .filter(|&i| {
                attributes
                    .iter()
                    .all(|(k, v)| store.items[i].0.get(k) == Some(v))
            })
            .map(item_path)
            .collect();
        if store.locked {
            (vec![], hits)
        } else {
            (hits, vec![])
        }
    }
}

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    fn create_item(
        &self,
        properties: HashMap<String, Variant<'_>>,
        secret: Secret,
        replace: bool,
    ) -> zbus::fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        let attributes: HashMap<String, String> = properties
            .get("org.freedesktop.Secret.Item.Attributes")
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("no attributes".into()))?;
        let mut store = self.0.lock().unwrap();
        store.calls.push("CreateItem");
        if replace {
            store.items.retain(|(a, _)| *a != attributes);
        }
        store.items.push((attributes, secret.2));
        Ok((item_path(store.items.len() - 1), path("/")))
    }
}

#[interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    fn get_secret(&self, session: OwnedObjectPath) -> zbus::fdo::Result<Secret> {
        let mut store = self.0.lock().unwrap();
        if store.locked {
            return Err(zbus::fdo::Error::Failed("IsLocked".into()));
        }
        store.calls.push("GetSecret");
        Ok((
            session,
            vec![],
            store.items[self.1].1.clone(),
            "text/plain".into(),
        ))
    }
    fn delete(&self) -> OwnedObjectPath {
        let mut store = self.0.lock().unwrap();
        store.items[self.1].0.clear();
        path("/")
    }
}

#[interface(name = "org.freedesktop.Secret.Prompt")]
impl Prompt {
    async fn prompt(
        &self,
        _window: String,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) {
        let refuses = {
            let mut store = self.0.lock().unwrap();
            store.calls.push("Prompt");
            store.locked = store.refuses;
            store.refuses
        };
        Self::completed(&emitter, refuses, Variant::new(""))
            .await
            .unwrap();
    }
    #[zbus(signal)]
    async fn completed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        dismissed: bool,
        result: Variant<'_>,
    ) -> zbus::Result<()>;
}

async fn bus(store: &Shared) -> Connection {
    let (a, b) = UnixStream::pair().unwrap();
    let mut server = Builder::unix_stream(a)
        .p2p()
        .server(zbus::Guid::generate())
        .serve_at(ROOT, Fake(store.clone()))
        .serve_at(
            "/org/freedesktop/secrets/collection/default",
            Collection(store.clone()),
        )
        .serve_at("/org/freedesktop/secrets/prompt/1", Prompt(store.clone()));
    for i in 0..4 {
        server = server.serve_at(item_path(i), Item(store.clone(), i));
    }
    let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
    std::mem::forget(server.unwrap());
    client.unwrap()
}

#[tokio::test]
async fn a_key_goes_to_the_keyring_comes_back_and_is_replaced() {
    let store = Shared::default();
    let bus = bus(&store).await;
    assert!(!has_on(&bus, "claude").await.unwrap());
    store_on(&bus, "claude", "sk-ant-first").await.unwrap();
    store_on(&bus, "openai", "sk-openai").await.unwrap();
    assert!(has_on(&bus, "claude").await.unwrap());
    assert_eq!(
        find_on(&bus, "claude", false).await.unwrap().as_deref(),
        Some("sk-ant-first")
    );
    // One key per provider: a new one replaces the old.
    store_on(&bus, "claude", "sk-ant-second").await.unwrap();
    assert_eq!(
        find_on(&bus, "claude", false).await.unwrap().as_deref(),
        Some("sk-ant-second")
    );
    assert_eq!(
        find_on(&bus, "openai", false).await.unwrap().as_deref(),
        Some("sk-openai")
    );
    assert_eq!(find_on(&bus, "gemini", false).await.unwrap(), None);
    let items = store.lock().unwrap().items.len();
    assert_eq!(items, 2, "replaced, not added");
}

#[tokio::test]
async fn asking_whether_a_key_exists_never_reads_it() {
    let store = Shared::default();
    let bus = bus(&store).await;
    store_on(&bus, "claude", "sk-ant").await.unwrap();
    store.lock().unwrap().calls.clear();
    assert!(has_on(&bus, "claude").await.unwrap());
    assert!(!store.lock().unwrap().calls.contains(&"GetSecret"));
}

#[tokio::test]
async fn forgetting_removes_the_key_and_a_locked_keyring_stores_nothing() {
    let store = Shared::default();
    let bus = bus(&store).await;
    store_on(&bus, "claude", "sk-ant").await.unwrap();
    forget_on(&bus, "claude").await.unwrap();
    assert!(!has_on(&bus, "claude").await.unwrap());
    forget_on(&bus, "claude").await.unwrap();

    {
        let mut store = store.lock().unwrap();
        (store.locked, store.refuses) = (true, true);
    }
    let err = store_on(&bus, "openai", "sk-openai").await.unwrap_err();
    assert!(err.to_string().contains("still locked"), "{err}");
    assert!(!has_on(&bus, "openai").await.unwrap());
}

/// Seen on Ubuntu: the key was in an older keyring that the login password does not open.
#[tokio::test]
async fn a_locked_keyring_asks_for_its_password_once_and_only_when_allowed() {
    let store = Shared::default();
    let bus = bus(&store).await;
    store_on(&bus, "claude", "sk-ant").await.unwrap();
    let prompts = || {
        let store = store.lock().unwrap();
        store.calls.iter().filter(|c| **c == "Prompt").count()
    };
    store.lock().unwrap().locked = true;
    assert!(has_on(&bus, "claude").await.unwrap());
    assert!(find_on(&bus, "claude", false).await.is_err());
    assert_eq!(prompts(), 0);
    let (first, second) =
        tokio::join!(find_on(&bus, "claude", true), find_on(&bus, "claude", true));
    assert_eq!(first.unwrap().as_deref(), Some("sk-ant"));
    assert_eq!(second.unwrap().as_deref(), Some("sk-ant"));
    assert_eq!(prompts(), 1, "one dialog for both");
}

/// A real Secret Service, for a private session bus only: see docs/DEVELOPMENT.md. Never run it on your own session.
#[test]
#[ignore = "needs gnome-keyring on a private session bus"]
fn a_real_keyring_takes_the_key_and_gives_it_back() {
    store("test-provider", "sk-real").unwrap();
    assert!(has("test-provider").unwrap());
    assert_eq!(find("test-provider").unwrap().as_deref(), Some("sk-real"));
    forget("test-provider").unwrap();
    assert!(!has("test-provider").unwrap());
}

#[tokio::test]
async fn no_service_on_the_bus_is_an_error_not_a_hang() {
    // A peer with no Secret Service object, as a bus answers when nobody owns the name.
    let (a, b) = UnixStream::pair().unwrap();
    let (server, client) = tokio::join!(
        Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at("/elsewhere", Collection(Shared::default()))
            .build(),
        Builder::unix_stream(b).p2p().build()
    );
    let _server = server.unwrap();
    assert!(store_on(&client.unwrap(), "claude", "sk").await.is_err());
}
