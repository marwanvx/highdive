//! What Windows would swallow input for: programs with higher rights, and screens only the user can reach.
use super::{Win32, hwnd};
use crate::blocked::{self, Block};
use ::windows::{
    Win32::{
        Foundation::HANDLE,
        Security::{
            GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
            TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
        },
        System::{
            RemoteDesktop::{
                WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
                WTSSessionInfoEx,
            },
            StationsAndDesktops::{
                CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS,
                GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
            },
            Threading::{
                GetCurrentProcessId, OpenProcess, OpenProcessToken,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    },
    core::{Owned, PWSTR},
};

/// The integrity level of a process (0x2000 medium, 0x3000 high), none when Windows does not tell.
fn integrity(pid: u32) -> Option<u32> {
    // SAFETY: the handles are owned and closed once; the buffer is as long as said and aligned for the label it
    // receives, whose SID points into it.
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        let mut label = [0u64; 16];
        let mut len = 0;
        GetTokenInformation(
            *token,
            TokenIntegrityLevel,
            Some(label.as_mut_ptr().cast()),
            size_of_val(&label) as u32,
            &mut len,
        )
        .ok()?;
        let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, last))
    }
}

/// Whether the user's session is locked. False when Windows does not tell: the desktop check still applies.
fn locked() -> bool {
    let mut buffer = PWSTR::null();
    let mut len = 0;
    // SAFETY: on success the buffer holds `len` bytes, is read only when that covers the structure, and is freed once.
    unsafe {
        if WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut len,
        )
        .is_err()
        {
            return false;
        }
        let info = buffer.0.cast::<WTSINFOEXW>();
        // WTS_SESSIONSTATE_LOCK is 0.
        let locked = len as usize >= size_of::<WTSINFOEXW>()
            && (*info).Level == 1
            && (*info).Data.WTSInfoExLevel1.SessionFlags == 0;
        WTSFreeMemory(buffer.0.cast());
        locked
    }
}

/// The name of the desktop that receives input. An ordinary program may not open the protected ones.
fn input_desktop() -> Option<String> {
    let mut name = [0u16; 256];
    // SAFETY: the buffer is as long as said, and the desktop is closed once.
    unsafe {
        let desktop =
            OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS).ok()?;
        let read = GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        );
        let _ = CloseDesktop(desktop);
        read.ok()?;
    }
    let end = name.iter().position(|&u| u == 0)?;
    Some(String::from_utf16_lossy(&name[..end]))
}

impl Win32 {
    /// Why input would not arrive: at `window`, or anywhere when there is none. Ask before every input.
    pub fn blocked(&self, window: Option<u64>) -> Option<Block> {
        blocked::screen(locked(), input_desktop().as_deref()).or_else(|| {
            let mut pid = 0;
            // SAFETY: the pointer is to a local; a closed window leaves it zero, which has no readable level.
            unsafe { GetWindowThreadProcessId(hwnd(window?), Some(&mut pid)) };
            // SAFETY: takes no pointer.
            let ours = integrity(unsafe { GetCurrentProcessId() });
            blocked::window(ours, integrity(pid))
        })
    }
}
