//! Global push-to-talk key through the XDG GlobalShortcuts portal (GNOME 48+ and KDE).
//! Tests drive the same code with a fake adapter: a live bind asks the user for a new
//! permission, so it is never run automatically.
use crate::adapters::{Edge, Hotkey};
use ashpd::desktop::{
    Session,
    global_shortcuts::{Activated, Deactivated, GlobalShortcuts, NewShortcut},
};
use futures_util::{Stream, StreamExt};
use std::{io, pin::Pin, sync::mpsc, thread, time::Duration};

/// The portal's shortcut ids and what the desktop's shortcut settings call them.
const TALK: (&str, &str) = ("push-to-talk", "Highdive push to talk");
const TYPE: (&str, &str) = ("type-a-request", "Highdive type a request");

/// Our identity for the portal: xdg-desktop-portal 1.20+ refuses shortcut sessions from a
/// host app that has not declared an app id ("An app id is required"). The id needs a
/// matching `<id>.desktop` installed (packaging/); the portal shows that file's name there.
pub const APP_ID: &str = "io.github.marwanvx.highdive";
/// The talk key belongs to another process, and GNOME keeps only what an app id bound last: under
/// one id the two shortcuts would forget each other and ask again at every start.
const VOICE_APP_ID: &str = "io.github.marwanvx.highdive.voice";
/// A failing service answers at once; a person needs longer to read the question.
const ANSWERED: Duration = Duration::from_secs(1);

type Signals<T> = Pin<Box<dyn Stream<Item = T> + Send>>;

pub struct PortalHotkey {
    bound: Option<Bound>,
    app: &'static str,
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
    pub fn new() -> Self {
        Self {
            bound: None,
            app: VOICE_APP_ID,
            id: TALK.0,
            label: TALK.1,
        }
    }

    /// The key that opens the text box from idle.
    pub fn type_box() -> Self {
        Self {
            app: APP_ID,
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

fn other(err: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(err)
}

/// Remembers a shortcut the user refused, so that the desktop does not ask again at every start.
/// Another shortcut is another question.
struct Refused(std::path::PathBuf);

impl Refused {
    fn user(id: &str) -> io::Result<Self> {
        let state = highdive_core::folders::state_home()?;
        Ok(Self(state.join("highdive").join(format!("refused-{id}"))))
    }

    fn is(&self, shortcut: &str) -> bool {
        std::fs::read_to_string(&self.0).is_ok_and(|refused| refused == shortcut)
    }

    fn remember(&self, shortcut: &str) -> io::Result<()> {
        std::fs::create_dir_all(self.0.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        std::fs::write(&self.0, shortcut)
    }
}

fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "you did not allow it; choose another under Keyboard shortcuts in Settings to be asked again",
    )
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

/// A bind can succeed and still leave the shortcut with no key (another app owns it): the portal's
/// answer names what it bound, so a missing or empty one is an error, not a key that never fires.
fn has_trigger<'a>(
    id: &str,
    bound: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> io::Result<()> {
    match bound.into_iter().find(|(bound, _)| *bound == id) {
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the desktop did not bind the shortcut",
        )),
        Some((_, trigger)) if trigger.trim().is_empty() => Err(io::Error::other(
            "the desktop left the shortcut without a key (another app may own it): choose one in its keyboard shortcut settings",
        )),
        Some(_) => Ok(()),
    }
}

/// Declares the first app id the portal takes, on the connection the portal proxies share. Portals
/// before 1.20 have no Registry interface and need no id, so this is best effort: a failure surfaces
/// as the next call's own error, which says what the desktop needs.
pub(super) async fn declare_app(ids: &[&str]) {
    for id in ids {
        if let Ok(app_id) = ashpd::AppID::try_from(*id)
            && ashpd::register_host_app(app_id).await.is_ok()
        {
            break;
        }
    }
}

impl Hotkey for PortalHotkey {
    async fn register(&mut self, shortcut: &str) -> io::Result<()> {
        let answer = Refused::user(self.id)?;
        if answer.is(shortcut) {
            return Err(refused());
        }
        // A checkout may have only the main entry installed.
        declare_app(&[self.app, APP_ID]).await;
        let proxy = GlobalShortcuts::new().await.map_err(other)?;
        let pressed = Box::pin(proxy.receive_activated().await.map_err(other)?);
        let released = Box::pin(proxy.receive_deactivated().await.map_err(other)?);
        let session = proxy
            .create_session(Default::default())
            .await
            .map_err(other)?;
        let wanted = trigger(shortcut);
        let asked = std::time::Instant::now();
        let bound = proxy
            .bind_shortcuts(
                &session,
                &[NewShortcut::new(self.id, self.label).preferred_trigger(wanted.as_str())],
                None,
                Default::default(),
            )
            .await
            .map_err(other)?
            .response();
        let bound = match bound {
            // GNOME gives a refusal the same code as a failure.
            Err(ashpd::Error::Response(_)) if asked.elapsed() >= ANSWERED => {
                answer.remember(shortcut)?;
                return Err(refused());
            }
            bound => bound.map_err(other)?,
        };
        has_trigger(
            self.id,
            bound
                .shortcuts()
                .iter()
                .map(|s| (s.id(), s.trigger_description())),
        )?;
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

/// Register `shortcut` (push to talk, or the one that opens the text box) and stream its edges: Some(true) on
/// press, Some(false) on release, None on loss during a hold. Fails here if the desktop refuses it.
pub fn push_to_talk<H: Hotkey + 'static>(
    hotkey: H,
    shortcut: String,
) -> io::Result<mpsc::Receiver<Option<bool>>> {
    keep_registered(hotkey, shortcut, Duration::from_secs(1))
}

/// A portal that drops the session (a restart of the desktop's shortcut service) ends `wait`:
/// register again, waiting longer after each failure up to 30 s, and say so once per outage.
fn keep_registered<H: Hotkey + 'static>(
    mut hotkey: H,
    shortcut: String,
    first_pause: Duration,
) -> io::Result<mpsc::Receiver<Option<bool>>> {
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
            if ready.send(outcome).is_err() || failed {
                return;
            }
            let mut retry = None;
            loop {
                // GNOME auto-repeats Activated while a shortcut is held. Forward one
                // press per hold for both shortcuts, resetting on a new portal session.
                let mut held = false;
                while let Ok(edge) = hotkey.wait().await {
                    let down = edge == Edge::Pressed;
                    if down == held {
                        continue;
                    }
                    held = down;
                    if keys.send(Some(down)).is_err() {
                        return;
                    }
                    retry = None;
                }
                // None cancels the hold. A synthetic release could submit stale audio.
                if held && keys.send(None).is_err() {
                    return;
                }
                if retry.is_none() {
                    highdive_core::note!("highdive: the shortcut was lost, registering it again");
                }
                // A successful bind can still return a closed signal stream. Only an edge
                // proves recovery; otherwise retain the backoff across consecutive bindings.
                loop {
                    retry = Some(if let Some(delay) = retry {
                        tokio::time::sleep(delay).await;
                        (delay * 2).min(Duration::from_secs(30))
                    } else {
                        first_pause
                    });
                    if hotkey.register(&shortcut).await.is_ok() {
                        break;
                    }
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
    impl Hotkey for Fake {
        async fn register(&mut self, _: &str) -> io::Result<()> {
            if self.1 {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }
        async fn wait(&mut self) -> io::Result<Edge> {
            match self.0.pop() {
                Some(edge) => Ok(edge),
                None => std::future::pending().await,
            }
        }
    }

    #[test]
    fn press_and_release_arrive_in_order() {
        let keys = push_to_talk(
            Fake(vec![Edge::Released, Edge::Pressed], true),
            "Ctrl+Alt+Space".into(),
        )
        .unwrap();
        let got: Vec<_> = (0..2)
            .map(|_| keys.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(got, [Some(true), Some(false)]);
    }

    #[test]
    fn auto_repeat_yields_one_press_and_release_per_hold() {
        let mut events = vec![Edge::Pressed; 300];
        events.extend([
            Edge::Released,
            Edge::Released,
            Edge::Pressed,
            Edge::Released,
        ]);
        events.reverse();
        let keys = push_to_talk(Fake(events, true), "Super+Alt+Space".into()).unwrap();
        for down in [true, false, true, false] {
            assert_eq!(keys.recv_timeout(Duration::from_secs(2)), Ok(Some(down)));
        }
    }

    /// Registers fine, then loses the session after one edge, `lost` times.
    struct Flaky {
        lost: u32,
        registers: std::sync::Arc<std::sync::atomic::AtomicU32>,
        fail_registers: u32,
        pending: Vec<Edge>,
    }
    impl Hotkey for Flaky {
        async fn register(&mut self, _: &str) -> io::Result<()> {
            use std::sync::atomic::Ordering::SeqCst;
            let n = self.registers.fetch_add(1, SeqCst);
            // The first registration works; re-registering fails a few times first.
            if n >= 1 && n <= self.fail_registers {
                return Err(io::ErrorKind::NotConnected.into());
            }
            self.pending = vec![Edge::Pressed];
            Ok(())
        }
        async fn wait(&mut self) -> io::Result<Edge> {
            match self.pending.pop() {
                Some(edge) => Ok(edge),
                None if self.lost > 0 => {
                    self.lost -= 1;
                    Err(io::ErrorKind::BrokenPipe.into())
                }
                None => std::future::pending().await,
            }
        }
    }

    #[test]
    fn a_lost_shortcut_session_is_registered_again_with_backoff() {
        let registers = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let flaky = Flaky {
            lost: 2,
            registers: registers.clone(),
            fail_registers: 2,
            pending: vec![],
        };
        let keys = keep_registered(flaky, "F9".into(), Duration::from_millis(1)).unwrap();
        // One press per registration: the key keeps working after every loss.
        for edge in [Some(true), None, Some(true), None, Some(true)] {
            assert_eq!(keys.recv_timeout(Duration::from_secs(5)), Ok(edge));
        }
        // 1 first + 2 refused + 2 that worked.
        assert_eq!(registers.load(std::sync::atomic::Ordering::SeqCst), 5);
    }

    #[test]
    fn successful_binds_without_edges_do_not_spin() {
        struct NoEdges {
            binds: mpsc::Sender<std::time::Instant>,
            attempts: u8,
            finished: mpsc::Receiver<()>,
        }

        impl Hotkey for NoEdges {
            async fn register(&mut self, _: &str) -> io::Result<()> {
                self.attempts += 1;
                self.binds.send(std::time::Instant::now()).unwrap();
                Ok(())
            }

            async fn wait(&mut self) -> io::Result<Edge> {
                if self.attempts < 3 {
                    Err(io::ErrorKind::BrokenPipe.into())
                } else {
                    // Let the worker report one last edge after its receiver is gone.
                    let _ = self.finished.recv();
                    Ok(Edge::Released)
                }
            }
        }

        let (binds, times) = mpsc::channel();
        let (finish, finished) = mpsc::channel();
        let retry = Duration::from_millis(20);
        let keys = keep_registered(
            NoEdges {
                binds,
                attempts: 0,
                finished,
            },
            "F9".into(),
            retry,
        )
        .unwrap();
        let time = || times.recv_timeout(Duration::from_secs(5)).unwrap();
        let _first = time();
        let second = time();
        let third = time();
        drop(keys);
        drop(finish);
        assert!(third.duration_since(second) >= retry);
    }

    #[test]
    fn a_refused_shortcut_is_remembered_until_another_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let answer = Refused(dir.path().join("highdive/refused-talk"));
        assert!(!answer.is("F9"));
        answer.remember("F9").unwrap();
        assert!(answer.is("F9"));
        assert!(!answer.is("F10"));
        // Each shortcut has its own app id, or GNOME would drop the one bound first.
        assert_ne!(PortalHotkey::new().app, PortalHotkey::type_box().app);
    }

    #[test]
    fn refused_shortcut_fails_up_front() {
        let err = push_to_talk(Fake(vec![], false), "F1".into()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_bind_that_left_no_key_is_an_error() {
        assert!(has_trigger("a", [("a", "Super+Alt+Space")]).is_ok());
        let missing = has_trigger("a", [("b", "F1")]).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        assert!(has_trigger("a", []).is_err());
        let empty = has_trigger("a", [("b", "F1"), ("a", " ")]).unwrap_err();
        assert!(empty.to_string().contains("without a key"));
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
