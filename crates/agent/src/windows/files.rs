//! What `script` needs from the file system on Windows. Paths are compared by the file they lead to,
//! never by spelling: Windows has short names, links, junctions, shares and several names for one file.
use crate::winpath;
use ::windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
            FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS, FindClose, FindFirstFileNameW,
            FindNextFileNameW, GetFileInformationByHandle, MOVE_FILE_FLAGS,
            MOVEFILE_REPLACE_EXISTING, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW,
            SetFileAttributesW,
        },
    },
    core::{HSTRING, PWSTR},
};
use std::{
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

/// The system's own error, so that it says what `std` would and carries the same kind.
fn io_error(error: ::windows::core::Error) -> io::Error {
    // A system error code sits in the low half of its HRESULT.
    let code = error.code().0;
    if code as u32 >> 16 == 0x8007 {
        io::Error::from_raw_os_error(code & 0xFFFF)
    } else {
        error.into()
    }
}

/// The path for a Windows call, which needs the long form from 248 characters on.
fn wide(path: &Path) -> HSTRING {
    let text = path.as_os_str();
    match text.to_str() {
        Some(text) if text.len() >= 248 && text.as_bytes().get(1) == Some(&b':') => {
            HSTRING::from(format!(r"\\?\{text}"))
        }
        _ => HSTRING::from(text),
    }
}

/// The network path that looking at `path` would reach, if any, found without contacting it: by its
/// spelling, then link by link, each read from this computer. The share the user's own profile is on
/// is already signed in to.
pub(crate) fn network(path: &Path) -> Option<String> {
    let profile = std::env::home_dir()
        .and_then(|home| home.to_str().map(str::to_owned))
        .filter(|home| winpath::network(home))
        .map(|home| winpath::share(&home));
    let mut next = path.as_os_str().to_string_lossy().replace('/', r"\");
    // Windows gives up on a longer chain of links too.
    'links: for _ in 0..64 {
        if winpath::network(&next) {
            return (profile != Some(winpath::share(&next))).then_some(next);
        }
        let mut walked = PathBuf::new();
        let collapsed = collapse(Path::new(&winpath::plain(&next)));
        let mut parts = collapsed.components();
        while let Some(part) = parts.next() {
            walked.push(part);
            if !matches!(part, Component::Normal(_)) {
                continue;
            }
            let Ok(meta) = walked.symlink_metadata() else {
                return None;
            };
            if meta.is_symlink()
                && let Ok(to) = fs::read_link(&walked)
            {
                let mut to = walked.parent()?.join(to);
                to.extend(parts);
                next = to.to_string_lossy().into_owned();
                continue 'links;
            }
        }
        return None;
    }
    None
}

/// Windows applies `..` to the text before it follows any link.
fn collapse(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            other => plain.push(other),
        }
    }
    plain
}

/// What a path leads to: every link, junction and short name resolved, in the file's own letter case.
/// What does not exist yet stays as written, under its nearest existing folder. A spelling Windows
/// would read as something else, and a path that cannot be followed, are refused.
pub(crate) fn resolve(path: &Path) -> Result<PathBuf, String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("{} is not text", path.display()))?
        .replace('/', r"\");
    winpath::check(&text)?;
    let plain = collapse(Path::new(&winpath::plain(&text)));
    let mut missing = Vec::new();
    let mut there = plain.as_path();
    while let Err(error) = there.symlink_metadata() {
        let unresolved = || format!("{}: {error}", plain.display());
        if error.kind() != io::ErrorKind::NotFound {
            return Err(unresolved());
        }
        let (Some(name), Some(parent)) = (there.file_name(), there.parent()) else {
            return Err(unresolved());
        };
        missing.push(name);
        there = parent;
    }
    let real = there
        .canonicalize()
        .map_err(|e| format!("{}: {e}", there.display()))?;
    let real = real
        .to_str()
        .map(winpath::plain)
        .ok_or_else(|| format!("{} is not text", real.display()))?;
    // A link can lead to a volume with no drive letter, or to a name no spelling can reach.
    winpath::check(&real)?;
    let mut real = PathBuf::from(real);
    real.extend(missing.into_iter().rev());
    Ok(real)
}

/// The file itself, whatever it is called: its volume, its number there, and how many names it has.
fn identity(path: &Path) -> Option<(u32, u64, u32)> {
    // No access is asked for, so a file another program holds open still answers.
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and `info` is the structure the call fills.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    Some((info.dwVolumeSerialNumber, index, info.nNumberOfLinks))
}

/// NTFS does not tell letter case apart.
pub(crate) fn key(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}

/// Whether two resolved paths name one file.
pub(crate) fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
        || identity(a).is_some_and(|a| identity(b).is_some_and(|b| (a.0, a.1) == (b.0, b.1)))
}

/// Whether `path` is `dir` or inside it, under any of the file's names.
pub(crate) fn within(path: &Path, dir: &Path) -> bool {
    // The part of `dir` that exists is found by identity, the rest of it by name.
    let anchor = dir.ancestors().find_map(|a| Some((a, identity(a)?)));
    let inside = |path: &Path| {
        key(path).starts_with(key(dir))
            || anchor.is_some_and(|(anchor, (volume, index, _))| {
                let rest = key(dir.strip_prefix(anchor).unwrap_or(dir));
                path.ancestors().any(|above| {
                    identity(above).is_some_and(|id| (id.0, id.1) == (volume, index))
                        && path
                            .strip_prefix(above)
                            .is_ok_and(|below| key(below).starts_with(&rest))
                })
            })
    };
    inside(path) || other_names(path).iter().any(|name| inside(name))
}

/// The other hard links of a file.
fn other_names(path: &Path) -> Vec<PathBuf> {
    let mut names = Vec::new();
    if !path.is_file() || identity(path).is_none_or(|(.., links)| links < 2) {
        return names;
    }
    // The names come from the volume's root, without the drive.
    let Some(Component::Prefix(drive)) = path.components().next() else {
        return names;
    };
    let mut name = vec![0u16; 32768];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is as long as the length passed with it.
    let Ok(search) =
        (unsafe { FindFirstFileNameW(&wide(path), 0, &mut length, PWSTR(name.as_mut_ptr())) })
    else {
        return names;
    };
    loop {
        // The length counts the closing zero.
        let text = std::ffi::OsString::from_wide(&name[..(length as usize).saturating_sub(1)]);
        let mut full = drive.as_os_str().to_owned();
        full.push(text);
        names.push(full.into());
        length = name.len() as u32;
        // SAFETY: as above, on the search the first call opened.
        if unsafe { FindNextFileNameW(search, &mut length, PWSTR(name.as_mut_ptr())) }.is_err() {
            break;
        }
    }
    // SAFETY: the search handle is open and closed once.
    let _ = unsafe { FindClose(search) };
    names
}

/// A name starting with a dot, or a folder or file Windows hides, such as AppData, where settings,
/// keys and autostart entries live.
pub(crate) fn hidden(path: &Path) -> bool {
    const HIDDEN: u32 = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
    path.components()
        .any(|c| matches!(c, Component::Normal(name) if name.as_encoded_bytes().starts_with(b".")))
        // A drive's root carries both attributes and hides nothing.
        || path.ancestors().any(|a| {
            a.parent().is_some()
                && a.symlink_metadata()
                    .is_ok_and(|m| m.file_attributes() & HIDDEN != 0)
        })
}

/// A test that forgets to name a trash gets an error, never the real one.
pub(crate) fn no_trash() -> PathBuf {
    r"\\?\no-trash-in-tests".into()
}

/// The Recycle Bin, or nothing. `home` is how Linux tests redirect their trash; Windows has one bin.
pub(crate) fn trash(path: &Path, home: Option<&Path>) -> Result<(), String> {
    if home == Some(&no_trash()) {
        return Err("no Recycle Bin in this test".into());
    }
    super::trash::trash(path)
}

pub(crate) fn temp_in(folder: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".highdive-")
        .tempfile_in(folder)
}

/// Nothing to do before the text goes in: the folder's permissions apply, and `commit` keeps those
/// of a file it replaces.
pub(crate) fn permit(
    _temp: &NamedTempFile,
    _target: &Path,
    _replace: bool,
    _like: Option<&fs::Metadata>,
) -> io::Result<()> {
    Ok(())
}

/// With every stream the file has: the mark that it came from the internet goes with it.
pub(crate) fn copy_into(source: &Path, temp: &mut NamedTempFile) -> io::Result<()> {
    fs::copy(source, temp.path()).map(drop)
}

/// Put the filled file in place. Without `replace` a file that appeared meanwhile is left alone. A
/// replaced file keeps its permissions, attributes and streams.
pub(crate) fn commit(temp: NamedTempFile, target: &Path, replace: bool) -> io::Result<()> {
    let temp = temp.into_temp_path();
    let (from, to) = (wide(&temp), wide(target));
    // The temporary file is marked temporary, which the finished one is not.
    // SAFETY: a path that ends in zero.
    unsafe { SetFileAttributesW(&from, FILE_ATTRIBUTE_NORMAL) }.map_err(io_error)?;
    if replace && target.exists() {
        // SAFETY: both paths end in zero; there is no backup.
        unsafe { ReplaceFileW(&to, &from, None, REPLACE_FILE_FLAGS(0), None, None) }
            .map_err(io_error)?;
    } else {
        rename(&temp, target, replace)?;
    }
    Ok(())
}

/// Within one drive only, as on Linux: across drives it fails with `CrossesDevices` and nothing is
/// touched, so that the copy and the removal are asked about as what they are.
pub(crate) fn rename(source: &Path, target: &Path, replace: bool) -> io::Result<()> {
    let flags = if replace {
        MOVEFILE_REPLACE_EXISTING
    } else {
        MOVE_FILE_FLAGS(0)
    };
    // SAFETY: both paths end in zero.
    unsafe { MoveFileExW(&wide(source), &wide(target), flags) }.map_err(io_error)
}

#[cfg(test)]
mod tests;
