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

/// Fixed diagnostic milestones. No request, tool arguments or model text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Round,
    Capture,
    Verify,
    OpenUnresolved,
    LaunchFocus,
    FocusUnconfirmed,
    Wait,
    Headers,
    Send,
    FirstData,
    StreamEnd,
    Model,
}

/// One line of a running task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum TaskEvent {
    /// Internal progress, consumed by the daemon before forwarding to clients.
    Progress {
        phase: Phase,
    },
    /// A tool call is starting.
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
    End(Ended),
}

/// Longest text of a line, so a frame always fits the 4096-byte limit.
pub const MAX_LINE_TEXT: usize = 1000;

pub fn clip(text: &str) -> String {
    text.chars().take(MAX_LINE_TEXT).collect()
}

/// What the user decided about the prompt with this id. An answer for any other id is ignored, so an
/// approval is bound to the one action it was asked for and an old answer cannot allow a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    pub yes: bool,
}

/// One request for the worker. Dropping `events` without an `End` fails the task.
pub struct Job {
    pub request: String,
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
    pub async fn next(&mut self) -> Option<Job> {
        self.queue.recv().await
    }

    /// The daemon's stop: the worker's tools must read this one, so that a stop from the socket
    /// reaches them without the worker's help.
    pub fn supervisor(&self) -> Supervisor {
        self.supervisor.clone()
    }
}
