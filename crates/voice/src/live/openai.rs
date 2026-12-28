//! GPT-Live's words, over its WebSocket or a WebRTC data channel ([`super::rtc`]), with client
//! delegation: the model says only that it hands work over, and Highdive takes the request from the
//! transcript. Fields and names are those of OpenAI's documents and SDK (openai-python 3.76.1).
use super::{Command, Decoded, Event, Failure, Protocol, Setup, pcm_base64, pcm_from};
use serde_json::{Value, json};

const ADDRESS: &str = "wss://api.openai.com";
/// An append holds at most 500 tokens.
const APPEND: usize = 1500;
/// How much of the talk a new connection is told.
const HISTORY: usize = 3000;

pub struct GptLive {
    model: &'static str,
    key: String,
    setup: Setup,
    base: Option<String>,
    events: u64,
    /// The end of the talk so far, for a new connection.
    history: String,
    /// Delegations of this connection: an older id means nothing to a new one.
    delegations: Vec<String>,
    closing: bool,
    /// What earlier connections were billed, and this one so far, in nano-USD.
    spent: u64,
    billed: u64,
}

impl GptLive {
    pub fn new(model: &'static str, key: String, setup: Setup, base: Option<&str>) -> Self {
        Self {
            model,
            key,
            setup,
            base: base.map(|b| b.trim_end_matches('/').to_owned()),
            events: 0,
            history: String::new(),
            delegations: Vec::new(),
            closing: false,
            spent: 0,
            billed: 0,
        }
    }

    fn id(&mut self) -> String {
        self.events += 1;
        format!("hd{}", self.events)
    }

    fn remember(&mut self, words: &str) {
        self.history.push_str(words);
        let extra = self.history.chars().count().saturating_sub(HISTORY);
        if let Some((cut, _)) = self.history.char_indices().nth(extra).filter(|_| extra > 0) {
            self.history.drain(..cut);
        }
    }

    /// $0.05 a minute, billed per second, of which the first 15 are always charged, and $0.02
    /// more for each minute of video.
    fn cost(&mut self, usage: &Value) -> Option<Decoded> {
        let seconds = usage["seconds"].as_f64()?.max(15.);
        let video = usage["video_seconds"].as_f64().unwrap_or(0.);
        self.billed = ((seconds * 50_000_000. + video * 20_000_000.) / 60.) as u64;
        Some(Decoded::Event(Event::Cost(self.spent + self.billed)))
    }

    /// A WebRTC session is billed 15 seconds when it is made.
    pub(super) fn created(&mut self) -> Event {
        self.billed = 15 * 50_000_000 / 60;
        Event::Cost(self.spent + self.billed)
    }

    fn base(&self) -> &str {
        self.base.as_deref().unwrap_or(ADDRESS)
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        vec![("authorization", format!("Bearer {}", self.key))]
    }

    /// The server's host and port.
    pub(super) fn authority(&self) -> String {
        let base = self.base();
        let host = base.split_once("://").map_or(base, |(_, host)| host);
        if host.contains(':') {
            host.into()
        } else {
            format!("{host}:443")
        }
    }

    /// What is set when a session is made, on either connection.
    fn session(&self) -> Value {
        let mut session = json!({
            "model": self.model,
            "instructions": self.setup.instructions,
            "delegation": {"type": "client"},
            "store": false,
        });
        if !self.history.is_empty() {
            let earlier = format!(
                "The connection was renewed. The talk so far: {}",
                self.history
            );
            session["input"] = json!([{
                "type": "message",
                "role": "developer",
                "content": [{"type": "input_text", "text": earlier}],
            }]);
        }
        session
    }

    /// The request that makes a WebRTC session from our SDP offer.
    pub(super) fn offer(&self, sdp: &str) -> (String, Vec<(&'static str, String)>, Value) {
        // wss becomes https, and a test's ws becomes http.
        let url = format!("{}/v1/live/sessions", self.base().replacen("ws", "http", 1));
        let body = json!({
            "session": self.session(),
            "transport": {"type": "webrtc", "sdp": sdp},
        });
        (url, self.headers(), body)
    }
}

impl Protocol for GptLive {
    fn maker(&self) -> &'static str {
        "OpenAI"
    }

    fn output_rate(&self) -> u32 {
        16000
    }

    fn calls_tools(&self) -> bool {
        false
    }

    fn pictures(&self) -> bool {
        false
    }

    fn socket(&self) -> (String, Vec<(&'static str, String)>) {
        (format!("{}/v1/live/sessions", self.base()), self.headers())
    }

    fn opening(&mut self) -> Vec<String> {
        let mut session = self.session();
        // WebRTC agrees on its sound format itself.
        session["audio"] = json!({"format": {"type": "audio/pcm", "rate": 16000}});
        let event_id = self.id();
        vec![json!({"type": "session.start", "event_id": event_id, "session": session}).to_string()]
    }

    fn audio(&mut self, pcm: &[i16]) -> String {
        json!({"type": "session.input_audio.append", "audio": pcm_base64(pcm)}).to_string()
    }

    fn encode(&mut self, command: &Command) -> Vec<String> {
        let Command::News {
            text,
            speak,
            delegation,
        } = command
        else {
            // No tools and no pictures over this socket.
            return Vec::new();
        };
        let kind = if *speak {
            "session.commentary.append"
        } else {
            "session.thinking.append"
        };
        let delegation = delegation.as_ref().filter(|d| self.delegations.contains(d));
        let content: String = text.chars().take(APPEND).collect();
        let event_id = self.id();
        vec![
            json!({
                "type": kind,
                "event_id": event_id,
                "delegation_id": delegation,
                "content": content,
            })
            .to_string(),
        ]
    }

    fn decode(&mut self, frame: &str) -> Vec<Decoded> {
        let Ok(event) = serde_json::from_str::<Value>(frame) else {
            return Vec::new();
        };
        let text = |key: &str| event[key].as_str().unwrap_or_default();
        let decoded = match text("type") {
            "session.started" => Some(Decoded::Event(Event::Ready)),
            "session.output_audio.delta" => Some(pcm_from(text("delta")))
                .filter(|pcm| !pcm.is_empty())
                .map(|pcm| Decoded::Event(Event::Audio(pcm))),
            "session.input_transcript.delta" => {
                let words = text("delta").to_owned();
                self.remember(&words);
                Some(Decoded::Event(Event::Heard(words)))
            }
            "session.output_transcript.delta" => {
                let words = text("delta").to_owned();
                self.remember(&words);
                Some(Decoded::Event(Event::Said(words)))
            }
            "session.delegation.created" => {
                let delegation = &event["delegation"];
                let ours = delegation["target"].as_str() != Some("responses");
                delegation["id"].as_str().filter(|_| ours).map(|id| {
                    if self.delegations.len() > 64 {
                        self.delegations.remove(0);
                    }
                    self.delegations.push(id.to_owned());
                    Decoded::Event(Event::Delegated(id.to_owned()))
                })
            }
            "session.usage.updated" => self.cost(&event["usage"]),
            "session.closed" => {
                let mut all: Vec<_> = self.cost(&event["usage"]).into_iter().collect();
                all.push(match text("reason") {
                    // Ours, or the session's own end; a lost connection may be taken up again.
                    "connection_lost" => Decoded::Reconnect,
                    "content" => Decoded::Trouble(Failure::Closed),
                    _ => Decoded::Closed,
                });
                return all;
            }
            "error" => {
                let error = &event["error"];
                let named = |key: &str| Failure::from_code(error[key].as_str().unwrap_or_default());
                let failure = named("code").or_else(|| named("type"));
                Some(Decoded::Trouble(failure.unwrap_or(Failure::Busy)))
            }
            _ => None,
        };
        decoded.into_iter().collect()
    }

    fn closing(&mut self) -> Vec<String> {
        self.closing = true;
        let event_id = self.id();
        vec![json!({"type": "session.close", "event_id": event_id}).to_string()]
    }

    /// A new session, told what was said.
    fn resume(&mut self) -> bool {
        self.delegations.clear();
        self.spent += std::mem::take(&mut self.billed);
        !self.closing
    }
}
