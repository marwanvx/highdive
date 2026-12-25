//! What speech needs from Windows. Its voices are in `speech.rs`, which `crate::speech` mounts.

use crate::{Result, SpeechError};
use ::windows::{
    Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus},
    Win32::{
        Globalization::{CP_ACP, CP_UTF8, GetACP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte},
        Storage::FileSystem::GetShortPathNameW,
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_Programs, KF_FLAG_DEFAULT,
            SHGetKnownFolderPath,
        },
    },
    core::{BOOL, GUID, HSTRING, PCSTR, PCWSTR},
};
use std::{
    ffi::{CString, OsString},
    os::windows::{ffi::OsStrExt, ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: the id is a constant GUID, and no token means the current user.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }?;
    // SAFETY: on success the call returns a NUL-terminated string that the caller frees once.
    unsafe {
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        Ok(folder.into())
    }
}

/// Where downloaded engines and models stay: the part of AppData that does not roam.
pub(crate) fn local_app_data() -> Result<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

/// The user's and everyone's Start menu.
pub(crate) fn start_menus() -> impl Iterator<Item = PathBuf> {
    [&FOLDERID_Programs, &FOLDERID_CommonPrograms]
        .into_iter()
        .filter_map(|id| known_folder(id).ok())
}

/// Start a program without a console window flashing up.
pub(crate) fn hidden(command: &mut Command) -> &mut Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW)
}

/// An argument file that is removed when the program is done with it.
pub(crate) struct ResponseFile(PathBuf);

impl Drop for ResponseFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Give whisper.cpp's program its arguments in a UTF-8 file. Its command line arrives in the
/// system's code page, but it reads the model's path as UTF-8, so a user name outside ASCII would
/// break it. The file holds paths and options only; the audio stays on stdin.
pub(crate) fn response_file(command: &mut Command, arguments: &[&str]) -> Result<ResponseFile> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // A relative ASCII name, so the folder's own name never reaches the command line.
    let name = format!(
        "highdive-whisper-{}-{}.args",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let folder = std::env::temp_dir();
    let file = ResponseFile(folder.join(&name));
    std::fs::write(&file.0, arguments.join("\n"))?;
    hidden(command).current_dir(folder).arg(format!("@{name}"));
    // Libraries Highdive ships beside itself (the Visual C++ runtime) serve the program too.
    let ours = std::env::current_exe()?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path).chain(ours.parent().map(Path::to_path_buf));
    command.env("PATH", std::env::join_paths(folders)?);
    Ok(file)
}

/// Whether Windows' privacy settings refuse this program the microphone. Windows before 1903
/// cannot say, and then opening it is what tells.
pub(crate) fn microphone_blocked() -> bool {
    AppCapability::Create(&HSTRING::from("microphone"))
        .and_then(|capability| capability.CheckAccess())
        .is_ok_and(|status| {
            status == AppCapabilityAccessStatus::DeniedByUser
                || status == AppCapabilityAccessStatus::DeniedBySystem
        })
}

/// A path for a library that takes `char*` and reads it in the system's code page, as Moonshine
/// does: the path itself when the code page can write it, else its short (8.3) name.
pub(crate) fn narrow_path(path: &Path) -> Result<CString> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if let Some(narrow) = narrow(&wide) {
        return Ok(CString::new(narrow)?);
    }
    let terminated: Vec<u16> = wide.iter().copied().chain([0]).collect();
    let mut short = vec![0; 32_768];
    // SAFETY: the input is NUL-terminated and the output length is that of the buffer.
    let length =
        unsafe { GetShortPathNameW(PCWSTR(terminated.as_ptr()), Some(&mut short)) } as usize;
    match short
        .get(..length)
        .filter(|s| !s.is_empty())
        .and_then(narrow)
    {
        Some(narrow) => Ok(CString::new(narrow)?),
        // Short names can be turned off for a drive.
        None => Err(SpeechError::ModelPath.into()),
    }
}

/// `wide` in the system's code page, or None when some character has no place in it.
fn narrow(wide: &[u16]) -> Option<Vec<u8>> {
    // SAFETY: takes nothing and only reads a system setting.
    if unsafe { GetACP() } == CP_UTF8 {
        return String::from_utf16(wide).ok().map(String::into_bytes);
    }
    let mut out = vec![0; wide.len() * 4 + 1];
    let mut lossy = BOOL(0);
    // SAFETY: both slices carry their lengths, and `lossy` outlives the call.
    let length = unsafe {
        WideCharToMultiByte(
            CP_ACP,
            WC_NO_BEST_FIT_CHARS,
            wide,
            Some(&mut out),
            PCSTR::null(),
            Some(&mut lossy),
        )
    };
    if length <= 0 || lossy.as_bool() {
        return None;
    }
    out.truncate(length as usize);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_any_language_reaches_a_narrow_library() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "plain",
            "Jos\u{e9} M\u{fc}ller",
            "\u{645}\u{631}\u{648}\u{627}\u{646} \u{65e5}\u{672c}",
        ] {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            let file = folder.join("tokenizer.bin");
            std::fs::write(&file, name).unwrap();
            let narrow = narrow_path(&file).unwrap();
            // What the C++ runtime does with it: read the bytes in the system's code page.
            let back = widen(narrow.as_bytes());
            assert_eq!(std::fs::read_to_string(back).unwrap(), name);
        }
    }

    fn widen(bytes: &[u8]) -> PathBuf {
        use ::windows::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};
        let mut wide = vec![0; bytes.len() + 1];
        // SAFETY: both slices carry their lengths.
        let length =
            unsafe { MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes, Some(&mut wide)) };
        assert!(length > 0);
        OsString::from_wide(&wide[..length as usize]).into()
    }
}
