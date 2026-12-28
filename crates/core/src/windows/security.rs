//! Who the current user is, who owns an object, and descriptors that let only that user in.
use ::windows::{
    Win32::{
        Foundation::{HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
            },
            GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
            SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
            TokenElevation, TokenElevationType, TokenElevationTypeFull, TokenElevationTypeLimited,
            TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
    core::{HSTRING, PWSTR},
};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
};

fn text(sid: PSID) -> io::Result<String> {
    let mut wide = PWSTR::null();
    // SAFETY: `sid` is a valid SID and `wide` receives an allocation.
    unsafe { ConvertSidToStringSidW(sid, &mut wide) }.map_err(io::Error::other)?;
    // SAFETY: a NUL-terminated string from the call above, freed once here.
    unsafe {
        let text = wide.to_string().map_err(io::Error::other);
        LocalFree(Some(HLOCAL(wide.0.cast())));
        text
    }
}

pub(crate) fn current_user() -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle of this process is always valid.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(io::Error::other)?;
    // SAFETY: the call succeeded, so this is an open handle that nothing else closes.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    let token = HANDLE(token.as_raw_handle());
    let mut size = 0;
    // SAFETY: with no buffer the call only reports the size it needs, and fails.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut size) };
    // In u64 units, so the structure is aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `size` bytes.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )
    }
    .map_err(io::Error::other)?;
    // SAFETY: on success the buffer starts with a TOKEN_USER whose SID points into it.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    text(user.User.Sid)
}

/// One fixed-size fact about this process's own token.
fn token_fact<T: Default>(class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle of this process is always valid.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    // SAFETY: the call succeeded, so this is an open handle that nothing else closes.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    let mut fact = T::default();
    let mut length = 0;
    // SAFETY: the value is as long as the length passed with it.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            class,
            Some((&raw mut fact).cast()),
            size_of::<T>() as u32,
            &mut length,
        )
    }
    .ok()?;
    Some(fact)
}

/// Whether this process runs as administrator: `None` when Windows does not say.
pub fn elevated() -> Option<bool> {
    token_fact::<TOKEN_ELEVATION>(TokenElevation).map(|e| e.TokenIsElevated != 0)
}

/// An administrator's account running with normal rights: it can restart with all of them and stay
/// the same user. A standard user would have to become another account. Only from Program Files: any program
/// could change a copy installed elsewhere, as ours is today, and so be run as administrator with it.
pub fn can_elevate() -> bool {
    let protected = std::env::var_os("ProgramFiles")
        .zip(std::env::current_exe().ok())
        .is_some_and(|(folder, exe)| exe.starts_with(folder));
    protected && token_fact(TokenElevationType) == Some(TokenElevationTypeLimited.0)
}

/// Started with all the rights of an account that normally runs without them.
pub fn was_elevated() -> bool {
    token_fact(TokenElevationType) == Some(TokenElevationTypeFull.0)
}

/// The SID that owns the kernel object behind `handle`. Without a special privilege nobody can
/// create an object owned by another user.
pub(crate) fn owner(handle: RawHandle) -> io::Result<String> {
    let mut sid = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sid` points into `descriptor`, which is allocated by the call.
    unsafe {
        GetSecurityInfo(
            HANDLE(handle),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut sid),
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .map_err(io::Error::other)?;
    let _free = Descriptor(descriptor);
    text(sid)
}

/// The owner and access list of a kernel object or a file, in the descriptor language.
#[cfg(test)]
pub(crate) fn describe(handle: RawHandle) -> io::Result<String> {
    use ::windows::Win32::Security::{
        Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, SE_FILE_OBJECT},
        DACL_SECURITY_INFORMATION,
    };
    let which = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` receives an allocation. SE_FILE_OBJECT also covers pipes and folders.
    unsafe {
        GetSecurityInfo(
            HANDLE(handle),
            SE_FILE_OBJECT,
            which,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .map_err(io::Error::other)?;
    let descriptor = Descriptor(descriptor);
    let mut wide = PWSTR::null();
    // SAFETY: a valid descriptor; `wide` receives a NUL-terminated string, freed once here.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            which,
            &mut wide,
            None,
        )
        .map_err(io::Error::other)?;
        let text = wide.to_string().map_err(io::Error::other);
        LocalFree(Some(HLOCAL(wide.0.cast())));
        text
    }
}

pub(crate) struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub(crate) fn parse(sddl: &str) -> io::Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the string is NUL-terminated and `descriptor` receives an allocation.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(io::Error::other)?;
        Ok(Self(descriptor))
    }

    /// For creating an object with this descriptor; valid while `self` lives.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by Windows with LocalAlloc and freed only here.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}
