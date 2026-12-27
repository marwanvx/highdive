//! GPT-Live over its WebSocket, with client delegation: the model says only that it hands work
//! over, and Highdive takes the request from the transcript. Fields and names are those of
//! OpenAI's documents and SDK (openai-python 3.76.1).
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

    /// $0.05 a minute, billed per second, of which the first 15 are always charged.
    fn cost(usage: &Value) -> Option<Decoded> {
        let seconds = usage["seconds"].as_f64()?.max(15.);
        Some(Decoded::Event(Event::Cost(
            (seconds * 50_000_000. / 60.) as u64,
        )))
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
        let base = self.base.clone().unwrap_or_else(|| ADDRESS.into());
        (
            format!("{base}/v1/live/sessions"),
            vec![("authorization", format!("Bearer {}", self.key))],
        )
    }

    fn opening(&mut self) -> Vec<String> {
        let mut session = json!({
            "model": self.model,
            "instructions": self.setup.instructions,
            "audio": {"format": {"type": "audio/pcm", "rate": 16000}},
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
            "session.usage.updated" => Self::cost(&event["usage"]),
            "session.closed" => {
                let mut all: Vec<_> = Self::cost(&event["usage"]).into_iter().collect();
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
        !self.closing
    }
}
