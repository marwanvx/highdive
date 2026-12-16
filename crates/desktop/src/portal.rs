//! Combined monitor and input grant. No input is dispatched during negotiation.
use super::TokenStore;
use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{DeviceType, RemoteDesktop, SelectDevicesOptions},
    screencast::{Screencast, SelectSourcesOptions, SourceType, Stream},
};
use std::{io, os::fd::OwnedFd};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Authorization {
    Restore,
    Reauthorize,
}

pub struct PortalSession {
    backend: Backend,
    pub streams: Vec<Stream>,
    eis: Option<OwnedFd>,
}

struct Backend {
    streams: Vec<Stream>,
    remote: RemoteDesktop,
    cast: Screencast,
    session: Session<RemoteDesktop>,
}

struct Grant {
    devices: DeviceType,
    token: Option<String>,
    monitors: usize,
}

trait Portal {
    fn version(&self) -> u32;
    async fn devices(&self) -> io::Result<DeviceType>;
    async fn start(&mut self, token: Option<&str>) -> io::Result<Grant>;
    async fn connect(&self) -> io::Result<OwnedFd>;
}

fn required() -> DeviceType {
    DeviceType::KEYBOARD | DeviceType::POINTER
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Re-authorize screen and input access in the desktop portal",
    )
}

async fn negotiate(
    portal: &mut impl Portal,
    store: &TokenStore,
    mode: Authorization,
) -> io::Result<OwnedFd> {
    if portal.version() < 2 || !portal.devices().await?.contains(required()) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "RemoteDesktop v2 with pointer and keyboard required",
        ));
    }
    let token = match mode {
        Authorization::Restore => Some(store.load()?.filter(|s| !s.is_empty()).ok_or_else(denied)?),
        Authorization::Reauthorize => None,
    };
    let grant = portal.start(token.as_deref()).await?;
    let replacement = grant.token.as_deref().filter(|s| !s.is_empty());
    store.replace(replacement)?;
    if !grant.devices.contains(required())
        || grant.monitors == 0
        || (replacement.is_none() && mode == Authorization::Restore)
    {
        return Err(denied());
    }
    portal.connect().await
}

impl Portal for Backend {
    fn version(&self) -> u32 {
        self.remote.version()
    }
    async fn devices(&self) -> io::Result<DeviceType> {
        if !self
            .cast
            .available_source_types()
            .await
            .map_err(io::Error::other)?
            .contains(SourceType::MONITOR)
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "ScreenCast monitor source unavailable",
            ));
        }
        self.remote
            .available_device_types()
            .await
            .map_err(io::Error::other)
    }
    async fn start(&mut self, token: Option<&str>) -> io::Result<Grant> {
        let options = SelectDevicesOptions::default()
            .set_devices(required())
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(token);
        self.remote
            .select_devices(&self.session, options)
            .await
            .map_err(io::Error::other)?
            .response()
            .map_err(|_| denied())?;
        let sources = SelectSourcesOptions::default()
            .set_sources(SourceType::MONITOR)
            .set_multiple(true);
        self.cast
            .select_sources(&self.session, sources)
            .await
            .map_err(io::Error::other)?
            .response()
            .map_err(|_| denied())?;
        let response = self
            .remote
            .start(&self.session, None, Default::default())
            .await
            .map_err(io::Error::other)?
            .response()
            .map_err(|_| denied())?;
        self.streams = response.streams().to_vec();
        let monitors = if self
            .streams
            .iter()
            .all(|s| s.source_type().is_none_or(|t| t == SourceType::MONITOR))
        {
            self.streams.len()
        } else {
            0
        };
        Ok(Grant {
            devices: response.devices(),
            token: response.restore_token().map(str::to_owned),
            monitors,
        })
    }
    async fn connect(&self) -> io::Result<OwnedFd> {
        self.remote
            .connect_to_eis(&self.session, Default::default())
            .await
            .map_err(io::Error::other)
    }
}

impl PortalSession {
    pub async fn open(mode: Authorization) -> io::Result<Self> {
        let store = TokenStore::from_env()?;
        store.prepare()?;
        let remote = RemoteDesktop::new().await.map_err(io::Error::other)?;
        let cast = Screencast::new().await.map_err(io::Error::other)?;
        let session = remote
            .create_session(Default::default())
            .await
            .map_err(io::Error::other)?;
        let mut backend = Backend {
            remote,
            cast,
            session,
            streams: vec![],
        };
        match negotiate(&mut backend, &store, mode).await {
            Ok(eis) => Ok(Self {
                streams: std::mem::take(&mut backend.streams),
                backend,
                eis: Some(eis),
            }),
            Err(e) => {
                let _ = backend.session.close().await;
                Err(e)
            }
        }
    }

    pub fn take_eis(&mut self) -> Option<OwnedFd> {
        self.eis.take()
    }

    pub async fn pipewire(&self) -> ashpd::Result<OwnedFd> {
        self.backend
            .cast
            .open_pipe_wire_remote(&self.backend.session, Default::default())
            .await
    }

    pub async fn close(self) -> ashpd::Result<()> {
        self.backend.session.close().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(f: impl Future<Output = io::Result<()>>) -> io::Result<()> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(f)
    }

    struct Fake {
        version: u32,
        available: DeviceType,
        grant: Option<Grant>,
        attempts: Vec<Option<String>>,
    }
    impl Fake {
        fn new() -> Self {
            Self {
                version: 2,
                available: required(),
                grant: Some(Grant {
                    devices: required(),
                    token: Some("next".into()),
                    monitors: 1,
                }),
                attempts: vec![],
            }
        }
    }
    impl Portal for Fake {
        fn version(&self) -> u32 {
            self.version
        }
        async fn devices(&self) -> io::Result<DeviceType> {
            Ok(self.available)
        }
        async fn start(&mut self, token: Option<&str>) -> io::Result<Grant> {
            self.attempts.push(token.map(str::to_owned));
            self.grant.take().ok_or_else(denied)
        }
        async fn connect(&self) -> io::Result<OwnedFd> {
            Ok(std::os::unix::net::UnixStream::pair()?.0.into())
        }
    }
    #[test]
    fn restore_rotates_and_reauthorization_omits_revoked_token() -> io::Result<()> {
        run(async {
            let dir = tempfile::tempdir()?;
            let store = TokenStore(dir.path().into());
            let mut portal = Fake::new();
            assert!(
                negotiate(&mut portal, &store, Authorization::Restore)
                    .await
                    .is_err()
            );
            assert!(portal.attempts.is_empty());
            store.replace(Some("old"))?;
            negotiate(&mut portal, &store, Authorization::Restore).await?;
            assert_eq!(store.load()?.as_deref(), Some("next"));
            assert_eq!(
                negotiate(&mut portal, &store, Authorization::Restore)
                    .await
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::PermissionDenied
            );
            assert_eq!(portal.attempts.len(), 2);
            portal.grant = Fake::new().grant;
            negotiate(&mut portal, &store, Authorization::Reauthorize).await?;
            assert_eq!(
                portal.attempts,
                [Some("old".into()), Some("next".into()), None]
            );
            Ok(())
        })
    }

    #[test]
    fn unsupported_portal_never_requests_access() -> io::Result<()> {
        run(async {
            let dir = tempfile::tempdir()?;
            let store = TokenStore(dir.path().into());
            for mut portal in [
                Fake {
                    version: 1,
                    ..Fake::new()
                },
                Fake {
                    available: DeviceType::POINTER,
                    ..Fake::new()
                },
            ] {
                assert_eq!(
                    negotiate(&mut portal, &store, Authorization::Reauthorize)
                        .await
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::Unsupported
                );
                assert!(portal.attempts.is_empty());
            }
            Ok(())
        })
    }

    #[test]
    fn incomplete_restore_pauses_after_consuming_token() -> io::Result<()> {
        run(async {
            let dir = tempfile::tempdir()?;
            let store = TokenStore(dir.path().into());
            for (devices, monitors, token) in [
                (required(), 0, Some("new")),
                (DeviceType::POINTER, 1, Some("new")),
                (required(), 1, None),
            ] {
                store.replace(Some("old"))?;
                let mut portal = Fake {
                    grant: Some(Grant {
                        devices,
                        monitors,
                        token: token.map(str::to_owned),
                    }),
                    ..Fake::new()
                };
                assert_eq!(
                    negotiate(&mut portal, &store, Authorization::Restore)
                        .await
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::PermissionDenied
                );
                assert_eq!(store.load()?.as_deref(), token);
            }
            Ok(())
        })
    }
    #[test]
    #[ignore = "requires a remembered desktop grant"]
    fn restore_combined_live() -> io::Result<()> {
        if !crate::live_portal_enabled() {
            return Ok(());
        }
        run(async {
            let session = PortalSession::open(Authorization::Restore).await?;
            println!("{} monitor streams and EIS", session.streams.len());
            let remote = session.pipewire().await;
            session.close().await.map_err(io::Error::other)?;
            remote.map_err(io::Error::other)?;
            Ok(())
        })
    }
    #[test]
    #[ignore = "requires a remembered input grant"]
    fn restore_input_live() -> io::Result<()> {
        if !crate::live_portal_enabled() {
            return Ok(());
        }
        run(async {
            let desktop = crate::Desktop::start().await.map_err(io::Error::other)?;
            let fd = desktop
                .portal
                .connect_to_eis(&desktop.session, Default::default())
                .await;
            desktop.close().await.map_err(io::Error::other)?;
            fd.map_err(io::Error::other)?;
            Ok(())
        })
    }
}
