#![cfg(target_os = "linux")]

pub mod adapters;
pub mod eis;
pub mod portal;
mod terminal;

use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{
        Axis, DeviceType, KeyState, NotifyPointerAxisOptions, RemoteDesktop, SelectDevicesOptions,
    },
};
use highdive_core::{
    action::{Authorized, Effect, Target},
    commands::Scroll,
};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::PathBuf,
};
use tempfile::NamedTempFile;

struct TokenStore(PathBuf);

impl TokenStore {
    fn from_env() -> io::Result<Self> {
        let state = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::home_dir().map(|home| home.join(".local/state")))
            .ok_or_else(|| io::Error::other("cannot locate highdive state directory"))?;
        Ok(Self(state.join("highdive")))
    }

    fn prepare(&self) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.0)?;
        if !self.0.symlink_metadata()?.is_dir() {
            return Err(io::Error::other(
                "expected a private highdive state directory",
            ));
        }
        fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700))
    }

    fn path(&self) -> PathBuf {
        self.0.join("remote-desktop.token")
    }

    fn load(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(self.path()) {
            Ok(token) => Ok(Some(token)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn replace(&self, token: Option<&str>) -> io::Result<()> {
        // Start consumes the previous token even if persistence wasn't granted.
        let Some(token) = token else {
            return match fs::remove_file(self.path()) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        };
        let mut file = NamedTempFile::new_in(&self.0)?;
        file.write_all(token.as_bytes())?;
        file.persist(self.path())?;
        Ok(())
    }
}

pub struct Desktop {
    devices: DeviceType,
    portal: RemoteDesktop,
    session: Session<RemoteDesktop>,
}

fn require_pointer(devices: DeviceType) -> io::Result<()> {
    if !devices.contains(DeviceType::POINTER) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "RemoteDesktop did not grant pointer access",
        ));
    }
    Ok(())
}

// Linux evdev KEY_PAGEUP and KEY_PAGEDOWN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Up = 104,
    Down = 109,
}

#[derive(Debug, PartialEq, Eq)]
enum Navigation {
    Page(Page),
    Wheel(i32),
}

fn navigation(authorized: Authorized) -> io::Result<Navigation> {
    let action = authorized.into_action();
    match (action.target, action.effect) {
        (Target::Focused, Effect::Scroll(Scroll::Down)) => Ok(Navigation::Page(Page::Down)),
        (Target::Focused, Effect::Scroll(Scroll::Up)) => Ok(Navigation::Page(Page::Up)),
        (Target::Pointer, Effect::Scroll(Scroll::Down)) => Ok(Navigation::Wheel(3)),
        (Target::Pointer, Effect::Scroll(Scroll::Up)) => Ok(Navigation::Wheel(-3)),
        _ => Err(io::Error::other("unsupported desktop action")),
    }
}

fn require_keyboard(devices: DeviceType) -> io::Result<()> {
    if !devices.contains(DeviceType::KEYBOARD) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "RemoteDesktop did not grant keyboard access",
        ));
    }
    Ok(())
}

impl Desktop {
    pub async fn start() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let store = TokenStore::from_env()?;
        store.prepare()?;
        let token = store.load()?;
        let portal = RemoteDesktop::new().await?;
        let session = portal.create_session(Default::default()).await?;
        let options = SelectDevicesOptions::default()
            .set_devices(DeviceType::POINTER | DeviceType::KEYBOARD)
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(token.as_deref());
        portal.select_devices(&session, options).await?.response()?;
        let grant = portal
            .start(&session, None, Default::default())
            .await?
            .response()?;
        store.replace(grant.restore_token())?;
        require_pointer(grant.devices())?;
        Ok(Self {
            devices: grant.devices(),
            portal,
            session,
        })
    }

    pub async fn dispatch(
        &self,
        authorized: Authorized,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        match navigation(authorized)? {
            Navigation::Page(page) => self.page(page).await?,
            Navigation::Wheel(dy) => self.scroll(0, dy).await?,
        }
        Ok(())
    }

    /// Wheel steps, positive to the right and down.
    async fn scroll(&self, dx: i32, dy: i32) -> ashpd::Result<()> {
        if dx == 0 && dy == 0 {
            return Ok(());
        }
        // Fresh XWayland Chrome windows lose the first notch on GNOME 50.1.
        // Establish the axis baseline without moving the pointer or scrolling.
        self.portal
            .notify_pointer_axis(
                &self.session,
                0.0,
                0.0,
                NotifyPointerAxisOptions::default().set_finish(true),
            )
            .await?;
        for (axis, steps) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
            if steps != 0 {
                self.portal
                    .notify_pointer_axis_discrete(&self.session, axis, steps, Default::default())
                    .await?;
            }
        }
        Ok(())
    }

    async fn page(&self, direction: Page) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        require_keyboard(self.devices)?;
        const LEFT_SHIFT: i32 = 42;
        let shift = terminal::focused().await;
        if shift {
            self.key(LEFT_SHIFT, KeyState::Pressed).await?;
        }
        let result = self.tap(direction as i32).await;
        if shift {
            self.key(LEFT_SHIFT, KeyState::Released).await?;
        }
        result?;
        Ok(())
    }

    async fn tap(&self, code: i32) -> ashpd::Result<()> {
        self.key(code, KeyState::Pressed).await?;
        self.key(code, KeyState::Released).await
    }

    async fn key(&self, code: i32, state: KeyState) -> ashpd::Result<()> {
        self.portal
            .notify_keyboard_keycode(&self.session, code, state, Default::default())
            .await
    }

    pub async fn close(self) -> ashpd::Result<()> {
        self.session.close().await
    }
}

#[cfg(test)]
fn live_portal_enabled() -> bool {
    env::var("HIGHDIVE_LIVE_PORTAL").as_deref() == Ok("1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_scroll_targets_map_to_input() {
        use highdive_core::action::instant_scroll;

        for (target, direction, expected) in [
            (Target::Focused, Scroll::Down, Navigation::Page(Page::Down)),
            (Target::Focused, Scroll::Up, Navigation::Page(Page::Up)),
            (Target::Pointer, Scroll::Down, Navigation::Wheel(3)),
            (Target::Pointer, Scroll::Up, Navigation::Wheel(-3)),
        ] {
            assert!(
                matches!(instant_scroll(target, direction, navigation), Ok(Ok(actual)) if actual == expected)
            );
        }
        let window = Target::Window {
            app: "editor".into(),
            id: 1,
        };
        assert!(matches!(
            instant_scroll(window, Scroll::Down, navigation),
            Ok(Err(_))
        ));
    }

    #[test]
    fn pointer_only_grant_cannot_page() {
        assert!(require_keyboard(DeviceType::POINTER).is_err());
    }

    #[test]
    fn keyboard_only_grant_cannot_scroll() {
        assert_eq!(
            require_pointer(DeviceType::KEYBOARD).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        require_pointer(DeviceType::POINTER).unwrap();
    }

    #[test]
    fn does_not_chmod_a_symlink_target() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().join("highdive"));
        std::os::unix::fs::symlink(dir.path(), &store.0).unwrap();
        assert!(store.prepare().is_err());
    }

    #[test]
    fn creates_and_repairs_private_state_directory() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().join("highdive"));
        store.prepare().unwrap();
        assert_eq!(
            store.0.metadata().unwrap().permissions().mode() & 0o7777,
            0o700
        );
        fs::set_permissions(&store.0, fs::Permissions::from_mode(0o775)).unwrap();
        store.prepare().unwrap();
        assert_eq!(
            store.0.metadata().unwrap().permissions().mode() & 0o7777,
            0o700
        );
    }

    #[test]
    fn rotates_private_restore_token() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().join("highdive"));
        store.prepare().unwrap();
        assert_eq!(store.load().unwrap(), None);
        for token in ["long-first-token", "new"] {
            store.replace(Some(token)).unwrap();
            assert_eq!(store.load().unwrap().as_deref(), Some(token));
            assert_eq!(
                fs::metadata(store.path()).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        store.replace(None).unwrap();
        assert_eq!(store.load().unwrap(), None);
        store.replace(None).unwrap();
    }

    #[test]
    fn unreadable_token_is_not_treated_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().to_owned());
        fs::write(store.path(), [0xff]).unwrap();
        assert_eq!(store.load().unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
