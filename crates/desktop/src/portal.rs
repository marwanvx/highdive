//! Combined monitor and input grant. No input is dispatched during negotiation.
use super::TokenStore;
use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{DeviceType, RemoteDesktop, SelectDevicesOptions},
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType, Stream},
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

struct Request<'a> {
    devices: DeviceType,
    sources: SourceType,
    cursor: CursorMode,
    persistence: PersistMode,
    token: Option<&'a str>,
}

trait Portal {
    fn version(&self) -> u32;
    async fn devices(&self) -> io::Result<DeviceType>;
    async fn start(&mut self, request: Request<'_>) -> io::Result<Grant>;
}

fn required() -> DeviceType {
    DeviceType::KEYBOARD | DeviceType::POINTER
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Screen and input access required. Run highdive setup screen",
    )
}

async fn negotiate(
    portal: &mut impl Portal,
    store: &TokenStore,
    mode: Authorization,
) -> io::Result<usize> {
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
    let grant = portal
        .start(Request {
            devices: required(),
            sources: SourceType::MONITOR,
            cursor: CursorMode::EMBEDDED,
            persistence: PersistMode::ExplicitlyRevoked,
            token: token.as_deref(),
        })
        .await?;
    let replacement = grant.token.as_deref().filter(|s| !s.is_empty());
    let complete = grant.devices.contains(required()) && grant.monitors > 0;
    // Start consumes a restore token. Fresh setup leaves the old grant untouched on failure.
    if mode == Authorization::Restore || (complete && replacement.is_some()) {
        store.replace(replacement)?;
    }
    if !complete || replacement.is_none() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "Granted pointer={}, keyboard={}, monitor streams={}, persistent token={}. Run highdive setup screen and allow all three with persistence",
                grant.devices.contains(DeviceType::POINTER),
                grant.devices.contains(DeviceType::KEYBOARD),
                grant.monitors,
                replacement.is_some()
            ),
        ));
    }
    Ok(grant.monitors)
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
    async fn start(&mut self, request: Request<'_>) -> io::Result<Grant> {
        let options = SelectDevicesOptions::default()
            .set_devices(request.devices)
            .set_persist_mode(request.persistence)
            .set_restore_token(request.token);
        self.remote
            .select_devices(&self.session, options)
            .await
            .map_err(io::Error::other)?
            .response()
            .map_err(|_| denied())?;
        let sources = SelectSourcesOptions::default()
            .set_sources(request.sources)
            .set_cursor_mode(request.cursor)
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
}

impl Backend {
    async fn open(mode: Authorization) -> io::Result<Self> {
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
        if let Err(e) = negotiate(&mut backend, &store, mode).await {
            let _ = backend.session.close().await;
            return Err(e);
        }
        Ok(backend)
    }
}

pub async fn setup_screen() -> io::Result<usize> {
    let backend = Backend::open(Authorization::Reauthorize).await?;
    let monitors = backend.streams.len();
    backend.session.close().await.map_err(io::Error::other)?;
    Ok(monitors)
}

pub(super) async fn restore_desktop() -> io::Result<super::Desktop> {
    let backend = Backend::open(Authorization::Restore).await?;
    Ok(super::Desktop {
        portal: backend.remote,
        session: backend.session,
    })
}

impl PortalSession {
    pub async fn open(mode: Authorization) -> io::Result<Self> {
        let mut backend = Backend::open(mode).await?;
        match backend
            .remote
            .connect_to_eis(&backend.session, Default::default())
            .await
        {
            Ok(fd) => Ok(Self {
                streams: std::mem::take(&mut backend.streams),
                backend,
                eis: Some(fd),
            }),
            Err(e) => {
                let _ = backend.session.close().await;
                Err(io::Error::other(e))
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
        async fn start(&mut self, request: Request<'_>) -> io::Result<Grant> {
            assert_eq!(request.devices, DeviceType::POINTER | DeviceType::KEYBOARD);
            assert_eq!(request.sources, SourceType::MONITOR);
            assert_eq!(request.cursor, CursorMode::EMBEDDED);
            assert_eq!(request.persistence, PersistMode::ExplicitlyRevoked);
            self.attempts.push(request.token.map(str::to_owned));
            self.grant.take().ok_or_else(denied)
        }
    }
    #[test]
    fn setup_replaces_input_only_grant_and_start_restores_same_request() -> io::Result<()> {
        run(async {
            let dir = tempfile::tempdir()?;
            let store = TokenStore(dir.path().into());
            store.replace(Some("input-only"))?;
            let mut portal = Fake::new();
            let count = negotiate(&mut portal, &store, Authorization::Reauthorize).await?;
            assert_eq!(count, 1);
            assert_eq!(store.load()?.as_deref(), Some("next"));
            portal.grant = Fake::new().grant;
            negotiate(&mut portal, &store, Authorization::Restore).await?;
            assert_eq!(portal.attempts, [None, Some("next".into())]);
            Ok(())
        })
    }

    #[test]
    fn setup_refuses_partial_or_temporary_grants_without_retry() -> io::Result<()> {
        run(async {
            let dir = tempfile::tempdir()?;
            let store = TokenStore(dir.path().into());
            for (devices, monitors, token) in [
                (required(), 0, Some("partial")),
                (DeviceType::KEYBOARD, 1, Some("partial")),
                (required(), 1, None),
                (required(), 1, Some("")),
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
                let error = negotiate(&mut portal, &store, Authorization::Reauthorize)
                    .await
                    .unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
                assert_eq!(portal.attempts, [None]);
                assert_eq!(store.load()?.as_deref(), Some("old"));
            }
            Ok(())
        })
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
