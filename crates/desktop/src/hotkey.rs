//! Global push-to-talk key through the XDG GlobalShortcuts portal (GNOME 48+ and KDE).
//! Tests drive the same code with a fake adapter: a live bind asks the owner for a new
//! permission, so it is never run automatically.
use crate::adapters::{Adapter, Capabilities, Edge, Hotkey};
use ashpd::desktop::{
    Session,
    global_shortcuts::{Activated, Deactivated, GlobalShortcuts, NewShortcut},
};
use futures_util::{Stream, StreamExt};
use std::{io, pin::Pin, sync::mpsc, thread};

/// The portal's shortcut ids and what the desktop's shortcut settings call them.
const TALK: (&str, &str) = ("push-to-talk", "Highdive push to talk");
const TYPE: (&str, &str) = ("type-a-request", "Highdive type a request");

type Signals<T> = Pin<Box<dyn Stream<Item = T> + Send>>;

pub struct PortalHotkey {
    bound: Option<Bound>,
    id: &'static str,
    label: &'static str,
}

struct Bound {
    _proxy: GlobalShortcuts,
    _session: Session<GlobalShortcuts>,
    pressed: Signals<Activated>,
    released: Signals<Deactivated>,
}

impl PortalHotkey {
    /// The push-to-talk key.
    pub fn new() -> Self {
        Self {
            bound: None,
            id: TALK.0,
            label: TALK.1,
        }
    }

    /// The key that opens the text box from idle: a second shortcut through the same portal path.
    pub fn type_box() -> Self {
        Self {
            id: TYPE.0,
            label: TYPE.1,
            ..Self::new()
        }
    }
}

impl Default for PortalHotkey {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for PortalHotkey {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            hotkey: self.bound.is_some(),
            ..Default::default()
        }
    }
}

fn other(err: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(err)
}

/// "Ctrl+Alt+Space" becomes the portal's "CTRL+ALT+space".
fn trigger(shortcut: &str) -> String {
    let mut keys: Vec<_> = shortcut.split('+').map(str::trim).collect();
    let key = keys.pop().unwrap_or_default();
    let mut out: Vec<String> = keys
        .iter()
        .map(|m| match m.to_ascii_uppercase().as_str() {
            "SUPER" | "META" => "LOGO".into(),
            m => m.to_owned(),
        })
        .collect();
    out.push(match key.to_ascii_lowercase().as_str() {
        "esc" => "Escape".into(),
        k if k.len() == 1 || k == "space" => k.to_owned(),
        _ => key.to_owned(),
    });
    out.join("+")
}

impl Hotkey for PortalHotkey {
    async fn register(&mut self, shortcut: &str) -> io::Result<()> {
        let proxy = GlobalShortcuts::new().await.map_err(other)?;
        let pressed = Box::pin(proxy.receive_activated().await.map_err(other)?);
        let released = Box::pin(proxy.receive_deactivated().await.map_err(other)?);
        let session = proxy
            .create_session(Default::default())
            .await
            .map_err(other)?;
        let wanted = trigger(shortcut);
        proxy
            .bind_shortcuts(
                &session,
                &[NewShortcut::new(self.id, self.label).preferred_trigger(wanted.as_str())],
                None,
                Default::default(),
            )
            .await
            .map_err(other)?
            .response()
            .map_err(other)?;
        self.bound = Some(Bound {
            _proxy: proxy,
            _session: session,
            pressed,
            released,
        });
        Ok(())
    }

    async fn wait(&mut self) -> io::Result<Edge> {
        let id = self.id;
        let bound = self.bound.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        loop {
            tokio::select! {
                Some(event) = bound.pressed.next() => {
                    if event.shortcut_id() == id {
                        return Ok(Edge::Pressed);
                    }
                }
                Some(event) = bound.released.next() => {
                    if event.shortcut_id() == id {
                        return Ok(Edge::Released);
                    }
                }
                else => return Err(io::ErrorKind::BrokenPipe.into()),
            }
        }
    }
}

/// Register `shortcut` and stream its edges (any key: push to talk, or the one that opens the text box): true while the key goes down, false on release.
/// Fails here, not later, when the desktop refuses the shortcut.
pub fn push_to_talk<H: Hotkey + 'static>(
    mut hotkey: H,
    shortcut: String,
) -> io::Result<mpsc::Receiver<bool>> {
    let (keys, edges) = mpsc::channel();
    let (ready, registered) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(err) => return drop(ready.send(Err(err))),
        };
        runtime.block_on(async {
            let outcome = hotkey.register(&shortcut).await;
            let failed = outcome.is_err();
            let _ = ready.send(outcome);
            while !failed && let Ok(edge) = hotkey.wait().await {
                if keys.send(edge == Edge::Pressed).is_err() {
                    break;
                }
            }
        });
    });
    registered
        .recv()
        .map_err(|_| io::Error::other("hotkey thread died"))??;
    Ok(edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<Edge>, bool);
    impl Adapter for Fake {
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }
    }
    impl Hotkey for Fake {
        async fn register(&mut self, _: &str) -> io::Result<()> {
            if self.1 {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }
        async fn wait(&mut self) -> io::Result<Edge> {
            self.0.pop().ok_or(io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn press_and_release_arrive_in_order() {
        let keys = push_to_talk(
            Fake(vec![Edge::Released, Edge::Pressed], true),
            "Ctrl+Alt+Space".into(),
        )
        .unwrap();
        assert_eq!(keys.iter().collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn refused_shortcut_fails_up_front() {
        let err = push_to_talk(Fake(vec![], false), "F1".into()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn config_names_become_portal_triggers() {
        assert_eq!(trigger("Ctrl+Alt+Space"), "CTRL+ALT+space");
        assert_eq!(trigger("Super+Esc"), "LOGO+Escape");
        assert_eq!(trigger("Ctrl+Shift+T"), "CTRL+SHIFT+t");
        assert_eq!(trigger("F9"), "F9");
        assert_eq!(trigger("Ctrl+Alt+Return"), "CTRL+ALT+Return");
    }
}
