//! Only text crosses the pipe. Clipboard contents never become command arguments.
use crate::tools::MAX_TEXT;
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

async fn read(program: &str, args: &[&str]) -> io::Result<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut text = String::new();
    child
        .stdout
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .take(MAX_TEXT as u64 + 1)
        .read_to_string(&mut text)
        .await?;
    if text.len() > MAX_TEXT || !child.wait().await?.success() {
        return Err(io::Error::other("clipboard unavailable or too long"));
    }
    Ok(text)
}

pub async fn access(auth: Authorized) -> io::Result<String> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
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
fn password_manager_hints_block_even_plain_text() {
    assert!(check_types("TARGETS\nUTF8_STRING").is_ok());
    assert!(check_types("text/plain\nx-kde-passwordManagerHint").is_err());
    assert!(check_types("image/png").is_err());
}
