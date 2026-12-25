//! The Moonshine library and its ONNX Runtime come from the vendor's wheel for this system and
//! CPU. A wheel is a zip file: setup verifies its pinned SHA-256 and unpacks what Moonshine loads,
//! under `$XDG_DATA_HOME/highdive/moonshine` (on Windows, the user's local AppData).
use crate::{Result, models};
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Where the library is inside the wheel, and so under the install folder.
const LIBRARY: &str = if cfg!(windows) {
    "moonshine_voice/moonshine.dll"
} else {
    "moonshine_voice/libmoonshine.so"
};

/// The wheel's platform tag for a system and CPU architecture (`std::env::consts`). The Linux
/// aarch64 build for glibc 2.31 also runs on newer systems; x86-64 is published for glibc 2.34 and
/// later only. Windows has an x86-64 build only.
fn platform(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("manylinux_2_34_x86_64"),
        ("linux", "aarch64") => Some("manylinux_2_31_aarch64"),
        ("windows", "x86_64") => Some("win_amd64"),
        _ => None,
    }
}

fn root() -> Result<PathBuf> {
    Ok(models::data_home()?.join("highdive/moonshine"))
}

/// `HIGHDIVE_MOONSHINE_LIB` (an absolute path to a trusted library), else the one setup installed.
pub(crate) fn path() -> Result<PathBuf> {
    let lib = match env::var_os("HIGHDIVE_MOONSHINE_LIB") {
        Some(lib) => PathBuf::from(lib),
        None => root()?.join(LIBRARY),
    };
    // Rebuilt with the system's separator: given a `/`, Windows does not search the library's own
    // folder, and loads the much older onnxruntime.dll in System32, which crashes.
    Ok(lib.components().collect())
}

/// Fetch and unpack the wheel for this machine. Returns the library path.
pub fn download(progress: &mut models::Progress) -> Result<PathBuf> {
    download_for(env::consts::OS, env::consts::ARCH, progress)
}

pub fn installed() -> bool {
    match env::var_os("HIGHDIVE_MOONSHINE_LIB") {
        Some(lib) => Path::new(&lib).is_file(),
        None => root().is_ok_and(|root| complete(&root)),
    }
}

/// The bytes of the download for this CPU; 0 when there is none.
pub fn size() -> u64 {
    platform(env::consts::OS, env::consts::ARCH)
        .and_then(|tag| models::wheel(tag).ok())
        .map_or(0, |w| w.size)
}

fn download_for(os: &str, arch: &str, progress: &mut models::Progress) -> Result<PathBuf> {
    let tag = platform(os, arch).ok_or_else(|| {
        format!("Moonshine publishes libraries for Linux x86_64 and aarch64 and Windows x86_64 only, not {os} {arch}")
    })?;
    let wheel = models::wheel(tag)?;
    let dir = root()?;
    // Outside the folder that is swapped, so a stopped download resumes and marks nothing.
    let file = dir.with_file_name(wheel.name);
    models::fetch_all(
        vec![models::Item {
            name: wheel.name.into(),
            url: wheel.url.into(),
            dest: file.clone(),
            sha256: wheel.sha256,
            size: wheel.size,
        }],
        progress,
    )?;
    install(&file, &dir)?;
    // The wheel is only the way in; the library is what runs.
    let _ = fs::remove_file(&file);
    Ok(dir.join(LIBRARY))
}

fn wanted(name: &str) -> bool {
    // The Windows wheel keeps both libraries beside each other. Each system's wheel has only its
    // own names.
    (matches!(
        name,
        "moonshine_voice/libmoonshine.so"
            | "moonshine_voice/moonshine.dll"
            | "moonshine_voice/onnxruntime.dll"
    ) || name.starts_with("moonshine_voice.libs/"))
        && !name.ends_with('/')
        && !name.contains("..")
        && !name.contains('\\')
}

/// A wanted member keeps its path.
fn member(name: &str) -> Option<&str> {
    wanted(name).then_some(name)
}

fn le16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn le32(b: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

/// Older versions unpacked in place and removed the wheel last: one still there means unfinished.
fn complete(root: &Path) -> bool {
    root.join(LIBRARY).is_file()
        && !fs::read_dir(root).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "whl"))
        })
}

/// Unpack beside `root` and swap the finished folder in, so a failure leaves the old one whole.
fn install(wheel: &Path, root: &Path) -> Result<()> {
    let part = root.with_extension("part");
    let _ = fs::remove_dir_all(&part);
    unpack(wheel, &part, member)?;
    if !part.join(LIBRARY).is_file() {
        return Err("the wheel has no Moonshine library".into());
    }
    let _ = fs::remove_dir_all(root);
    fs::rename(part, root)?;
    Ok(())
}

/// Extract members of a zip file (stored or deflated, no zip64) under `dest`. `keep` gives the
/// relative path a member goes to, or None to leave it.
pub(crate) fn unpack(
    zip: &Path,
    dest: &Path,
    keep: impl Fn(&str) -> Option<&str>,
) -> Result<usize> {
    let mut f = File::open(zip)?;
    let total = f.metadata()?.len();
    let tail = total.min(66_000);
    f.seek(SeekFrom::Start(total - tail))?;
    let mut end = vec![0; tail as usize];
    f.read_exact(&mut end)?;
    let at = end
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or("the archive is not a zip file")?;
    let (count, size, offset) = (
        le16(&end, at + 10),
        le32(&end, at + 12),
        le32(&end, at + 16),
    );
    let mut dir = vec![0; size as usize];
    f.seek(SeekFrom::Start(offset))?;
    f.read_exact(&mut dir)?;
    let (mut pos, mut written) = (0, 0);
    for _ in 0..count {
        if dir
            .get(pos..pos + 46)
            .is_none_or(|h| &h[..4] != b"PK\x01\x02")
        {
            return Err("damaged zip directory".into());
        }
        let (method, packed, unpacked) = (
            le16(&dir, pos + 10),
            le32(&dir, pos + 20),
            le32(&dir, pos + 24),
        );
        let (name_len, extra, comment) = (
            le16(&dir, pos + 28),
            le16(&dir, pos + 30),
            le16(&dir, pos + 32),
        );
        let local = le32(&dir, pos + 42);
        let name = String::from_utf8_lossy(&dir[pos + 46..pos + 46 + name_len]).into_owned();
        pos += 46 + name_len + extra + comment;
        let Some(to) = keep(&name) else {
            continue;
        };
        let mut head = [0; 30];
        f.seek(SeekFrom::Start(local))?;
        f.read_exact(&mut head)?;
        f.seek(SeekFrom::Current(
            (le16(&head, 26) + le16(&head, 28)) as i64,
        ))?;
        let mut data = Vec::new();
        (&mut f).take(packed).read_to_end(&mut data)?;
        let bytes = match method {
            0 => data,
            8 => {
                let mut out = Vec::with_capacity(unpacked as usize);
                // Bounded: a damaged member cannot expand past its declared size.
                flate2::read::DeflateDecoder::new(&data[..])
                    .take(unpacked + 1)
                    .read_to_end(&mut out)?;
                out
            }
            other => return Err(format!("{name}: unsupported zip method {other}").into()),
        };
        if bytes.len() as u64 != unpacked {
            return Err(format!("{name}: size differs from the zip directory").into());
        }
        let target = dest.join(to);
        fs::create_dir_all(target.parent().ok_or("member without a directory")?)?;
        let mut part = target.clone().into_os_string();
        part.push(".part");
        File::create(&part)?.write_all(&bytes)?;
        fs::rename(part, target)?;
        written += 1;
    }
    if written == 0 {
        return Err("the archive has nothing that is needed".into());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip with one stored and one deflated member, plus one the unpacker must ignore.
    fn zip(members: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut dir = Vec::new();
        for (name, data, deflate) in members {
            let packed = if *deflate {
                let mut enc =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            } else {
                data.to_vec()
            };
            let offset = out.len() as u32;
            let method: u16 = if *deflate { 8 } else { 0 };
            let mut local = b"PK\x03\x04".to_vec();
            local.extend([20, 0, 0, 0]);
            local.extend(method.to_le_bytes());
            local.extend([0; 8]);
            local.extend((packed.len() as u32).to_le_bytes());
            local.extend((data.len() as u32).to_le_bytes());
            local.extend((name.len() as u16).to_le_bytes());
            local.extend([0, 0]);
            out.extend(&local);
            out.extend(name.as_bytes());
            out.extend(&packed);
            let mut entry = b"PK\x01\x02".to_vec();
            entry.extend([20, 0, 20, 0, 0, 0]);
            entry.extend(method.to_le_bytes());
            entry.extend([0; 8]);
            entry.extend((packed.len() as u32).to_le_bytes());
            entry.extend((data.len() as u32).to_le_bytes());
            entry.extend((name.len() as u16).to_le_bytes());
            entry.extend([0; 12]);
            entry.extend(offset.to_le_bytes());
            entry.extend(name.as_bytes());
            dir.extend(entry);
        }
        let start = out.len() as u32;
        out.extend(&dir);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((members.len() as u16).to_le_bytes());
        out.extend((members.len() as u16).to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn a_wheel_yields_the_library_and_its_runtime_and_nothing_else() {
        let big: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
        let wheel = zip(&[
            ("moonshine_voice/__init__.py", b"print()", true),
            ("moonshine_voice/libmoonshine.so", &big, true),
            (
                "moonshine_voice.libs/libonnxruntime.so.1",
                b"runtime",
                false,
            ),
            ("moonshine_voice.libs/../escape", b"no", false),
            ("moonshine_voice.libs/", b"", false),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.whl");
        fs::write(&file, wheel).unwrap();
        assert_eq!(unpack(&file, dir.path(), member).unwrap(), 2);
        assert_eq!(
            fs::read(dir.path().join("moonshine_voice/libmoonshine.so")).unwrap(),
            big
        );
        assert_eq!(
            fs::read(dir.path().join("moonshine_voice.libs/libonnxruntime.so.1")).unwrap(),
            b"runtime"
        );
        assert!(!dir.path().join("moonshine_voice/__init__.py").exists());
        assert!(!dir.path().join("moonshine_voice.libs/../escape").exists());
        fs::write(&file, b"not a zip at all").unwrap();
        assert!(unpack(&file, dir.path(), member).is_err());
    }

    #[test]
    fn a_failed_update_leaves_the_install_and_a_half_unpacked_one_does_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let (root, file) = (dir.path().join("moonshine"), dir.path().join("w.whl"));
        let lib = root.join(LIBRARY);
        let good = |data: &[u8]| zip(&[(LIBRARY, data, false)]);
        fs::write(&file, good(b"old")).unwrap();
        install(&file, &root).unwrap();
        assert!(complete(&root));
        // The second member cannot be unpacked: nothing of the new wheel is taken.
        let mut broken = zip(&[
            (LIBRARY, b"new", false),
            (
                "moonshine_voice.libs/libonnxruntime.so.1",
                b"runtime",
                false,
            ),
        ]);
        let at = broken.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        broken[at + 10] = 99;
        fs::write(&file, broken).unwrap();
        assert!(install(&file, &root).is_err());
        assert_eq!(fs::read(&lib).unwrap(), b"old");
        assert!(complete(&root));
        // What an older version left when it stopped mid-way: the wheel is still beside the library.
        fs::write(root.join("w.whl"), b"").unwrap();
        assert!(!complete(&root));
        fs::write(&file, good(b"new")).unwrap();
        install(&file, &root).unwrap();
        assert_eq!(fs::read(&lib).unwrap(), b"new");
        assert!(complete(&root));
    }

    #[test]
    fn every_supported_cpu_has_a_pinned_wheel_and_others_get_a_clear_refusal() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
        ] {
            let tag = platform(os, arch).unwrap();
            let w = models::wheel(tag).unwrap();
            assert!(
                w.url.starts_with("https://files.pythonhosted.org/")
                    && w.name.ends_with(&format!("{tag}.whl"))
            );
            assert!(w.size > 1_000_000 && w.sha256.len() == 64);
        }
        let err = download_for("linux", "riscv64", &mut |_, _, _| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("riscv64") && err.contains("aarch64"), "{err}");
    }
}
