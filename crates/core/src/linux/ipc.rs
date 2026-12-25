//! The control channel is a Unix socket in a directory only the user can enter, and both ends check
//! that the other one is the same user.
use rustix::process::geteuid;
use std::{
    env,
    fs::{self, DirBuilder, File, Permissions, TryLockError},
    io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    net::{UnixListener, UnixStream},
    signal::unix::{SignalKind, signal},
    time::timeout,
};

/// A blocking connection for a caller that is not async.
pub(crate) type Writer = std::os::unix::net::UnixStream;

pub(crate) fn runtime_dir() -> io::Result<PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR must be an absolute path"))?;
    let dir = runtime.join("highdive");
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("expected a runtime directory"));
    }
    Ok(dir)
}

/// Held while the daemon runs, so a second one is refused.
pub(crate) fn lock(dir: &Path) -> io::Result<File> {
    // Lock the directory itself so a stale lock file never needs removal.
    let lock = File::open(dir)?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::WouldBlock) => return Err(io::Error::other("already running")),
        Err(TryLockError::Error(err)) => return Err(err),
    }
    lock.set_permissions(Permissions::from_mode(0o700))?;
    Ok(lock)
}

pub(crate) struct Listener(UnixListener);

impl Listener {
    pub(crate) fn bind(path: &Path) -> io::Result<Self> {
        // The session lock excludes another live daemon during crash recovery.
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_socket())
        {
            fs::remove_file(path)?;
        }
        UnixListener::bind(path).map(Self)
    }

    /// The next connection from this user, and the process at its other end.
    pub(crate) async fn accept(&mut self) -> io::Result<(UnixStream, Option<u32>)> {
        loop {
            let (stream, _) = self.0.accept().await?;
            let Ok(cred) = stream.peer_cred() else {
                continue;
            };
            if check_uid(cred.uid()).is_ok() {
                return Ok((stream, cred.pid().map(i32::unsigned_abs)));
            }
        }
    }
}

/// Remove the socket of a daemon that ends.
pub(crate) fn unbind(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

fn check_uid(peer: u32) -> io::Result<()> {
    if peer == geteuid().as_raw() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Connect, and check who answers before anything is sent.
pub(crate) async fn connect(path: &Path) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(path).await?;
    check_uid(stream.peer_cred()?.uid())?;
    Ok(stream)
}

/// Connect and send `first`; what follows is written without a runtime.
#[tokio::main(flavor = "current_thread")]
pub(crate) async fn writer(path: &Path, first: &[u8]) -> io::Result<Writer> {
    let mut stream = timeout(Duration::from_secs(2), connect(path)).await??;
    stream.write_all(first).await?;
    let stream = stream.into_std()?;
    // A daemon that stops reading must cost one second, not hang the recognizer.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    Ok(stream)
}

/// Ready when the daemon is asked to end. Watching starts with this call.
pub(crate) fn shutdown() -> io::Result<impl Future<Output = ()>> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => (),
            _ = interrupt.recv() => (),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_different_uid() {
        let other = geteuid().as_raw() ^ 1;
        assert_eq!(
            check_uid(other).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(check_uid(geteuid().as_raw()).is_ok());
    }
}
