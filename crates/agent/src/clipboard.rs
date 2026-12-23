//! Only text crosses the pipe. Clipboard contents never become command arguments.
use highdive_core::action::{Authorized, Effect};
use std::{io, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

fn check_types(types: &str) -> io::Result<()> {
    let types = types.to_ascii_lowercase();
    if [
        "password",
        "sensitive",
        "secret",
        "x-kde-passwordmanagerhint",
        "x-keepass",
        "concealed",
    ]
    .iter()
    .any(|marker| types.contains(marker))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "sensitive clipboard",
        ));
    }
    if !types
        .lines()
        .any(|t| t.starts_with("text/plain") || t == "utf8_string")
    {
        return Err(io::Error::other("clipboard has no plain text"));
    }
    Ok(())
}

/// A long page is about this much text; the rest is cut, not refused.
const MAX_READ: usize = 16 * 1024;

/// The text, or its start when it is longer than `MAX_READ`, cut between two characters.
fn shown(mut bytes: Vec<u8>) -> String {
    if bytes.len() <= MAX_READ {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    bytes.truncate(MAX_READ);
    let whole = bytes.utf8_chunks().next().map_or("", |c| c.valid());
    format!("{whole}\n[Cut here: the clipboard holds more. Copy a smaller part to read the rest.]")
}

async fn read(program: &str, args: &[&str]) -> io::Result<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut text = Vec::new();
    child
        .stdout
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .take(MAX_READ as u64 + 1)
        .read_to_end(&mut text)
        .await?;
    // The program still has text to write when it was cut, so its exit says nothing then.
    if text.len() <= MAX_READ && !child.wait().await?.success() {
        return Err(io::Error::other("clipboard unavailable"));
    }
    Ok(shown(text))
}

pub async fn access(auth: Authorized) -> io::Result<String> {
    let wayland = highdive_core::DesktopSession::current().wayland;
    timeout(Duration::from_secs(2), async {
        match auth.into_action().effect {
            Effect::ClipboardRead => {
                if wayland {
                    check_types(&read("wl-paste", &["--list-types"]).await?)?;
                    read("wl-paste", &["--no-newline", "--type", "text"]).await
                } else {
                    check_types(
                        &read("xclip", &["-selection", "clipboard", "-o", "-t", "TARGETS"]).await?,
                    )?;
                    read(
                        "xclip",
                        &["-selection", "clipboard", "-o", "-t", "UTF8_STRING"],
                    )
                    .await
                }
            }
            Effect::ClipboardWrite(text) if !text.sensitive => {
                let mut cmd = if wayland {
                    Command::new("wl-copy")
                } else {
                    let mut cmd = Command::new("xclip");
                    cmd.args(["-selection", "clipboard", "-i"]);
                    cmd
                };
                let mut child = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .spawn()?;
                child
                    .stdin
                    .take()
                    .ok_or(io::ErrorKind::BrokenPipe)?
                    .write_all(text.text.as_bytes())
                    .await?;
                if !child.wait().await?.success() {
                    return Err(io::Error::other("clipboard unavailable"));
                }
                Ok("copied".into())
            }
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        }
    })
    .await
    .map_err(|_| io::ErrorKind::TimedOut)?
}

#[test]
fn long_text_is_cut_between_characters_not_refused() {
    assert_eq!(shown("خلدون".into()), "خلدون");
    // Two bytes a letter after one of one byte: the limit falls inside a letter.
    let long = shown(format!("a{}", "خ".repeat(MAX_READ)).into_bytes());
    assert!(long.starts_with("aخ") && long.contains("خ\n[Cut here"));
    assert!(!long.contains('\u{fffd}'));
}

#[test]
fn password_manager_hints_block_even_plain_text() {
    assert!(check_types("TARGETS\nUTF8_STRING").is_ok());
    assert!(check_types("text/plain\nx-kde-passwordManagerHint").is_err());
    assert!(check_types("image/png").is_err());
}
