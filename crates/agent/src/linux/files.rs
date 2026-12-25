//! What `script` needs from the file system on Linux: what a path leads to, moving without replacing,
//! permissions that stay as they were, and the desktop's trash.
use std::{
    fs::{self, File},
    io,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

/// Symlinks and `..` resolved as the system would; what does not exist yet stays as written.
/// No path here makes the system sign in to another computer by being looked at.
pub(crate) fn network(_path: &Path) -> Option<String> {
    None
}

pub(crate) fn resolve(path: &Path) -> Result<PathBuf, String> {
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            other => {
                real.push(other);
                if real.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
                    real = real
                        .canonicalize()
                        .map_err(|e| format!("{}: {e}", real.display()))?;
                }
            }
        }
    }
    // Process memory and environment, devices and kernel switches are not files.
    if ["/proc", "/sys", "/dev"]
        .iter()
        .any(|d| real.starts_with(d))
    {
        return Err(format!("{} is not a file", real.display()));
    }
    Ok(real)
}

/// Whether a resolved path is `dir` or inside it.
pub(crate) fn within(path: &Path, dir: &Path) -> bool {
    path.starts_with(dir)
}

/// Whether two resolved paths name one file.
pub(crate) fn same(a: &Path, b: &Path) -> bool {
    a == b
}

/// The spelling under which two paths that the system treats as one compare equal.
pub(crate) fn key(path: &Path) -> PathBuf {
    path.to_owned()
}

pub(crate) fn hidden(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::Normal(name) if name.as_encoded_bytes().starts_with(b".")))
}

/// A temporary file to fill and then put in place of another in `folder`.
pub(crate) fn temp_in(folder: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".highdive-")
        .permissions(fs::Permissions::from_mode(0o666))
        .tempfile_in(folder)
}

/// An existing file keeps its permissions; a new one gets those of `like`, the file it copies, never
/// made executable.
pub(crate) fn permit(
    temp: &NamedTempFile,
    target: &Path,
    replace: bool,
    like: Option<&fs::Metadata>,
) -> io::Result<()> {
    let permissions = match fs::metadata(target) {
        Ok(old) if replace => Some(old.permissions()),
        _ => like.map(|m| fs::Permissions::from_mode(m.permissions().mode() & 0o666)),
    };
    match permissions {
        Some(permissions) => temp.as_file().set_permissions(permissions),
        None => Ok(()),
    }
}

pub(crate) fn copy_into(source: &Path, temp: &mut NamedTempFile) -> io::Result<()> {
    io::copy(&mut File::open(source)?, temp.as_file_mut()).map(drop)
}

/// Put the filled file in place. Without `replace` a file that appeared meanwhile is left alone.
pub(crate) fn commit(temp: NamedTempFile, target: &Path, replace: bool) -> io::Result<()> {
    if replace {
        temp.persist(target).map_err(|e| e.error)?;
    } else {
        temp.persist_noclobber(target).map_err(|e| e.error)?;
    }
    Ok(())
}

/// Within one file system only: across them it fails with `CrossesDevices` and nothing is touched,
/// so that the copy and the removal are asked about as what they are.
pub(crate) fn rename(source: &Path, target: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return fs::rename(source, target);
    }
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        target,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(Into::into)
}

/// A test that forgets to name a trash gets an error, never the real one.
pub(crate) fn no_trash() -> PathBuf {
    "/proc/no-trash-in-tests".into()
}

/// The desktop's trash, or nothing: never a permanent removal. `home` replaces the user's in tests.
pub(crate) fn trash(path: &Path, home: Option<&Path>) -> Result<(), String> {
    let mut gio = std::process::Command::new("gio");
    gio.args(["trash", "--"]).arg(path);
    if let Some(home) = home {
        gio.env("HOME", home).env("XDG_DATA_HOME", home);
    }
    let out = gio.output().map_err(|e| format!("gio: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}
