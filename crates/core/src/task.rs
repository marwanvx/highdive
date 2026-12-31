//! One agent task over the control socket. This crate cannot name the agent, so the daemon hands each
//! request to a worker the embedder starts and relays what the worker reports. The same lines drive
//! the terminal, the voice client and the bar.
use crate::supervisor::Supervisor;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc::UnboundedReceiver, mpsc::UnboundedSender, oneshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EndKind {
    Done,
    Partial,
    /// The agent needs the user: answer with the next request.
    Asked,
    /// The model stopped talking without finishing the task.
    Said,
    Paused,
    Stopped,
    /// The daily cap is reached.
    Refused,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub kind: EndKind,
    pub text: String,
    pub success: bool,
}

impl Ended {
    pub fn succeeded(&self) -> bool {
        match self.kind {
            EndKind::Done => self.success,
            EndKind::Said => !self.text.trim().is_empty(),
            _ => false,
        }
    }

    pub fn admission_refused(&self) -> bool {
        self.kind == EndKind::Failed && self.text == BUSY
    }
}

pub(crate) const BUSY: &str = "The agent is busy. One request is already waiting.";

/// What one model reply cost: numbers only. `None` is unknown, never zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// From sending the request to the first output.
    pub first_ms: Option<u64>,
    /// From sending the request to the end of the reply (Codex: to its first call or message).
    pub end_ms: Option<u64>,
    /// All input tokens, cached ones included.
    pub input: Option<u64>,
    pub cached: Option<u64>,
    /// All output tokens, thinking included.
    pub output: Option<u64>,
    pub thinking: Option<u64>,
    /// Tool calls in the reply, a `do` call counted as its steps.
    pub actions: u32,
    /// How many of them only looked or waited.
    #[serde(default)]
    pub looks: u32,
}

/// The line `highdive timing` shows.
impl std::fmt::Display for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("reply")?;
        for (name, value) in [
            ("first_ms", self.first_ms),
            ("end_ms", self.end_ms),
            ("input", self.input),
            ("cached", self.cached),
            ("output", self.output),
            ("thinking", self.thinking),
        ] {
            match value {
                Some(n) => write!(f, " {name}={n}")?,
                None => write!(f, " {name}=?")?,
            }
        }
        write!(f, " actions={}", self.actions)
    }
}

/// Fixed diagnostic milestones. No request, tool arguments or model text. The daemon adds a cleaned
/// reason to a failure (`control::cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Round,
    CallbackReceived,
    CallValidated,
    DispatchFinished,
    PngReady,
    EncodeFailed,
    ResponseFlushed,
    FirstInbound,
    /// The model sent nothing for too long and was asked again.
    NoAnswer,
    LaunchTimeout,
    InventoryUnavailable,
    HandlerUnknown,
    NoMatchingWindow,
    AmbiguousWindows,
    ActivationFailed,
    ActivationUnconfirmed,
    FrameMismatch,

    Capture,
    Verify,
    OpenUnresolved,
    LaunchFocus,
    BrowserReuse,
    BrowserLaunch,
    FocusConfirmed,
    CaptureOk,
    FrameUnchanged,
    CaptureFailed,
    CaptureTimeout,
    CaptureStreamClosed,
    CaptureMaskFailed,
    CaptureFocusBlocked,
    FocusChanged,
    FocusUnknown,
    ActionLimit,
    Correction,
    ApprovalDeclined,
    PolicyDenied,
    VisualChanging,
    VisualUnchanged,
    AgentReportedFailure,
    UnknownTool,
    InvalidToolArguments,
    LaunchAlreadySent,
    EngineLaunchFailed,
    SignInRequired,
    ForbiddenTool,
    ProtocolError,
    EngineFailed,
    DesktopUnavailable,
    SharingDenied,
    SessionStartFailed,

    FocusUnconfirmed,
    Wait,
    Headers,
    Send,
    FirstData,
    StreamEnd,
    Model,
    Reply(Reply),
}

/// One line of a running task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum TaskEvent {
    /// Internal progress, consumed by the daemon before forwarding to clients.
    Progress {
        phase: Phase,
    },
    Call {
        text: String,
    },
    /// An irreversible action announced before automatic dispatch.
    Risky {
        text: String,
    },
    Result {
        ok: bool,
        text: String,
    },
    /// The agent's words to the user while its task goes on. Only shown (and spoken): it answers
    /// no prompt and changes nothing.
    Answer {
        text: String,
    },
    /// The task is held up by something only the user can do; an empty text means the wait is
    /// over.
    Waiting {
        text: String,
        /// Restarting Highdive as administrator would end the wait.
        #[serde(default)]
        administrator: bool,
    },
    /// The trusted prompt: the client answers with `approve` and this `id`, and silence is a no.
    Approve {
        text: String,
        id: u64,
    },
    /// The agent's drawing for the overlay, empty shapes to clear it. Only the bar shows it, so it
    /// never reaches an `ask` client.
    Annotate {
        shapes: Vec<crate::overlay::Shape>,
        seconds: u32,
    },
    /// Highdive's own pointer. Only the bar shows it.
    Pointer {
        cue: crate::overlay::Cue,
    },
    End(Ended),
}

/// The longest request or correction, in characters of any script.
pub const MAX_REQUEST_CHARS: usize = 8000;

/// The longest line a client may send: every character of a request as JSON's longest escape
/// (`\u0000`, six bytes), and room for the fields around it.
pub const MAX_REQUEST_FRAME: usize = MAX_REQUEST_CHARS * 6 + 1024;

/// Longest text of a line, in characters and in bytes as JSON writes it, so that a frame always
/// fits the 4096-byte limit whatever the script.
pub const MAX_LINE_TEXT: usize = 1000;
const MAX_LINE_BYTES: usize = 3900;

pub fn clip(text: &str) -> String {
    clip_to(text, MAX_LINE_TEXT, "")
}

/// [`clip`], leaving room in the line for `after`.
pub fn clip_to(text: &str, chars: usize, after: &str) -> String {
    let escaped = |c: char| match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        ..' ' => 6,
        c => c.len_utf8(),
    };
    let mut room = MAX_LINE_BYTES.saturating_sub(after.chars().map(escaped).sum());
    text.chars()
        .take(chars)
        .take_while(|&c| {
            let fits = escaped(c) <= room;
            room = room.saturating_sub(escaped(c));
            fits
        })
        .collect()
}

/// What the user decided about the prompt with this id. An answer for any other id is ignored, so an
/// approval is bound to the one action it was asked for and an old answer cannot allow a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    pub yes: bool,
}

/// A live model's tool call, by its catalogue name. `view` numbers the picture that positions in it,
/// 0 to 1000 each way, are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub name: String,
    pub args: serde_json::Value,
    pub view: Option<u64>,
}

/// The longest result a live model gets, in characters.
pub const MAX_RESULT: usize = 8000;

/// What the worker is to do with a [`Job`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// Run the request on the chosen provider.
    Ask,
    /// Run a live model's tool call, with no model of ours.
    Tool(ToolCall),
    /// Take a filtered view of the desktop for [`Supervisor::view`].
    View,
}

/// One request for the worker. Dropping `events` without an `End` fails the task.
pub struct Job {
    pub request: String,
    /// What the user said, when the model is to hear it itself. `request` is then only a label.
    pub recording: Option<crate::recording::Recording>,
    pub kind: JobKind,
    pub events: UnboundedSender<TaskEvent>,
    /// The answers to `Approve` events, from the asking client or the bar. Closed when the client is gone.
    pub answers: UnboundedReceiver<Answer>,
    /// Fires when the client hangs up: stop the task.
    pub cancel: oneshot::Receiver<()>,
    /// `Supervisor::stops` when the request was queued. A stop since then was meant for this request
    /// too, whether it was waiting behind a task or only not picked up yet, so it never starts.
    pub stops: u64,
}

/// Requests in arrival order; the worker runs them one at a time.
pub struct Jobs {
    pub(crate) queue: UnboundedReceiver<Job>,
    pub(crate) supervisor: Supervisor,
}

impl Jobs {
    /// The queue a worker reads, and where its requests are put.
    pub fn channel(supervisor: Supervisor) -> (tokio::sync::mpsc::UnboundedSender<Job>, Self) {
        let (jobs, queue) = tokio::sync::mpsc::unbounded_channel();
        (jobs, Self { queue, supervisor })
    }

    pub async fn next(&mut self) -> Option<Job> {
        self.queue.recv().await
    }

    /// The daemon's stop: the worker's tools must read this one, so that a stop from the socket
    /// reaches them without the worker's help.
    pub fn supervisor(&self) -> Supervisor {
        self.supervisor.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clipped_text_fits_a_frame_in_any_script() {
        for c in ["a", "é", "東", "😀", "\"", "\n", "\u{1}", "😀\n"] {
            let text = clip(&c.repeat(5000));
            let line = serde_json::to_vec(&TaskEvent::Answer { text }).unwrap();
            assert!(line.len() < 4000, "{c:?}: {}", line.len());
        }
        assert_eq!(clip(&"a".repeat(5000)).len(), MAX_LINE_TEXT);
    }
}
