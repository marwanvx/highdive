//! OpenAI Responses API: function tools, image input, streamed events, stateless (store: false).
use super::{Key, Msg, Request, Round, Wire, event_json, failure, request_text};
use crate::{engine::Chunk, spend::Tokens, tools::ToolSpec};
use highdive_core::Speed;
use highdive_core::task::Reply;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
};

const URL: &str = "https://api.openai.com/v1/responses";

/// From the model pages at developers.openai.com/api/docs/models: a level a model lacks is a 400.
fn least_effort(model: &str) -> Option<&'static str> {
    match model {
        "gpt-6-luna" | "gpt-6.1-terra" => Some("none"),
        "gpt-6.3-astra" | "gpt-6.2-sol" | "gpt-6.1-sol" => Some("low"),
        _ => None,
    }
}

pub(super) struct Responses {
    model: String,
    key: Key,
    instructions: String,
    /// Stream position of an output item -> the call it carries.
    calls: HashMap<u64, usize>,
    /// Calls whose arguments arrived as deltas, so the closing item does not repeat them.
    streamed: HashSet<usize>,
}

impl Responses {
    pub fn new(model: &str, key: Key, instructions: &str) -> Self {
        Self {
            model: model.into(),
            key,
            instructions: instructions.into(),
            calls: HashMap::new(),
            streamed: HashSet::new(),
        }
    }
}

impl Wire for Responses {
    fn matches_key(&self, key: Option<&Key>) -> bool {
        key.is_some_and(|key| self.key.same_secret(key))
    }

    fn hears(&self) -> bool {
        self.model == "gpt-6.3-astra"
    }

    fn reset(&mut self) {
        self.calls.clear();
        self.streamed.clear();
    }

    fn request(&self, tools: &[ToolSpec], history: &[Msg], speed: Speed) -> Request {
        let mut input = vec![];
        for msg in history {
            match msg {
                Msg::User(text, view) => {
                    let mut content =
                        vec![json!({"type": "input_text", "text": request_text(text, view)})];
                    if let Some((.., url)) = view {
                        content.push(json!({"type": "input_image", "image_url": url}));
                    }
                    input.push(json!({"role": "user", "content": content}));
                }
                Msg::Audio(urls) => {
                    // Part of the request before it, not a message of its own.
                    if let Some(content) =
                        input.last_mut().and_then(|m| m["content"].as_array_mut())
                    {
                        let part = |url| json!({"type": "input_audio", "audio_url": url});
                        content.extend(urls.iter().map(part));
                    }
                }
                Msg::Model(m) => input.extend(m.raw.iter().cloned()),
                Msg::Results(results) => {
                    for r in results {
                        let text = if r.ok {
                            r.text.clone()
                        } else {
                            format!("error: {}", r.text)
                        };
                        let output = match &r.image {
                            Some(url) => json!([
                                {"type": "input_text", "text": text},
                                {"type": "input_image", "image_url": url, "detail": "auto"},
                            ]),
                            None => json!(text),
                        };
                        input.push(json!({"type": "function_call_output", "call_id": r.id, "output": output}));
                    }
                }
            }
        }
        let tools: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.schema, "strict": false}))
            .collect();
        let mut request = Request {
            url: URL.into(),
            headers: vec![("authorization", format!("Bearer {}", self.key.reveal()))],
            body: json!({
                "model": self.model,
                "instructions": self.instructions,
                "input": input,
                "tools": tools,
                "store": false,
                "stream": true,
            }),
        };
        if let (Speed::Faster, Some(effort)) = (speed, least_effort(&self.model)) {
            request.body["reasoning"] = json!({"effort": effort});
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
        let at = v["output_index"].as_u64().unwrap_or_default();
        let item = &v["item"];
        match v["type"].as_str().unwrap_or_default() {
            "response.output_item.added" if item["type"] == "function_call" => {
                let id = item["call_id"].as_str().unwrap_or_default();
                let name = item["name"].as_str().unwrap_or_default();
                let index = round.start(id, name, emit)?;
                self.calls.insert(at, index);
            }
            "response.function_call_arguments.delta" => {
                if let Some(&index) = self.calls.get(&at) {
                    self.streamed.insert(index);
                    round.args(index, v["delta"].as_str().unwrap_or_default(), emit)?;
                }
            }
            "response.output_item.done" => {
                round.raw.push(item.clone());
                if let Some(&index) = self
                    .calls
                    .get(&at)
                    .filter(|_| item["type"] == "function_call")
                    && !self.streamed.contains(&index)
                {
                    round.args(index, item["arguments"].as_str().unwrap_or_default(), emit)?;
                }
            }
            // A refusal is the model's reply to the user too.
            "response.output_text.delta" | "response.refusal.delta" => {
                round.text.push_str(v["delta"].as_str().unwrap_or_default())
            }
            end @ ("response.completed" | "response.incomplete" | "response.failed") => {
                let u = &v["response"]["usage"];
                let get = |x: &Value| x.as_u64().unwrap_or_default();
                round.counts = Reply {
                    input: u["input_tokens"].as_u64(),
                    cached: u["input_tokens_details"]["cached_tokens"].as_u64(),
                    output: u["output_tokens"].as_u64(),
                    thinking: u["output_tokens_details"]["reasoning_tokens"].as_u64(),
                    ..Reply::default()
                };
                let cached = get(&u["input_tokens_details"]["cached_tokens"]);
                let written = get(&u["input_tokens_details"]["cache_write_tokens"]);
                usage.input += get(&u["input_tokens"]).saturating_sub(cached + written);
                usage.cached_input += cached;
                usage.cache_written += written;
                usage.output += get(&u["output_tokens"]);
                // A reply that ended early was still billed, so this follows the count.
                match end {
                    "response.failed" => return Err(failure(&v["response"])),
                    "response.incomplete" => {
                        let why = v["response"]["incomplete_details"]["reason"]
                            .as_str()
                            .unwrap_or("unknown");
                        round.cut = Some(io::Error::other(format!(
                            "the response was cut off ({why})"
                        )));
                    }
                    _ => round.done = true,
                }
            }
            "error" => return Err(failure(&v)),
            _ => {}
        }
        Ok(())
    }
}
