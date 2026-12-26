//! API keys live in the desktop's Secret Service (GNOME Keyring, KWallet), never in config.toml.
//! Plain transport: the key crosses the user's own session bus once, which only the user and the
//! bus daemon can read. A crate such as oo7 would encrypt that hop, at the price of its own crypto
//! and async stacks.
use futures_util::StreamExt as _;
use std::{collections::HashMap, io, time::Duration};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const WAIT: Duration = Duration::from_secs(5);
/// For the user to type the keyring's password.
const ANSWER: Duration = Duration::from_secs(120);
/// Held while the desktop asks for that password, so that one dialog serves everyone waiting for a key.
static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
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

/// The saved items that can be read, and those in a locked keyring.
async fn items(
    service: &Proxy<'_>,
    provider: &str,
) -> io::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
    service
        .call("SearchItems", &(attributes(provider),))
        .await
        .map_err(other)
}

/// Logging in opens only the keyring that has the login password. For another one the desktop shows
/// its own password dialog.
async fn unlock_on(
    bus: &Connection,
    service: &Proxy<'_>,
    locked: &OwnedObjectPath,
) -> io::Result<()> {
    let _one = ASKING.lock().await;
    let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service
        .call("Unlock", &(vec![locked],))
        .await
        .map_err(other)?;
    if prompt.as_str() == NONE {
        return Ok(());
    }
    let prompt = Proxy::new(
        bus,
        SERVICE,
        prompt.as_str().to_owned(),
        "org.freedesktop.Secret.Prompt",
    )
    .await
    .map_err(other)?;
    let mut completed = prompt.receive_signal("Completed").await.map_err(other)?;
    let () = prompt.call("Prompt", &("",)).await.map_err(other)?;
    if let Ok(Some(answer)) = tokio::time::timeout(ANSWER, completed.next()).await
        && let (false, _) = answer
            .body()
            .deserialize::<(bool, OwnedVariant)>()
            .map_err(other)?
    {
        return Ok(());
    }
    Err(io::Error::other("the keyring is still locked"))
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
    unlock_on(bus, &service, &collection).await?;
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

/// `ask`: whether a locked keyring may bring up the password dialog. Without it the call still waits
/// for a dialog that is already open.
pub async fn find_on(bus: &Connection, provider: &str, ask: bool) -> io::Result<Option<String>> {
    let service = service(bus).await?;
    let (open, locked) = items(&service, provider).await?;
    let item = match (open.into_iter().next(), locked.into_iter().next()) {
        (Some(item), _) => item,
        (None, Some(item)) => {
            if ask {
                unlock_on(bus, &service, &item).await?;
            } else {
                drop(ASKING.lock().await);
            }
            item
        }
        (None, None) => return Ok(None),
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
    let (open, locked) = items(&service(bus).await?, provider).await?;
    Ok(!open.is_empty() || !locked.is_empty())
}

/// Delete the saved key for this provider; not an error when there is none.
pub async fn forget_on(bus: &Connection, provider: &str) -> io::Result<()> {
    let service = service(bus).await?;
    let (open, locked) = items(&service, provider).await?;
    if let Some(item) = locked.first() {
        unlock_on(bus, &service, item).await?;
    }
    for item in open.into_iter().chain(locked) {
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

/// Run one of the above on the user's session bus, from a thread that is not async, with a deadline on
/// each call so a keyring that never answers cannot freeze the caller.
#[tokio::main(flavor = "current_thread")]
async fn on_session<T>(run: impl AsyncFnOnce(&Connection) -> io::Result<T>) -> io::Result<T> {
    with_session(run).await
}

async fn with_session<T>(run: impl AsyncFnOnce(&Connection) -> io::Result<T>) -> io::Result<T> {
    let unreachable =
        || io::Error::other("no keyring is reachable: start GNOME Keyring or KWallet");
    let connect = async {
        zbus::connection::Builder::session()
            .method_timeout(WAIT)
            .build()
            .await
    };
    let bus = tokio::time::timeout(WAIT, connect)
        .await
        .map_err(|_| unreachable())?
        .map_err(|_| unreachable())?;
    run(&bus).await
}

pub fn store(provider: &str, key: &str) -> io::Result<()> {
    on_session(async |bus| store_on(bus, provider, key).await)
}

pub fn find(provider: &str) -> io::Result<Option<String>> {
    on_session(async |bus| find_on(bus, provider, false).await)
}

/// For something the user just started: a locked keyring asks them for its password.
pub fn unlock(provider: &str) -> io::Result<()> {
    on_session(async |bus| find_on(bus, provider, true).await.map(drop))
}

/// As [`unlock`] then [`find`], without blocking a runtime thread; dropping the future cancels the wait.
pub async fn find_async(provider: &str) -> io::Result<Option<String>> {
    with_session(async |bus| find_on(bus, provider, true).await).await
}

pub fn has(provider: &str) -> io::Result<bool> {
    on_session(async |bus| has_on(bus, provider).await)
}

pub fn forget(provider: &str) -> io::Result<()> {
    on_session(async |bus| forget_on(bus, provider).await)
}

#[cfg(test)]
mod tests;
