use crate::{
    commands::Reflex,
    debuglog::{Entry, Id},
    ipc,
    recording::{MAX_WAV, Recording, VOICE_REQUEST},
    supervisor::Supervisor,
    task::{
        Answer, Ended, Job, JobKind, MAX_REQUEST_CHARS, MAX_REQUEST_FRAME, Phase, TaskEvent, clip,
    },
    timeline::Timeline,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

mod door;
pub use door::{context_at, control_path, picture_at, task_at, tool_at};

use std::{io, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{broadcast, mpsc, oneshot},
    time::timeout,
};

#[derive(Default)]
struct History(Option<Timeline>, Trace);

// Only the timing response can exceed the normal 4 KiB frame. No task text or arguments.
const TRACE_LIMIT: usize = 1024;
const TIMING_BYTES: u64 = 256 * 1024;

#[derive(Default, Serialize, Deserialize)]
struct Trace {
    task: u64,
    round: u32,
    #[serde(default)]
    dropped: usize,
    marks: VecDeque<(u64, u32, String)>,
    /// The running call's errors can quote what it read, so they are not logged.
    #[serde(skip)]
    reads: bool,
}

/// Why something failed, without content: our own or the provider's words, minus quoted text (labels,
/// titles, typed text), paths, addresses, anything not ASCII and all lines but the first.
fn cause(text: &str) -> String {
    let (mut out, mut quoted) = (String::new(), false);
    let mut chars = text.lines().next().unwrap_or_default().chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '"' => {
                quoted = !quoted;
                out.push(' ');
            }
            _ if !quoted => out.push(c),
            _ => {}
        }
    }
    let words: Vec<_> = out
        .split_whitespace()
        .filter(|w| w.is_ascii() && !w.contains(['/', '@', '=']))
        .collect();
    let mut words = words.join(" ");
    words.truncate(120);
    words
}

impl Trace {
    fn start(&mut self) {
        self.task += 1;
        self.round = 0;
        self.marks.clear();
        self.dropped = 0;
        self.mark("start", Duration::ZERO);
    }

    fn mark(&mut self, label: impl Into<String>, elapsed: Duration) {
        let label = label.into();
        if self.marks.len() >= TRACE_LIMIT {
            self.dropped += 1;
            self.marks.pop_front();
        }
        let ms = elapsed.as_millis() as u64;
        crate::note!(
            "task={} round={} elapsed_ms={ms} phase={label}",
            self.task,
            self.round
        );
        self.marks.push_back((ms, self.round, label));
    }

    fn event(&mut self, event: &TaskEvent, elapsed: Duration) {
        let label = match event {
            TaskEvent::Progress { phase } => match phase {
                Phase::Round => {
                    self.round += 1;
                    "prepare"
                }
                Phase::Wait => "wait_for_change",
                Phase::Reply(reply) => return self.mark(reply.to_string(), elapsed),
                // The rest are logged under their wire names.
                phase => match serde_json::to_value(phase) {
                    Ok(serde_json::Value::String(name)) => return self.mark(name, elapsed),
                    _ => return,
                },
            },
            TaskEvent::Call { text } => {
                let name = crate::debuglog::action(text);
                self.reads = matches!(name, "script" | "read_text" | "clipboard_read" | "tool");
                name
            }
            TaskEvent::Result { ok: true, .. } => "tool_ok",
            TaskEvent::Result { .. } if self.reads => "tool_error",
            TaskEvent::Result { text, .. } => {
                return self.mark(format!("tool_error {}", cause(text)), elapsed);
            }
            TaskEvent::Risky { .. } => "risk_notice",
            TaskEvent::Answer { .. } => "answer",
            TaskEvent::Waiting { .. } => "waiting",
            TaskEvent::Approve { .. } => "approval",
            TaskEvent::Annotate { .. } | TaskEvent::Pointer { .. } => return,
            TaskEvent::End(e) => match e.kind {
                crate::task::EndKind::Partial => "partial",
                crate::task::EndKind::Stopped => "stopped",
                crate::task::EndKind::Paused => "paused",
                crate::task::EndKind::Asked => "question",
                crate::task::EndKind::Refused => "refused",
                crate::task::EndKind::Failed => {
                    return self.mark(format!("runtime_failed {}", cause(&e.text)), elapsed);
                }
                crate::task::EndKind::Said if !e.succeeded() => "empty_reply",
                _ if e.succeeded() => "complete",
                _ => "failed",
            },
        };
        self.mark(label, elapsed);
    }
}

impl History {
    fn record(&mut self, timeline: Timeline) {
        self.0 = Some(timeline);
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Context {},
    Subscribe {},
    Listen {},
    Status {},
    Timing {},
    Capture {},
    /// A live model's tool call, which the daemon runs with no model of its own (see `door`).
    Tool {
        name: String,
        args: serde_json::Value,
        /// The picture that positions in it are on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<u64>,
    },
    /// What GPT-Live hands over: as `ask`, but its words are never read as a stop or an answer.
    Live {
        request: String,
    },
    /// The filtered view of the focused window as JPEG, at most once a second unless `fresh`.
    View {
        #[serde(default)]
        fresh: bool,
    },
    Record {
        timeline: Timeline,
    },
    /// Run one agent task. The daemon streams `TaskEvent` lines until `end`.
    Ask {
        request: String,
    },
    /// The answer to the prompt with this `id`: from the client that asked or from the bar. Only the
    /// prompt that is open is answered, and only once.
    Approve {
        id: u64,
        yes: bool,
    },
    /// Stop the running task now: the spoken reflex, the bar's button, the start shortcut pressed
    /// again and the stop hotkey all send this. It touches the supervisor and nothing else.
    Stop {},
    Pause {},
    Composing {
        open: bool,
    },
    /// Text the user typed in the bar. It is routed as a spoken utterance is: stop, cancel and pause
    /// halt, yes and no answer the prompt that is open, anything else is a request for the agent
    /// (and streams `TaskEvent` lines like `Ask`).
    Say {
        #[serde(default, skip_serializing_if = "InputContext::is_empty")]
        context: InputContext,
        text: String,
    },
    /// A spoken request with no transcript: this many bytes of WAV follow the line (see
    /// [`Recording`]). It is routed as typed text is, except that no word in it is read here, so it
    /// is never a stop, a yes or a no.
    Voice {
        #[serde(default, skip_serializing_if = "InputContext::is_empty")]
        context: InputContext,
        bytes: usize,
    },
    /// Open a window of the bar: the settings page, or the text box from idle (the type shortcut,
    /// `highdive type`, `highdive settings`). Nothing happens unless the bar is running.
    Open {
        page: Page,
    },
    /// From a Highdive just started as administrator: one with normal rights ends and leaves it its
    /// place.
    #[cfg(windows)]
    Replace {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    Settings,
    Text,
}

pub(crate) async fn serve(
    mut listener: ipc::Listener,
    jobs: mpsc::UnboundedSender<Job>,
    supervisor: Supervisor,
    speak: Option<crate::daemon::Speak>,
) -> io::Result<()> {
    let tx = broadcast::channel(64).0;
    let speech = speak.map(|f| Speech::start(f, tx.clone(), supervisor.clone()));
    let events = Arc::new(VoiceBus {
        tx,
        sessions: Mutex::new(0),
        supervisor,
        running: AtomicUsize::new(0),
        foreground: tokio::sync::Mutex::new(()),
        prompt: Mutex::new(None),
        click_only: AtomicBool::new(false),
        viewed: tokio::sync::Mutex::new(None),
        paused: AtomicBool::new(false),
        replaced: tokio::sync::Notify::new(),
        speech,
    });
    let history = Arc::new(Mutex::new(History::default()));
    loop {
        let (stream, pid) = tokio::select! {
            client = listener.accept() => client?,
            () = events.replaced.notified() => return Ok(()),
        };
        let client = pid.map(Client::new);
        let (history, events, jobs) = (history.clone(), events.clone(), jobs.clone());
        tokio::spawn(async move {
            let _client = client;
            handle(stream, history, events, jobs).await
        });
    }
}

/// Processes connected to the control socket right now: the bar with its text box, the CLI.
static CLIENTS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Whether a process is one of our clients. Focus it holds (the user typing to us in the text
/// box) is not the user switching apps, so the agent may take it back for the window it works in.
pub fn is_client(pid: u32) -> bool {
    CLIENTS.lock().unwrap().contains(&pid)
}

struct Client(u32);

impl Client {
    fn new(pid: u32) -> Self {
        CLIENTS.lock().unwrap().push(pid);
        Self(pid)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let mut all = CLIENTS.lock().unwrap();
        if let Some(i) = all.iter().position(|p| *p == self.0) {
            all.swap_remove(i);
        }
    }
}

async fn handle(
    stream: impl AsyncRead + AsyncWrite + Send,
    history: Arc<Mutex<History>>,
    events: Arc<VoiceBus>,
    jobs: mpsc::UnboundedSender<Job>,
) -> io::Result<()> {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    loop {
        let request = read_bounded_line(&mut reader, MAX_REQUEST_FRAME as u64);
        let line = timeout(Duration::from_secs(30), request).await??;
        let timing;
        let reply = match serde_json::from_slice::<Request>(&line) {
            Ok(Request::Subscribe {}) => return events.forward(reader, writer).await,
            Ok(Request::Listen {}) => return events.receive(reader).await,
            Ok(Request::Context {}) => {
                timing = serde_json::to_string(&events.context())? + "\n";
                &timing
            }
            Ok(Request::Status {}) => RUNNING,
            Ok(Request::Approve { id, yes }) => {
                if events.answer(id, yes) {
                    ANSWERED
                } else {
                    STALE
                }
            }
            Ok(Request::Stop {}) => events.halt(false),
            Ok(Request::Pause {}) => events.halt(true),
            Ok(Request::Ask { request }) if too_long(&request) => TOO_LONG,
            Ok(Request::Say { text, .. }) if too_long(&text) => TOO_LONG,
            Ok(Request::Ask { request }) => {
                // While a task runs, stop words and corrections are taken as from the bar.
                let routed = (events.running.load(Ordering::SeqCst) > 0).then(|| {
                    let context = InputContext {
                        typed: true,
                        ..events.context()
                    };
                    events.route(&request, context)
                });
                match routed {
                    Some(Routed::Reply(reply)) => as_end(reply),
                    _ => {
                        events
                            .task(
                                &mut reader,
                                &mut writer,
                                (request, None),
                                From::User,
                                None,
                                &jobs,
                                &history,
                            )
                            .await?;
                        continue;
                    }
                }
            }
            Ok(Request::Tool { name, args, view }) => match door::check(name, args, view) {
                // Queued, it would land on whatever is on screen minutes later.
                Ok(_) if events.running.load(Ordering::SeqCst) > 0 => door::BUSY_ACT,
                Ok(call) => {
                    let request = (door::ACT.to_owned(), None);
                    let from = From::Act(call);
                    events
                        .task(
                            &mut reader,
                            &mut writer,
                            request,
                            from,
                            None,
                            &jobs,
                            &history,
                        )
                        .await?;
                    continue;
                }
                Err(why) => {
                    timing = door::refused(&why);
                    &timing
                }
            },
            Ok(Request::Live { request }) if too_long(&request) => TOO_LONG,
            Ok(Request::Live { request }) if request.trim().is_empty() => NOT_A_REQUEST,
            Ok(Request::Live { request }) => {
                // No word of it is read here: a model never stops, pauses or answers by saying so.
                if events.running.load(Ordering::SeqCst) > 0 && events.correct(&request) {
                    ADDED
                } else {
                    let request = (request, None);
                    events
                        .task(
                            &mut reader,
                            &mut writer,
                            request,
                            From::Live,
                            None,
                            &jobs,
                            &history,
                        )
                        .await?;
                    continue;
                }
            }
            Ok(Request::View { fresh }) => {
                let picture = events.view(&jobs, fresh).await;
                let named = (events.supervisor.apps(), events.supervisor.controls());
                door::write_picture(&mut writer, picture, named).await?;
                continue;
            }
            Ok(Request::Composing { open }) => {
                events.supervisor.compose(open);
                COMPOSED
            }
            Ok(Request::Say { text, context }) => match events.route(&text, context) {
                Routed::Reply(reply) => reply,
                // The bar passes it on to the session, which is the listener's.
                Routed::Request if context.typed && live().is_some_and(|m| m.reads()) => {
                    let line = serde_json::json!({"event": "user", "text": text});
                    crate::chats::record(line);
                    LIVE
                }
                Routed::Request => {
                    events
                        .task(
                            &mut reader,
                            &mut writer,
                            (text, None),
                            From::User,
                            context.stops,
                            &jobs,
                            &history,
                        )
                        .await?;
                    continue;
                }
            },
            Ok(Request::Voice { context, bytes }) => {
                let Some(recording) = read_recording(&mut reader, bytes).await? else {
                    // What follows cannot be told from requests, so the connection ends here.
                    return writer.write_all(NOT_A_RECORDING.as_bytes()).await;
                };
                match events.route_recording(&recording, context) {
                    Routed::Reply(reply) => reply,
                    Routed::Request => {
                        events
                            .task(
                                &mut reader,
                                &mut writer,
                                (VOICE_REQUEST.into(), Some(recording)),
                                From::User,
                                context.stops,
                                &jobs,
                                &history,
                            )
                            .await?;
                        continue;
                    }
                }
            }
            Ok(Request::Open { page }) => events.open(page),
            #[cfg(windows)]
            Ok(Request::Replace {}) if crate::elevated() == Some(true) => STAYS,
            #[cfg(windows)]
            Ok(Request::Replace {}) => {
                writer.write_all(LEAVES.as_bytes()).await?;
                events.replaced.notify_one();
                return Ok(());
            }
            Ok(Request::Capture {}) => {
                timing = serde_json::to_string(&crate::capture_stats::summary())? + "\n";
                &timing
            }
            Ok(Request::Timing {}) => {
                let history = history.lock().unwrap();
                timing = serde_json::to_string(
                    &serde_json::json!({"timeline": history.0, "trace":history.1}),
                )? + "\n";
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

fn too_long(text: &str) -> bool {
    text.chars().count() > MAX_REQUEST_CHARS
}

/// Refused before anything is sent: the daemon would refuse it too.
fn fits(text: &str) -> io::Result<()> {
    if too_long(text) {
        let why = format!("too long: at most {MAX_REQUEST_CHARS} characters");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    Ok(())
}

const TOO_LONG: &str = "{\"event\":\"end\",\"kind\":\"failed\",\"text\":\"That is too long: a request can have at most 8000 characters.\",\"success\":false}\n";

const RUNNING: &str = "{\"status\":\"running\"}\n";

const RECORDED: &str = "{\"recorded\":true}\n";

const ANSWERED: &str = "{\"answered\":true}\n";

const STALE: &str = "{\"answered\":false}\n";

const OPENED: &str = "{\"opened\":true}\n";

const NOT_OPENED: &str = "{\"opened\":false}\n";

#[cfg(windows)]
const LEAVES: &str = "{\"leaves\":true}\n";

#[cfg(windows)]
const STAYS: &str = "{\"leaves\":false}\n";

const ACTING: &str = "{\"acting\":true}\n";

const IDLE: &str = "{\"acting\":false}\n";

const COMPOSED: &str = "{\"composing\":true}\n";

const ADDED: &str = "{\"event\":\"end\",\"kind\":\"said\",\"text\":\"Added to the running task.\",\"success\":true}\n";

const NOT_A_RECORDING: &str = "{\"error\":\"not a recording\"}\n";

const NOT_A_REQUEST: &str = "{\"error\":\"nothing to say\"}\n";

/// Where a task came from. One from a live model is answered only by a click or by typing, and its
/// reply is not read out: the live model speaks.
enum From {
    User,
    Live,
    Act(crate::task::ToolCall),
}

/// Typed text is for the live model that was chosen.
const LIVE: &str = "{\"live\":true}\n";

fn live() -> Option<&'static crate::live::Model> {
    crate::config::live_settings().ok()?.map(|live| live.model)
}

/// The bytes that follow a `voice` line: refused by size before anything is held, then by content.
async fn read_recording(
    reader: &mut (impl AsyncBufReadExt + Unpin),
    bytes: usize,
) -> io::Result<Option<Recording>> {
    if bytes > MAX_WAV {
        return Ok(None);
    }
    let mut wav = vec![0; bytes];
    timeout(Duration::from_secs(30), reader.read_exact(&mut wav)).await??;
    Ok(Recording::new(wav))
}

/// A routed reply as the end an `ask` client waits for.
fn as_end(reply: &'static str) -> &'static str {
    match reply {
        ADDED => ADDED,
        ACTING | IDLE => {
            "{\"event\":\"end\",\"kind\":\"stopped\",\"text\":\"Stop or pause sent.\",\"success\":false}\n"
        }
        ANSWERED => {
            "{\"event\":\"end\",\"kind\":\"said\",\"text\":\"Answered.\",\"success\":true}\n"
        }
        _ => {
            "{\"event\":\"end\",\"kind\":\"failed\",\"text\":\"Nothing was done.\",\"success\":false}\n"
        }
    }
}

#[cfg(target_os = "linux")]
pub type Channel = tokio::net::UnixStream;
#[cfg(windows)]
pub type Channel = tokio::net::windows::named_pipe::NamedPipeClient;

/// Connect to the daemon at `path`, for a client that speaks the protocol itself.
pub async fn connect(path: &Path) -> io::Result<Channel> {
    ipc::connect(path).await
}

async fn exchange(path: &Path, request: Request) -> io::Result<Vec<u8>> {
    let mut stream = ipc::connect(path).await?;
    let mut line = serde_json::to_vec(&request)?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut reader = BufReader::new(stream);
    if matches!(request, Request::Timing {}) {
        read_bounded_line(&mut reader, TIMING_BYTES).await
    } else {
        read_line(&mut reader).await
    }
}

pub(crate) async fn capture_stats(path: &Path) -> io::Result<String> {
    Ok(serde_json::from_slice(
        &exchange(path, Request::Capture {}).await?,
    )?)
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
    Push {
        down: bool,
    },
    Level {
        percent: u8,
    },
    Speaking {
        active: bool,
    },
    Heard {
        text: String,
        done: bool,
    },
    /// Fixed local diagnostic only. Provider error bodies never reach the bar.
    SpeechError {
        message: String,
    },
    /// Empty text indicates lost audio.
    Retry {
        text: String,
    },
    /// The current push-to-talk hold reached its limit without a release.
    TalkTimedOut,
    Idle,
    /// A piece of what the user or a live model said, for the saved chat alone: never sent on.
    Words {
        ai: bool,
        text: String,
    },
    /// A prompt waits for the user (the bar shows Allow and Deny, and the voice client listens for
    /// yes or no); id 0 means no prompt is open any more.
    Approval {
        id: u64,
        text: String,
    },
    /// What the agent is doing, for the bar. `state` is working, done, paused, stopped, failed or
    /// question; `answer` carries the agent's words while its task goes on, and `waiting` what the
    /// task waits for the user to do (empty once that is over). `administrator` is a wait that
    /// restarting Highdive as administrator would end.
    Status {
        state: String,
        text: String,
    },
    /// The agent's drawing for the Qt overlay (a Shell extension draws it itself): empty shapes clear it.
    Annotate {
        shapes: Vec<crate::overlay::Shape>,
        seconds: u32,
    },
    /// Highdive's own pointer, for the Qt overlay.
    Pointer {
        cue: crate::overlay::Cue,
    },
    Open {
        page: Page,
    },
    /// A live model's session: `state` is connecting, listening, speaking, working, ready, waiting or
    /// ended; `text` says why it ended. With `said`, which is no state, it is the model's words.
    /// `screen` is whether the model sees the screen, `hears` whether the microphone is open.
    Live {
        state: String,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hears: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        screen: bool,
    },
}

struct Speech {
    generation: Arc<AtomicUsize>,
    queue: std::sync::mpsc::Sender<Say>,
}

/// Reply number, stop count, and the text as [`crate::daemon::Speak`] takes it.
type Say = (usize, u64, Option<String>);

/// A task's claim on the voice: however the task ends, an unused prepared voice is dropped.
struct Spoken<'a>(&'a Speech, usize, u64);

impl Spoken<'_> {
    fn say(&self, text: Option<String>) {
        let _ = self.0.queue.send((self.1, self.2, text));
    }
}

impl Drop for Spoken<'_> {
    fn drop(&mut self) {
        self.say(Some(String::new()));
    }
}

impl Speech {
    fn start(
        speak: crate::daemon::Speak,
        tx: broadcast::Sender<VoiceEvent>,
        supervisor: Supervisor,
    ) -> Self {
        let (queue, rx) = std::sync::mpsc::channel::<Say>();
        let generation = Arc::new(AtomicUsize::new(0));
        let current = generation.clone();
        std::thread::spawn(move || {
            for (id, stops, text) in rx {
                let cancelled =
                    || current.load(Ordering::SeqCst) != id || supervisor.stops() != stops;
                let voice = crate::voice_settings().ok().filter(|s| s.spoken_replies);
                let Some(voice) = voice.filter(|_| !cancelled()) else {
                    speak(Some(""), "", &cancelled, &|| {});
                    continue;
                };
                speak(text.as_deref(), &voice.language().code, &cancelled, &|| {
                    let _ = tx.send(VoiceEvent::Speaking { active: true });
                });
                if text.is_some_and(|t| !t.is_empty()) {
                    let _ = tx.send(VoiceEvent::Speaking { active: false });
                }
            }
        });
        Self { generation, queue }
    }
    fn interrupt(&self) {
        let id = self.generation.fetch_add(1, Ordering::SeqCst);
        // A stale id: the thread drops any prepared voice.
        let _ = self.queue.send((id, 0, Some(String::new())));
    }
}

struct VoiceBus {
    speech: Option<Speech>,
    tx: broadcast::Sender<VoiceEvent>,
    sessions: Mutex<usize>,
    supervisor: Supervisor,
    /// Tasks that were asked for and have not ended: the agent is acting.
    running: AtomicUsize,
    foreground: tokio::sync::Mutex<()>,
    prompt: Mutex<Option<(u64, mpsc::UnboundedSender<Answer>)>>,
    /// The open prompt came from a live model's request: see `From`.
    click_only: AtomicBool,
    /// When the last picture was given out.
    viewed: tokio::sync::Mutex<Option<std::time::Instant>>,
    /// The bar was last told that a task is paused.
    paused: AtomicBool,
    /// Another Highdive takes this one's place: the daemon ends.
    replaced: tokio::sync::Notify,
}

/// Requests in flight: the running task plus one waiting behind it. More are refused, so
/// background noise or a fast talker cannot line up a queue of stale commands. Reflexes never
/// come here: stop and pause are always answered.
const MAX_RUNNING: usize = 2;

/// A prompt the user can answer while this lives; dropping it takes the prompt off the bar.
struct Open<'a>(&'a VoiceBus, u64);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0
            .prompt
            .lock()
            .unwrap()
            .take_if(|(id, _)| *id == self.1);
        let _ = self.0.tx.send(VoiceEvent::Approval {
            id: 0,
            text: String::new(),
        });
    }
}

struct Running<'a>(&'a AtomicUsize);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

enum Routed {
    Reply(&'static str),
    Request,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputContext {
    pub prompt: Option<u64>,
    pub stops: Option<u64>,
    /// Typed rather than spoken: a correction then also answers the open prompt with no.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub typed: bool,
}

impl InputContext {
    fn is_empty(&self) -> bool {
        self.stops.is_none() && self.prompt.is_none() && !self.typed
    }
}

pub fn input_context() -> io::Result<InputContext> {
    Ok(serde_json::from_slice(&query(Request::Context {})?)?)
}

impl VoiceBus {
    fn context(&self) -> InputContext {
        InputContext {
            stops: Some(self.supervisor.stops()),
            prompt: self.prompt.lock().unwrap().as_ref().map(|(id, _)| *id),
            typed: false,
        }
    }

    /// The same routing the voice client gives an utterance (see `commands`), so typing "stop" is the
    /// reflex and typing "yes" while a prompt is open is the answer, never a request to the model.
    fn route(&self, text: &str, context: InputContext) -> Routed {
        if context.stops.is_some_and(|n| n != self.supervisor.stops()) {
            return Routed::Reply(STALE);
        }
        // What was being typed has arrived, so actions need not wait for it any more.
        if context.typed {
            self.supervisor.compose(false);
        }
        let phrases = crate::phrases();
        if let Some(r) = phrases.reflex(text) {
            return Routed::Reply(self.halt(r == Reflex::Pause));
        }
        if let Some(yes) = phrases.answer(text)
            && (context.prompt.is_some() || self.prompt.lock().unwrap().is_some())
        {
            // A speaker can carry a live model's "yes" into the microphone.
            if yes && !context.typed && self.click_only.load(Ordering::SeqCst) {
                return Routed::Reply(STALE);
            }
            return Routed::Reply(if context.prompt.is_some_and(|id| self.answer(id, yes)) {
                ANSWERED
            } else {
                STALE
            });
        }
        if text.trim().is_empty() {
            return Routed::Reply("{\"error\":\"nothing to say\"}\n");
        }
        if self.supervisor.steer(text) {
            // The action waiting for approval was chosen before the correction. Spoken words may
            // not be meant for us, so they leave the question open.
            let open = self.prompt.lock().unwrap().as_ref().map(|(id, _)| *id);
            if context.typed
                && let Some(id) = open
            {
                self.answer(id, false);
            }
            let _ = self.tx.send(VoiceEvent::Status {
                state: "steer".into(),
                text: clip(text),
            });
            return Routed::Reply(ADDED);
        }
        Routed::Request
    }

    /// A recording goes where typed text goes, to the running task or the queue. Nothing here
    /// knows what was said, so it answers no prompt: not even the denial a typed correction gives.
    fn route_recording(&self, recording: &Recording, context: InputContext) -> Routed {
        if context.stops.is_some_and(|n| n != self.supervisor.stops()) {
            return Routed::Reply(STALE);
        }
        if self.supervisor.steer_recording(recording) {
            let _ = self.tx.send(VoiceEvent::Status {
                state: "steer".into(),
                text: VOICE_REQUEST.into(),
            });
            return Routed::Reply(ADDED);
        }
        Routed::Request
    }

    /// Deliver the user's answer to the prompt with this id. False for any other id, for a prompt
    /// that was already answered or is over: an answer allows one action, once.
    fn answer(&self, id: u64, yes: bool) -> bool {
        let sender = self.prompt.lock().unwrap().take_if(|(open, _)| *open == id);
        let answered = sender.is_some_and(|(_, to)| to.send(Answer { id, yes }).is_ok());
        if answered {
            crate::debuglog::record(Entry::Approval { yes });
        }
        answered
    }

    fn open(&self, page: Page) -> &'static str {
        if self.tx.send(VoiceEvent::Open { page }).is_ok() {
            OPENED
        } else {
            NOT_OPENED
        }
    }

    fn halt(&self, pause: bool) -> &'static str {
        if let Some(s) = &self.speech {
            s.interrupt();
        }
        let acting = self.running.load(Ordering::SeqCst) > 0;
        // A stop also ends requests queued behind the task and a task the worker has not counted yet,
        // so it never waits for the count.
        if !pause {
            self.supervisor.stop();
            // A paused task has already ended, so nothing else would take it off the bar.
            if self.paused.swap(false, Ordering::SeqCst) && !acting {
                let _ = self.tx.send(VoiceEvent::Status {
                    state: "stopped".into(),
                    text: String::new(),
                });
            }
        } else if acting {
            self.supervisor.pause();
        }
        if acting { ACTING } else { IDLE }
    }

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
                    let event = match event {
                        Ok(event) => event,
                        // Ending here would close the bar, and with it the daemon.
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    };
                    timeout(Duration::from_secs(2), writer.write_all(&event.frame()?)).await??;
                }
            }
        }
    }

    /// Hand one request to the worker and relay its lines until it ends. A hang-up cancels the task.
    #[allow(clippy::too_many_arguments)]
    async fn task(
        &self,
        reader: &mut (impl AsyncBufReadExt + Unpin),
        writer: &mut (impl AsyncWriteExt + Unpin),
        (request, recording): (String, Option<Recording>),
        from: From,
        started: Option<u64>,
        jobs: &mpsc::UnboundedSender<Job>,
        history: &Mutex<History>,
    ) -> io::Result<()> {
        // Admission (see `MAX_RUNNING`) is one atomic step, and a refusal is written before anything
        // is claimed as heard.
        let stops = started.unwrap_or_else(|| self.supervisor.stops());
        if self.running.fetch_add(1, Ordering::SeqCst) >= MAX_RUNNING {
            self.running.fetch_sub(1, Ordering::SeqCst);
            let busy = TaskEvent::End(Ended {
                kind: crate::task::EndKind::Failed,
                text: crate::task::BUSY.into(),
                success: false,
            });

            let mut line = serde_json::to_vec(&busy)?;
            line.push(b'\n');
            return writer.write_all(&line).await;
        }
        let _running = Running(&self.running);
        // Keep the request, approval and completion on the same foreground task.
        // Halt and approval replies bypass this gate in route().
        let _foreground = match self.foreground.try_lock() {
            Ok(lock) => lock,
            Err(_) => {
                let _ = self.tx.send(VoiceEvent::Status {
                    state: "queued".into(),
                    text: String::new(),
                });
                tokio::select! {
                    biased;
                    _ = reader.fill_buf() => {
                        let _ = self.tx.send(VoiceEvent::Status { state: "unqueued".into(), text: String::new() });
                        return Ok(());
                    }
                    lock = self.foreground.lock() => lock,
                }
            }
        };
        if stops != self.supervisor.stops() {
            let _ = self.tx.send(VoiceEvent::Status {
                state: "unqueued".into(),
                text: String::new(),
            });
            let mut line = serde_json::to_vec(&TaskEvent::End(Ended {
                kind: crate::task::EndKind::Stopped,
                text: "Stopped".into(),
                success: false,
            }))?;
            line.push(b'\n');
            return writer.write_all(&line).await;
        }
        let started = std::time::Instant::now();
        let number = {
            let trace = &mut history.lock().unwrap().1;
            trace.start();
            trace.mark(crate::config::engine_label(), Duration::ZERO);
            trace.task
        };
        let (provider, model) = match (&from, live()) {
            (From::Act(_), Some(live)) => (live.provider.into(), live.id.into()),
            _ => crate::config::engine_ids(),
        };
        crate::debuglog::record(Entry::TaskStart {
            task: number,
            input: if recording.is_some() {
                "recording"
            } else {
                "text"
            },
            provider: Id::new(&provider),
            model: Id::new(&model),
        });
        let click_only = !matches!(from, From::User);
        let step = matches!(from, From::Act(_));
        // Declared after the foreground lock, so it is dropped before the next task takes over.
        let speech = self.speech.as_ref().filter(|_| !click_only).map(|s| {
            s.interrupt();
            Spoken(s, s.generation.load(Ordering::SeqCst), stops)
        });
        if let Some(speech) = &speech {
            speech.say(None);
        }
        let _ = self.tx.send(VoiceEvent::Heard {
            text: clip(&request),
            done: false,
        });
        let (events, mut lines) = mpsc::unbounded_channel();
        let (answer, answers) = mpsc::unbounded_channel();
        let (cancel, cancelled) = oneshot::channel();
        let job = Job {
            request,
            recording,
            kind: match from {
                From::Act(call) => JobKind::Tool(call),
                From::User | From::Live => JobKind::Ask,
            },
            events,
            answers,
            cancel: cancelled,
            stops,
        };
        let failed = |text: &str| {
            TaskEvent::End(Ended {
                kind: crate::task::EndKind::Failed,
                text: text.into(),
                success: false,
            })
        };
        let mut cancel = Some(cancel);
        let mut open: Option<Open<'_>> = None;
        let mut review = false;
        let mut event = match jobs.send(job) {
            Ok(()) => None,
            Err(_) => Some(failed("no agent is running in this daemon")),
        };
        loop {
            if let Some(event) = event.take() {
                let elapsed = started.elapsed();
                let round = {
                    let trace = &mut history.lock().unwrap().1;
                    trace.event(&event, elapsed);
                    trace.round
                };
                crate::debuglog::task_event(number, round, elapsed.as_millis() as u64, &event);
                if let TaskEvent::Progress { phase } = &event {
                    let state = match phase {
                        Phase::Round | Phase::Model => "model",
                        Phase::Capture => "capturing",
                        Phase::Verify => "checking",
                        _ => continue,
                    };
                    let _ = self.tx.send(VoiceEvent::Status {
                        state: state.into(),
                        text: String::new(),
                    });
                    continue;
                }
                let ended = matches!(event, TaskEvent::End(_));
                match &event {
                    TaskEvent::Approve { id, text } => {
                        // Answerable before the asker or the bar has even seen it.
                        *self.prompt.lock().unwrap() = Some((*id, answer.clone()));
                        self.click_only.store(click_only, Ordering::SeqCst);
                        open.replace(Open(self, *id));
                        let _ = self.tx.send(VoiceEvent::Approval {
                            id: *id,
                            text: text.clone(),
                        });
                    }
                    // Whatever follows a prompt means it is over: answered, denied, timed out or stopped.
                    _ => {
                        open.take();
                    }
                }
                if matches!(event, TaskEvent::Risky { .. }) {
                    // History carries timing only. Labels stay on the transient task stream.
                    let mut timer = crate::timeline::RequestTimer::new(started);
                    timer.mark(crate::timeline::Stage::RiskyAction);
                    history.lock().unwrap().record(timer.finish());
                }
                match &event {
                    TaskEvent::Call { text } => {
                        review = !matches!(
                            text.split_whitespace().next(),
                            Some("done" | "ask_user" | "plan" | "note" | "memory")
                        );
                    }
                    TaskEvent::Result { ok, .. } if std::mem::take(&mut review) => {
                        let _ = self.tx.send(VoiceEvent::Status {
                            state: if *ok { "model" } else { "recovering" }.into(),
                            text: String::new(),
                        });
                    }
                    _ => {}
                }
                match &event {
                    // What came of a live model's step is told to the model, not to the user.
                    TaskEvent::End(end) if step => self.show(&TaskEvent::End(Ended {
                        text: String::new(),
                        ..end.clone()
                    })),
                    event => self.show(event),
                }
                use crate::task::EndKind::{Asked, Done, Partial, Said};
                let spoken = match &event {
                    TaskEvent::Answer { text } => Some(text),
                    TaskEvent::End(e) if matches!(e.kind, Done | Asked | Partial | Said) => {
                        Some(&e.text)
                    }
                    _ => None,
                };
                if let Some(text) = spoken
                    && let Some(speech) = &speech
                {
                    speech.say(Some(clip(text)));
                }
                if !matches!(
                    event,
                    TaskEvent::Annotate { .. } | TaskEvent::Pointer { .. }
                ) {
                    let mut line = serde_json::to_vec(&event)?;
                    line.push(b'\n');
                    timeout(Duration::from_secs(2), writer.write_all(&line)).await??;
                }
                if ended {
                    return Ok(());
                }
            }
            tokio::select! {
                next = lines.recv() => {
                    // The worker dropped the job without an end: say so rather than hang.
                    event = Some(next.unwrap_or_else(|| failed("the agent stopped unexpectedly")));
                }
                ready = reader.fill_buf() => {
                    if ready?.is_empty() {
                        if let Some(cancel) = cancel.take() {
                            let _ = cancel.send(());
                        }
                        crate::debuglog::record(Entry::TaskEnd {
                            task: number,
                            ms: started.elapsed().as_millis() as u64,
                            end: "client_gone",
                            error: None,
                            status: None,
                        });
                        let _ = self.tx.send(VoiceEvent::Status { state: "stopped".into(), text: String::new() });
                        return Ok(());
                    }
                    let line = timeout(Duration::from_secs(30), read_line(reader)).await??;
                    // A live session is not the user: it may only hang up.
                    if let Ok(Request::Approve { id, yes }) = serde_json::from_slice(&line)
                        && !click_only
                    {
                        self.answer(id, yes);
                    }
                }
            }
        }
    }

    fn show(&self, event: &TaskEvent) {
        use crate::task::EndKind::*;
        let (state, text) = match event {
            TaskEvent::Annotate { shapes, seconds } => {
                let _ = self.tx.send(VoiceEvent::Annotate {
                    shapes: shapes.clone(),
                    seconds: *seconds,
                });
                return;
            }
            TaskEvent::Pointer { cue } => {
                let _ = self.tx.send(VoiceEvent::Pointer { cue: *cue });
                return;
            }
            TaskEvent::Call { text }
                if text.starts_with("done ") || text.starts_with("ask_user ") =>
            {
                return;
            }
            TaskEvent::Call { text } | TaskEvent::Risky { text } => ("working", text.clone()),
            TaskEvent::Progress { .. } | TaskEvent::Result { .. } => return,
            TaskEvent::Answer { text } => ("answer", text.clone()),
            // The bar offers its "Restart as administrator" button on this one.
            TaskEvent::Waiting {
                text,
                administrator: true,
            } => ("administrator", text.clone()),
            TaskEvent::Waiting { text, .. } => ("waiting", text.clone()),
            TaskEvent::Approve { text, .. } => ("question", format!("Allow? {text}")),
            TaskEvent::End(e) => match (e.kind, e.succeeded()) {
                (Asked, _) => ("question", e.text.clone()),
                (Partial, _) => ("partial", e.text.clone()),
                (Done, true) => ("done", e.text.clone()),
                (Said, true) => ("done", e.text.clone()),
                (Said, false) => (
                    "failed",
                    "The model returned an empty reply. Try again or choose another model.".into(),
                ),
                (Paused, _) => ("paused", e.text.clone()),
                (Stopped, _) => ("stopped", e.text.clone()),
                _ => ("failed", e.text.clone()),
            },
        };
        self.paused.store(state == "paused", Ordering::SeqCst);
        let _ = self.tx.send(VoiceEvent::Status {
            state: state.into(),
            text: clip(&text),
        });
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
        // One that died said nothing.
        self.supervisor.live_over();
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
            if !matches!(
                event,
                VoiceEvent::Heard { .. }
                    | VoiceEvent::SpeechError { .. }
                    | VoiceEvent::Retry { .. }
                    | VoiceEvent::TalkTimedOut
                    | VoiceEvent::Push { .. }
                    | VoiceEvent::Live { .. }
                    | VoiceEvent::Level { percent: 0..=100 }
                    | VoiceEvent::Words { .. }
            ) {
                break;
            }
            if let VoiceEvent::Words { ai, text } = &event {
                if let Some(model) = live() {
                    crate::chats::words(*ai, text, model.id);
                }
                continue;
            }
            if matches!(event, VoiceEvent::Push { down: true }) {
                // A request is likely to follow. Not composing: that would hold actions.
                self.supervisor.expect();
                if let Some(s) = &self.speech {
                    s.interrupt();
                }
            }
            if matches!(&event, VoiceEvent::Live { state, .. }
                if ["listening", "ready", "ended"].contains(&state.as_str()))
            {
                self.supervisor.live_over();
            }
            let _ = self.tx.send(event);
        }
        Ok(())
    }
}

async fn read_line(reader: &mut (impl AsyncBufReadExt + Unpin)) -> io::Result<Vec<u8>> {
    read_bounded_line(reader, 4096).await
}

async fn read_bounded_line(
    reader: &mut (impl AsyncBufReadExt + Unpin),
    limit: u64,
) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(limit).read_until(b'\n', &mut line).await?;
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

pub struct VoiceSession(ipc::Writer);

impl VoiceSession {
    fn start_at(path: &Path) -> io::Result<Self> {
        ipc::writer(path, b"{\"command\":\"listen\"}\n").map(Self)
    }

    pub fn feedback(&mut self, event: VoiceEvent) -> io::Result<()> {
        use std::io::Write;
        self.0.write_all(&event.frame()?)
    }
}

/// What the voice client tells the bar. The daemon may start after it or restart under it: a failed
/// write drops the connection and the next event opens a new one, at most once a second.
pub struct Feedback {
    path: Option<std::path::PathBuf>,
    session: Option<VoiceSession>,
    tried: Option<std::time::Instant>,
}

impl Feedback {
    pub fn new() -> Self {
        let path = crate::daemon::runtime_dir().ok();
        Self::at(path.map(|dir| dir.join("control.sock")))
    }

    fn at(path: Option<std::path::PathBuf>) -> Self {
        Self {
            path,
            session: None,
            tried: None,
        }
    }

    pub fn send(&mut self, event: VoiceEvent) {
        if let Some(session) = &mut self.session {
            let Err(error) = session.feedback(event.clone()) else {
                return;
            };
            self.session = None;
            // A daemon that only stopped reading is not tried again for the same event.
            if matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) {
                return;
            }
            // It went and may be back. This event still goes: a lost "listening" would leave
            // the bar on "Connecting…".
            self.tried = None;
        }
        if self.session.is_none()
            && self
                .tried
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.tried = Some(std::time::Instant::now());
            self.session = self
                .path
                .as_deref()
                .and_then(|p| VoiceSession::start_at(p).ok());
        }
        if let Some(session) = &mut self.session
            && session.feedback(event).is_err()
        {
            self.session = None;
        }
    }
}

impl Default for Feedback {
    fn default() -> Self {
        Self::new()
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn subscribe(mut emit: impl FnMut(VoiceEvent) -> bool) -> io::Result<()> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    let mut stream = ipc::connect(&path).await?;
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

/// Stop the task that is running; true when there was one. A bounded wait: a stop that cannot reach
/// the daemon must say so instead of hanging its caller.
pub fn stop() -> io::Result<bool> {
    halt(Request::Stop {})
}

pub fn pause() -> io::Result<bool> {
    halt(Request::Pause {})
}

#[tokio::main(flavor = "current_thread")]
async fn halt(request: Request) -> io::Result<bool> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    halt_at(&path, matches!(request, Request::Pause {})).await
}

/// How long the daemon may take to confirm. It acts at once; a slow computer may answer late.
const CONFIRM: Duration = Duration::from_secs(2);

pub async fn halt_at(path: &Path, pause: bool) -> io::Result<bool> {
    let request = if pause {
        Request::Pause {}
    } else {
        Request::Stop {}
    };
    let reply = timeout(CONFIRM, exchange(path, request)).await??;
    Ok(reply == ACTING.as_bytes())
}

/// The bar's text box opened or closed: actions wait while it is open.
pub fn composing(open: bool) -> io::Result<()> {
    query(Request::Composing { open }).map(drop)
}

/// Ask the bar to open a window; false when no bar is running to open it.
pub fn open(page: Page) -> io::Result<bool> {
    Ok(query(Request::Open { page })? == OPENED.as_bytes())
}

/// Started as administrator: a Highdive that runs with normal rights ends first. Otherwise this start
/// would only open that one's text box, and it cannot control an administrator's windows.
#[cfg(windows)]
pub fn replace_normal() -> io::Result<()> {
    if crate::elevated() != Some(true) {
        return Ok(());
    }
    replace_at(&crate::daemon::runtime_dir()?.join("control.sock"))
}

#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn replace_at(path: &Path) -> io::Result<()> {
    let gone = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
    match timeout(CONFIRM, exchange(path, Request::Replace {})).await {
        Ok(Err(e)) if gone(&e) => return Ok(()),
        Ok(Ok(reply)) if reply != LEAVES.as_bytes() => return Ok(()),
        // No answer: it may be closing already, as after "Restart as administrator".
        _ => {}
    }
    let until = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < until {
        if ipc::connect(path).await.is_err_and(|e| gone(&e)) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(io::Error::other(
        "it is still running with normal rights. Quit it, then try again.",
    ))
}

/// Answer the prompt with this id (the bar's Allow and Deny, the user's spoken yes or no). True when
/// it was the open prompt; a late or repeated answer is refused.
pub fn answer(id: u64, yes: bool) -> io::Result<bool> {
    answer_blocking(id, yes)
}

#[tokio::main(flavor = "current_thread")]
async fn answer_blocking(id: u64, yes: bool) -> io::Result<bool> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    answer_at(&path, id, yes).await
}

pub async fn answer_at(path: &Path, id: u64, yes: bool) -> io::Result<bool> {
    let reply = timeout(CONFIRM, exchange(path, Request::Approve { id, yes })).await??;
    Ok(reply == ANSWERED.as_bytes())
}

/// Runs one request through the running daemon and returns how it ended. `on_event` sees every
/// line; `approve` answers the trusted prompt with what the user decided, or returns None to leave
/// it to someone else.
#[tokio::main(flavor = "current_thread")]
pub async fn ask(
    request: &str,
    on_event: impl FnMut(&TaskEvent),
    approve: impl FnMut(&str) -> Option<bool>,
) -> io::Result<Ended> {
    let path = crate::daemon::runtime_dir()?.join("control.sock");
    ask_at(&path, request, on_event, approve).await
}

pub async fn ask_at(
    path: &Path,
    request: &str,
    mut on_event: impl FnMut(&TaskEvent),
    mut approve: impl FnMut(&str) -> Option<bool>,
) -> io::Result<Ended> {
    fits(request)?;
    let mut stream = ipc::connect(path).await?;
    let mut line = serde_json::to_vec(&Request::Ask {
        request: request.into(),
    })?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut reader = BufReader::new(stream);
    loop {
        let event: TaskEvent = serde_json::from_slice(&read_line(&mut reader).await?)?;
        on_event(&event);
        match event {
            TaskEvent::End(ended) => return Ok(ended),
            TaskEvent::Approve { text, id } => {
                // None: someone else answers (the bar, or the user speaking), and the task goes on
                // when they do.
                if let Some(yes) = approve(&text) {
                    let mut line = serde_json::to_vec(&Request::Approve { id, yes })?;
                    line.push(b'\n');
                    reader.get_mut().write_all(&line).await?;
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug)]
pub enum Said {
    /// A stop, cancel or pause: whether a task was running to halt.
    Halted(bool),
    /// A yes or no for the open prompt: whether it was taken.
    Answered(bool),
    /// Nothing ran: the text is for the live model, whose session the listener has.
    Live,
    Ended(Ended),
}

pub async fn say_at(path: &Path, text: &str) -> io::Result<Said> {
    say_from_at(path, text, InputContext::default()).await
}

#[tokio::main(flavor = "current_thread")]
pub async fn say_from(text: &str, context: InputContext) -> io::Result<Said> {
    say_from_at(
        &crate::daemon::runtime_dir()?.join("control.sock"),
        text,
        context,
    )
    .await
}

#[tokio::main(flavor = "current_thread")]
pub async fn say_recording(recording: &Recording, context: InputContext) -> io::Result<Said> {
    say_recording_at(
        &crate::daemon::runtime_dir()?.join("control.sock"),
        recording,
        context,
    )
    .await
}

/// Send a spoken request with no transcript, and wait as [`say_at`] does.
pub async fn say_recording_at(
    path: &Path,
    recording: &Recording,
    context: InputContext,
) -> io::Result<Said> {
    let mut message = serde_json::to_vec(&Request::Voice {
        context,
        bytes: recording.wav().len(),
    })?;
    message.push(b'\n');
    message.extend_from_slice(recording.wav());
    send_request(path, &message).await
}

async fn say_from_at(path: &Path, text: &str, context: InputContext) -> io::Result<Said> {
    fits(text)?;
    let mut line = serde_json::to_vec(&Request::Say {
        text: text.into(),
        context,
    })?;
    line.push(b'\n');
    send_request(path, &line).await
}

async fn send_request(path: &Path, message: &[u8]) -> io::Result<Said> {
    let mut stream = ipc::connect(path).await?;
    stream.write_all(message).await?;
    let mut reader = BufReader::new(stream);
    loop {
        let line = read_line(&mut reader).await?;
        match line.as_slice() {
            l if l == ACTING.as_bytes() => return Ok(Said::Halted(true)),
            l if l == IDLE.as_bytes() => return Ok(Said::Halted(false)),
            l if l == ANSWERED.as_bytes() => return Ok(Said::Answered(true)),
            l if l == STALE.as_bytes() => return Ok(Said::Answered(false)),
            l if l == LIVE.as_bytes() => return Ok(Said::Live),
            l => match serde_json::from_slice(l) {
                Ok(TaskEvent::End(ended)) => return Ok(Said::Ended(ended)),
                // The bar answers a prompt with its own buttons, and sees every line on its subscription.
                Ok(_) => {}
                Err(_) => return Err(io::Error::other("the daemon refused the text")),
            },
        }
    }
}

pub fn timing() -> io::Result<()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reply {
        timeline: Option<Timeline>,
        #[serde(default)]
        trace: Trace,
    }
    let reply: Reply = serde_json::from_slice(&query(Request::Timing {})?)?;
    if !reply.trace.marks.is_empty() {
        println!("Task {} (times from dispatch)", reply.trace.task);
        if reply.trace.dropped > 0 {
            println!("{} earlier milestones omitted", reply.trace.dropped);
        }
        for (ms, round, label) in reply.trace.marks {
            println!("{ms:>8} ms  round {round:>2}  {label}");
        }
        return Ok(());
    }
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
    fn a_client_counts_as_ours_only_while_connected() {
        let pid = 4_000_001;
        assert!(!is_client(pid));
        let client = Client::new(pid);
        assert!(is_client(pid));
        drop(client);
        assert!(!is_client(pid), "gone with its connection");
    }

    /// A daemon's end of the channel, driven by hand from a test that is not async.
    struct Daemon {
        listener: ipc::Listener,
        runtime: tokio::runtime::Runtime,
        path: std::path::PathBuf,
    }

    impl Daemon {
        fn at(path: &Path) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _guard = runtime.enter();
            let listener = ipc::Listener::bind(path).unwrap();
            drop(_guard);
            Self {
                listener,
                runtime,
                path: path.into(),
            }
        }

        fn accept(&mut self) -> Option<(impl tokio::io::AsyncRead + Unpin + use<>, Option<u32>)> {
            let wait = Duration::from_millis(200);
            self.runtime
                .block_on(async { timeout(wait, self.listener.accept()).await })
                .ok()
                .map(Result::unwrap)
        }

        fn end(self) {
            let _guard = self.runtime.enter();
            drop(self.listener);
            let _ = ipc::unbind(&self.path);
        }
    }

    #[test]
    fn feedback_finds_a_daemon_that_starts_late_or_restarts_but_knocks_once_a_second() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let mut feedback = Feedback::at(Some(path.clone()));
        feedback.send(VoiceEvent::Idle);
        assert!(feedback.session.is_none(), "no daemon yet");

        let mut daemon = Daemon::at(&path);
        feedback.send(VoiceEvent::Idle);
        assert!(
            daemon.accept().is_none() && feedback.session.is_none(),
            "a second try within the second"
        );
        std::thread::sleep(Duration::from_millis(1100));
        feedback.send(VoiceEvent::Idle);
        assert!(daemon.accept().is_some() && feedback.session.is_some());

        // The daemon goes away: a failed write drops the connection.
        daemon.end();
        for _ in 0..50 {
            feedback.send(VoiceEvent::Idle);
            if feedback.session.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(feedback.session.is_none(), "the dead connection was kept");

        let mut daemon = Daemon::at(&path);
        std::thread::sleep(Duration::from_millis(1100));
        feedback.send(VoiceEvent::Idle);
        assert!(daemon.accept().is_some() && feedback.session.is_some());
    }

    #[test]
    fn a_word_is_not_lost_with_a_connection_that_died() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let mut daemon = Daemon::at(&path);
        let mut feedback = Feedback::at(Some(path.clone()));
        let live = |state: &str| VoiceEvent::Live {
            hears: true,
            state: state.into(),
            text: String::new(),
            screen: false,
        };
        feedback.send(live("connecting"));
        drop(daemon.accept().expect("no connection"));
        daemon.end();
        let mut daemon = Daemon::at(&path);
        feedback.send(live("listening"));
        let (stream, _) = daemon.accept().expect("no new connection");
        let mut lines = BufReader::new(stream);
        // The first line asks to listen.
        let heard = daemon.runtime.block_on(async {
            read_line(&mut lines).await.unwrap();
            read_line(&mut lines).await.unwrap()
        });
        assert!(String::from_utf8(heard).unwrap().contains("listening"));
    }

    #[test]
    fn feedback_to_a_daemon_that_stopped_reading_fails_instead_of_hanging() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let mut daemon = Daemon::at(&path);
        let mut feedback = Feedback::at(Some(path));
        let big = || VoiceEvent::Heard {
            text: "x".repeat(2000),
            done: false,
        };
        feedback.send(big());
        // The daemon takes the connection and never reads: its buffer fills, then a write times out.
        let _held = daemon.accept().expect("no connection");
        let start = std::time::Instant::now();
        while feedback.session.is_some() && start.elapsed() < Duration::from_secs(10) {
            feedback.send(big());
        }
        assert!(feedback.session.is_none(), "still writing after 10 s");
    }

    #[test]
    fn task_trace_is_bounded_and_contains_no_content() {
        let mut trace = Trace::default();
        for _ in 0..2 {
            trace.start();
            assert_eq!(trace.marks.len(), 1);
            for i in 0..1100 {
                trace.event(
                    &TaskEvent::Progress {
                        phase: Phase::Round,
                    },
                    Duration::from_secs(i),
                );
                trace.event(
                    &TaskEvent::Call {
                        text: "private input".into(),
                    },
                    Duration::from_secs(i),
                );
            }
        }
        let line = serde_json::to_string(&trace).unwrap();
        assert_eq!(
            (trace.task, trace.round, trace.marks.len()),
            (2, 1100, TRACE_LIMIT)
        );
        assert_eq!(trace.dropped, 2201 - TRACE_LIMIT);
        assert!(
            line.len() > 4096 && line.len() < TIMING_BYTES as usize && !line.contains("private")
        );
    }

    #[test]
    fn timing_reply_fits_even_with_full_width_counters_and_long_labels() {
        let most = Some(u64::MAX);
        let longest = crate::task::Reply {
            first_ms: most,
            end_ms: most,
            input: most,
            cached: most,
            output: most,
            thinking: most,
            actions: u32::MAX,
            looks: u32::MAX,
        };
        let trace = Trace {
            task: u64::MAX,
            round: u32::MAX,
            dropped: usize::MAX,
            marks: std::iter::repeat_n((u64::MAX, u32::MAX, longest.to_string()), TRACE_LIMIT)
                .collect(),
            reads: false,
        };
        assert!(serde_json::to_vec(&trace).unwrap().len() + 1 < TIMING_BYTES as usize);
    }

    #[tokio::test]
    async fn timing_alone_can_read_a_long_trace_and_never_returns_task_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let mut listener = ipc::Listener::bind(&path).unwrap();
        let mut history = History::default();
        let trace = &mut history.1;
        trace.start();
        for _ in 0..100 {
            for event in [
                TaskEvent::Call {
                    text: "open_app private".into(),
                },
                TaskEvent::Progress {
                    phase: Phase::OpenUnresolved,
                },
                TaskEvent::Result {
                    ok: true,
                    text: "private".into(),
                },
            ] {
                trace.event(&event, Duration::ZERO);
            }
        }
        trace.event(
            &TaskEvent::End(Ended {
                kind: crate::task::EndKind::Failed,
                text: "the provider answered 402: \"private\" /home/private خاص\nprivate".into(),
                success: false,
            }),
            Duration::ZERO,
        );
        let server = async {
            let (stream, _) = listener.accept().await.unwrap();
            let _ = handle(
                stream,
                Arc::new(Mutex::new(history)),
                bus(),
                mpsc::unbounded_channel().0,
            )
            .await;
        };
        let (_, reply) = tokio::join!(server, exchange(&path, Request::Timing {}));
        let reply = reply.unwrap();
        assert!(reply.len() > 4096 && read_line(&mut reply.as_slice()).await.is_err());
        assert!(!String::from_utf8_lossy(&reply).contains("private"));
        let data: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        let marks = data["trace"]["marks"].as_array().unwrap();
        assert_eq!(marks[0][2], "start");
        assert_eq!(marks[1][2], "open_app");
        assert_eq!(marks[2][2], "open_unresolved");
        assert_eq!(marks[301][2], "runtime_failed the provider answered 402:");
    }

    #[test]
    fn a_tool_error_says_why_but_never_what_a_reading_tool_read() {
        let mut trace = Trace::default();
        for call in ["click x", "read_text x"] {
            trace.event(&TaskEvent::Call { text: call.into() }, Duration::ZERO);
            trace.event(
                &TaskEvent::Result {
                    ok: false,
                    text: r#"button "Pay \"Bob\" now" is gone"#.into(),
                },
                Duration::ZERO,
            );
        }
        let labels: Vec<_> = trace.marks.iter().map(|m| m.2.as_str()).collect();
        assert_eq!(
            labels,
            [
                "click",
                "tool_error button is gone",
                "read_text",
                "tool_error"
            ]
        );
        assert!(cause(&"x ".repeat(500)).len() <= 120);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn oversized_transcript_is_never_partially_sent() {
        let (sender, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        let err = VoiceSession(sender)
            .feedback(VoiceEvent::Heard {
                text: "x".repeat(4096),
                done: false,
            })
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

    #[tokio::test]
    async fn talk_timeout_reaches_the_bar_without_a_transcript() {
        let events = bus();
        let mut bar = events.tx.subscribe();
        let line = VoiceEvent::TalkTimedOut.frame().unwrap();
        assert_eq!(line, b"{\"event\":\"talktimedout\"}\n");
        events.read_results(&mut line.as_slice()).await.unwrap();
        assert!(matches!(
            bar.recv().await.unwrap(),
            VoiceEvent::TalkTimedOut
        ));
    }

    #[tokio::test]
    async fn drawings_reach_the_bar_and_not_the_asking_client() {
        let bus = VoiceBus {
            tx: broadcast::channel(64).0,
            sessions: Mutex::new(0),
            supervisor: Supervisor::default(),
            running: AtomicUsize::new(0),
            foreground: tokio::sync::Mutex::new(()),
            prompt: Mutex::new(None),
            click_only: AtomicBool::new(false),
            viewed: tokio::sync::Mutex::new(None),
            paused: AtomicBool::new(false),
            replaced: tokio::sync::Notify::new(),
            speech: None,
        };
        let mut bar = bus.tx.subscribe();
        let shapes = vec![crate::overlay::Shape::Highlight {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        }];
        bus.show(&TaskEvent::Annotate {
            shapes: shapes.clone(),
            seconds: 8,
        });
        let sent = bar.recv().await.unwrap();
        assert!(matches!(&sent, VoiceEvent::Annotate { shapes: s, seconds: 8 } if *s == shapes));
        // The bar's line is small enough for a frame, with a label of the longest size.
        let long = crate::overlay::Shape::Text {
            x: 0,
            y: 0,
            text: "é".repeat(crate::overlay::MAX_LABEL),
        };
        let full = VoiceEvent::Annotate {
            shapes: vec![long; crate::overlay::MAX_SHAPES],
            seconds: 60,
        };
        assert!(full.frame().is_ok());
        // Our pointer goes the same way.
        let cue = crate::overlay::Cue::Point {
            x: -1920,
            y: 7,
            ms: 180,
            click: true,
        };
        bus.show(&TaskEvent::Pointer { cue });
        let sent = bar.recv().await.unwrap();
        assert!(matches!(sent, VoiceEvent::Pointer { cue: c } if c == cue));
        assert!(sent.frame().is_ok());
    }

    fn bus() -> Arc<VoiceBus> {
        Arc::new(VoiceBus {
            tx: broadcast::channel(64).0,
            sessions: Mutex::new(0),
            supervisor: Supervisor::default(),
            running: AtomicUsize::new(0),
            foreground: tokio::sync::Mutex::new(()),
            prompt: Mutex::new(None),
            click_only: AtomicBool::new(false),
            viewed: tokio::sync::Mutex::new(None),
            paused: AtomicBool::new(false),
            replaced: tokio::sync::Notify::new(),
            speech: None,
        })
    }

    #[tokio::test]
    async fn stop_takes_a_paused_task_off_the_bar_and_says_nothing_otherwise() {
        let events = bus();
        let mut bar = events.tx.subscribe();
        events.show(&TaskEvent::End(Ended {
            kind: crate::task::EndKind::Paused,
            text: "Paused. Say continue.".into(),
            success: false,
        }));
        assert!(matches!(
            bar.try_recv(),
            Ok(VoiceEvent::Status { state, .. }) if state == "paused"
        ));
        events.halt(true);
        assert!(bar.try_recv().is_err(), "a pause changes nothing");
        assert_eq!(events.halt(false), IDLE);
        assert!(matches!(
            bar.try_recv(),
            Ok(VoiceEvent::Status { state, .. }) if state == "stopped"
        ));
        events.halt(false);
        assert!(bar.try_recv().is_err(), "a reply on screen stays");
    }

    #[tokio::test]
    async fn a_bar_that_falls_behind_misses_events_and_stays_subscribed() {
        let events = bus();
        // Too small for the first line, so the bar stands still until it is read.
        let (server, client) = tokio::io::duplex(8);
        let (reader, writer) = tokio::io::split(server);
        let bus = events.clone();
        let serving =
            tokio::spawn(async move { bus.forward(BufReader::new(reader), writer).await });
        while events.tx.receiver_count() == 0 {
            tokio::task::yield_now().await;
        }
        for _ in 0..200 {
            let _ = events.tx.send(VoiceEvent::Level { percent: 1 });
        }
        let _ = events.tx.send(VoiceEvent::Speaking { active: true });
        let mut lines = BufReader::new(client).lines();
        let last = async {
            while !lines
                .next_line()
                .await
                .unwrap()
                .unwrap()
                .contains("speaking")
            {}
        };
        timeout(Duration::from_secs(5), last).await.unwrap();
        assert!(!serving.is_finished());
    }

    #[tokio::test]
    async fn speech_is_interrupted_even_after_the_agent_has_finished() {
        let mut events = bus();
        let (queue, _) = std::sync::mpsc::channel();
        let generation = Arc::new(AtomicUsize::new(0));
        Arc::get_mut(&mut events).unwrap().speech = Some(Speech {
            generation: generation.clone(),
            queue,
        });
        let mut bar = events.tx.subscribe();
        assert_eq!(events.halt(false), IDLE);
        assert_eq!(
            events.supervisor.state(),
            crate::supervisor::State::Stopped,
            "an idle stop still reaches a task the count has not seen yet"
        );
        assert_eq!(generation.load(Ordering::SeqCst), 1);
        events.supervisor.reset();
        events
            .read_results(&mut VoiceEvent::Push { down: true }.frame().unwrap().as_slice())
            .await
            .unwrap();
        assert_eq!(generation.load(Ordering::SeqCst), 2);
        // The press connects ahead, and does not hold actions as typing does.
        let soon = Duration::from_millis(100);
        timeout(soon, events.supervisor.opened()).await.unwrap();
        timeout(soon, events.supervisor.hold()).await.unwrap();
        assert!(matches!(
            bar.recv().await.unwrap(),
            VoiceEvent::Push { down: true }
        ));
        for invalid in [
            VoiceEvent::Level { percent: 101 },
            VoiceEvent::Speaking { active: true },
        ] {
            events
                .read_results(&mut invalid.frame().unwrap().as_slice())
                .await
                .unwrap();
            assert!(bar.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn a_live_model_that_listens_again_ends_its_request() {
        let events = bus();
        let soon = Duration::from_millis(100);
        for (state, over) in [("working", false), ("speaking", false), ("listening", true)] {
            let live = VoiceEvent::Live {
                state: state.into(),
                text: String::new(),
                hears: true,
                screen: true,
            };
            let line = live.frame().unwrap();
            events.read_results(&mut line.as_slice()).await.unwrap();
            let ended = timeout(soon, events.supervisor.live_ended()).await;
            assert_eq!(ended.is_ok(), over, "{state}");
        }
    }

    #[tokio::test]
    async fn the_voice_is_prepared_with_the_request_and_dropped_without_a_reply() {
        use crate::task::EndKind::{Done, Failed};
        for (kind, spoken) in [(Done, vec!["ok", ""]), (Failed, vec![""])] {
            let mut events = bus();
            let (queue, said) = std::sync::mpsc::channel();
            Arc::get_mut(&mut events).unwrap().speech = Some(Speech {
                generation: Arc::default(),
                queue,
            });
            let (jobs, mut worker) = mpsc::unbounded_channel();
            let task = tokio::spawn({
                let events = events.clone();
                async move {
                    let (mut writer, history) = (Vec::new(), Mutex::default());
                    // A reader that never ends: the client stays connected.
                    let (_hold, pending) = tokio::io::duplex(1);
                    let mut reader = BufReader::new(pending);
                    events
                        .task(
                            &mut reader,
                            &mut writer,
                            ("go".into(), None),
                            From::User,
                            None,
                            &jobs,
                            &history,
                        )
                        .await
                }
            });
            let job = worker.recv().await.unwrap();
            let prepared: Vec<_> = said.try_iter().map(|(_, _, text)| text).collect();
            assert_eq!(prepared, [Some(String::new()), None]);
            job.events
                .send(TaskEvent::End(Ended {
                    kind,
                    text: "ok".into(),
                    success: true,
                }))
                .unwrap();
            task.await.unwrap().unwrap();
            let after: Vec<_> = said.try_iter().filter_map(|(_, _, text)| text).collect();
            assert_eq!(after, spoken);
        }
    }

    #[tokio::test]
    async fn a_request_of_any_script_is_taken_whole_up_to_the_limit() {
        assert!(TOO_LONG.contains(&MAX_REQUEST_CHARS.to_string()));
        // Plain, four bytes in UTF-8, and JSON's longest escape.
        for c in ["a", "😀", "\u{1}"] {
            let events = bus();
            let (jobs, mut taken) = mpsc::unbounded_channel();
            let (client, server) = tokio::io::duplex(1 << 20);
            let serving = tokio::spawn(handle(server, Arc::default(), events.clone(), jobs));
            let (reader, mut writer) = tokio::io::split(client);
            let mut reader = BufReader::new(reader);
            let ask = |request: String| {
                let mut line = serde_json::to_vec(&Request::Ask { request }).unwrap();
                line.push(b'\n');
                line
            };
            let over = ask(c.repeat(MAX_REQUEST_CHARS + 1));
            writer.write_all(&over).await.unwrap();
            assert_eq!(
                read_line(&mut reader).await.unwrap(),
                TOO_LONG.as_bytes(),
                "{c:?}"
            );
            let whole = c.repeat(MAX_REQUEST_CHARS);
            writer.write_all(&ask(whole.clone())).await.unwrap();
            let job = timeout(Duration::from_secs(5), taken.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(job.request, whole, "{c:?}");
            serving.abort();
        }
        let long = "x".repeat(MAX_REQUEST_CHARS + 1);
        let nowhere = Path::new("/nonexistent/highdive.sock");
        let refused = ask_at(nowhere, &long, |_| {}, |_| None).await.unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
        let refused = say_at(nowhere, &long).await.unwrap_err();
        assert!(refused.to_string().contains("8000"), "{refused}");
    }

    async fn typed(
        events: &Arc<VoiceBus>,
        jobs: mpsc::UnboundedSender<Job>,
        text: &str,
    ) -> (Vec<u8>, tokio::task::JoinHandle<io::Result<()>>) {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(handle(server, Arc::default(), events.clone(), jobs));
        let (reader, mut writer) = tokio::io::split(client);
        let mut line = serde_json::to_vec(&Request::Say {
            text: text.into(),
            context: events.context(),
        })
        .unwrap();
        line.push(b'\n');
        writer.write_all(&line).await.unwrap();
        std::mem::forget(writer);
        (read_line(&mut BufReader::new(reader)).await.unwrap(), task)
    }

    #[tokio::test]
    async fn opening_a_window_reaches_every_bar_window_and_says_when_no_bar_runs() {
        let events = bus();
        let (jobs, _worker) = mpsc::unbounded_channel();
        let ask = async |page| {
            let (client, server) = tokio::io::duplex(64 * 1024);
            tokio::spawn(handle(server, Arc::default(), events.clone(), jobs.clone()));
            let (reader, mut writer) = tokio::io::split(client);
            let mut line = serde_json::to_vec(&Request::Open { page }).unwrap();
            line.push(b'\n');
            writer.write_all(&line).await.unwrap();
            std::mem::forget(writer);
            read_line(&mut BufReader::new(reader)).await.unwrap()
        };
        assert_eq!(ask(Page::Text).await, NOT_OPENED.as_bytes());
        let (mut bar, mut overlay) = (events.tx.subscribe(), events.tx.subscribe());
        assert_eq!(ask(Page::Settings).await, OPENED.as_bytes());
        for window in [&mut bar, &mut overlay] {
            assert!(matches!(
                window.recv().await.unwrap(),
                VoiceEvent::Open {
                    page: Page::Settings
                }
            ));
        }
        assert_eq!(
            serde_json::to_string(&VoiceEvent::Open { page: Page::Text }).unwrap(),
            r#"{"event":"open","page":"text"}"#
        );
        assert!(serde_json::from_str::<Request>(r#"{"command":"open","page":"shell"}"#).is_err());
    }

    /// CI runs this both as administrator and as a standard user.
    #[cfg(windows)]
    #[test]
    fn a_start_as_administrator_replaces_only_a_daemon_with_normal_rights() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        replace_at(&path).unwrap();
        let (ended, end) = std::sync::mpsc::channel();
        let (bound, ready) = std::sync::mpsc::channel();
        let daemon = path.clone();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let served = runtime.block_on(async {
                let listener = ipc::Listener::bind(&daemon).unwrap();
                bound.send(()).unwrap();
                let (jobs, _worker) = mpsc::unbounded_channel();
                serve(listener, jobs, Supervisor::default(), None).await
            });
            drop(runtime);
            let _ = ended.send(served);
        });
        ready.recv().unwrap();
        replace_at(&path).unwrap();
        if crate::elevated() == Some(true) {
            assert!(end.recv_timeout(Duration::from_millis(300)).is_err());
        } else {
            end.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        }
    }

    #[test]
    fn delayed_input_cannot_cross_stop_or_replace_an_approval() {
        let events = bus();
        let before = events.context();
        let (answers, mut taken) = mpsc::unbounded_channel();
        *events.prompt.lock().unwrap() = Some((7, answers.clone()));
        let first = events.context();
        *events.prompt.lock().unwrap() = Some((8, answers));
        for context in [before, first] {
            assert!(matches!(events.route("yes", context), Routed::Reply(STALE)));
        }
        assert!(taken.try_recv().is_err());
        let next = events.context();
        events.halt(false);
        for text in ["open browser", "yes"] {
            assert!(matches!(events.route(text, next), Routed::Reply(STALE)));
        }
        assert!(taken.try_recv().is_err());
    }

    #[tokio::test]
    async fn typed_text_is_routed_like_speech() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();

        let (reply, _) = typed(&events, jobs.clone(), "Stop").await;
        assert_eq!(reply, IDLE.as_bytes());
        events.running.store(1, Ordering::SeqCst);
        let stops = events.supervisor.stops();
        let (reply, _) = typed(&events, jobs.clone(), "stop!").await;
        assert_eq!(reply, ACTING.as_bytes());
        assert_eq!(events.supervisor.stops(), stops + 1);
        events.running.store(0, Ordering::SeqCst);
        assert!(worker.try_recv().is_err(), "a reflex is not a request");

        let (answers, mut taken) = mpsc::unbounded_channel();
        *events.prompt.lock().unwrap() = Some((7, answers));
        let (reply, _) = typed(&events, jobs.clone(), "yes").await;
        assert_eq!(reply, ANSWERED.as_bytes());
        let taken = taken.try_recv().unwrap();
        assert_eq!((taken.id, taken.yes), (7, true));
        assert!(worker.try_recv().is_err());
        let (answers, _kept) = mpsc::unbounded_channel();
        *events.prompt.lock().unwrap() = Some((8, answers));
        let (reply, _) = typed(&events, jobs.clone(), "no").await;
        assert_eq!(reply, ANSWERED.as_bytes());
        assert!(events.prompt.lock().unwrap().is_none());

        let (reply, _) = typed(&events, jobs.clone(), "   ").await;
        assert!(String::from_utf8(reply).unwrap().contains("error"));
        let (client, server) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(handle(server, Arc::default(), events.clone(), jobs));
        let (reader, mut writer) = tokio::io::split(client);
        writer
            .write_all(b"{\"command\":\"say\",\"text\":\"yes please open the settings\"}\n")
            .await
            .unwrap();
        let job = worker.recv().await.unwrap();
        assert_eq!(job.request, "yes please open the settings");
        job.events
            .send(TaskEvent::End(Ended {
                kind: crate::task::EndKind::Done,
                text: "ok".into(),
                success: true,
            }))
            .unwrap();
        let line = read_line(&mut BufReader::new(reader)).await.unwrap();
        assert!(matches!(
            serde_json::from_slice(&line),
            Ok(TaskEvent::End(Ended { success: true, .. }))
        ));
        drop(writer);
        task.abort();
    }

    #[tokio::test]
    async fn a_recording_is_a_request_that_answers_nothing_and_anything_else_is_refused() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();
        let send = async |head: String, body: Vec<u8>| {
            let (client, server) = tokio::io::duplex(64 * 1024);
            tokio::spawn(handle(server, Arc::default(), events.clone(), jobs.clone()));
            let (reader, mut writer) = tokio::io::split(client);
            writer.write_all(head.as_bytes()).await.unwrap();
            writer.write_all(&body).await.unwrap();
            (BufReader::new(reader), writer)
        };
        let head = |bytes| format!("{{\"command\":\"voice\",\"bytes\":{bytes}}}\n");

        // Too long is refused before any of it is read; the rest by what it holds.
        let (mut reply, _open) = send(head(MAX_WAV + 1), Vec::new()).await;
        assert_eq!(
            read_line(&mut reply).await.unwrap(),
            NOT_A_RECORDING.as_bytes()
        );
        let (mut reply, _open) = send(head(64), vec![0; 64]).await;
        assert_eq!(
            read_line(&mut reply).await.unwrap(),
            NOT_A_RECORDING.as_bytes()
        );
        assert!(worker.try_recv().is_err());

        let (answers, mut taken) = mpsc::unbounded_channel();
        *events.prompt.lock().unwrap() = Some((7, answers));
        let said = Recording::from_pcm(&[1; 16]).unwrap();
        let wav = said.wav().to_vec();
        // While a task that can hear runs, it is a correction, and the prompt stays open.
        events.supervisor.open();
        events.supervisor.hearing();
        let (mut reply, _open) = send(head(wav.len()), wav.clone()).await;
        assert_eq!(read_line(&mut reply).await.unwrap(), ADDED.as_bytes());
        assert_eq!(
            events.supervisor.take_steer().unwrap().1,
            std::slice::from_ref(&said)
        );
        assert!(events.prompt.lock().unwrap().is_some());
        assert!(taken.try_recv().is_err());

        // Spoken words join it as well, and leave the question open.
        let spoken = events.context();
        assert!(matches!(
            events.route("or whatever", spoken),
            Routed::Reply(ADDED)
        ));
        assert_eq!(events.supervisor.take_steer().unwrap().0, "or whatever");
        assert!(events.prompt.lock().unwrap().is_some());

        // Otherwise it is a request of its own, shown only as a label.
        events.supervisor.close();
        let mut shown = events.tx.subscribe();
        let _open = send(head(wav.len()), wav).await;
        let job = worker.recv().await.unwrap();
        assert_eq!(job.request, VOICE_REQUEST);
        assert_eq!(job.recording, Some(said));
        assert!(matches!(
            shown.recv().await.unwrap(),
            VoiceEvent::Heard { text, done: false } if text == VOICE_REQUEST
        ));
        assert!(taken.try_recv().is_err(), "a recording approves nothing");
    }

    /// A connection to the daemon's handler, as a live session holds one.
    async fn connection(
        events: &Arc<VoiceBus>,
        jobs: &mpsc::UnboundedSender<Job>,
        line: &str,
    ) -> BufReader<tokio::io::DuplexStream> {
        let (mut client, server) = tokio::io::duplex(8192);
        let (events, jobs) = (events.clone(), jobs.clone());
        tokio::spawn(async move { handle(server, Arc::default(), events, jobs).await });
        client.write_all(line.as_bytes()).await.unwrap();
        BufReader::new(client)
    }

    #[tokio::test]
    async fn a_live_models_prompt_takes_a_click_or_typing_and_never_a_yes_of_its_own() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();
        let act = "{\"command\":\"tool\",\"name\":\"do\",\"args\":{\"steps\":[]}}\n";
        for (line, typed) in [
            (act, false),
            ("{\"command\":\"live\",\"request\":\"send it\"}\n", true),
        ] {
            let mut client = connection(&events, &jobs, line).await;
            let mut job = worker.recv().await.unwrap();
            assert_eq!(matches!(job.kind, JobKind::Tool(_)), !typed);
            let approve = TaskEvent::Approve {
                text: "send".into(),
                id: 7,
            };
            job.events.send(approve).unwrap();
            read_line(&mut client).await.unwrap();
            // Its own connection, a spoken yes and a task saying yes: none of them answers.
            let own = b"{\"command\":\"approve\",\"id\":7,\"yes\":true}\n";
            client.get_mut().write_all(own).await.unwrap();
            let spoken = InputContext {
                prompt: Some(7),
                stops: None,
                typed: false,
            };
            assert!(matches!(events.route("yes", spoken), Routed::Reply(STALE)));
            let mut second = connection(
                &events,
                &jobs,
                "{\"command\":\"live\",\"request\":\"yes\"}\n",
            )
            .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(job.answers.try_recv().is_err());
            assert!(events.prompt.lock().unwrap().is_some());
            // The user's own answer does: the bar's button, or typing.
            if typed {
                let typed = InputContext {
                    typed: true,
                    ..spoken
                };
                assert!(matches!(
                    events.route("yes", typed),
                    Routed::Reply(ANSWERED)
                ));
            } else {
                assert!(events.answer(7, true));
            }
            assert!(job.answers.recv().await.unwrap().yes);
            let done = Ended {
                kind: crate::task::EndKind::Done,
                text: "Done.".into(),
                success: true,
            };
            job.events.send(TaskEvent::End(done)).unwrap();
            read_line(&mut client).await.unwrap();
            // The waiting "yes" now runs as a request of its own, not as an answer.
            let queued = worker.recv().await.unwrap();
            assert_eq!(queued.request, "yes");
            drop(queued);
            read_line(&mut second).await.unwrap();
        }
    }

    #[tokio::test]
    async fn the_report_of_a_live_models_step_goes_to_the_model_and_not_to_the_bar() {
        let events = bus();
        let mut bar = events.tx.subscribe();
        let (jobs, mut worker) = mpsc::unbounded_channel();
        let act = "{\"command\":\"tool\",\"name\":\"do\",\"args\":{\"steps\":[]}}\n";
        let mut client = connection(&events, &jobs, act).await;
        let job = worker.recv().await.unwrap();
        let report = "Ran 1 of 2 actions. Controls here: Open; Close.";
        let failed = Ended {
            kind: crate::task::EndKind::Failed,
            text: report.into(),
            success: false,
        };
        job.events.send(TaskEvent::End(failed)).unwrap();
        let told = read_line(&mut client).await.unwrap();
        assert!(String::from_utf8(told).unwrap().contains(report));
        let shown = loop {
            if let VoiceEvent::Status { state, text } = bar.recv().await.unwrap()
                && state == "failed"
            {
                break text;
            }
        };
        assert_eq!(shown, "");
    }

    #[tokio::test]
    async fn the_door_takes_only_tools_that_act_or_read_and_none_while_a_task_runs() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();
        let line = |name: &str| {
            format!("{{\"command\":\"tool\",\"name\":\"{name}\",\"args\":{{}},\"view\":7}}\n")
        };
        for name in ["done", "ask_user", "plan", "approve", "shell"] {
            let mut client = connection(&events, &jobs, &line(name)).await;
            let end: TaskEvent =
                serde_json::from_slice(&read_line(&mut client).await.unwrap()).unwrap();
            assert!(matches!(end, TaskEvent::End(e) if !e.success), "{name}");
        }
        assert!(worker.try_recv().is_err());
        let client = connection(&events, &jobs, &line("script")).await;
        let job = worker.recv().await.unwrap();
        assert!(
            matches!(job.kind, JobKind::Tool(call) if call.name == "script" && call.view == Some(7))
        );
        drop(client);
        while events.running.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        events.running.fetch_add(1, Ordering::SeqCst);
        let mut client = connection(&events, &jobs, &line("do")).await;
        assert_eq!(
            read_line(&mut client).await.unwrap(),
            door::BUSY_ACT.as_bytes()
        );
        assert!(worker.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_view_is_taken_at_most_once_a_second_and_asked_again_it_is_the_same() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();
        events.running.fetch_add(1, Ordering::SeqCst);
        let number = events.supervisor.viewed(vec![1, 2, 3]);
        let first = events.view(&jobs, false).await.unwrap();
        assert_eq!(
            (first.0, first.1.as_slice()),
            (number, [1, 2, 3].as_slice())
        );
        // The video has just taken its picture: a look still gets it.
        events.supervisor.viewed(vec![4]);
        let again = events.view(&jobs, false).await.expect("the recent picture");
        assert_eq!(again.1.as_slice(), [4]);
        // After an action only a new one will do, and a running task takes none here.
        assert!(events.view(&jobs, true).await.is_none());
        assert!(worker.try_recv().is_err());
        // Idle, a new one is asked for at once.
        events.running.store(0, Ordering::SeqCst);
        let after = tokio::spawn({
            let events = events.clone();
            async move { events.view(&jobs, true).await }
        });
        let job = worker.recv().await.unwrap();
        assert_eq!(job.kind, JobKind::View);
        events.supervisor.viewed(vec![5]);
        let done = Ended {
            kind: crate::task::EndKind::Done,
            text: String::new(),
            success: true,
        };
        job.events.send(TaskEvent::End(done)).unwrap();
        assert_eq!(after.await.unwrap().unwrap().1.as_slice(), [5]);
    }

    #[tokio::test]
    async fn one_request_waits_behind_the_agent_and_more_are_refused() {
        let events = bus();
        let (jobs, mut worker) = mpsc::unbounded_channel();

        events.running.store(1, Ordering::SeqCst);
        let (client, server) = tokio::io::duplex(64 * 1024);
        let waiting = tokio::spawn(handle(server, Arc::default(), events.clone(), jobs.clone()));
        let (reader, mut writer) = tokio::io::split(client);
        writer
            .write_all(b"{\"command\":\"say\",\"text\":\"while you work\"}\n")
            .await
            .unwrap();
        let job = worker.recv().await.unwrap();
        assert_eq!(job.request, "while you work");
        job.events
            .send(TaskEvent::End(Ended {
                kind: crate::task::EndKind::Done,
                text: "ok".into(),
                success: true,
            }))
            .unwrap();
        assert!(matches!(
            serde_json::from_slice(&read_line(&mut BufReader::new(reader)).await.unwrap()),
            Ok(TaskEvent::End(Ended { success: true, .. }))
        ));
        drop(writer);
        waiting.abort();

        // The waiting one has not ended for the count yet: a further request is refused at once
        // with an end of its own, and never reaches the agent.
        events.running.store(2, Ordering::SeqCst);
        let (reply, refused) = typed(&events, jobs, "a third one").await;
        assert!(matches!(
            serde_json::from_slice(&reply),
            Ok(TaskEvent::End(Ended {
                kind: crate::task::EndKind::Failed,
                ..
            }))
        ));
        assert!(
            worker.try_recv().is_err(),
            "a refused request is not queued"
        );
        refused.abort();
    }
}
