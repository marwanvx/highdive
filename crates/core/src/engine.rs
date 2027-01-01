//! Turn-based engines. An engine owns the model conversation; the host owns every effect.
use serde_json::Value;
use std::fmt;

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod plan;
mod process;
#[cfg(test)]
mod transcript;

/// A frame of the focused window, already filtered by the capture layer.
pub struct Image {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl Image {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.base64())
    }

    fn base64(&self) -> String {
        use base64::{Engine, prelude::BASE64_STANDARD};
        BASE64_STANDARD.encode(&self.bytes)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

pub struct ToolOutput {
    pub ok: bool,
    pub text: String,
    pub image: Option<Image>,
}

/// Goes before what the user sent while a task ran. A question must not end or derail the task.
pub const STEERED: &str = "[The user sent this while you were working. If it is a question, answer it in a sentence or two in the same reply as your next action, and carry on. If it changes the task, follow it.]";

/// Follows a reply that only answered the user, so that the task goes on.
pub const ANSWER_SHOWN: &str = "[Your words were shown to the user. The task still stands: go on with it. Call done only if it is finished or the user wanted it to end.]";

/// Follows a reply with no words and no call, which is asked for once more.
pub const EMPTY_REPLY: &str =
    "[Your last reply was empty. Answer the user, take the next step, or call done.]";

/// Follows an end in the middle of a task: words alone, or a done that says it failed.
pub const UNFINISHED: &str = "[Is everything the user asked for done? If it is, or only the user can go on, call done with your answer. If you can still do something about what is missing or wrong, go on.]";

/// The registry side. `call` must pass the action-safety executor before any effect.
pub trait ToolHost {
    fn progress(&mut self, _phase: crate::task::Phase) {}

    /// A validated terminal tool supplied the outcome. No assistant prose is needed.
    fn finished(&self) -> bool {
        false
    }

    fn call(&mut self, name: &str, args: Value) -> impl Future<Output = ToolOutput>;

    /// The provider accepted the turn. Accounting must not depend on it finishing.
    fn turn_started(&mut self) {}

    fn desktop_ready(&mut self) -> impl Future<Output = Result<(), EngineError>> {
        async { Ok(()) }
    }

    /// Whether this turn may still send the request or any tool result.
    fn sharing_allowed(&self) -> bool {
        true
    }

    /// What the user added to the task since the last call: text and recordings.
    fn added(&mut self) -> Option<(String, Vec<crate::recording::Recording>)> {
        None
    }

    /// The engine could not add it to this turn.
    fn add_later(&mut self, _text: String, _recordings: Vec<crate::recording::Recording>) {}

    /// Something the model wrote to the user during the turn.
    fn said(&mut self, _text: &str) {}

    /// The turn ended with `reply`: what to say to the model in a further turn, if the task must
    /// go on.
    fn carry_on(&mut self, _reply: &str) -> Option<String> {
        None
    }

    /// Ready once the user stopped the task. An engine that is waiting for the model must then give
    /// the turn up instead of waiting for a reply that may never come.
    fn stopped(&self) -> impl Future<Output = ()> {
        std::future::pending()
    }
}

pub const NO_PROVIDER: &str =
    "Choose a provider in Settings → AI provider and key. Nothing was sent.";

/// The user's own program that runs the conversation on their plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Codex,
    Claude,
    Antigravity,
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Antigravity => "Antigravity",
        })
    }
}

#[derive(Debug)]
pub enum EngineError {
    /// No provider is chosen, so nothing may be sent.
    NoConsent,
    /// Sharing was withdrawn or the destination changed during the task.
    SharingChanged,
    DesktopUnavailable(String),
    Launch(Program, String),
    NotSignedIn(Program),
    /// The model tried to leave the catalogue (shell, MCP, file write, web); the turn was cancelled.
    Forbidden(Program, String),
    Protocol(Program, String),
    Failed(Program, String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConsent => f.write_str(NO_PROVIDER),
            Self::SharingChanged => {
                f.write_str("The provider changed in Settings, so the task was stopped.")
            }
            Self::DesktopUnavailable(reason) => f.write_str(reason),
            Self::Launch(program, e) => write!(f, "could not start {program}: {e}"),
            Self::NotSignedIn(Program::Codex) => f.write_str("sign in to Codex with ChatGPT first"),
            Self::NotSignedIn(Program::Claude) => {
                f.write_str("sign in to Claude Code with your Claude plan first")
            }
            Self::NotSignedIn(Program::Antigravity) => {
                f.write_str("sign in to Antigravity with Google first")
            }
            Self::Forbidden(program, what) => {
                write!(f, "{program} tried a tool outside the catalogue: {what}")
            }
            Self::Protocol(program, e) => write!(f, "{program} connection: {e}"),
            Self::Failed(program, e) => write!(f, "{program} turn failed: {e}"),
        }
    }
}

impl std::error::Error for EngineError {}

#[cfg(test)]
mod tests {
    use super::Image;

    #[test]
    fn base64_pads_every_length() {
        for (bytes, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            let url = Image {
                mime: "image/png",
                bytes: bytes.into(),
            }
            .data_url();
            assert_eq!(url, format!("data:image/png;base64,{want}"));
        }
    }
}
