use rustix::process::geteuid;
use serde::Deserialize;
use std::{fs, io, os::unix::fs::FileTypeExt, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Status {},
}

pub(crate) fn bind(path: &Path) -> io::Result<UnixListener> {
    // The session lock excludes another live daemon during crash recovery.
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_socket())
    {
        fs::remove_file(path)?;
    }
    UnixListener::bind(path)
}

fn check_uid(peer: u32) -> io::Result<()> {
    if peer == geteuid().as_raw() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

pub(crate) async fn serve(listener: UnixListener) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        if stream
            .peer_cred()
            .and_then(|cred| check_uid(cred.uid()))
            .is_err()
        {
            continue;
        }
        tokio::spawn(handle(stream));
    }
}

async fn handle(mut stream: UnixStream) -> io::Result<()> {
    let (reader, mut writer) = stream.split();
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut frame = (&mut reader).take(4096);
        timeout(Duration::from_secs(30), frame.read_until(b'\n', &mut line)).await??;
        if !line.ends_with(b"\n") {
            return Ok(());
        }
        let reply = match serde_json::from_slice::<Request>(&line) {
            Ok(Request::Status {}) => RUNNING,
            Err(_) => "{\"error\":\"invalid request\"}\n",
        };
        writer.write_all(reply.as_bytes()).await?;
    }
}

const RUNNING: &str = "{\"status\":\"running\"}\n";

pub(crate) async fn probe(path: &Path) -> io::Result<()> {
    let mut stream = UnixStream::connect(path).await?;
    check_uid(stream.peer_cred()?.uid())?;
    stream.write_all(b"{\"command\":\"status\"}\n").await?;
    let mut reply = Vec::new();
    BufReader::new(stream.take(4096))
        .read_until(b'\n', &mut reply)
        .await?;
    if reply != RUNNING.as_bytes() {
        return Err(io::Error::other("unexpected status reply"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_different_uid() {
        let other = geteuid().as_raw() ^ 1;
        assert_eq!(
            check_uid(other).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
