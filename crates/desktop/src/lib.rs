#![cfg(target_os = "linux")]

use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{Axis, DeviceType, RemoteDesktop, SelectDevicesOptions},
};
use std::{
    env, fs,
    io::{self, Write},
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
        fs::create_dir_all(&self.0)?;
        let mut file = NamedTempFile::new_in(&self.0)?;
        file.write_all(token.as_bytes())?;
        file.persist(self.path())?;
        Ok(())
    }
}

pub struct Desktop {
    portal: RemoteDesktop,
    session: Session<RemoteDesktop>,
}

impl Desktop {
    pub async fn start() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let store = TokenStore::from_env()?;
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
        Ok(Self { portal, session })
    }

    /// Wheel steps, positive to the right and down.
    pub async fn scroll(&self, dx: i32, dy: i32) -> ashpd::Result<()> {
        for (axis, steps) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
            if steps != 0 {
                self.portal
                    .notify_pointer_axis_discrete(&self.session, axis, steps, Default::default())
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn close(self) -> ashpd::Result<()> {
        self.session.close().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn rotates_private_restore_token() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().join("highdive"));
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
