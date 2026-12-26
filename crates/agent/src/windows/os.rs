//! Which Windows this is. Its own product name in the registry still says 10 on Windows 11.
use crate::run::facts::windows_name;

pub(crate) fn name() -> String {
    let info = super::info();
    // Anything but `VER_NT_WORKSTATION` is a server, which shares its build numbers with the others.
    windows_name(
        info.dwMajorVersion,
        info.dwBuildNumber,
        info.wProductType != 1,
    )
    .to_owned()
}
