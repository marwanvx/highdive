//! The apps the Start menu lists, opened through the shell without a command interpreter, and the
//! system's own answer to which app handles what.
use super::{on_sta, text};
use crate::open::{Entry, entries};
use ::windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{
                ASSOCF, ASSOCF_IS_PROTOCOL, ASSOCF_NONE, ASSOCSTR, ASSOCSTR_APPID,
                ASSOCSTR_COMMAND, ASSOCSTR_EXECUTABLE, AssocQueryStringW, BHID_EnumItems,
                FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT,
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHGetKnownFolderItem,
                SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR},
};
use highdive_core::{
    action::{Authorized, Effect, Open},
    risk,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

/// The Start menu is a shell folder, not a list of directories. Tests name fixture folders instead.
pub fn app_dirs() -> Vec<PathBuf> {
    Vec::new()
}

pub fn scan(dirs: &[PathBuf]) -> Vec<Entry> {
    // A unit test never reads this computer's apps.
    if !dirs.is_empty() || cfg!(test) {
        return entries::scan(dirs);
    }
    on_sta(apps)
        .and_then(|found| found.map_err(io::Error::other))
        .unwrap_or_default()
}

/// The Run dialog is Win+R by another door, which the key policy refuses.
const REFUSED: &str = "Microsoft.Windows.Shell.RunDialog";

/// Everything in the shell's Applications folder, desktop programs and packaged apps alike, under
/// the names the Start menu shows in the user's language.
pub(crate) fn apps() -> ::windows::core::Result<Vec<Entry>> {
    // SAFETY: the interfaces are used on the thread that made them.
    let items: IEnumShellItems = unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        folder.BindToHandler(None, &BHID_EnumItems)?
    };
    let mut found = Vec::new();
    loop {
        let mut next = [None];
        // SAFETY: room for the one item asked for.
        unsafe { items.Next(&mut next, None) }?;
        let Some(item) = next[0].take() else {
            break;
        };
        // SAFETY: the strings these return are ours to free, which `owned` does.
        let (name, id) = unsafe {
            (
                owned(item.GetDisplayName(SIGDN_NORMALDISPLAY)),
                owned(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)),
            )
        };
        let (Some(name), Some(id)) = (name, id) else {
            continue;
        };
        if id.eq_ignore_ascii_case(REFUSED) {
            continue;
        }
        // A desktop program's shortcut names its file, whose name is what its windows report.
        let program = item.cast::<IShellItem2>().ok().and_then(|item| {
            // SAFETY: as above.
            let target = unsafe { owned(item.GetString(&PKEY_Link_TargetParsingPath)) }?;
            let target = Path::new(&target);
            target
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                .then(|| target.file_stem()?.to_str().map(str::to_owned))?
        });
        // A packaged app's id is its package family, `!`, then the app.
        let family = id.split_once('!').map(|(family, _)| family.to_owned());
        found.push(Entry {
            path: id.clone().into(),
            names: vec![name.to_lowercase()],
            // The program's file name is the English fallback in any display language.
            keywords: program.iter().map(|p| p.to_lowercase()).collect(),
            capabilities: Vec::new(),
            classes: program
                .into_iter()
                .chain(family)
                .chain([id.clone()])
                .collect(),
            dbus_activatable: false,
            id,
            name,
        });
    }
    Ok(found)
}

/// SAFETY: `string` must be one the shell allocated for the caller.
unsafe fn owned(string: ::windows::core::Result<PWSTR>) -> Option<String> {
    let string = string.ok()?;
    // SAFETY: it ends in zero and is freed once, after the copy.
    let text = unsafe { string.to_string() };
    unsafe { CoTaskMemFree(Some(string.0 as _)) };
    text.ok().filter(|t| !t.is_empty())
}

/// Start what the executor authorized. The shell starts it outside Highdive's job, so it stays open
/// when Highdive ends.
pub async fn launch(authorized: Authorized) -> io::Result<()> {
    let (target, folder) = match &authorized.into_action().effect {
        Effect::Open(Open::App { entry, .. }) => (format!(r"shell:AppsFolder\{entry}"), None),
        Effect::Open(Open::Url(t)) => (t.clone(), None),
        Effect::Open(Open::File(t) | Open::Program(t) | Open::Folder(t)) => {
            (t.clone(), Path::new(t).parent().map(Path::to_owned))
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let folder = folder.or_else(std::env::home_dir);
    tokio::task::spawn_blocking(move || {
        // What this process starts itself would get its administrator rights.
        if highdive_core::was_elevated() {
            highdive_core::open_unelevated(&target, folder.as_deref())
        } else {
            on_sta(move || execute(&target, folder.as_deref()))?
        }
    })
    .await?
}

fn execute(target: &str, folder: Option<&Path>) -> io::Result<()> {
    let file = HSTRING::from(target);
    let folder = folder
        .map(|f| HSTRING::from(f.as_os_str()))
        .unwrap_or_default();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // No dialog of the shell's own: the reason goes back to the model and the user.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the structure and the strings it points to live through the call.
    unsafe { ShellExecuteExW(&mut info) }
        .map_err(|e| io::Error::other(format!("Windows could not open it: {}", e.message())))
}

/// What the registry says for a file type (`.txt`) or a protocol (`https`).
fn association(flags: ASSOCF, ask: ASSOCSTR, what: &str) -> Option<String> {
    let what = HSTRING::from(what);
    let mut buffer = vec![0u16; 4096];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as the length passed with it.
    unsafe {
        AssocQueryStringW(
            flags,
            ask,
            &what,
            PCWSTR::null(),
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    }
    .ok()
    .ok()?;
    Some(text(&buffer)).filter(|t| !t.is_empty())
}

/// The app that opens `what`, as `handles` knows it: a program's file name, else a packaged app's id.
fn opener(flags: ASSOCF, what: &str) -> Option<String> {
    association(flags, ASSOCSTR_EXECUTABLE, what)
        .and_then(|exe| Path::new(&exe).file_stem()?.to_str().map(str::to_owned))
        // The "how do you want to open this" dialog is not an app for the type.
        .filter(|stem| !stem.eq_ignore_ascii_case("OpenWith"))
        .or_else(|| association(flags, ASSOCSTR_APPID, what))
}

/// A slow or broken registration must not hold up the request.
async fn ask(work: impl FnOnce() -> Option<String> + Send + 'static) -> Option<String> {
    let work = tokio::task::spawn_blocking(move || on_sta(work).ok().flatten());
    timeout(Duration::from_millis(1500), work)
        .await
        .ok()?
        .ok()?
}

pub(crate) async fn default_browser() -> Option<String> {
    ask(|| opener(ASSOCF_IS_PROTOCOL, "https")).await
}

pub(crate) async fn handler(target: &Open) -> Option<String> {
    match target {
        Open::Url(url) => {
            let scheme = url.split_once(':')?.0.to_ascii_lowercase();
            ask(move || opener(ASSOCF_IS_PROTOCOL, &scheme)).await
        }
        Open::File(path) => {
            let extension = format!(".{}", Path::new(path).extension()?.to_str()?);
            ask(move || opener(ASSOCF_NONE, &extension)).await
        }
        Open::Folder(_) => ask(|| opener(ASSOCF_NONE, "Folder")).await,
        _ => None,
    }
}

fn pathext() -> String {
    std::env::var("PATHEXT").unwrap_or_default()
}

pub(crate) fn code_name(path: &Path) -> bool {
    risk::win::runs_code(&path.to_string_lossy(), &pathext(), None)
}

pub(crate) fn runs_code(real: &Path, _meta: &fs::Metadata) -> bool {
    let command = real
        .extension()
        .and_then(|e| e.to_str())
        .and_then(|e| association(ASSOCF_NONE, ASSOCSTR_COMMAND, &format!(".{e}")));
    risk::win::runs_code(&real.to_string_lossy(), &pathext(), command.as_deref())
}

pub(crate) fn real(path: &Path) -> Result<PathBuf, String> {
    let real = super::files::resolve(path)?;
    real.symlink_metadata().map_err(|e| e.to_string())?;
    // A folder named `x.{CLSID}` is shown as, and opens, whatever the class is.
    let disguised = |name: &str| {
        name.rsplit_once(".{")
            .is_some_and(|(_, class)| class.ends_with('}'))
    };
    if real
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(disguised)
    {
        return Err("opens a part of Windows, not the folder it looks like".into());
    }
    Ok(real)
}

/// The path of a `file:` address after its `//`: `/C:/...`, on this computer only.
pub(crate) fn url_path(path: &str) -> Option<&str> {
    path.strip_prefix('/')
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
}

/// The window class that names a window's app: its program's name without `.exe`.
pub(crate) fn class(app: &str) -> &str {
    match app
        .len()
        .checked_sub(4)
        .and_then(|at| app.split_at_checked(at))
    {
        Some((name, end)) if end.eq_ignore_ascii_case(".exe") => name,
        _ => app,
    }
}

pub(crate) fn handler_id(handler: &str) -> Option<&str> {
    // The shared test desktop answers with desktop entry ids.
    #[cfg(test)]
    let handler = handler.strip_suffix(".desktop").unwrap_or(handler);
    Some(handler).filter(|id| !id.is_empty())
}

pub(crate) fn handles(entry: &Entry, id: &str) -> bool {
    entry.id.eq_ignore_ascii_case(id) || entry.classes.iter().any(|c| c.eq_ignore_ascii_case(id))
}

#[cfg(test)]
mod tests;
