use std::{
    env,
    fs::{DirBuilder, File, Permissions, TryLockError},
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::PathBuf,
};
use tokio::signal::unix::{SignalKind, signal};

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

#[tokio::main(flavor = "current_thread")]
pub async fn run() -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let dir = runtime_dir()?;
    // Lock the directory itself so a stale lock file never needs removal.
    let lock = File::open(&dir)?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::WouldBlock) => return Err(io::Error::other("already running")),
        Err(TryLockError::Error(err)) => return Err(err),
    }
    lock.set_permissions(Permissions::from_mode(0o700))?;
    let _config = crate::config::load()?;
    let path = dir.join("control.sock");
    let listener = crate::control::bind(&path)?;
    eprintln!("highdive ready");
    let result = tokio::select! {
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
        result = crate::control::serve(listener) => result,
    };
    std::fs::remove_file(path)?;
    result
}
