//! Anthropic Messages API: tool use, image input, streamed events.
use super::{Key, Msg, Request, Round, Wire, base64, event_json, failure, mime, request_text};
use crate::{engine::Chunk, spend::Tokens, tools::ToolSpec};
use highdive_core::Speed;
use serde_json::{Value, json};
use std::{collections::HashMap, io};

pub(super) const VERSION: &str = "2023-06-01";

/// An Anthropic client's base address, which may or may not be written with its `/v1`.
pub(super) fn root(base: &str) -> &str {
    let base = base.trim().trim_end_matches('/');
    base.strip_suffix("/v1").unwrap_or(base)
}
/// Thinking counts against it too. Every model in the price table allows 128k and the older ones
/// still served at least 32k; this bounds a runaway answer.
const MAX_TOKENS: u32 = 32_000;

/// platform.claude.com/docs/en/build-with-claude/effort lists these; others answer 400.
fn takes_effort(model: &str) -> bool {
    matches!(
        model,
        "claude-fable-5-2"
            | "claude-mythos-5-2"
            | "claude-fable-5-1"
            | "claude-mythos-5-1"
            | "claude-fable-5"
            | "claude-mythos-5"
            | "claude-mythos-preview"
            | "claude-opus-5-6"
            | "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-opus-4-8"
            | "claude-opus-4-7"
            | "claude-opus-4-6"
            | "claude-opus-4-5"
            | "claude-opus-4-5-20251101"
            | "claude-sonnet-5-6"
            | "claude-sonnet-5-5"
            | "claude-sonnet-5"
            | "claude-sonnet-4-6"
            | "claude-haiku-5-5"
    )
}

pub(super) struct Messages {
    model: String,
    key: Option<Key>,
    instructions: String,
    url: String,
    /// The conversation's id, only for a server of the user's own: Anthropic itself takes what it
    /// documents, such as the effort setting, and a compatible server may refuse it.
    own: Option<String>,
    /// Content block index -> the call it carries.
    calls: HashMap<u64, usize>,
    /// Calls that received argument text, so a call with none still gets an empty object.
    fed: Vec<usize>,
}

impl Messages {
    pub fn new(
        model: &str,
        key: Option<Key>,
        instructions: &str,
        base: &str,
        own: bool,
    ) -> io::Result<Self> {
        Ok(Self {
            model: model.into(),
            key,
            instructions: instructions.into(),
            url: super::endpoint(root(base), "/v1/messages")?,
            own: own.then(super::session),
            calls: HashMap::new(),
            fed: vec![],
        })
    }
}

impl Wire for Messages {
    fn matches_key(&self, key: Option<&Key>) -> bool {
        match (self.key.as_ref(), key) {
            (Some(current), Some(expected)) => current.same_secret(expected),
            (None, None) => true,
            _ => false,
        }
    }

    fn reset(&mut self) {
        self.calls.clear();
        self.fed.clear();
    }

    fn request(&self, tools: &[ToolSpec], history: &[Msg], speed: Speed) -> Request {
        let mut messages = vec![];
        for msg in history {
            match msg {
                Msg::User(text, view) => {
                    let mut content = json!(request_text(text, view));
                    if let Some((.., url)) = view {
                        content = json!([
                            {"type": "text", "text": content},
                            {"type": "image", "source": {"type": "base64", "media_type": mime(url), "data": base64(url)}},
                        ]);
                    }
                    messages.push(json!({"role": "user", "content": content}));
                }
                Msg::Model(m) => {
                    let mut content = vec![];
                    if !m.text.is_empty() {
                        content.push(json!({"type": "text", "text": m.text}));
                    }
                    for c in &m.calls {
                        let input = serde_json::from_str(&c.args).unwrap_or_else(|_| json!({}));
                        content.push(
                            json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}),
                        );
                    }
                    if !content.is_empty() {
                        messages.push(json!({"role": "assistant", "content": content}));
                    }
                }
                // Their models are not offered recordings (`Wire::hears`).
                Msg::Audio(_) => {}
                Msg::Results(results) => {
                    let content: Vec<Value> = results
                        .iter()
                        .map(|r| {
                            let mut parts = vec![json!({"type": "text", "text": r.text})];
                            if let Some(url) = &r.image {
                                parts.push(json!({"type": "image", "source": {"type": "base64", "media_type": mime(url), "data": base64(url)}}));
                            }
                            json!({"type": "tool_result", "tool_use_id": r.id, "content": parts, "is_error": !r.ok})
                        })
                        .collect();
                    messages.push(json!({"role": "user", "content": content}));
                }
            }
        }
        // Cache up to the newest call: the next request sends it unchanged, while the result
        // after it loses its picture. The system breakpoint covers the tools too.
        let cache = json!({"type": "ephemeral"});
        if let Some(block) = messages
            .iter_mut()
            .rfind(|m| m["role"] == "assistant")
            .and_then(|m| m["content"].as_array_mut()?.last_mut())
        {
            block["cache_control"] = cache.clone();
        }
        let tools: Vec<Value> = tools
            .iter()
            .map(
                |t| json!({"name": t.name, "description": t.description, "input_schema": t.schema}),
            )
            .collect();
        let mut request = Request {
            url: self.url.clone(),
            headers: self
                .key
                .iter()
                .map(|k| ("x-api-key", k.reveal().into()))
                .chain([("anthropic-version", VERSION.into())])
                .chain(self.own.iter().map(|id| ("x-opencode-session", id.clone())))
                .collect(),
            body: json!({
                "model": self.model,
                "max_tokens": MAX_TOKENS,
                "system": [{"type": "text", "text": self.instructions, "cache_control": cache}],
                "messages": messages,
                "tools": tools,
                "stream": true,
            }),
        };
        if speed == Speed::Faster && self.own.is_none() && takes_effort(&self.model) {
            request.body["output_config"] = json!({"effort": "low"});
            // The models that may skip up-front thinking and would otherwise think. Opus 5 may too,
            // but then can write a tool call into its text.
            let off = match self.model.as_str() {
                "claude-sonnet-5-5" => Some("between_tools"),
                "claude-sonnet-5" | "claude-haiku-5-5" => Some("disabled"),
                _ => None,
            };
            if let Some(off) = off {
                request.body["thinking"] = json!({"type": off});
            }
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
        let at = v["index"].as_u64().unwrap_or_default();
        let get = |x: &Value| x.as_u64().unwrap_or_default();
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let u = &v["message"]["usage"];
                let cached = get(&u["cache_read_input_tokens"]);
                let written = get(&u["cache_creation_input_tokens"]);
                usage.input += get(&u["input_tokens"]);
                usage.cache_written += written;
                usage.cached_input += cached;
                round.counts.input = u["input_tokens"].as_u64().map(|n| n + written + cached);
                round.counts.cached = u["cache_read_input_tokens"].as_u64();
            }
            "content_block_start" if v["content_block"]["type"] == "tool_use" => {
                let b = &v["content_block"];
                let index = round.start(
                    b["id"].as_str().unwrap_or_default(),
                    b["name"].as_str().unwrap_or_default(),
                    emit,
                )?;
                self.calls.insert(at, index);
            }
            "content_block_delta" => {
                let d = &v["delta"];
                match d["type"].as_str().unwrap_or_default() {
                    "text_delta" => round.text.push_str(d["text"].as_str().unwrap_or_default()),
                    "input_json_delta" => {
                        if let Some(&index) = self.calls.get(&at) {
                            self.fed.push(index);
                            round.args(
                                index,
                                d["partial_json"].as_str().unwrap_or_default(),
                                emit,
                            )?;
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                // A tool with no parameters streams no argument text; close it now, not at the end of the turn.
                if let Some(&index) = self.calls.get(&at)
                    && !self.fed.contains(&index)
                {
                    self.fed.push(index);
                    round.args(index, "{}", emit)?;
                }
            }
            "message_delta" => {
                // Cumulative for the message, sent once at its end.
                usage.output += get(&v["usage"]["output_tokens"]);
                round.counts.output = v["usage"]["output_tokens"].as_u64();
                if let Some(reason @ ("max_tokens" | "model_context_window_exceeded")) =
                    v["delta"]["stop_reason"].as_str()
                {
                    round.cut = Some(io::Error::other(format!(
                        "the response was cut off ({reason})"
                    )));
                }
            }
            "message_stop" => round.done = true,
            "error" => return Err(failure(&v)),
            _ => {}
        }
        Ok(())
    }
}
