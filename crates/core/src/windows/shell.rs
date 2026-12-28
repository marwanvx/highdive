//! Restarting with administrator rights, and opening things without them afterwards.
use ::windows::{
    Win32::{
        Foundation::ERROR_CANCELLED,
        System::{
            Com::{
                CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoAllowSetForegroundWindow,
                CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
            },
            Variant::VARIANT,
        },
        UI::{
            Shell::{
                IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SID_STopLevelBrowser,
                SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteExW, ShellWindows,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{BSTR, HSTRING, Interface, PCWSTR, w},
};
use std::{io, path::Path};

/// On a thread of its own, so the caller's COM apartment does not matter.
fn in_apartment<T: Send>(work: impl FnOnce() -> io::Result<T> + Send) -> io::Result<T> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: a new thread, and the call is undone below when it succeeds.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let done = work();
                if com.is_ok() {
                    // SAFETY: matches the call above.
                    unsafe { CoUninitialize() };
                }
                done
            })
            .join()
            .map_err(|_| io::Error::other("the shell call failed"))?
    })
}

/// Start `program` with administrator rights through Windows's own question, which only the
/// user can answer. False when the answer was no.
pub fn run_elevated(program: &Path, argument: &str) -> io::Result<bool> {
    let (file, argument) = (HSTRING::from(program.as_os_str()), HSTRING::from(argument));
    in_apartment(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(argument.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: the structure and the strings it points to live through the call.
        match unsafe { ShellExecuteExW(&mut info) } {
            Ok(()) => Ok(true),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
            Err(e) => Err(io::Error::other(e.message())),
        }
    })
}

/// Have the desktop's shell, which runs with the user's normal rights, open `target`: what an
/// elevated process starts itself would be elevated too. The shell does not say whether it worked.
pub fn open_unelevated(target: &str, folder: Option<&Path>) -> io::Result<()> {
    let folder = folder.map(|f| f.to_string_lossy().into_owned());
    in_apartment(move || {
        through_the_shell(target, folder.as_deref().unwrap_or_default()).map_err(|e| {
            io::Error::other(format!(
                "Windows could not open it without administrator rights: {}",
                e.message()
            ))
        })
    })
}

/// The way Microsoft gives for it: ask the desktop's own folder view for its shell object.
fn through_the_shell(target: &str, folder: &str) -> ::windows::core::Result<()> {
    let none = VARIANT::default();
    let mut window = 0;
    // SAFETY: every interface is used on this thread, and every pointer is to a local that
    // outlives its call.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop =
            windows.FindWindowSW(&none, &none, SWC_DESKTOP, &mut window, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let background: IShellFolderViewDual =
            view.GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?.cast()?;
        let shell: IShellDispatch2 = background.Application()?.cast()?;
        // Or what it starts may open behind the window in front.
        let _ = CoAllowSetForegroundWindow(&shell, None);
        shell.ShellExecute(
            &BSTR::from(target),
            &none,
            &VARIANT::from(folder),
            &none,
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}
