//! OpenAI-compatible chat completions at a base URL (Ollama, vLLM, OpenRouter, OpenCode Go, NVIDIA NIM, ...).
use super::{Key, Msg, Request, Round, Wire, event_json, failure, request_text};
use crate::{engine::Chunk, spend::Tokens, tools::ToolSpec};
use highdive_core::task::Reply;
use highdive_core::{Thinking, providers};
use serde_json::{Value, json};
use std::{collections::HashMap, io};

pub(super) struct Chat {
    model: String,
    key: Option<Key>,
    instructions: String,
    url: String,
    session: String,
    /// The listed provider at this address, or empty.
    provider: &'static str,
    /// The provider's call index to our position in the round.
    calls: HashMap<u64, usize>,
}

impl Chat {
    pub fn new(model: &str, key: Option<Key>, instructions: &str, base: &str) -> io::Result<Self> {
        Ok(Self {
            model: model.into(),
            provider: providers::at(base).map_or("", |p| p.id),
            calls: HashMap::new(),
            key,
            instructions: instructions.into(),
            url: super::endpoint(base, "/chat/completions")?,
            session: super::session(),
        })
    }
}

/// What goes back as it came: fields of the message, then fields of its calls by their position.
fn kept(round: &mut Round) -> &mut [Value] {
    if round.raw.is_empty() {
        round.raw = vec![json!({}), json!({})];
    }
    &mut round.raw
}

fn append(to: &mut Value, text: &str) {
    match to {
        Value::String(kept) => kept.push_str(text),
        _ => *to = text.into(),
    }
}

/// A block of text arrives in pieces and must go back whole; encrypted blocks arrive whole.
fn add_detail(details: &mut Vec<Value>, new: &Value) {
    let text = match new["type"].as_str() {
        Some("reasoning.text") => "text",
        Some("reasoning.summary") => "summary",
        _ => return details.push(new.clone()),
    };
    match details.last_mut() {
        Some(last) if last["type"] == new["type"] && last["index"] == new["index"] => {
            for (name, value) in new.as_object().into_iter().flatten() {
                match value.as_str() {
                    Some(piece) if name == text => append(&mut last[text], piece),
                    _ if !value.is_null() => last[name] = value.clone(),
                    _ => {}
                }
            }
        }
        _ => details.push(new.clone()),
    }
}

impl Wire for Chat {
    fn matches_key(&self, key: Option<&Key>) -> bool {
        match (self.key.as_ref(), key) {
            (Some(current), Some(expected)) => current.same_secret(expected),
            (None, None) => true,
            _ => false,
        }
    }

    fn reset(&mut self) {
        self.calls.clear();
    }

    fn request(&self, tools: &[ToolSpec], history: &[Msg], thinking: Option<Thinking>) -> Request {
        let mut messages = vec![json!({"role": "system", "content": self.instructions})];
        // openrouter.ai/docs/guides/best-practices/prompt-caching: Claude caches only what is marked. The
        // tools come before the system message, so this covers them too.
        if self.provider == "openrouter" && self.model.starts_with("anthropic/") {
            messages[0]["content"] = json!([
                {"type": "text", "text": self.instructions, "cache_control": {"type": "ephemeral"}},
            ]);
        }
        for msg in history {
            match msg {
                Msg::User(text, view) => {
                    let mut content = json!(request_text(text, view));
                    if let Some((.., url)) = view {
                        content = json!([
                            {"type": "text", "text": content},
                            {"type": "image_url", "image_url": {"url": url}},
                        ]);
                    }
                    messages.push(json!({"role": "user", "content": content}));
                }
                Msg::Model(m) => {
                    let mut message = json!({"role": "assistant", "content": (!m.text.is_empty()).then_some(&m.text)});
                    if !m.calls.is_empty() {
                        message["tool_calls"] = m
                            .calls
                            .iter()
                            .enumerate()
                            .map(|(at, c)| {
                                let mut call = json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args}});
                                if let (Some(call), Some(extra)) = (
                                    call.as_object_mut(),
                                    m.raw.get(1).and_then(|all| all[at.to_string()].as_object()),
                                ) {
                                    call.extend(extra.clone());
                                }
                                call
                            })
                            .collect();
                    }
                    // DeepSeek refuses a tool conversation in which a turn lacks its reasoning.
                    if self.provider == "deepseek" {
                        message["reasoning_content"] = json!("");
                    }
                    if let (Some(message), Some(kept)) = (
                        message.as_object_mut(),
                        m.raw.first().and_then(Value::as_object),
                    ) {
                        message.extend(kept.clone());
                    }
                    messages.push(message);
                }
                // Their models are not offered recordings (`Wire::hears`).
                Msg::Audio(_) => {}
                Msg::Results(results) => {
                    // A tool message takes text only: the frame follows as a user message.
                    for r in results {
                        let text = if r.ok {
                            r.text.clone()
                        } else {
                            format!("error: {}", r.text)
                        };
                        messages
                            .push(json!({"role": "tool", "tool_call_id": r.id, "content": text}));
                    }
                    if let Some(url) = results.iter().rev().find_map(|r| r.image.as_ref()) {
                        messages.push(json!({"role": "user", "content": [
                            {"type": "image_url", "image_url": {"url": url}},
                        ]}));
                    }
                }
            }
        }
        let tools: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
            .collect();
        let mut request = Request {
            url: self.url.clone(),
            headers: self
                .key
                .iter()
                .map(|k| ("authorization", format!("Bearer {}", k.reveal())))
                .chain([("x-opencode-session", self.session.clone())])
                // Keeps a conversation at the provider that has it cached. Without it OpenRouter goes by
                // the first message, which changes when its picture is dropped.
                .chain(
                    (self.provider == "openrouter").then(|| ("x-session-id", self.session.clone())),
                )
                .collect(),
            body: json!({
                "model": self.model,
                "messages": messages,
                "tools": tools,
                "stream": true,
                "stream_options": {"include_usage": true},
            }),
        };
        // Mistral refuses the field, and counts the tokens without being asked.
        if self.provider == "mistral"
            && let Some(body) = request.body.as_object_mut()
        {
            body.remove("stream_options");
        }
        if let Some(level) = thinking {
            if matches!(self.provider, "openrouter" | "vercel") {
                request.body["reasoning"] = json!({"effort": level.name()});
            } else {
                request.body["reasoning_effort"] = json!(level.name());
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
        if data == "[DONE]" {
            round.done = true;
            return Ok(());
        }
        let v = event_json(data)?;
        if v.get("error").is_some() {
            return Err(failure(&v));
        }
        // OpenRouter can report a failure inside a choice.
        if v["choices"][0].get("error").is_some() {
            return Err(failure(&v["choices"][0]));
        }
        let get = |x: &Value| x.as_u64().unwrap_or_default();
        let choice = &v["choices"][0];
        let delta = &choice["delta"];
        // A refusal is the model's reply to the user too.
        if let Some(text) = delta["content"].as_str().or(delta["refusal"].as_str()) {
            round.text.push_str(text);
        }
        // Models that think between calls need that thinking back, or they forget why they acted and
        // what they saw in dropped pictures. It returns under the name this endpoint gave it.
        if let Some((name, text)) = ["reasoning_content", "reasoning"]
            .iter()
            .find_map(|name| Some((*name, delta[*name].as_str()?)))
        {
            append(&mut kept(round)[0][name], text);
        }
        // The gateways carry the signatures of Gemini, Claude and OpenAI here, and Gemini refuses a
        // tool conversation without them.
        for detail in delta["reasoning_details"].as_array().into_iter().flatten() {
            let details = &mut kept(round)[0]["reasoning_details"];
            if details.is_null() {
                *details = json!([]);
            }
            if let Some(details) = details.as_array_mut() {
                add_detail(details, detail);
            }
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let function = &call["function"];
            // The first piece of a call carries its id and name; later pieces only argument text.
            // Without an index, a new id is a new call and no id continues the last one.
            let index = call["index"].as_u64();
            let id = call["id"].as_str().filter(|id| !id.is_empty());
            let known = match (index, id) {
                (Some(index), _) => self.calls.get(&index).copied(),
                (None, Some(id)) => round.calls.iter().position(|c| c.id == id),
                (None, None) => round.calls.len().checked_sub(1),
            };
            let at = match known {
                Some(at) => at,
                None => {
                    let id =
                        id.map_or_else(|| format!("call-{}", round.calls.len()), str::to_owned);
                    let name = function["name"].as_str().unwrap_or_default();
                    let at = round.start(&id, name, emit)?;
                    if let Some(index) = index {
                        self.calls.insert(index, at);
                    }
                    at
                }
            };
            // Whatever else a service puts on a call goes back with it: Google's own endpoint signs
            // Gemini's calls in `extra_content` and answers 400 when that is missing.
            for (name, value) in call.as_object().into_iter().flatten() {
                if !matches!(name.as_str(), "index" | "id" | "type" | "function")
                    && !value.is_null()
                {
                    kept(round)[1][at.to_string()][name] = value.clone();
                }
            }
            if let Some(args) = function["arguments"].as_str() {
                round.args(at, args, emit)?;
            }
        }
        match choice["finish_reason"].as_str() {
            Some("length") => {
                round.cut = Some(io::Error::other("the response was cut off (length)"));
            }
            Some(_) => round.done = true,
            None => {}
        }
        if v["usage"].is_object() {
            let u = &v["usage"];
            round.counts = Reply {
                input: u["prompt_tokens"].as_u64(),
                cached: u["prompt_tokens_details"]["cached_tokens"].as_u64(),
                output: u["completion_tokens"].as_u64(),
                thinking: u["completion_tokens_details"]["reasoning_tokens"].as_u64(),
                ..Reply::default()
            };
            let cached = get(&u["prompt_tokens_details"]["cached_tokens"]);
            usage.input += get(&u["prompt_tokens"]).saturating_sub(cached);
            usage.cached_input += cached;
            // xAI leaves the thinking out of the completion and counts it in the total only.
            usage.output += get(&u["completion_tokens"])
                .max(get(&u["total_tokens"]).saturating_sub(get(&u["prompt_tokens"])));
            // OpenRouter reports what the request cost in credits (1 credit = 1 USD) on every stream.
            if let Some(cost) = u["cost"].as_f64().filter(|c| c.is_finite() && *c >= 0.0) {
                let nano = (cost * 1e9).round() as u64;
                usage.reported_nano_usd =
                    Some(usage.reported_nano_usd.unwrap_or(0).saturating_add(nano));
            }
        }
        Ok(())
    }
}
