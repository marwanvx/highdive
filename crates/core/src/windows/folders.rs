use ::windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_RoamingAppData,
            KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
        },
    },
    core::GUID,
};
use std::{ffi::OsString, io, os::windows::ffi::OsStringExt, path::PathBuf};

/// The user's AppData folder: the part that roams with the profile, or the part that stays here.
pub(crate) fn known_folder(roams: bool) -> io::Result<PathBuf> {
    let id = if roams {
        &FOLDERID_RoamingAppData
    } else {
        &FOLDERID_LocalAppData
    };
    path(id, KF_FLAG_DEFAULT)
}

/// Documents and Downloads, wherever the user or OneDrive moved them.
pub(crate) fn save_folders() -> [Option<PathBuf>; 2] {
    // Unverified, because checking a folder on an unreachable network share can take long.
    [FOLDERID_Documents, FOLDERID_Downloads].map(|id| path(&id, KF_FLAG_DONT_VERIFY).ok())
}

fn path(id: &GUID, flags: KNOWN_FOLDER_FLAG) -> io::Result<PathBuf> {
    // SAFETY: the id is a constant GUID, and no token means the current user.
    let path = unsafe { SHGetKnownFolderPath(id, flags, None) }.map_err(io::Error::other)?;
    // SAFETY: on success the call returns a NUL-terminated string that the caller frees once.
    unsafe {
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        Ok(folder.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names_both_save_folders() {
        for folder in save_folders() {
            assert!(
                folder.as_ref().is_some_and(|f| f.is_absolute()),
                "{folder:?}"
            );
        }
    }
}
