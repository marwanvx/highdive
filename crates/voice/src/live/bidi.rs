//! Gemini 4 Live over the Live API WebSocket (`BidiGenerateContent`). Fields and names are those
//! of Google's API reference and guides.
use super::{
    Call, Command, Decoded, Event, Failed, Failure, Protocol, Setup, base64, gemini::token_cost,
    pcm_base64, pcm_from,
};
use serde_json::{Value, json};

const HOST: &str = "generativelanguage.googleapis.com";
const PATH: &str = "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

pub struct GeminiBidi {
    model: &'static str,
    key: String,
    setup: Setup,
    base: Option<String>,
    /// What a new connection resumes the session with.
    handle: Option<String>,
    spent: u64,
    /// Calls the server took back: it wants no response to them.
    cancelled: Vec<String>,
    /// An answer is due; the model has given something of one; the turn was cut short.
    due: bool,
    gave: bool,
    cut: bool,
    closing: bool,
}

impl GeminiBidi {
    pub fn new(model: &'static str, key: String, setup: Setup, base: Option<&str>) -> Self {
        Self {
            model,
            key,
            setup,
            base: base.map(|b| b.trim_end_matches('/').to_owned()),
            handle: None,
            spent: 0,
            cancelled: Vec::new(),
            due: false,
            gave: false,
            cut: false,
            closing: false,
        }
    }

    /// A turn of the user's own. A picture in a tool response would be shrunk; here it is whole.
    fn turn(&mut self, jpeg: Option<&[u8]>, text: &str) -> Value {
        self.due = true;
        let mut parts = Vec::new();
        if let Some(jpeg) = jpeg {
            parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": base64(jpeg)}}));
        }
        if !text.is_empty() {
            parts.push(json!({"text": text}));
        }
        json!({"clientContent": {
            "turns": [{"role": "user", "parts": parts}],
            "turnComplete": true,
        }})
    }

    /// Each report is of one turn, which is billed with all it was given.
    fn usage(&mut self, usage: &Value, out: &mut Vec<Decoded>) {
        let n = |key: &str| usage[key].as_u64().unwrap_or(0);
        let turn = token_cost(
            (&usage["promptTokensDetails"], n("promptTokenCount")),
            (&usage["responseTokensDetails"], n("responseTokenCount")),
            n("thoughtsTokenCount"),
            "tokenCount",
        );
        if turn > 0 {
            self.spent += turn;
            out.push(Decoded::Event(Event::Cost(self.spent)));
        }
    }

    fn content(&mut self, content: &Value, out: &mut Vec<Decoded>) {
        for part in content["modelTurn"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let pcm = pcm_from(part["inlineData"]["data"].as_str().unwrap_or_default());
            if !pcm.is_empty() {
                self.gave = true;
                out.push(Decoded::Event(Event::Audio(pcm)));
            }
        }
        if content["interrupted"] == true {
            self.cut = true;
            out.push(Decoded::Event(Event::Interrupted));
        }
        // The interim transcript of the user is not read: it changes under us.
        let words = |key: &str| content[key]["text"].as_str().filter(|t| !t.is_empty());
        if let Some(heard) = words("inputTranscription") {
            self.due |= heard.chars().any(char::is_alphanumeric);
            out.push(Decoded::Event(Event::Heard(heard.into())));
        }
        if let Some(said) = words("outputTranscription") {
            self.gave = true;
            out.push(Decoded::Event(Event::Said(said.into())));
        }
        if content["turnComplete"] == true && content["interactionStatus"] != "IN_PROGRESS" {
            // After a cut the answer is still to come.
            if !std::mem::take(&mut self.cut) && std::mem::take(&mut self.due) && !self.gave {
                out.push(Decoded::Event(Event::Lost));
            }
            self.gave = false;
        }
    }
}

impl Protocol for GeminiBidi {
    fn maker(&self) -> &'static str {
        "Google"
    }

    fn output_rate(&self) -> u32 {
        24000
    }

    fn stills(&self) -> bool {
        true
    }

    fn socket(&self) -> (String, Vec<(&'static str, String)>) {
        let base = self.base.clone().unwrap_or_else(|| format!("wss://{HOST}"));
        (
            format!("{base}{PATH}"),
            vec![("x-goog-api-key", self.key.clone())],
        )
    }

    fn opening(&mut self) -> Vec<String> {
        let tools: Vec<Value> = (self.setup.tools.iter())
            .map(|tool| {
                json!({
                    "name": tool["name"],
                    "description": tool["description"],
                    "parametersJsonSchema": tool["parameters"],
                    // Talk goes on while a tool runs.
                    "behavior": "NON_BLOCKING",
                })
            })
            .collect();
        let resumption = match &self.handle {
            Some(handle) => json!({"handle": handle}),
            None => json!({}),
        };
        let setup = json!({"setup": {
            "model": format!("models/{}", self.model),
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "mediaResolution": "MEDIA_RESOLUTION_HIGH",
                // Minimal is also what still takes a tool response's scheduling.
                "thinkingConfig": {"thinkingLevel": "MINIMAL"},
            },
            "systemInstruction": {"parts": [{"text": self.setup.instructions}]},
            "tools": [{"functionDeclarations": tools}],
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            "contextWindowCompression": {"slidingWindow": {}},
            "sessionResumption": resumption,
        }});
        vec![setup.to_string()]
    }

    fn audio(&mut self, pcm: &[i16]) -> Option<String> {
        let audio = json!({"data": pcm_base64(pcm), "mimeType": "audio/pcm;rate=16000"});
        Some(json!({"realtimeInput": {"audio": audio}}).to_string())
    }

    fn encode(&mut self, command: &Command) -> Vec<String> {
        let message = match command {
            // Every turn of ours cuts the model off, so what needs no answer goes as video.
            Command::Picture(jpeg)
            | Command::Show {
                jpeg: Some(jpeg),
                silent: true,
                ..
            } => json!({"realtimeInput": {
                "video": {"mimeType": "image/jpeg", "data": base64(jpeg)},
            }}),
            Command::Show {
                jpeg: None, text, ..
            } if text.is_empty() => return Vec::new(),
            // Not a finished turn, so it is known and not answered.
            Command::Show {
                text, silent: true, ..
            } => json!({"clientContent": {
                "turns": [{"role": "user", "parts": [{"text": text}]}],
                "turnComplete": false,
            }}),
            Command::Show { jpeg, text, .. } => self.turn(jpeg.as_deref(), text),
            Command::Result {
                call,
                ok,
                text,
                shows,
            } => {
                if self.cancelled.contains(&call.id) {
                    return Vec::new();
                }
                let key = if *ok { "output" } else { "error" };
                let mut response =
                    json!({"id": call.id, "name": call.name, "response": {key: text}});
                // The picture that follows is what to answer.
                if *shows {
                    response["scheduling"] = "SILENT".into();
                }
                json!({"toolResponse": {"functionResponses": [response]}})
            }
            Command::News {
                text, speak: true, ..
            } => self.turn(None, text),
            Command::News { .. } | Command::End => return Vec::new(),
        };
        vec![message.to_string()]
    }

    fn decode(&mut self, frame: &str) -> Vec<Decoded> {
        let Ok(message) = serde_json::from_str::<Value>(frame) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if message["setupComplete"].is_object() {
            out.push(Decoded::Event(Event::Ready));
        }
        self.usage(&message["usageMetadata"], &mut out);
        self.content(&message["serverContent"], &mut out);
        for call in message["toolCall"]["functionCalls"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let text = |key: &str| call[key].as_str().unwrap_or_default().to_owned();
            self.gave = true;
            out.push(Decoded::Event(Event::Call(Call {
                id: text("id"),
                name: text("name"),
                args: call["args"].clone(),
            })));
        }
        let cancelled = message["toolCallCancellation"]["ids"].as_array();
        for id in cancelled.into_iter().flatten().filter_map(Value::as_str) {
            if self.cancelled.len() > 32 {
                self.cancelled.remove(0);
            }
            self.cancelled.push(id.to_owned());
        }
        let update = &message["sessionResumptionUpdate"];
        if update["resumable"] == true
            && let Some(handle) = update["newHandle"].as_str().filter(|h| !h.is_empty())
        {
            self.handle = Some(handle.to_owned());
        }
        // Without a handle the connection is used until the server ends it.
        if message["goAway"].is_object() && self.handle.is_some() {
            out.push(Decoded::Reconnect);
        }
        if message["error"].is_object() {
            let failed = Failed::from_error(&message["error"], None, Failure::Busy);
            out.push(Decoded::Trouble(failed));
        }
        out
    }

    /// Closing the socket ends the session.
    fn closing(&mut self) -> Vec<String> {
        self.closing = true;
        Vec::new()
    }

    fn resume(&mut self) -> bool {
        !self.closing && self.handle.is_some()
    }

    fn restart(&mut self) -> bool {
        self.handle = None;
        self.cancelled.clear();
        (self.due, self.gave, self.cut) = (false, false, false);
        !self.closing
    }
}
