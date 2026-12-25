//! API keys live in Windows Credential Manager, never in config.toml. Windows encrypts them for the
//! signed-in user. A key that does not fit is refused, never written somewhere else.
use ::windows::{
    Win32::{
        Foundation::ERROR_NOT_FOUND,
        Security::Credentials::{
            CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
            CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW,
        },
    },
    core::{HRESULT, HSTRING, PWSTR},
};
use std::{io, ptr, slice};

fn target(provider: &str) -> String {
    format!("highdive/{provider}")
}

fn failed(e: ::windows::core::Error) -> io::Error {
    io::Error::other(format!("Windows Credential Manager: {e}"))
}

fn missing(e: &::windows::core::Error) -> bool {
    e.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0)
}

/// Keep the key for this provider, replacing an earlier one.
pub fn store(provider: &str, key: &str) -> io::Result<()> {
    let limit = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
    if key.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "this key is {} bytes long; Windows Credential Manager holds at most {limit}",
                key.len()
            ),
        ));
    }
    let mut name: Vec<u16> = target(provider).encode_utf16().chain([0]).collect();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: key.len() as u32,
        CredentialBlob: key.as_ptr().cast_mut(),
        // This computer only: a key does not follow a roaming profile.
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: `name` and `key` outlive the call, which copies them and writes through neither.
    unsafe { CredWriteW(&credential, 0) }.map_err(failed)
}

/// A credential Windows allocated, freed with it.
struct Credential(*mut CREDENTIALW);

impl Drop for Credential {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful CredReadW and is freed only here.
        unsafe { CredFree(self.0.cast_const().cast()) }
    }
}

fn read(provider: &str) -> io::Result<Option<Credential>> {
    let mut found = ptr::null_mut();
    let name = HSTRING::from(target(provider));
    // SAFETY: `name` is NUL-terminated and `found` receives the allocation.
    match unsafe { CredReadW(&name, CRED_TYPE_GENERIC, None, &mut found) } {
        Ok(()) => Ok(Some(Credential(found))),
        Err(e) if missing(&e) => Ok(None),
        Err(e) => Err(failed(e)),
    }
}

/// The saved key for this provider.
pub fn find(provider: &str) -> io::Result<Option<String>> {
    let Some(credential) = read(provider)? else {
        return Ok(None);
    };
    // SAFETY: the credential is valid until dropped; its blob holds CredentialBlobSize bytes.
    let blob = unsafe {
        let c = &*credential.0;
        if c.CredentialBlob.is_null() {
            Vec::new()
        } else {
            slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        }
    };
    String::from_utf8(blob).map(Some).map_err(io::Error::other)
}

/// As [`find`]; reading Credential Manager does not wait for anything, so there is nothing to cancel.
pub async fn find_async(provider: &str) -> io::Result<Option<String>> {
    find(provider)
}

/// Whether a key is saved for this provider.
pub fn has(provider: &str) -> io::Result<bool> {
    Ok(read(provider)?.is_some())
}

/// Delete the saved key for this provider; not an error when there is none.
pub fn forget(provider: &str) -> io::Result<()> {
    let name = HSTRING::from(target(provider));
    // SAFETY: `name` is NUL-terminated.
    match unsafe { CredDeleteW(&name, CRED_TYPE_GENERIC, None) } {
        Err(e) if !missing(&e) => Err(failed(e)),
        _ => Ok(()),
    }
}

/// Delete every saved key, for an uninstall that removes the user's data too.
pub fn forget_all() -> io::Result<()> {
    let (mut count, mut found) = (0, ptr::null_mut());
    let filter = HSTRING::from(target("*"));
    // SAFETY: `filter` is NUL-terminated; the other two receive the allocation and its length.
    match unsafe { CredEnumerateW(&filter, None, &mut count, &mut found) } {
        Err(e) if missing(&e) => return Ok(()),
        other => other.map_err(failed)?,
    }
    // SAFETY: `found` points to `count` credentials, valid until freed below.
    let listed = unsafe { slice::from_raw_parts(found, count as usize) };
    let done = listed.iter().try_for_each(|&credential| {
        // SAFETY: each is a credential with a NUL-terminated name, from the same allocation.
        let name = unsafe { (*credential).TargetName.to_string() }.map_err(io::Error::other)?;
        name.strip_prefix(&target("")).map_or(Ok(()), forget)
    });
    // SAFETY: the pointer came from a successful CredEnumerateW and is freed only here.
    unsafe { CredFree(found.cast_const().cast()) };
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    /// A name no real provider has, removed again even when the test fails.
    struct Temporary(String);

    impl Temporary {
        fn new(what: &str) -> Self {
            Self(format!("test-{what}-{}", std::process::id()))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = forget(&self.0);
        }
    }

    #[test]
    fn a_key_round_trips_is_replaced_and_is_forgotten() {
        let name = Temporary::new("round");
        assert!(!has(&name.0).unwrap() && find(&name.0).unwrap().is_none());
        store(&name.0, "first").unwrap();
        store(&name.0, "zweite-ключ-鍵").unwrap();
        assert!(has(&name.0).unwrap());
        assert_eq!(find(&name.0).unwrap().as_deref(), Some("zweite-ключ-鍵"));
        forget(&name.0).unwrap();
        forget(&name.0).unwrap();
        assert!(!has(&name.0).unwrap());
    }

    #[test]
    fn a_key_over_the_limit_is_refused_and_the_old_one_stays() {
        let name = Temporary::new("limit");
        let most = "k".repeat(CRED_MAX_CREDENTIAL_BLOB_SIZE as usize);
        store(&name.0, &most).unwrap();
        let error = store(&name.0, &format!("{most}k")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("2560"), "{error}");
        assert_eq!(find(&name.0).unwrap(), Some(most));
    }

    /// Files under `dir` that hold `needle` as UTF-8 or UTF-16.
    fn holding(dir: &Path, needle: &str, found: &mut Vec<std::path::PathBuf>) {
        let wide: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                holding(&path, needle, found);
            } else if meta.len() < 4 << 20
                && let Ok(bytes) = fs::read(&path)
                && [needle.as_bytes(), &wide]
                    .iter()
                    .any(|n| bytes.windows(n.len()).any(|w| w == *n))
            {
                found.push(path);
            }
        }
    }

    #[test]
    fn a_stored_key_is_in_no_file() {
        let name = Temporary::new("files");
        // Built at run time, so it is in no program file either.
        let key = format!("highdive-canary-{}-{:p}", std::process::id(), &name);
        store(&name.0, &key).unwrap();
        let temp = tempfile::tempdir().unwrap();
        // The search finds a planted copy, so finding nothing elsewhere means something.
        fs::write(temp.path().join("planted"), &key).unwrap();
        let mut found = Vec::new();
        holding(temp.path(), &key, &mut found);
        assert_eq!(found.len(), 1);
        found.clear();
        let roaming = crate::windows::known_folder(true).unwrap();
        let local = crate::windows::known_folder(false).unwrap();
        for dir in [&roaming, &local] {
            // Where Windows itself keeps credentials, encrypted, and where Highdive keeps files.
            for part in ["Microsoft/Credentials", "Microsoft/Vault", "highdive"] {
                holding(&dir.join(part), &key, &mut found);
            }
        }
        assert!(found.is_empty(), "{found:?}");
    }
}
