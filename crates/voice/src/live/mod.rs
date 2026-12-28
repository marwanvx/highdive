//! Live conversation: the microphone goes to a model that answers aloud. One adapter layer
//! ([`Protocol`]) says each maker's words, [`socket`] carries them and [`session`] acts on them
//! (see docs/architecture/voice.md).
use serde_json::Value;

pub mod bidi;
pub mod devices;
pub mod echo;
pub mod gemini;
pub mod openai;
pub mod prompt;
pub mod rtc;
#[cfg(test)]
mod rtc_tests;
pub mod session;
pub mod socket;
#[cfg(test)]
mod tests;
pub mod video;
#[cfg(test)]
mod wire_tests;

/// A tool call as the model wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// What the session tells the model, apart from its audio.
#[derive(Debug, PartialEq)]
pub enum Command {
    /// The next frame of video.
    Picture(Vec<u8>),
    /// A full picture and words about it as a message of its own, for a model that takes one
    /// ([`Protocol::stills`]). With `silent` the model does not answer it.
    Show {
        jpeg: Option<Vec<u8>>,
        text: String,
        silent: bool,
    },
    Result {
        call: Call,
        ok: bool,
        text: String,
        /// A [`Command::Show`] follows, which is what the model should answer.
        shows: bool,
    },
    /// An update about a task: `speak` asks the model to say it, else it only knows.
    News {
        text: String,
        speak: bool,
        /// The request of the model's that this answers, where the maker names one.
        delegation: Option<String>,
    },
    End,
}

/// What the model tells the session.
#[derive(Debug, PartialEq)]
pub enum Event {
    Ready,
    /// PCM at [`Protocol::output_rate`].
    Audio(Vec<i16>),
    Interrupted,
    /// Fragments of both transcripts.
    Heard(String),
    Said(String),
    Call(Call),
    /// GPT-Live hands work over without saying what: the id to answer under.
    Delegated(String),
    /// What the maker's usage counts come to so far in this session, in nano-USD.
    Cost(u64),
    /// The model's turn ended with nothing in it, though an answer was due.
    Lost,
    /// The screen cannot be shown to it after all, and why; the talk goes on with sound.
    Blind(String),
}

/// One frame from the server, decoded.
#[derive(Debug, PartialEq)]
pub enum Decoded {
    Event(Event),
    /// The maker asks us to connect again to the same session.
    Reconnect,
    /// The session is over on the server.
    Closed,
    Trouble(Failure),
}

/// Why a session failed, in words of our own: nothing the server wrote is shown or kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Key,
    Credit,
    Model,
    Region,
    Limit,
    Busy,
    Network,
    Silent,
    Closed,
    /// The server did not take a message of ours.
    Rejected,
}

impl Failure {
    /// The sentence for the user.
    pub fn sentence(self, maker: &str) -> String {
        match self {
            Self::Key => format!(
                "{maker} rejected the key. Paste a new one in Settings, under Live conversation."
            ),
            Self::Credit => {
                format!(
                    "The {maker} account has no credit or reached its spending limit. Add credit with {maker}."
                )
            }
            Self::Model => format!(
                "This live model is not available to your {maker} account. Choose another one."
            ),
            Self::Region => format!(
                "{maker} does not offer live conversation in your country. Choose another company's model."
            ),
            Self::Limit => format!("{maker}'s usage limit is reached. Try again later."),
            Self::Busy => format!("{maker} is not available right now. Try again."),
            Self::Network => format!("No connection to {maker}. Check your network."),
            Self::Silent => format!("{maker} stopped answering."),
            Self::Closed => format!("{maker} ended the session."),
            Self::Rejected => {
                format!("{maker} did not accept what Highdive sent. Check for a newer Highdive.")
            }
        }
    }

    /// Whether a running session cannot go on after it.
    pub(crate) fn fatal(self) -> bool {
        matches!(
            self,
            Self::Key | Self::Credit | Self::Model | Self::Region | Self::Limit
        )
    }

    /// Both makers' error codes, in any case; anything else is None.
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        let code = code.to_ascii_lowercase();
        Some(match code.as_str() {
            "authentication" | "unauthenticated" | "invalid_api_key" | "permission_denied" => {
                Self::Key
            }
            "payment_required"
            | "failed_precondition"
            | "insufficient_quota"
            | "credit_balance_exhausted" => Self::Credit,
            c if c.ends_with("spend_limit_exceeded")
                || c == "organization_usage_limit_exceeded" =>
            {
                Self::Credit
            }
            "model_not_found" | "invalid_model" | "not_found" => Self::Model,
            "unsupported_country_region_territory" => Self::Region,
            "rate_limit_exceeded"
            | "quota_exceeded"
            | "too_many_requests"
            | "resource_exhausted"
            | "slow_down" => Self::Limit,
            "api_error"
            | "server_error"
            | "service_unavailable"
            | "server_is_overloaded"
            | "deadline_exceeded"
            | "internal"
            | "unavailable" => Self::Busy,
            "invalid_request"
            | "invalid_request_error"
            | "invalid_argument"
            | "parameter_unknown" => Self::Rejected,
            _ => return None,
        })
    }

    pub(crate) fn from_status(status: u16, code: &str) -> Self {
        let named = Self::from_code(code);
        match status {
            401 => Self::Key,
            402 => Self::Credit,
            403 => named.unwrap_or(Self::Key),
            404 => Self::Model,
            429 => named.unwrap_or(Self::Limit),
            500.. => Self::Busy,
            _ => named.unwrap_or(Self::Rejected),
        }
    }
}

/// What a session is told at its start.
pub struct Setup {
    pub instructions: String,
    /// Function tools, for the makers that take them.
    pub tools: Vec<Value>,
}

/// One maker's wire format. It does no I/O.
pub trait Protocol: Send {
    fn maker(&self) -> &'static str;
    fn output_rate(&self) -> u32;
    /// Whether the model calls the tools; else it only hands work over ([`Event::Delegated`]).
    fn calls_tools(&self) -> bool {
        true
    }
    /// Whether a picture can be sent mid-session.
    fn pictures(&self) -> bool {
        true
    }
    /// Whether it takes [`Command::Show`].
    fn stills(&self) -> bool {
        false
    }
    /// Whether an update can reach the model outside a tool result.
    fn takes_news(&self) -> bool {
        true
    }
    /// A request to make before the socket, as an HTTPS POST of JSON.
    fn create(&self) -> Option<(String, Value)> {
        None
    }
    fn created(&mut self, _response: &Value) -> Result<(), Failure> {
        Ok(())
    }
    /// The socket's address and headers; the key is in a header, never the address.
    fn socket(&self) -> (String, Vec<(&'static str, String)>);
    /// Sent as soon as the socket is open.
    fn opening(&mut self) -> Vec<String>;
    fn audio(&mut self, pcm: &[i16]) -> String;
    fn encode(&mut self, command: &Command) -> Vec<String>;
    fn decode(&mut self, frame: &str) -> Vec<Decoded>;
    fn closing(&mut self) -> Vec<String>;
    /// Prepare to connect again after a lost connection; false when the maker allows none.
    fn resume(&mut self) -> bool;
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub(crate) fn pcm_base64(pcm: &[i16]) -> String {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    base64(&bytes)
}

/// Odd or damaged audio is dropped rather than played as noise.
pub(crate) fn pcm_from(data: &str) -> Vec<i16> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap_or_default();
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect()
}

/// Connect to the model of a setting. GPT-Live sees the screen only over WebRTC
/// ([`rtc`]); everything else goes over [`socket`].
pub fn open(
    model: &highdive_core::live::Model,
    key: String,
    setup: Setup,
    screen: bool,
    base: Option<&str>,
) -> session::Link {
    if screen && model.screen && model.delegates() {
        let gpt = openai::GptLive::new(model.id, key, setup, base);
        rtc::open(gpt, video::fetch)
    } else {
        socket::open(protocol(model, key, setup, base))
    }
}

/// The model of a setting, ready to connect with `key`. `base` replaces the maker's address in
/// tests, and only with a made-up key.
pub fn protocol(
    model: &highdive_core::live::Model,
    key: String,
    setup: Setup,
    base: Option<&str>,
) -> Box<dyn Protocol> {
    if model.provider == "openai" {
        Box::new(openai::GptLive::new(model.id, key, setup, base))
    } else if model.id == "gemini-4-live" {
        Box::new(bidi::GeminiBidi::new(model.id, key, setup, base))
    } else {
        Box::new(gemini::Gemini::new(model.id, key, setup, base))
    }
}
