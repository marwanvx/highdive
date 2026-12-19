//! API keys live in the desktop's Secret Service (GNOME Keyring, KWallet), never in config.toml.
//! Plain transport: the key crosses the user's own session bus once, which only the user and the
//! bus daemon can read. A crate such as oo7 would encrypt that hop, at the price of its own crypto
//! and async stacks.
use std::{collections::HashMap, io, time::Duration};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const WAIT: Duration = Duration::from_secs(5);
/// "/" is the Secret Service's "no prompt needed".
const NONE: &str = "/";

type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

fn other(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(e)
}

fn attributes(provider: &str) -> HashMap<String, String> {
    HashMap::from([
        ("application".into(), "highdive".into()),
        ("provider".into(), provider.into()),
    ])
}

async fn service(bus: &Connection) -> io::Result<Proxy<'_>> {
    Proxy::new(bus, SERVICE, ROOT, "org.freedesktop.Secret.Service")
        .await
        .map_err(|e| io::Error::other(format!("no keyring is running ({e})")))
}

async fn session(service: &Proxy<'_>) -> io::Result<OwnedObjectPath> {
    let (_, session): (OwnedVariant, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Variant::new("")))
        .await
        .map_err(other)?;
    Ok(session)
}

async fn items(service: &Proxy<'_>, provider: &str) -> io::Result<Vec<OwnedObjectPath>> {
    let (mut open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service
        .call("SearchItems", &(attributes(provider),))
        .await
        .map_err(other)?;
    open.extend(locked);
    Ok(open)
}

/// Keep the key for this provider, replacing an earlier one.
pub async fn store_on(bus: &Connection, provider: &str, key: &str) -> io::Result<()> {
    let service = service(bus).await?;
    let session = session(&service).await?;
    let collection: OwnedObjectPath = service
        .call("ReadAlias", &("default",))
        .await
        .map_err(other)?;
    if collection.as_str() == NONE {
        return Err(io::Error::other("the keyring has no default collection"));
    }
    let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service
        .call("Unlock", &(vec![&collection],))
        .await
        .map_err(other)?;
    if prompt.as_str() != NONE {
        return Err(io::Error::other(
            "unlock your keyring, then save the key again",
        ));
    }
    let properties: HashMap<&str, Variant> = HashMap::from([
        (
            "org.freedesktop.Secret.Item.Label",
            Variant::new(format!("Highdive {provider} key")),
        ),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Variant::new(attributes(provider)),
        ),
    ]);
    let secret: Secret = (
        session,
        vec![],
        key.as_bytes().to_vec(),
        "text/plain".into(),
    );
    let collection = Proxy::new(
        bus,
        SERVICE,
        collection.as_str().to_owned(),
        "org.freedesktop.Secret.Collection",
    )
    .await
    .map_err(other)?;
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = collection
        .call("CreateItem", &(properties, secret, true))
        .await
        .map_err(other)?;
    if prompt.as_str() != NONE {
        return Err(io::Error::other(
            "the keyring asked for a prompt; save the key again",
        ));
    }
    Ok(())
}

/// The saved key for this provider.
pub async fn find_on(bus: &Connection, provider: &str) -> io::Result<Option<String>> {
    let service = service(bus).await?;
    let Some(item) = items(&service, provider).await?.into_iter().next() else {
        return Ok(None);
    };
    let session = session(&service).await?;
    let item = Proxy::new(
        bus,
        SERVICE,
        item.as_str().to_owned(),
        "org.freedesktop.Secret.Item",
    )
    .await
    .map_err(other)?;
    let (_, _, value, _): Secret = item.call("GetSecret", &(session,)).await.map_err(other)?;
    String::from_utf8(value).map(Some).map_err(other)
}

/// Whether a key is saved for this provider, without reading it.
pub async fn has_on(bus: &Connection, provider: &str) -> io::Result<bool> {
    Ok(!items(&service(bus).await?, provider).await?.is_empty())
}

/// Delete the saved key for this provider; not an error when there is none.
pub async fn forget_on(bus: &Connection, provider: &str) -> io::Result<()> {
    for item in items(&service(bus).await?, provider).await? {
        let item = Proxy::new(
            bus,
            SERVICE,
            item.as_str().to_owned(),
            "org.freedesktop.Secret.Item",
        )
        .await
        .map_err(other)?;
        let prompt: OwnedObjectPath = item.call("Delete", &()).await.map_err(other)?;
        if prompt.as_str() != NONE {
            return Err(io::Error::other(
                "the keyring asked for a prompt; try again",
            ));
        }
    }
    Ok(())
}

/// Run one of the above on the user's session bus, from a thread that is not async, with a deadline
/// so a keyring that never answers cannot freeze the caller.
#[tokio::main(flavor = "current_thread")]
async fn on_session<T>(run: impl AsyncFnOnce(&Connection) -> io::Result<T>) -> io::Result<T> {
    with_session(run).await
}

async fn with_session<T>(run: impl AsyncFnOnce(&Connection) -> io::Result<T>) -> io::Result<T> {
    tokio::time::timeout(WAIT, async {
        let bus = Connection::session().await.map_err(|_| {
            io::Error::other("no keyring is reachable: start GNOME Keyring or KWallet")
        })?;
        run(&bus).await
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the keyring did not answer"))?
}

pub fn store(provider: &str, key: &str) -> io::Result<()> {
    on_session(async |bus| store_on(bus, provider, key).await)
}

pub fn find(provider: &str) -> io::Result<Option<String>> {
    on_session(async |bus| find_on(bus, provider).await)
}

/// Read without blocking a runtime thread; dropping the future cancels the wait.
pub async fn find_async(provider: &str) -> io::Result<Option<String>> {
    with_session(async |bus| find_on(bus, provider).await).await
}

pub fn has(provider: &str) -> io::Result<bool> {
    on_session(async |bus| has_on(bus, provider).await)
}

pub fn forget(provider: &str) -> io::Result<()> {
    on_session(async |bus| forget_on(bus, provider).await)
}

#[cfg(test)]
mod tests;
