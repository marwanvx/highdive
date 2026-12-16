use crate::timeline::Timeline;
use rustix::process::geteuid;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use std::{fs, io, os::unix::fs::FileTypeExt, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};

#[derive(Default)]
struct History(VecDeque<Timeline>);

impl History {
    fn record(&mut self, timeline: Timeline) {
        if self.0.len() == 100 {
            self.0.pop_front();
        }
        self.0.push_back(timeline);
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Status {},
    Timing {},
    Record { timeline: Timeline },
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
    let history = Arc::new(Mutex::new(History::default()));
    loop {
        let (stream, _) = listener.accept().await?;
        if stream
            .peer_cred()
            .and_then(|cred| check_uid(cred.uid()))
            .is_err()
        {
            continue;
        }
        tokio::spawn(handle(stream, history.clone()));
    }
}

async fn handle(mut stream: UnixStream, history: Arc<Mutex<History>>) -> io::Result<()> {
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
        let timing;
        let reply = match serde_json::from_slice::<Request>(&line) {
            Ok(Request::Status {}) => RUNNING,
            Ok(Request::Timing {}) => {
                let latest = history.lock().unwrap().0.back().cloned();
                timing = serde_json::to_string(&serde_json::json!({"timeline": latest}))? + "\n";
                &timing
            }
            Ok(Request::Record { timeline }) if timeline.valid() => {
                history.lock().unwrap().record(timeline);
                RECORDED
            }
            _ => "{\"error\":\"invalid request\"}\n",
        };
        writer.write_all(reply.as_bytes()).await?;
    }
}

const RUNNING: &str = "{\"status\":\"running\"}\n";

const RECORDED: &str = "{\"recorded\":true}\n";

async fn exchange(path: &Path, request: Request) -> io::Result<Vec<u8>> {
    let mut stream = UnixStream::connect(path).await?;
    check_uid(stream.peer_cred()?.uid())?;
    let mut line = serde_json::to_vec(&request)?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut reply = Vec::new();
    BufReader::new(stream.take(4096))
        .read_until(b'\n', &mut reply)
        .await?;
    if !reply.ends_with(b"\n") {
        return Err(io::Error::other("incomplete control reply"));
    }
    Ok(reply)
}

pub(crate) async fn probe(path: &Path) -> io::Result<()> {
    if exchange(path, Request::Status {}).await? != RUNNING.as_bytes() {
        return Err(io::Error::other("unexpected status reply"));
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn query(request: Request) -> io::Result<Vec<u8>> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    timeout(Duration::from_secs(2), exchange(&path, request)).await?
}

pub fn publish(timeline: Timeline) -> io::Result<()> {
    if query(Request::Record { timeline })? != RECORDED.as_bytes() {
        return Err(io::Error::other("timing rejected"));
    }
    Ok(())
}

pub fn timing() -> io::Result<()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reply {
        timeline: Option<Timeline>,
    }
    let reply: Reply = serde_json::from_slice(&query(Request::Timing {})?)?;
    let Some(timeline) = reply.timeline else {
        println!("No requests recorded");
        return Ok(());
    };
    if !timeline.valid() {
        return Err(io::Error::other("invalid timeline"));
    }
    for (stage, delta, elapsed) in timeline.stages() {
        println!(
            "{} {:.6} ms (+{:.6} ms)",
            stage.name(),
            elapsed.as_secs_f64() * 1000.,
            delta.as_secs_f64() * 1000.
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_only_latest_hundred() {
        let mut history = History::default();
        for _ in 0..101 {
            history.record(crate::timeline::RequestTimer::new(std::time::Instant::now()).finish());
        }
        assert_eq!(history.0.len(), 100);
    }

    #[test]
    fn refuses_different_uid() {
        let other = geteuid().as_raw() ^ 1;
        assert_eq!(
            check_uid(other).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
