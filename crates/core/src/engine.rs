//! Turn-based engines. An engine owns the model conversation; the host owns every effect.
//! Minimal shape from agent-loop/design.md, to be merged with the tool registry (task 1.1).
use serde_json::Value;
use std::fmt;

pub mod codex;

/// A frame of the focused window, already filtered by the capture layer.
pub struct Image {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl Image {
    pub fn data_url(&self) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = format!("data:{};base64,", self.mime);
        for c in self.bytes.chunks(3) {
            let n = c
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..=c.len() {
                out.push(char::from(A[(n >> (18 - 6 * i) & 63) as usize]));
            }
            out.extend(std::iter::repeat_n('=', 2 - (c.len() - 1)));
        }
        out
    }
}

/// One catalogue tool: fixed name and JSON schema.
#[derive(Clone)]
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

    /// Whether the local desktop can still safely provide a turn or tool result.
    fn desktop_ready(&mut self) -> impl Future<Output = Result<(), EngineError>> {
        async { Ok(()) }
    }

    /// Whether this turn may still send the request or any tool result.
    fn sharing_allowed(&self) -> bool {
        true
    }

    /// Ready once the user stopped the task. An engine that is waiting for the model must then give
    /// the turn up instead of waiting for a reply that may never come.
    fn stopped(&self) -> impl Future<Output = ()> {
        std::future::pending()
    }
}

pub trait Engine {
    /// One request on the warm thread; returns the agent's final text.
    fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> impl Future<Output = Result<String, EngineError>>;
}

/// What every surface says while no provider is chosen.
pub const NO_PROVIDER: &str = "Choose a provider in Settings → Provider. Nothing was sent.";

#[derive(Debug)]
pub enum EngineError {
    /// No provider is chosen, so nothing may be sent.
    NoConsent,
    /// Sharing was withdrawn or the destination changed during the task.
    SharingChanged,
    DesktopUnavailable(String),
    Launch(String),
    NotSignedIn,
    /// The model tried to leave the catalogue (shell, MCP, file write, web); the turn was cancelled.
    Forbidden(String),
    Protocol(String),
    Failed(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConsent => f.write_str(NO_PROVIDER),
            Self::SharingChanged => {
                f.write_str("The provider changed in Settings, so the task was stopped.")
            }
            Self::DesktopUnavailable(reason) => f.write_str(reason),
            Self::Launch(e) => write!(f, "could not start Codex: {e}"),
            Self::NotSignedIn => f.write_str("sign in to Codex with ChatGPT first"),
            Self::Forbidden(what) => write!(f, "Codex tried a tool outside the catalogue: {what}"),
            Self::Protocol(e) => write!(f, "Codex app-server: {e}"),
            Self::Failed(e) => write!(f, "Codex turn failed: {e}"),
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
