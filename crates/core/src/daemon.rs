use crate::{supervisor::Supervisor, task::Jobs};
use std::{
    env,
    fs::{DirBuilder, File, Permissions, TryLockError},
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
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

/// Unoptimized builds put about a megabyte of async frames on this thread, past the 2 MiB default.
/// Stack pages are only backed once used, so the spare room costs nothing.
pub const WORKER_STACK: usize = 16 << 20;

/// Say a reply in the language in effect (a catalog code): text, language, cancelled, started.
/// No text prepares the voice for a coming reply; empty text drops what was prepared.
pub type Speak = fn(Option<&str>, &str, &dyn Fn() -> bool, &dyn Fn());

/// Runs the daemon in `$XDG_RUNTIME_DIR/highdive`. `worker` runs on its own thread and takes the
/// agent tasks that arrive on the control socket.
pub fn run_with_speech(worker: impl FnOnce(Jobs) + Send + 'static, speak: Speak) -> io::Result<()> {
    start(&runtime_dir()?, worker, Some(speak), None)
}

/// Desktop launcher owns both processes. Bind before spawning the subscriber.
pub fn run_with_bar(
    worker: impl FnOnce(Jobs) + Send + 'static,
    speak: Speak,
    bar: std::process::Command,
) -> io::Result<()> {
    start(&runtime_dir()?, worker, Some(speak), Some(bar))
}

async fn bar_exit(bar: Option<std::process::Command>) -> io::Result<()> {
    let Some(mut command) = bar else {
        return std::future::pending().await;
    };
    let mut child = command.spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "highdive-ui exited with {status}"
                )))
            };
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

pub fn run_in(dir: &Path, worker: impl FnOnce(Jobs) + Send + 'static) -> io::Result<()> {
    start(dir, worker, None, None)
}

#[tokio::main(flavor = "current_thread")]
async fn start(
    dir: &Path,
    worker: impl FnOnce(Jobs) + Send + 'static,
    speech: Option<Speak>,
    bar: Option<std::process::Command>,
) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    // Lock the directory itself so a stale lock file never needs removal.
    let lock = File::open(dir)?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::WouldBlock) => return Err(io::Error::other("already running")),
        Err(TryLockError::Error(err)) => return Err(err),
    }
    lock.set_permissions(Permissions::from_mode(0o700))?;
    let _config = crate::config::load()?;
    let path = dir.join("control.sock");
    let listener = crate::control::bind(&path)?;
    let (jobs, queue) = tokio::sync::mpsc::unbounded_channel();
    let supervisor = Supervisor::default();
    let jobs_for_worker = Jobs {
        queue,
        supervisor: supervisor.clone(),
    };
    std::thread::Builder::new()
        .name("highdive-agent".into())
        .stack_size(WORKER_STACK)
        .spawn(move || worker(jobs_for_worker))?;
    eprintln!("highdive ready");
    let result = tokio::select! {
        result = bar_exit(bar) => result,
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
        result = crate::control::serve(listener, jobs, supervisor,speech) => result,
    };
    if let Some(speak) = speech {
        speak(Some(""), "", &|| true, &|| {});
    }
    std::fs::remove_file(path)?;
    result
}
