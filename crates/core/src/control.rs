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
    sync::broadcast,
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
    Subscribe {},
    Listen {},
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
    let events = Arc::new(VoiceBus {
        tx: broadcast::channel(16).0,
        sessions: Mutex::new(0),
    });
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
        tokio::spawn(handle(stream, history.clone(), events.clone()));
    }
}

async fn handle(
    mut stream: UnixStream,
    history: Arc<Mutex<History>>,
    events: Arc<VoiceBus>,
) -> io::Result<()> {
    let (reader, mut writer) = stream.split();
    let mut reader = BufReader::new(reader);
    loop {
        let line = timeout(Duration::from_secs(30), read_line(&mut reader)).await??;
        let timing;
        let reply = match serde_json::from_slice::<Request>(&line) {
            Ok(Request::Subscribe {}) => return events.forward(reader, writer).await,
            Ok(Request::Listen {}) => return events.receive(reader).await,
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
    read_line(&mut BufReader::new(stream)).await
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase", deny_unknown_fields)]
pub enum VoiceEvent {
    Listening,
    Heard {
        text: String,
        done: bool,
    },
    /// Nothing acted: ask the user to say it again. Empty text means audio was lost.
    Retry {
        text: String,
    },
    Idle,
}

struct VoiceBus {
    tx: broadcast::Sender<VoiceEvent>,
    sessions: Mutex<usize>,
}

impl VoiceBus {
    async fn forward(
        &self,
        mut reader: impl AsyncBufReadExt + Unpin,
        mut writer: impl AsyncWriteExt + Unpin,
    ) -> io::Result<()> {
        // Snapshot only listening state. Never replay a previous transcript.
        let (mut subscriber, active) = {
            let count = self.sessions.lock().unwrap();
            (self.tx.subscribe(), *count > 0)
        };
        writer.write_all(RUNNING.as_bytes()).await?;
        if active {
            writer.write_all(&VoiceEvent::Listening.frame()?).await?;
        }
        loop {
            tokio::select! {
                _ = reader.fill_buf() => return Ok(()),
                event = subscriber.recv() => {
                    let Ok(event) = event else { return Ok(()) };
                    timeout(Duration::from_secs(2), writer.write_all(&event.frame()?)).await??;
                }
            }
        }
    }

    async fn receive(&self, mut reader: impl AsyncBufReadExt + Unpin) -> io::Result<()> {
        {
            let mut count = self.sessions.lock().unwrap();
            *count += 1;
            if *count == 1 {
                let _ = self.tx.send(VoiceEvent::Listening);
            }
        }
        let result = self.read_results(&mut reader).await;
        let mut count = self.sessions.lock().unwrap();
        *count -= 1;
        if *count == 0 {
            let _ = self.tx.send(VoiceEvent::Idle);
        }
        result
    }

    async fn read_results(&self, reader: &mut (impl AsyncBufReadExt + Unpin)) -> io::Result<()> {
        // Silence between utterances has no deadline. Bound each frame once it starts.
        while !reader.fill_buf().await?.is_empty() {
            let line = timeout(Duration::from_secs(30), read_line(reader)).await??;
            let event = serde_json::from_slice(&line)?;
            if !matches!(event, VoiceEvent::Heard { .. } | VoiceEvent::Retry { .. }) {
                break;
            }
            let _ = self.tx.send(event);
        }
        Ok(())
    }
}

async fn read_line(reader: &mut (impl AsyncBufReadExt + Unpin)) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(4096).read_until(b'\n', &mut line).await?;
    if !line.ends_with(b"\n") {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

impl VoiceEvent {
    fn frame(&self) -> io::Result<Vec<u8>> {
        let mut line = serde_json::to_vec(self)?;
        line.push(b'\n');
        if line.len() > 4096 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(line)
    }
}

pub struct VoiceSession(std::os::unix::net::UnixStream);

impl VoiceSession {
    #[tokio::main(flavor = "current_thread")]
    pub async fn start() -> io::Result<Self> {
        let path = crate::daemon::runtime_dir()?.join("control.sock");
        let mut stream = timeout(Duration::from_secs(2), UnixStream::connect(path)).await??;
        check_uid(stream.peer_cred()?.uid())?;
        stream.write_all(b"{\"command\":\"listen\"}\n").await?;
        Ok(Self(stream.into_std()?))
    }

    pub fn heard(&mut self, text: String, done: bool) -> io::Result<()> {
        use std::io::Write;
        self.0.write_all(&VoiceEvent::Heard { text, done }.frame()?)
    }

    pub fn retry(&mut self, text: String) -> io::Result<()> {
        use std::io::Write;
        self.0.write_all(&VoiceEvent::Retry { text }.frame()?)
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn subscribe(mut emit: impl FnMut(VoiceEvent) -> bool) -> io::Result<()> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    let mut stream = UnixStream::connect(path).await?;
    check_uid(stream.peer_cred()?.uid())?;
    stream.write_all(b"{\"command\":\"subscribe\"}\n").await?;
    let mut reader = BufReader::new(stream);
    if read_line(&mut reader).await? != RUNNING.as_bytes() {
        return Err(io::Error::other("subscription rejected"));
    }
    while !reader.fill_buf().await?.is_empty() {
        if !emit(serde_json::from_slice(&read_line(&mut reader).await?)?) {
            break;
        }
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
    fn oversized_transcript_is_never_partially_sent() {
        let (sender, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        let err = VoiceSession(sender)
            .heard("x".repeat(4096), false)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(std::io::Read::read(&mut reader, &mut [0]).unwrap(), 0);
    }

    #[test]
    fn retry_frame_has_a_stable_shape() {
        let line = VoiceEvent::Retry {
            text: String::new(),
        }
        .frame()
        .unwrap();
        assert_eq!(line, b"{\"event\":\"retry\",\"text\":\"\"}\n");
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
