//! MiniCPM-o 5.5's words, over ModelBest's realtime WebSocket. Fields and names are those of
//! ModelBest's documents, read 2027-01-02; what the real service makes of any of it is for the
//! probe to check. The session is FC duplex: the model listens, watches, speaks and calls tools
//! while the talk goes on. The adapter does no I/O.
use super::{Call, Command, Decoded, Event, Failed, Failure, Protocol, Setup, base64, record};
use serde_json::{Value, json};

const ADDRESS: &str = "wss://api.modelbest.ai";
/// The name the address must carry, exactly; the setting's id is lower-case.
const MODEL: &str = "MiniCPM-o-5.5";
/// A Unit is always one second of 16 kHz mono audio: 16,000 samples of headerless float32 LE.
const UNIT: usize = 16_000;

pub struct MiniCPM {
    key: String,
    setup: Setup,
    base: Option<String>,
    /// Whether the screen is shared, so the mode is omni: one frame goes with every Unit. The
    /// mode is fixed at the connection and cannot change after.
    omni: bool,
    /// The sound of the Unit being collected; the session gives 20 ms chunks.
    unit: Vec<i16>,
    /// The id of the next message that names one.
    ids: u64,
    /// The newest frame, and the one the last Unit took: omni needs one frame per Unit, so the
    /// last goes again when no newer one has come.
    frame: Option<Vec<u8>>,
    sent: Option<Vec<u8>>,
    /// A tool call being assembled: its id, its name, and its arguments so far.
    call: Option<(String, String, String)>,
    closing: bool,
}

impl MiniCPM {
    pub fn new(key: String, setup: Setup, screen: bool, base: Option<&str>) -> Self {
        Self {
            key,
            setup,
            base: base.map(|b| b.trim_end_matches('/').to_owned()),
            omni: screen,
            unit: Vec::with_capacity(UNIT),
            ids: 0,
            frame: None,
            sent: None,
            call: None,
            closing: false,
        }
    }

    fn id(&mut self) -> String {
        self.ids += 1;
        format!("hd{}", self.ids)
    }

    fn base(&self) -> &str {
        self.base.as_deref().unwrap_or(ADDRESS)
    }

    /// Words that are not audio, as an external event: the documents' channel for injecting
    /// content, and what typed requests, updates and the talk of a new session travel as.
    /// UNVERIFIED against the real service: the documents name it for external events, not for
    /// what the user types; the probe is to check what the model makes of a typed request here.
    fn event(&mut self, text: &str) -> String {
        let event_id = self.id();
        json!({"type": "input.standalone_event", "event_id": event_id, "content": text}).to_string()
    }
}

impl Protocol for MiniCPM {
    fn maker(&self) -> &'static str {
        "ModelBest"
    }

    fn output_rate(&self) -> u32 {
        24000
    }

    fn socket(&self) -> (String, Vec<(&'static str, String)>) {
        // The mode is fixed here and for the whole connection: omni with the screen, else sound.
        let mode = if self.omni { "omni" } else { "audio" };
        (
            format!("{}/v1/realtime?model={MODEL}&mode={mode}", self.base()),
            vec![("authorization", format!("Bearer {}", self.key))],
        )
    }

    fn opening(&mut self) -> Vec<String> {
        // FC duplex: the model calls the tools itself and keeps working while they run. The tools
        // come flat, as the agent's do; the wire wants each under a `function` of its own.
        let tools: Vec<Value> = self
            .setup
            .tools
            .iter()
            .map(|tool| {
                json!({"type": "function", "function": {
                    "name": tool["name"],
                    "description": tool["description"],
                    "parameters": tool["parameters"],
                }})
            })
            .collect();
        // No reference audio: the hosted platform has a default voice. The other settings stay at
        // their documented defaults until a test shows a need. Sent at once; the older servers'
        // `session.queue_done` is ignored, and input waits for `session.created`.
        vec![
            json!({"type": "session.init", "payload": {
                "fc_duplex": true,
                "generate_audio": true,
                "system": {"segments": [{"kind": "text", "text": self.setup.instructions}]},
                "tools": tools,
            }})
            .to_string(),
        ]
    }

    fn audio(&mut self, pcm: &[i16]) -> Option<String> {
        self.unit.extend_from_slice(pcm);
        if self.unit.len() > 2 * UNIT {
            // More than a second behind with nothing to send: old sound is worth nothing, so the
            // present is kept and the rest dropped, rather than a backlog built.
            let drop = self.unit.len() - UNIT;
            self.unit.drain(..drop);
        }
        if self.unit.len() < UNIT {
            return None;
        }
        // The frame this Unit will carry: the newest picture, or the last one again when no newer
        // has come. Omni needs exactly one frame per Unit, so with no picture at all the Unit
        // waits for the first, and the session takes one every second from the start.
        let frame = if self.omni {
            match self.frame.take() {
                Some(fresh) => {
                    self.sent = Some(fresh.clone());
                    Some(fresh)
                }
                None => self.sent.clone(),
            }
        } else {
            None
        };
        if self.omni && frame.is_none() {
            return None;
        }
        // More than one Unit is held, as while omni waited for its first picture: the old sound
        // is worth nothing, so only the present goes.
        if self.unit.len() > UNIT {
            let drop = self.unit.len() - UNIT;
            self.unit.drain(..drop);
        }
        let unit: Vec<i16> = self.unit.drain(..UNIT).collect();
        let mut append = json!({
            "type": "input.append",
            "input_id": self.id(),
            "audio_base64": float_base64(&unit),
        });
        if let Some(frame) = frame {
            append["video_frames"] = json!([base64(&frame)]);
        }
        Some(append.to_string())
    }

    fn encode(&mut self, command: &Command) -> Vec<String> {
        match command {
            // The frame goes with the next Unit, and with every Unit until a newer one comes.
            Command::Picture(jpeg) => {
                self.frame = Some(jpeg.clone());
                Vec::new()
            }
            // A picture of its own is the newest frame, and its words an event of their own. A
            // result whose picture follows never comes to this model: it takes no `stills`, so no
            // step is answered by a picture of its own, and `shows` is always false.
            Command::Show { jpeg, text, .. } => {
                if let Some(jpeg) = jpeg {
                    self.frame = Some(jpeg.clone());
                }
                if text.is_empty() {
                    return Vec::new();
                }
                vec![self.event(text)]
            }
            // A failed tool is answered as failed: its text already says so, in the maker's words.
            Command::Result { call, text, .. } => vec![
                json!({
                    "type": "input.tool_result",
                    "tool_call_id": call.id,
                    "content": text,
                })
                .to_string(),
            ],
            Command::News { text, .. } => vec![self.event(text)],
            Command::End => Vec::new(),
        }
    }

    fn decode(&mut self, frame: &str) -> Vec<Decoded> {
        let Ok(event) = serde_json::from_str::<Value>(frame) else {
            return Vec::new();
        };
        let text = |key: &str| event[key].as_str().unwrap_or_default();
        match text("type") {
            "session.created" => vec![Decoded::Event(Event::Ready)],
            // `session.queue_done` is of older servers; nothing is waited for.
            "session.closed" => vec![Decoded::Closed],
            "response.spoken.delta" => {
                let mut out = Vec::new();
                let pcm = float_pcm(text("audio"));
                if !pcm.is_empty() {
                    out.push(Decoded::Event(Event::Audio(pcm)));
                }
                // The steps are an ordered list; the text entries of a delta are its new words.
                // The model's thinking never comes here: it is `response.think.*`.
                let words: String = event["steps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|step| step["kind"] == "text")
                    .filter_map(|step| step["text"].as_str())
                    .collect();
                if !words.is_empty() {
                    out.push(Decoded::Event(Event::Said(words)));
                }
                out
            }
            // Thinking is never the answer: that it thought is known, and nothing of what.
            "response.think.begin" => {
                record("thinking", None);
                Vec::new()
            }
            "response.tool_call.begin" => {
                self.call = Some((
                    text("tool_call_id").to_owned(),
                    String::new(),
                    String::new(),
                ));
                Vec::new()
            }
            "response.tool_call.delta" => {
                if let Some((_, name, args)) = &mut self.call {
                    name.push_str(event["call"]["name"].as_str().unwrap_or_default());
                    args.push_str(event["call"]["arguments"].as_str().unwrap_or_default());
                }
                Vec::new()
            }
            "response.tool_call.done" => {
                let Some((id, name, args)) = self.call.take() else {
                    return Vec::new();
                };
                let parsed = serde_json::from_str(&args).ok();
                match (event.get("error").is_some_and(|e| !e.is_null()), parsed) {
                    // The server could not parse the arguments and tells the model itself; there
                    // is no call of ours to answer.
                    (true, _) | (false, None) => {
                        record("tool_call_error", None);
                        Vec::new()
                    }
                    (false, Some(args)) => {
                        vec![Decoded::Event(Event::Call(Call { id, name, args }))]
                    }
                }
            }
            // The Unit's own course and the ends of what it carried: the session needs nothing of
            // them beyond the words and the calls above. An empty turn is no loss: the model
            // listens between talks, and a question left unanswered ends the session by its own
            // quiet rule.
            "response.unit.started"
            | "response.unit.committed"
            | "response.spoken.end"
            | "response.non_spoken.end" => Vec::new(),
            "error" => {
                let failed = Failed::from_error(&event["error"], None, Failure::Busy);
                vec![Decoded::Trouble(failed)]
            }
            _ => Vec::new(),
        }
    }

    fn closing(&mut self) -> Vec<String> {
        self.closing = true;
        vec![json!({"type": "session.close"}).to_string()]
    }

    /// Its sessions do not survive a dropped connection, so none is joined again.
    fn resume(&mut self) -> bool {
        false
    }

    /// A new session begins, and the session tells it the talk, as for any new one.
    fn restart(&mut self) -> bool {
        self.unit.clear();
        self.frame = None;
        self.sent = None;
        self.call = None;
        !self.closing
    }
}

/// i16 samples as headerless float32 LE, base64: what a Unit's `audio_base64` holds. No WAV
/// header and no sample rate: a Unit is always one second of 16 kHz mono.
fn float_base64(unit: &[i16]) -> String {
    let bytes: Vec<u8> = unit
        .iter()
        .flat_map(|sample| (f32::from(*sample) / 32768.0).to_le_bytes())
        .collect();
    base64(&bytes)
}

/// The model's voice: float32 LE at 24 kHz, base64, as i16. Out of range and not-a-number
/// saturate to the ends or to silence, never wrap.
fn float_pcm(data: &str) -> Vec<i16> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap_or_default();
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| (f32::from_le_bytes(*b) * 32767.0).round() as i16)
        .collect()
}
