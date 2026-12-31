//! The door a live model uses: tool calls with no model of ours, a task whose words are data, and
//! the filtered view. It can ask and be told, and nothing else: it never answers an approval.
use super::{Request, VoiceBus, ipc, read_bounded_line};
use crate::task::{Ended, Job, JobKind, TaskEvent, ToolCall};
use serde_json::{Value, json};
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

/// What the bar and the task line call a live model's step.
pub(super) const ACT: &str = "Live action";
pub(super) const BUSY_ACT: &str = "{\"event\":\"end\",\"kind\":\"failed\",\"text\":\"A task is running: stop it or wait for it.\",\"success\":false}\n";
/// What a live model may call. The rest of the catalogue plans, asks or ends a task, which it does
/// in its own words.
const TOOLS: [&str; 5] = ["do", "script", "elements", "read_text", "memory"];
const MAX_PICTURE: usize = 4 << 20;
/// A result may be a page of text, all of it escaped.
const MAX_ANSWER: u64 = 64 << 10;

/// The worker checks the arguments against the tool's schema as it does any model's. `view` is the
/// picture that positions are on.
pub(super) fn check(name: String, args: Value, view: Option<u64>) -> Result<ToolCall, String> {
    if !TOOLS.contains(&name.as_str()) {
        return Err("There is no such tool.".into());
    }
    Ok(ToolCall { name, args, view })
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
    picture: Option<(u64, Arc<Vec<u8>>)>,
    (apps, controls): (String, (Option<u64>, Vec<String>)),
) -> io::Result<()> {
    let (view, jpeg) = picture.unwrap_or_default();
    let jpeg = if jpeg.len() <= MAX_PICTURE {
        &jpeg[..]
    } else {
        &[]
    };
    let head = json!({"picture": jpeg.len(), "view": view, "apps": apps, "controls": controls});
    let head = format!("{head}\n");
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

    /// The view and its number, taken at most once a second and else the last one again. `fresh`
    /// is for the screen after an action: it takes one now and gives nothing older.
    pub(super) async fn view(
        &self,
        jobs: &mpsc::UnboundedSender<Job>,
        fresh: bool,
    ) -> Option<(u64, Arc<Vec<u8>>)> {
        // Held while the picture is taken, so a second asker gets it instead of the one before.
        let mut last = self.viewed.lock().await;
        if !fresh && last.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return self.supervisor.view();
        }
        *last = Some(Instant::now());
        self.supervisor.want_view();
        let before = self.supervisor.views();
        // A running task publishes what it sees; an idle worker is asked for one view. The action
        // just answered may still hold the foreground for a moment.
        let idle = self.running.load(Ordering::SeqCst) == 0;
        let foreground = match idle {
            true if fresh => timeout(Duration::from_secs(2), self.foreground.lock())
                .await
                .ok(),
            true => self.foreground.try_lock().ok(),
            false => None,
        };
        if foreground.is_some() {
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
        let view = self.supervisor.view();
        view.filter(|(number, _)| !fresh || *number > before)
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
        let event: TaskEvent =
            serde_json::from_slice(&read_bounded_line(&mut reader, MAX_ANSWER).await?)?;
        on_event(&event);
        if let TaskEvent::End(ended) = event {
            return Ok(ended);
        }
    }
}

/// Run one tool call with no model. `view` is the number of the picture the model last got.
pub async fn tool_at(
    path: &Path,
    name: String,
    args: Value,
    view: Option<u64>,
    on_event: impl FnMut(&TaskEvent),
) -> io::Result<Ended> {
    run_at(path, Request::Tool { name, args, view }, on_event).await
}

/// Hand a request to the provider's usual model, or add it to the running task.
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

/// A view's number, its JPEG, the open apps, and its controls by name with their window.
pub type Picture = (u64, Vec<u8>, String, (Option<u64>, Vec<String>));

/// The filtered view of the focused window as JPEG, or None: not now, or none to be had. `fresh` asks for one taken
/// after this call.
pub async fn picture_at(path: &Path, fresh: bool) -> io::Result<Option<Picture>> {
    let mut stream = ipc::connect(path).await?;
    let mut line = serde_json::to_vec(&Request::View { fresh })?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut reader = BufReader::new(stream);
    let mut head: Value =
        serde_json::from_slice(&read_bounded_line(&mut reader, MAX_ANSWER).await?)?;
    let bytes = head["picture"].as_u64().unwrap_or(0) as usize;
    if bytes == 0 || bytes > MAX_PICTURE {
        return Ok(None);
    }
    let mut jpeg = vec![0; bytes];
    timeout(Duration::from_secs(5), reader.read_exact(&mut jpeg)).await??;
    let named = |key: &str| head[key].as_str().unwrap_or_default().to_owned();
    let view = head["view"].as_u64().unwrap_or(0);
    let apps = named("apps");
    let controls = serde_json::from_value(head["controls"].take()).unwrap_or_default();
    Ok(Some((view, jpeg, apps, controls)))
}
