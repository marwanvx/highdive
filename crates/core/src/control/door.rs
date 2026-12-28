//! The door a live model uses: `do` steps with no model, a task whose words are data, and the
//! filtered view. It can ask and be told, and nothing else: it never answers an approval.
use super::{Request, VoiceBus, ipc, read_line};
use crate::task::{Ended, Job, JobKind, TaskEvent};
use serde_json::Value;
use std::{
    io,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{mpsc, oneshot},
    time::timeout,
};

/// What the bar and the task line call an `act`.
pub(super) const ACT: &str = "Live action";
pub(super) const BUSY_ACT: &str = "{\"event\":\"end\",\"kind\":\"failed\",\"text\":\"A task is running: stop it or wait for it.\",\"success\":false}\n";
/// "One to a few": a longer plan is a task for the chosen AI.
const MAX_STEPS: usize = 5;
/// No step that reads or writes the clipboard, draws or takes notes.
const OPS: [&str; 11] = [
    "click", "hover", "type", "key", "scroll", "set", "open", "focus", "wait", "media", "volume",
];
const MAX_PICTURE: usize = 4 << 20;

/// The `do` arguments for these steps. The worker checks them against the `do` schema as it does a
/// model's; this only narrows what a live model may send.
pub(super) fn check(steps: &[Value]) -> Result<String, String> {
    if !(1..=MAX_STEPS).contains(&steps.len()) {
        return Err(format!("1 to {MAX_STEPS} steps"));
    }
    for step in steps {
        let step = step.as_object().ok_or("each step is an object")?;
        let op = step.get("op").and_then(Value::as_str).unwrap_or_default();
        if !OPS.contains(&op) {
            return Err(format!("each step needs op, one of {OPS:?}"));
        }
        // The model saw an older picture than the one the steps would land on.
        let point = ["at", "x", "y", "from", "to", "path"];
        // "path" is also a file to open.
        if point
            .iter()
            .any(|key| step.contains_key(*key) && !(op == "open" && *key == "path"))
        {
            return Err("aim by a control's name, not at a point".into());
        }
    }
    Ok(serde_json::json!({ "steps": steps }).to_string())
}

pub(super) fn refused(why: &str) -> String {
    let end = TaskEvent::End(failed(why));
    serde_json::to_string(&end).unwrap_or_default() + "\n"
}

fn failed(text: &str) -> Ended {
    Ended {
        kind: crate::task::EndKind::Failed,
        text: text.into(),
        success: false,
    }
}

pub(super) async fn write_picture(
    writer: &mut (impl AsyncWrite + Unpin),
    jpeg: Option<&[u8]>,
) -> io::Result<()> {
    let jpeg = jpeg.filter(|j| j.len() <= MAX_PICTURE).unwrap_or_default();
    let head = format!("{{\"picture\":{}}}\n", jpeg.len());
    timeout(Duration::from_secs(5), async {
        writer.write_all(head.as_bytes()).await?;
        writer.write_all(jpeg).await
    })
    .await?
}

impl VoiceBus {
    /// Add the live model's words to the running task; false when it takes none, so they queue.
    pub(super) fn correct(&self, text: &str) -> bool {
        let taken = self.supervisor.steer(text);
        if taken {
            let _ = self.tx.send(super::VoiceEvent::Status {
                state: "steer".into(),
                text: crate::task::clip(text),
            });
        }
        taken
    }

    /// The view, taken at most once a second and else the last one again: the video of a shared
    /// screen must not leave the model's look with nothing.
    pub(super) async fn view(&self, jobs: &mpsc::UnboundedSender<Job>) -> Option<Arc<Vec<u8>>> {
        // Held while the picture is taken, so a second asker gets it instead of the one before.
        let mut last = self.viewed.lock().await;
        if last.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return self.supervisor.view();
        }
        *last = Some(Instant::now());
        self.supervisor.want_view();
        // A running task publishes what it sees; an idle worker is asked for one view.
        if self.running.load(Ordering::SeqCst) == 0
            && let Ok(_foreground) = self.foreground.try_lock()
        {
            let (events, mut lines) = mpsc::unbounded_channel();
            let (_answer, answers) = mpsc::unbounded_channel();
            let (_cancel, cancelled) = oneshot::channel();
            let job = Job {
                request: String::new(),
                recording: None,
                kind: JobKind::View,
                events,
                answers,
                cancel: cancelled,
                stops: self.supervisor.stops(),
            };
            jobs.send(job).ok()?;
            let ended = async {
                while let Some(event) = lines.recv().await {
                    if let TaskEvent::End(end) = event {
                        return end.success;
                    }
                }
                false
            };
            if !timeout(Duration::from_secs(10), ended).await.ok()? {
                return None;
            }
        }
        self.supervisor.view()
    }
}

/// Send one request and pass on every line until the end. Dropping the call hangs up, which
/// cancels the task.
async fn run_at(
    path: &Path,
    request: Request,
    mut on_event: impl FnMut(&TaskEvent),
) -> io::Result<Ended> {
    let mut stream = ipc::connect(path).await?;
    let mut line = serde_json::to_vec(&request)?;
    line.push(b'\n');
    if line.len() > crate::task::MAX_REQUEST_FRAME {
        return Ok(failed("That is too long."));
    }
    stream.write_all(&line).await?;
    let mut reader = BufReader::new(stream);
    loop {
        let event: TaskEvent = serde_json::from_slice(&read_line(&mut reader).await?)?;
        on_event(&event);
        if let TaskEvent::End(ended) = event {
            return Ok(ended);
        }
    }
}

/// Run `do` steps with no model.
pub async fn act_at(
    path: &Path,
    steps: Vec<Value>,
    on_event: impl FnMut(&TaskEvent),
) -> io::Result<Ended> {
    run_at(path, Request::Do { steps }, on_event).await
}

/// Hand a request to the chosen provider, or add it to the running task.
pub async fn task_at(
    path: &Path,
    request: &str,
    on_event: impl FnMut(&TaskEvent),
) -> io::Result<Ended> {
    super::fits(request)?;
    let request = request.to_owned();
    run_at(path, Request::Live { request }, on_event).await
}

/// The running daemon's socket.
pub fn control_path() -> io::Result<std::path::PathBuf> {
    Ok(crate::daemon::runtime_dir()?.join("control.sock"))
}

/// What a client compares to learn that Stop was pressed since it last asked.
pub async fn context_at(path: &Path) -> io::Result<super::InputContext> {
    let reply = timeout(
        Duration::from_millis(500),
        super::exchange(path, Request::Context {}),
    );
    Ok(serde_json::from_slice(&reply.await??)?)
}

/// The filtered view of the focused window as JPEG, or None: not now, or none to be had.
pub async fn picture_at(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut stream = ipc::connect(path).await?;
    let mut line = serde_json::to_vec(&Request::View {})?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut reader = BufReader::new(stream);
    let head: Value = serde_json::from_slice(&read_line(&mut reader).await?)?;
    let bytes = head["picture"].as_u64().unwrap_or(0) as usize;
    if bytes == 0 || bytes > MAX_PICTURE {
        return Ok(None);
    }
    let mut jpeg = vec![0; bytes];
    timeout(Duration::from_secs(5), reader.read_exact(&mut jpeg)).await??;
    Ok(Some(jpeg))
}
