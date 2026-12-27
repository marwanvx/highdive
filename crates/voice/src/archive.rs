//! Unpacking the archives the speech engines come in. Only plain files and links inside one folder
//! are written, and a finished folder is swapped in whole, so a broken unpack is never picked up.
use crate::Result;
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path},
};

/// Unpack a `.zip` or `.tar.gz` beside `dir` and move it into place when one of `programs` is in
/// it. `zip` gives where a zip member goes (None: nowhere); `skip` names what a tar leaves out.
pub(crate) fn install(
    archive: &Path,
    dir: &Path,
    programs: &[&str],
    zip: fn(&str) -> Option<&str>,
    skip: fn(&str) -> bool,
) -> Result<()> {
    let part = dir.with_extension("part");
    let _ = fs::remove_dir_all(&part);
    fs::create_dir_all(&part)?;
    if archive.extension().is_some_and(|x| x == "zip") {
        unpack_zip(archive, &part, zip)?;
    } else {
        unpack_tar(
            flate2::read::GzDecoder::new(File::open(archive)?),
            &part,
            skip,
        )?;
    }
    if !programs.iter().any(|p| part.join(p).is_file()) {
        return Err(format!("the archive has no {}", programs.join(" or ")).into());
    }
    let _ = fs::remove_dir_all(dir);
    fs::rename(part, dir)?;
    Ok(())
}

/// A tar of one folder of files and links between them, unpacked into `dest` without the folder.
/// Anything that could land or point elsewhere is an error. `skip` names, without the folder, what
/// is left out: its top folders may hold anything, since none of it is written.
fn unpack_tar(mut tar: impl Read, dest: &Path, skip: fn(&str) -> bool) -> Result<()> {
    let text = |field: &[u8]| -> Result<String> {
        let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
        Ok(std::str::from_utf8(&field[..end])?.to_owned())
    };
    let plain = |path: &str| {
        Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    };
    loop {
        let mut head = [0; 512];
        tar.read_exact(&mut head)?;
        if head.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let size = u64::from_str_radix(text(&head[124..136])?.trim(), 8)?;
        let mut data = (&mut tar).take(size.next_multiple_of(512));
        let name = text(&head[..100])?;
        // ustar puts the front of a long path here; GNU tar leaves it empty.
        let prefix = text(&head[345..500])?;
        let kind = head[156];
        let unsafe_member = || format!("unsafe member in the archive: {name}");
        if !prefix.is_empty() || !plain(&name) {
            return Err(unsafe_member().into());
        }
        let mut parts = Path::new(&name).components().skip(1);
        let (file, deeper) = (parts.next(), parts.next());
        let skipped = file.is_some_and(|f| f.as_os_str().to_str().is_some_and(skip));
        match (kind, file) {
            _ if skipped => {}
            (b'5', None) | (b'g', _) => {}
            (b'0' | 0, Some(file)) if deeper.is_none() => {
                let mode = u32::from_str_radix(text(&head[100..108])?.trim(), 8)?;
                let mut options = File::options();
                options.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(
                    &mut options,
                    if mode & 0o111 == 0 { 0o644 } else { 0o755 },
                );
                // Windows has no such permission.
                #[cfg(not(unix))]
                let _ = mode;
                let mut out = options.open(dest.join(file))?;
                if io::copy(&mut (&mut data).take(size), &mut out)? != size {
                    return Err("the archive is cut short".into());
                }
            }
            #[cfg(unix)]
            (b'2', Some(file)) if deeper.is_none() => {
                let target = text(&head[157..257])?;
                if target.contains('/') || !plain(&target) || target.is_empty() {
                    return Err(unsafe_member().into());
                }
                std::os::unix::fs::symlink(target, dest.join(file))?;
            }
            _ => return Err(unsafe_member().into()),
        }
        io::copy(&mut data, &mut io::sink())?;
    }
}

fn le16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn le32(b: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

/// Extract members of a zip file (stored or deflated, no zip64) under `dest`. `keep` gives the
/// relative path a member goes to, or None to leave it.
fn unpack_zip(zip: &Path, dest: &Path, keep: impl Fn(&str) -> Option<&str>) -> Result<usize> {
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
    use std::path::PathBuf;

    const PROGRAMS: &[&str] = &["whisper-cli", "whisper-cli.exe"];

    fn keep(name: &str) -> Option<&str> {
        name.strip_prefix("Release/")
            .filter(|file| !file.contains(['/', '\\']) && !file.is_empty())
    }

    /// A zip of these members, deflated where the flag says so, else stored.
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
    fn a_zip_yields_only_what_is_wanted_and_a_broken_one_keeps_the_old_install() {
        let dir = tempfile::tempdir().unwrap();
        let (to, file) = (dir.path().join("installed"), dir.path().join("w.zip"));
        let big: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(
            &file,
            zip(&[
                ("Release/whisper-cli", &big, true),
                ("Release/ggml.dll", b"library", false),
                ("Release/../escape", b"no", false),
                ("readme.txt", b"no", false),
            ]),
        )
        .unwrap();
        install(&file, &to, PROGRAMS, keep, |_| false).unwrap();
        assert_eq!(fs::read(to.join("whisper-cli")).unwrap(), big);
        assert_eq!(fs::read(to.join("ggml.dll")).unwrap(), b"library");
        assert!(!dir.path().join("escape").exists() && !to.join("readme.txt").exists());
        let mut broken = zip(&[("Release/whisper-cli", b"new", false)]);
        let at = broken.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        broken[at + 10] = 99;
        fs::write(&file, broken).unwrap();
        assert!(install(&file, &to, PROGRAMS, keep, |_| false).is_err());
        fs::write(&file, b"not a zip at all").unwrap();
        assert!(install(&file, &to, PROGRAMS, keep, |_| false).is_err());
        assert_eq!(fs::read(to.join("whisper-cli")).unwrap(), big);
    }

    #[test]
    fn what_is_skipped_may_be_deep_and_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = archive(
            dir.path(),
            &[
                member("t/", b'5', "", b""),
                member("t/licenses/", b'5', "", b""),
                member("t/licenses/ggml/LICENSE", b'0', "", b"MIT"),
                member("t/libggml-vulkan.so", b'0', "", &[1; 700]),
                member("t/whisper-cli", b'0', "", b"program"),
            ],
        );
        let to = dir.path().join("installed");
        install(&file, &to, PROGRAMS, keep, |name| {
            name == "licenses" || name.contains("vulkan")
        })
        .unwrap();
        assert_eq!(fs::read(to.join("whisper-cli")).unwrap(), b"program");
        assert!(!to.join("licenses").exists() && !to.join("libggml-vulkan.so").exists());
    }

    fn member(name: &str, kind: u8, link: &str, data: &[u8]) -> Vec<u8> {
        let mut head = vec![0; 512];
        let put =
            |head: &mut Vec<u8>, at: usize, v: &[u8]| head[at..at + v.len()].copy_from_slice(v);
        put(&mut head, 0, name.as_bytes());
        put(&mut head, 100, b"0000755\0");
        put(&mut head, 124, format!("{:011o}\0", data.len()).as_bytes());
        head[156] = kind;
        put(&mut head, 157, link.as_bytes());
        head.extend(data);
        head.resize(512 + data.len().next_multiple_of(512), 0);
        head
    }

    fn archive(dir: &Path, members: &[Vec<u8>]) -> PathBuf {
        let file = dir.join("a.tar.gz");
        let mut out = flate2::write::GzEncoder::new(
            File::create(&file).unwrap(),
            flate2::Compression::fast(),
        );
        for m in members {
            out.write_all(m).unwrap();
        }
        out.write_all(&[0; 1024]).unwrap();
        out.finish().unwrap();
        file
    }

    #[test]
    #[cfg_attr(
        not(target_os = "linux"),
        ignore = "the Linux release has symbolic links"
    )]
    fn a_release_installs_flat_with_its_links() {
        let dir = tempfile::tempdir().unwrap();
        let program = vec![7; 1000];
        let file = archive(
            dir.path(),
            &[
                member("w/", b'5', "", b""),
                member("w/lib.so.1", b'0', "", b"library"),
                member("w/lib.so", b'2', "lib.so.1", b""),
                member("w/whisper-cli", b'0', "", &program),
            ],
        );
        let to = dir.path().join("installed");
        install(&file, &to, PROGRAMS, keep, |_| false).unwrap();
        assert_eq!(fs::read(to.join("whisper-cli")).unwrap(), program);
        assert_eq!(fs::read(to.join("lib.so")).unwrap(), b"library");
    }

    #[test]
    fn nothing_leaves_the_folder() {
        for bad in [
            vec![member("w/../escape", b'0', "", b"no")],
            vec![member("../escape", b'0', "", b"no")],
            vec![member("/tmp/escape", b'0', "", b"no")],
            vec![member("w/deep/file", b'0', "", b"no")],
            vec![member("w/link", b'2', "../escape", b"")],
            vec![member("w/link", b'2', "/etc/passwd", b"")],
            vec![member("w/link", b'2', "..", b"")],
            vec![member("w/hard", b'1', "lib", b"")],
            // Writing through a link that is already there.
            vec![
                member("w/a", b'2', "b", b""),
                member("w/a", b'0', "", b"no"),
            ],
            vec![member("w/no-program", b'0', "", b"x")],
        ] {
            let dir = tempfile::tempdir().unwrap();
            let file = archive(dir.path(), &bad);
            let to = dir.path().join("sub/installed");
            assert!(install(&file, &to, PROGRAMS, keep, |_| false).is_err());
            assert!(!to.exists() && !dir.path().join("sub/escape").exists());
        }
    }
}
