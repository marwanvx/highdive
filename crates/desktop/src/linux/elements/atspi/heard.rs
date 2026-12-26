//! What applications announce about an input: where the keyboard focus went and which object received
//! text. An application that announces nothing gives no answer, never a guess.
use super::value::{EDITABLE, FOCUSED};
use super::*;
use crate::elements::NOT_RECEIVED;
use futures_util::stream;
use std::sync::{Arc, Mutex};
use zbus::{MatchRule, Message, MessageStream, message::Type};

/// One answer, from the first question to the application to the sentence. A popup made for the
/// first time keeps an application busy for about 400 ms.
const ANSWER: Duration = Duration::from_millis(600);
const PASSWORD_TEXT: u32 = 40;
const CLIMB: usize = 8;
const CUT: usize = 40;

type Object = (String, String);

#[derive(Default)]
struct Log {
    focus: Option<Object>,
    /// Since the last [`Heard::reset`].
    moved: bool,
    typed: Vec<Object>,
}

/// Dropping it stops listening.
pub(super) struct Heard {
    log: Arc<Mutex<Log>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Heard {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Heard {
    pub(super) async fn start(bus: &Connection) -> zbus::Result<Self> {
        let signals = |member: &'static str| {
            MatchRule::builder()
                .msg_type(Type::Signal)
                .interface("org.a11y.atspi.Event.Object")
                .member(member)
        };
        let focus = signals("StateChanged").arg(0, "focused").build()?;
        let text = signals("TextChanged").build()?;
        let mut events = stream::select(
            MessageStream::for_match_rule(focus, bus, None).await?,
            MessageStream::for_match_rule(text, bus, None).await?,
        );
        // Some toolkits announce only what somebody registered for.
        for event in ["object:state-changed:focused", "object:text-changed"] {
            bus.call_method(
                Some(REGISTRY),
                "/org/a11y/atspi/registry",
                Some(REGISTRY),
                "RegisterEvent",
                &(event,),
            )
            .await?;
        }
        let log = Arc::new(Mutex::new(Log::default()));
        let kept = log.clone();
        // Drained all the time: a full queue would hold up every other answer on this connection.
        let task = tokio::spawn(async move {
            while let Some(message) = events.next().await {
                if let Ok(message) = message {
                    note(&mut kept.lock().unwrap(), &message);
                }
            }
        });
        Ok(Self { log, task })
    }

    /// Who has the focus before anything was announced.
    pub(super) fn begin(&self, app: String, path: String) {
        self.log.lock().unwrap().focus.get_or_insert((app, path));
    }

    /// Forget what came before the next input, but not who has the focus.
    pub(super) fn reset(&self) {
        let mut log = self.log.lock().unwrap();
        log.moved = false;
        log.typed.clear();
    }

    pub(super) async fn answer(&self, bus: &Connection, typing: bool) -> Option<String> {
        tokio::time::timeout(ANSWER, async {
            loop {
                let (app, path) = self.log.lock().unwrap().focus.clone()?;
                // The application answers once it has dealt with the input, so its events are in.
                let states: Vec<u32> = states(bus, &app, &path).await.ok()?;
                let (moved, received) = {
                    let log = self.log.lock().unwrap();
                    let focus = (app.clone(), path.clone());
                    if log.focus.as_ref() != Some(&focus) {
                        continue;
                    }
                    (log.moved, log.typed.contains(&focus))
                };
                let state = *states.first()?;
                if state & FOCUSED == 0 {
                    return None;
                }
                let on = describe(bus, &app, &path).await.ok()?;
                return match (typing, received) {
                    (true, true) => Some(format!("it went into {on}")),
                    (true, false) if state & EDITABLE == 0 => {
                        Some(format!("{NOT_RECEIVED}: the keyboard is on {on}"))
                    }
                    (true, false) => None,
                    (false, _) => moved.then(|| format!("the keyboard is now on {on}")),
                };
            }
        })
        .await
        .ok()?
    }
}

fn note(log: &mut Log, message: &Message) {
    let header = message.header();
    let (Some(app), Some(path), Some(member)) = (header.sender(), header.path(), header.member())
    else {
        return;
    };
    let object = (app.to_string(), path.to_string());
    if member.as_str() == "TextChanged" {
        if !log.typed.contains(&object) && log.typed.len() < 32 {
            log.typed.push(object);
        }
    } else if gained(message) {
        log.moved |= log.focus.as_ref() != Some(&object);
        log.focus = Some(object);
    }
}

/// The last field differs between toolkits.
fn gained(message: &Message) -> bool {
    type Event<T> = (String, i32, i32, OwnedVariant, T);
    let body = message.body();
    body.deserialize::<Event<HashMap<String, OwnedVariant>>>()
        .map(|e| e.1)
        .or_else(|_| {
            body.deserialize::<Event<(String, OwnedObjectPath)>>()
                .map(|e| e.1)
        })
        .is_ok_and(|on| on == 1)
}

async fn states(bus: &Connection, app: &str, path: &str) -> zbus::Result<Vec<u32>> {
    Ok(call!(bus, app, path, "Accessible", "GetState", &()))
}

async fn role(bus: &Connection, app: &str, path: &str) -> zbus::Result<u32> {
    Ok(call!(bus, app, path, "Accessible", "GetRole", &()))
}

async fn property(
    bus: &Connection,
    app: &str,
    path: &str,
    name: &str,
) -> zbus::Result<OwnedVariant> {
    bus.call_method(
        Some(app),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.a11y.atspi.Accessible", name),
    )
    .await?
    .body()
    .deserialize()
}

/// Role and quoted name, with the dialog it is in, or for a nameless object what it belongs to.
async fn describe(bus: &Connection, app: &str, path: &str) -> zbus::Result<String> {
    let own = role(bus, app, path).await?;
    if own == PASSWORD_TEXT {
        return Ok("a password field".into());
    }
    let (mut said, named) = label(bus, app, path).await?;
    let mut at = path.to_owned();
    for _ in 0..CLIMB {
        let parent: (String, OwnedObjectPath) =
            property(bus, app, &at, "Parent").await?.try_into()?;
        at = parent.1.to_string();
        let role = role(bus, app, &at).await?;
        if parent.0 != app || [FRAME, WINDOW].contains(&role) {
            break;
        }
        let (outer, has_name) = label(bus, app, &at).await?;
        if role == DIALOG || !named && has_name {
            said = format!("{said} in {outer}");
            break;
        }
    }
    Ok(said)
}

async fn label(bus: &Connection, app: &str, path: &str) -> zbus::Result<(String, bool)> {
    let role: String = call!(bus, app, path, "Accessible", "GetRoleName", &());
    let name: String = property(bus, app, path, "Name").await?.try_into()?;
    let name: String = name.trim().chars().take(CUT).collect();
    Ok(match name.is_empty() {
        true => (format!("a {role} without a name"), false),
        false => (format!("{role} {name:?}"), true),
    })
}

#[cfg(test)]
impl Heard {
    pub(super) fn with(messages: &[Message]) -> Self {
        let mut log = Log::default();
        messages.iter().for_each(|m| note(&mut log, m));
        Self {
            log: Arc::new(Mutex::new(log)),
            task: tokio::spawn(async {}),
        }
    }
}
