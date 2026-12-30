//! Gemini generateContent: function calling, image input (also inside function responses), SSE.
use super::{Key, Msg, Request, Round, Wire, base64, event_json, failure, mime, request_text};
use crate::{engine::Chunk, spend::Tokens, tools::ToolSpec};
use highdive_core::task::Reply;
use highdive_core::{Thinking, providers};
use serde_json::{Value, json};
use std::io;

/// Older Gemini models send calls without an id; this prefix marks the ones we made up.
const MADE_UP: &str = "gemini-call-";

pub(super) struct Generate {
    model: String,
    key: Key,
    instructions: String,
    base: String,
}

impl Generate {
    pub fn new(model: &str, key: Key, instructions: &str, base: &str) -> Self {
        Self {
            model: model.into(),
            key,
            instructions: instructions.into(),
            base: base.into(),
        }
    }
}

impl Wire for Generate {
    fn matches_key(&self, key: Option<&Key>) -> bool {
        key.is_some_and(|key| self.key.same_secret(key))
    }

    fn reset(&mut self) {}

    fn request(&self, tools: &[ToolSpec], history: &[Msg], thinking: Thinking) -> Request {
        let mut contents: Vec<Value> = vec![];
        let mut asked: &[crate::engine::RawCall] = &[];
        for msg in history {
            match msg {
                Msg::User(text, view) => {
                    let mut parts = vec![json!({"text": request_text(text, view)})];
                    if let Some((.., url)) = view {
                        parts.push(
                            json!({"inlineData": {"mimeType": mime(url), "data": base64(url)}}),
                        );
                    }
                    // A correction follows results, which are a user turn already.
                    match contents.last_mut().filter(|c| c["role"] == "user") {
                        Some(last) => last["parts"]
                            .as_array_mut()
                            .into_iter()
                            .for_each(|p| p.append(&mut parts)),
                        None => contents.push(json!({"role": "user", "parts": parts})),
                    }
                }
                Msg::Model(m) => {
                    asked = &m.calls;
                    // Signed parts go back exactly as they came, in order.
                    if !m.raw.is_empty() {
                        contents.push(json!({"role": "model", "parts": m.raw}));
                    }
                }
                // Their models are not offered recordings (`Wire::hears`).
                Msg::Audio(_) => {}
                Msg::Results(results) => {
                    let parts: Vec<Value> = results
                        .iter()
                        .enumerate()
                        .map(|(n, r)| {
                            let name = asked.iter().find(|c| c.id == r.id).map_or("", |c| &c.name);
                            let mut response = json!({"ok": r.ok, "text": r.text});
                            let mut part = json!({"name": name});
                            if !r.id.starts_with(MADE_UP) {
                                part["id"] = json!(r.id);
                            }
                            if let Some(url) = &r.image {
                                let shot = format!("screenshot-{n}.png");
                                response["screenshot"] = json!({"$ref": shot});
                                part["parts"] = json!([{"inlineData": {"displayName": shot, "mimeType": mime(url), "data": base64(url)}}]);
                            }
                            part["response"] = response;
                            json!({"functionResponse": part})
                        })
                        .collect();
                    contents.push(json!({"role": "user", "parts": parts}));
                }
            }
        }
        let declarations: Vec<Value> = tools
            .iter()
            .map(|t| json!({"name": t.name, "description": t.description, "parametersJsonSchema": t.schema}))
            .collect();
        let mut request = Request {
            url: format!(
                "{}/models/{}:streamGenerateContent?alt=sse",
                self.base, self.model
            ),
            headers: vec![("x-goog-api-key", self.key.reveal().into())],
            body: json!({
                "systemInstruction": {"parts": [{"text": self.instructions}]},
                "contents": contents,
                "tools": [{"functionDeclarations": declarations}],
            }),
        };
        if let Some(level) = thinking.among(providers::thinking("gemini", &self.model)) {
            request.body["generationConfig"] =
                json!({"thinkingConfig": {"thinkingLevel": level.name()}});
        }
        request
    }

    fn event(
        &mut self,
        data: &str,
        round: &mut Round,
        usage: &mut Tokens,
        emit: &mut dyn FnMut(Chunk) -> io::Result<()>,
    ) -> io::Result<()> {
        let v = event_json(data)?;
        if v.get("error").is_some() {
            return Err(failure(&v));
        }
        let get = |x: &Value| x.as_u64().unwrap_or_default();
        let candidate = &v["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            round.raw.push(part.clone());
            if let Some(text) = part["text"].as_str().filter(|_| part["thought"] != true) {
                round.text.push_str(text);
            }
            let call = &part["functionCall"];
            if call.is_object() {
                // Gemini sends a call whole: start and arguments in one go.
                let id = call["id"]
                    .as_str()
                    .map_or_else(|| format!("{MADE_UP}{}", round.calls.len()), str::to_owned);
                let index = round.start(&id, call["name"].as_str().unwrap_or_default(), emit)?;
                round.args(index, &call["args"].to_string(), emit)?;
            }
        }
        let blocked = v["promptFeedback"]["blockReason"].as_str();
        let finished = candidate["finishReason"].as_str();
        if blocked.is_some() || finished.is_some() {
            // Usage is cumulative within a response and the last chunk holds the total.
            let u = &v["usageMetadata"];
            let cached = get(&u["cachedContentTokenCount"]);
            usage.input += get(&u["promptTokenCount"]).saturating_sub(cached);
            usage.cached_input += cached;
            usage.output += get(&u["candidatesTokenCount"]) + get(&u["thoughtsTokenCount"]);
            let thinking = u["thoughtsTokenCount"].as_u64();
            round.counts = Reply {
                input: u["promptTokenCount"].as_u64(),
                cached: u["cachedContentTokenCount"].as_u64(),
                output: u["candidatesTokenCount"]
                    .as_u64()
                    .map(|n| n + thinking.unwrap_or(0)),
                thinking,
                ..Reply::default()
            };
        }
        // A reply that ended early was still billed, so this follows the count.
        if let Some(why) = blocked {
            return Err(io::Error::other(format!("the prompt was blocked ({why})")));
        }
        if let Some(reason) = finished {
            if !matches!(reason, "STOP" | "FINISH_REASON_UNSPECIFIED") {
                let early = io::Error::other(format!("the response ended early ({reason})"));
                if reason != "MAX_TOKENS" {
                    return Err(early);
                }
                round.cut = Some(early);
            }
            round.done = true;
        }
        Ok(())
    }
}
