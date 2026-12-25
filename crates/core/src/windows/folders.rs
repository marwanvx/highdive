use ::windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{
        FOLDERID_LocalAppData, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    },
};
use std::{ffi::OsString, io, os::windows::ffi::OsStringExt, path::PathBuf};

/// The user's AppData folder: the part that roams with the profile, or the part that stays here.
pub(crate) fn known_folder(roams: bool) -> io::Result<PathBuf> {
    let id = if roams {
        &FOLDERID_RoamingAppData
    } else {
        &FOLDERID_LocalAppData
    };
    // SAFETY: the id is a constant GUID, and no token means the current user.
    let path =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map_err(io::Error::other)?;
    // SAFETY: on success the call returns a NUL-terminated string that the caller frees once.
    unsafe {
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        Ok(folder.into())
    }
}
