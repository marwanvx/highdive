//! Live models: the microphone goes to a model that answers aloud. One adapter layer
//! ([`Protocol`]) says each maker's words, [`socket`] carries them and [`session`] acts on them
//! (see docs/architecture/voice.md).
use highdive_core::debuglog::{self, Entry};
use serde_json::Value;

pub mod bidi;
pub mod devices;
pub mod echo;
pub mod gemini;
pub mod minicpm;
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
    /// The connection went, and it is being made again; [`Event::Ready`] follows.
    Away(Failure),
    /// The next [`Event::Ready`] is of a new session, which knows nothing of the talk so far.
    Anew,
}

/// One frame from the server, decoded.
#[derive(Debug, PartialEq)]
pub enum Decoded {
    Event(Event),
    /// The maker asks us to connect again to the same session.
    Reconnect,
    /// The session is over on the server.
    Closed,
    Trouble(Failed),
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
    /// The line took nothing for too long.
    Slow,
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
                "{maker} rejected the key. Paste a new one in Settings, under AI provider and key."
            ),
            Self::Credit => {
                format!(
                    "The {maker} account has no credit or reached its spending limit. Add credit with {maker}."
                )
            }
            Self::Model => format!(
                "This live model is not available to your {maker} account. Choose another one."
            ),
            Self::Region => {
                format!("{maker} does not offer this model in your country. Choose another one.")
            }
            Self::Limit => format!("{maker}'s usage limit is reached. Try again later."),
            Self::Busy => format!("{maker} is not available right now. Try again."),
            Self::Network => format!("No connection to {maker}. Check your network."),
            Self::Slow => "Your internet connection is too slow for a live model right now.".into(),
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

    /// Its fixed name, for the debug log.
    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Credit => "credit",
            Self::Model => "model",
            Self::Region => "region",
            Self::Limit => "limit",
            Self::Busy => "busy",
            Self::Network => "network",
            Self::Slow => "slow",
            Self::Silent => "silent",
            Self::Closed => "closed",
            Self::Rejected => "rejected",
        }
    }

    /// Both makers' error codes, in any case; anything else is None.
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        known(code).map(|(_, why)| why)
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

/// The makers' error codes: apart from a close frame's words, all that is ever kept of what they
/// say.
const CODES: &[(&str, Failure)] = &[
    ("authentication", Failure::Key),
    ("unauthenticated", Failure::Key),
    ("invalid_api_key", Failure::Key),
    ("permission_denied", Failure::Key),
    ("payment_required", Failure::Credit),
    ("failed_precondition", Failure::Credit),
    ("insufficient_quota", Failure::Credit),
    ("credit_balance_exhausted", Failure::Credit),
    ("organization_usage_limit_exceeded", Failure::Credit),
    ("model_not_found", Failure::Model),
    ("invalid_model", Failure::Model),
    ("not_found", Failure::Model),
    ("unsupported_country_region_territory", Failure::Region),
    ("rate_limit_exceeded", Failure::Limit),
    ("quota_exceeded", Failure::Limit),
    ("too_many_requests", Failure::Limit),
    ("resource_exhausted", Failure::Limit),
    ("slow_down", Failure::Limit),
    ("api_error", Failure::Busy),
    ("server_error", Failure::Busy),
    ("service_unavailable", Failure::Busy),
    ("server_is_overloaded", Failure::Busy),
    ("deadline_exceeded", Failure::Busy),
    ("internal", Failure::Busy),
    ("unavailable", Failure::Busy),
    ("invalid_request", Failure::Rejected),
    ("invalid_request_error", Failure::Rejected),
    ("invalid_argument", Failure::Rejected),
    ("parameter_unknown", Failure::Rejected),
    // ModelBest's realtime errors.
    ("worker_busy", Failure::Busy),
    ("init_timeout", Failure::Rejected),
    ("input_mode_error", Failure::Rejected),
];

/// A maker's code as our own copy of the word.
fn known(code: &str) -> Option<(&'static str, Failure)> {
    let code = code.to_ascii_lowercase();
    if code.ends_with("spend_limit_exceeded") {
        return Some(("spend_limit_exceeded", Failure::Credit));
    }
    CODES.iter().find(|(word, _)| *word == code).copied()
}

/// Why a session failed, with what tells one cause from another: fixed words and numbers only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub why: Failure,
    /// The maker's error code, or a word of ours for what its close frame said.
    pub code: Option<&'static str>,
    /// An HTTP status, or from 1000 on a WebSocket close code.
    pub number: Option<u16>,
    /// The kind of message that went to the server last.
    pub last: Option<&'static str>,
}

impl From<Failure> for Failed {
    fn from(why: Failure) -> Self {
        Self {
            why,
            code: None,
            number: None,
            last: None,
        }
    }
}

impl Failed {
    /// The sentence for the user, with the code and number for a report.
    pub fn sentence(self, maker: &str) -> String {
        let number = self.number.map(|n| match n {
            1000.. => format!("close code {n}"),
            _ => format!("HTTP {n}"),
        });
        let detail: Vec<String> = self
            .code
            .map(str::to_owned)
            .into_iter()
            .chain(number)
            .collect();
        let sentence = self.why.sentence(maker);
        if detail.is_empty() {
            sentence
        } else {
            format!("{sentence} ({})", detail.join(", "))
        }
    }

    /// From the `error` object of a message or a response, whose HTTP status is `status`.
    pub(crate) fn from_error(error: &Value, status: Option<u16>, unknown: Failure) -> Self {
        let code = ["code", "status", "type"]
            .iter()
            .find_map(|key| known(error[*key].as_str()?));
        let number = status.or_else(|| {
            let code = &error["code"];
            let number = code.as_u64().or_else(|| code.as_str()?.parse().ok())?;
            u16::try_from(number)
                .ok()
                .filter(|n| (100..600).contains(n))
        });
        let why = match number {
            Some(number) => Failure::from_status(number, code.map_or("", |c| c.0)),
            None => code.map_or(unknown, |c| c.1),
        };
        Self {
            number,
            code: code.map(|c| c.0),
            ..why.into()
        }
    }
}

/// A step of a live conversation in the debug log.
pub(crate) fn record(what: &'static str, failed: Option<Failed>) {
    debuglog::record(Entry::Live {
        what,
        why: failed.map(|f| f.why.name()),
        error: failed.and_then(|f| f.code),
        code: failed.and_then(|f| f.number),
        last: failed.and_then(|f| f.last),
        request: None,
    });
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
    /// The message for a chunk of microphone audio, or None when the adapter holds the chunk for
    /// now: MiniCPM sends a whole second of sound at a time, not every 20 ms piece.
    fn audio(&mut self, pcm: &[i16]) -> Option<String>;
    fn encode(&mut self, command: &Command) -> Vec<String>;
    fn decode(&mut self, frame: &str) -> Vec<Decoded>;
    fn closing(&mut self) -> Vec<String>;
    /// Prepare to connect again after a lost connection; false when the maker allows none.
    fn resume(&mut self) -> bool;
    /// Forget the session, so that the next connection begins a new one; false when it is ending or
    /// `resume` does that already.
    fn restart(&mut self) -> bool {
        false
    }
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
        socket::open(protocol(model, key, setup, screen, base))
    }
}

/// The model of a setting, ready to connect with `key`. `base` replaces the maker's address in
/// tests, and only with a made-up key. `screen` is whether the screen is to be shared: MiniCPM's
/// mode is fixed at the connection, so it must know now.
pub fn protocol(
    model: &highdive_core::live::Model,
    key: String,
    setup: Setup,
    screen: bool,
    base: Option<&str>,
) -> Box<dyn Protocol> {
    if model.provider == "openai" {
        Box::new(openai::GptLive::new(model.id, key, setup, base))
    } else if model.provider == "modelbest" {
        Box::new(minicpm::MiniCPM::new(key, setup, screen, base))
    } else if model.id == "gemini-4-live" {
        Box::new(bidi::GeminiBidi::new(model.id, key, setup, base))
    } else {
        Box::new(gemini::Gemini::new(model.id, key, setup, base))
    }
}
