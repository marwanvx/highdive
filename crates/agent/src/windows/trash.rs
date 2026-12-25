//! The Recycle Bin, through the folder's own transfer source. It only recycles: a file the bin cannot
//! take (too large, or on a network or removable drive) stays where it is. `IFileOperation` removes
//! such a file for good, with any flags that ask nothing.
use ::windows::{
    Win32::UI::Shell::{
        BHID_Transfer, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND, COPYENGINE_E_RECYCLE_SIZE_TOO_BIG,
        FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
        SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_NORMAL,
    },
    core::HSTRING,
};
use std::{io, path::Path};

fn recycle(path: &HSTRING) -> ::windows::core::Result<()> {
    // SAFETY: the interfaces are used on the thread that made them, with a path that ends in zero.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(path, None)?;
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let source: ITransferSource = item.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        source
            .RecycleItem(&item, &bin, TSF_NORMAL.0 as u32)
            .map(drop)
    }
}

/// Move a file or folder to the Recycle Bin, or leave it.
pub(crate) fn trash(path: &Path) -> Result<(), String> {
    let name = HSTRING::from(path.as_os_str());
    let done = super::on_sta(move || recycle(&name)).map_err(|e| e.to_string())?;
    // A success without the new item's name is reported as an error that is none.
    let why = match done {
        Err(error) if error.code().is_err() => Some(match error.code() {
            COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => {
                "it is larger than the Recycle Bin may hold".to_owned()
            }
            COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => {
                "its drive has no Recycle Bin, as network and removable drives do not".to_owned()
            }
            code => format!("error {:#010x} {}", code.0, error.message()),
        }),
        _ if path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            None
        }
        _ => Some("Windows did not move it".to_owned()),
    };
    why.map_or(Ok(()), |why| {
        Err(format!(
            "it could not be put in the Recycle Bin and was left where it is: {why}"
        ))
    })
}
