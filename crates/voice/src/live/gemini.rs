//! Gemini Live 1 and Live Duplex over the Live Interactions WebSocket. Fields and names are those
//! of Google's documents and SDK (python-genai 3.12.0).
use super::{
    Call, Command, Decoded, Event, Failed, Failure, Protocol, Setup, base64, pcm_base64, pcm_from,
};
use serde_json::{Value, json};

const HOST: &str = "generativelanguage.googleapis.com";
/// The revision Google's SDK sends on the socket.
const REVISION: &str = "2026-05-20";

/// Nano-USD for tokens at Live 1's list prices, which Gemini 4 Live shares. Each side is its
/// counts by modality, under `count`, and its total; what is left unsorted counts as audio.
pub(super) fn token_cost(
    input: (&Value, u64),
    output: (&Value, u64),
    thoughts: u64,
    count: &str,
) -> u64 {
    let split = |(parts, all): (&Value, u64), rate: fn(&str) -> u64, rest: u64| {
        let mut counted = 0;
        let mut cost = 0;
        for part in parts.as_array().into_iter().flatten() {
            let tokens = part[count].as_u64().unwrap_or(0);
            let modality = part["modality"].as_str().unwrap_or_default();
            counted += tokens;
            cost += tokens * rate(&modality.to_ascii_lowercase());
        }
        cost + all.saturating_sub(counted) * rest
    };
    // Text, audio and pictures in; text and audio out.
    let in_rate = |m: &str| match m {
        "text" => 750,
        "image" | "video" => 1_000,
        _ => 3_000,
    };
    let out_rate = |m: &str| if m == "text" { 4_500 } else { 12_000 };
    split(input, in_rate, 3_000) + split(output, out_rate, 12_000) + thoughts * 4_500
}

pub struct Gemini {
    model: &'static str,
    key: String,
    setup: Setup,
    base: Option<String>,
    interaction: String,
    /// The transcripts that are the user's.
    users: Vec<String>,
    /// Cost so far: the largest usage report, on top of what sessions before this one came to.
    spent: u64,
    before: u64,
    closing: bool,
    /// Results whose picture is on its way.
    held: Vec<String>,
}

impl Gemini {
    pub fn new(model: &'static str, key: String, setup: Setup, base: Option<&str>) -> Self {
        Self {
            model,
            key,
            setup,
            base: base.map(|b| b.trim_end_matches('/').to_owned()),
            interaction: String::new(),
            users: Vec::new(),
            spent: 0,
            before: 0,
            closing: false,
            held: Vec::new(),
        }
    }

    fn duplex(&self) -> bool {
        self.model.contains("duplex")
    }

    /// Both report totals for the session so far: Duplex seconds and tokens, Live 1 tokens.
    fn cost(&mut self, usage: &Value) -> Option<u64> {
        let n = |key: &str| usage[key].as_f64().unwrap_or(0.) as u64;
        let total = if self.duplex() {
            // Nano-USD: $0.09 and $0.105 a minute, $1.50 and $7.50 a million tokens.
            n("total_audio_seconds") * 1_500_000
                + n("total_audio_video_seconds") * 1_750_000
                + n("total_input_tokens") * 1_500
                + (n("total_output_tokens") + n("total_thought_tokens")) * 7_500
        } else {
            token_cost(
                (&usage["input_tokens_by_modality"], n("total_input_tokens")),
                (
                    &usage["output_tokens_by_modality"],
                    n("total_output_tokens"),
                ),
                n("total_thought_tokens"),
                "tokens",
            )
        };
        if total == 0 {
            return None;
        }
        // Adding reports up would count the first request once more with every one that follows.
        // It stays across a reconnect, which is to the same session.
        self.spent = self.spent.max(self.before + total);
        Some(self.spent)
    }

    fn one(&mut self, event: &Value, out: &mut Vec<Decoded>) {
        let text = |key: &str| event[key].as_str().unwrap_or_default();
        let kind = text("event_type");
        match kind {
            "interaction.created" | "interaction.connected" => {
                out.push(Decoded::Event(Event::Ready));
            }
            "output.audio.append" => {
                let pcm = pcm_from(text("data"));
                if !pcm.is_empty() {
                    out.push(Decoded::Event(Event::Audio(pcm)));
                }
            }
            "output.interrupted" => out.push(Decoded::Event(Event::Interrupted)),
            "output.transcript.start" if text("source") == "user" => {
                // Bounded: a turn has one, and old ones never speak again.
                if self.users.len() > 32 {
                    self.users.remove(0);
                }
                self.users.push(text("transcript_id").to_owned());
            }
            "output.transcript.delta" if text("transcription_type") != "interim" => {
                let words = text("text").to_owned();
                if !words.is_empty() {
                    let user = self.users.iter().any(|id| id == text("transcript_id"));
                    out.push(Decoded::Event(if user {
                        Event::Heard(words)
                    } else {
                        Event::Said(words)
                    }));
                }
            }
            "function_call" => out.push(Decoded::Event(Event::Call(Call {
                id: text("call_id").to_owned(),
                name: text("name").to_owned(),
                args: event["arguments"].clone(),
            }))),
            "usage_update" | "interaction.status_update" => {
                let usage = match &event["usage"] {
                    Value::Null if kind == "usage_update" => event,
                    usage => usage,
                };
                if let Some(cost) = self.cost(usage) {
                    out.push(Decoded::Event(Event::Cost(cost)));
                }
            }
            "interaction.requires_reconnection" => out.push(Decoded::Reconnect),
            "interaction.completed" | "interaction.cancelled" | "interaction.canceled" => {
                if let Some(cost) = self.cost(&event["usage"]) {
                    out.push(Decoded::Event(Event::Cost(cost)));
                }
                out.push(Decoded::Closed);
            }
            "error" => {
                let failed = Failed::from_error(&event["error"], None, Failure::Busy);
                out.push(Decoded::Trouble(failed));
            }
            // Steps, media states, transcript ends and whatever is new.
            _ => {}
        }
    }
}

impl Protocol for Gemini {
    fn maker(&self) -> &'static str {
        "Google"
    }

    fn output_rate(&self) -> u32 {
        24000
    }

    fn takes_news(&self) -> bool {
        !self.duplex()
    }

    fn stills(&self) -> bool {
        !self.duplex()
    }

    fn create(&self) -> Option<(String, Value)> {
        if !self.interaction.is_empty() {
            return None;
        }
        let base = match &self.base {
            Some(base) => base.replacen("ws", "http", 1),
            None => format!("https://{HOST}"),
        };
        let mut body = json!({
            "model": self.model,
            "store": false,
            "system_instruction": self.setup.instructions,
            "tools": self.setup.tools,
            "generation_config": {
                "audio_config": {"input_stream": "audio/pcm;rate=16000"},
            },
        });
        // The least thinking each takes with tools: Live 1's default is already "minimal",
        // which Duplex rejects (its default is "medium").
        if self.duplex() {
            body["generation_config"]["thinking_level"] = "low".into();
        }
        Some((format!("{base}/v1beta/interactions"), body))
    }

    fn created(&mut self, response: &Value) -> Result<(), Failure> {
        self.interaction = response["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or(Failure::Rejected)?
            .to_owned();
        Ok(())
    }

    fn socket(&self) -> (String, Vec<(&'static str, String)>) {
        let base = self.base.clone().unwrap_or_else(|| format!("wss://{HOST}"));
        (
            format!("{base}/v1beta/interactions/live"),
            vec![
                ("x-goog-api-key", self.key.clone()),
                ("api-revision", REVISION.into()),
            ],
        )
    }

    fn opening(&mut self) -> Vec<String> {
        vec![json!({"event_type": "interaction.connect", "id": self.interaction}).to_string()]
    }

    fn audio(&mut self, pcm: &[i16]) -> Option<String> {
        Some(json!({"event_type": "input.audio.append", "data": pcm_base64(pcm)}).to_string())
    }

    fn encode(&mut self, command: &Command) -> Vec<String> {
        let message = match command {
            Command::Picture(jpeg) => json!({
                "event_type": "input.video.append",
                "mime_type": "image/jpeg",
                "data": base64(jpeg),
            }),
            Command::Show { jpeg, text, silent } if !self.duplex() => {
                let mut content = Vec::new();
                if !text.is_empty() {
                    content.push(json!({"type": "text", "text": text}));
                }
                if let Some(jpeg) = jpeg {
                    content.push(json!({
                        "type": "image",
                        "mime_type": "image/jpeg",
                        "data": base64(jpeg),
                        // What Google advises for using a computer: twice the detail of the default.
                        "resolution": "ultra_high",
                    }));
                }
                if content.is_empty() {
                    return std::mem::take(&mut self.held);
                }
                let mut input = json!({"event_type": "input", "content": content});
                // It answers every message that is not silent. After the result and again after its
                // picture it did the next step twice, so the picture goes first and unanswered.
                if !self.held.is_empty() && !*silent {
                    input["mode"] = "silent".into();
                    let mut both = vec![input.to_string()];
                    both.append(&mut self.held);
                    return both;
                }
                if *silent {
                    input["mode"] = "silent".into();
                }
                input
            }
            Command::Result {
                call,
                ok,
                text,
                shows,
            } => {
                let result = json!({
                    "event_type": "function_result",
                    "call_id": call.id,
                    "name": call.name,
                    "is_error": !ok,
                    "result": {"output": text},
                });
                if *shows {
                    self.held.push(result.to_string());
                    return Vec::new();
                }
                result
            }
            // Duplex takes no text mid-session, and what a silent update does is not documented.
            Command::News {
                text, speak: true, ..
            } if !self.duplex() => json!({
                "event_type": "input",
                "content": [{"type": "text", "text": text}],
            }),
            Command::News { .. } | Command::Show { .. } | Command::End => return Vec::new(),
        };
        vec![message.to_string()]
    }

    fn decode(&mut self, frame: &str) -> Vec<Decoded> {
        let Ok(value) = serde_json::from_str::<Value>(frame) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match value["events"].as_array() {
            Some(events) => events.iter().for_each(|e| self.one(e, &mut out)),
            None => self.one(&value, &mut out),
        }
        out
    }

    fn closing(&mut self) -> Vec<String> {
        self.closing = true;
        vec![json!({"event_type": "interaction.complete"}).to_string()]
    }

    /// The same interaction is attached again.
    fn resume(&mut self) -> bool {
        !self.closing && !self.interaction.is_empty()
    }

    fn restart(&mut self) -> bool {
        self.interaction.clear();
        self.held.clear();
        self.users.clear();
        self.before = self.spent;
        !self.closing
    }
}
