//! OpenAI-compatible chat completions at a base URL (Ollama, vLLM, OpenRouter, OpenCode Go, NVIDIA NIM, ...).
use super::{Key, Msg, Request, Round, Wire, event_json, failure, invalid};
use crate::{engine::Chunk, spend::Tokens, tools::ToolSpec};
use serde_json::{Value, json};
use std::io;

pub(super) struct Chat {
    model: String,
    key: Option<Key>,
    instructions: String,
    url: String,
    /// OpenCode routes a conversation by this header and Go refuses requests without it.
    session: Option<String>,
}

/// Endpoints paid by a flat subscription or free credits, which report no per-request cost:
/// OpenCode Go and NVIDIA NIM. Their requests are counted like plan turns, never priced.
pub(super) fn flat_rate(base: &str) -> bool {
    let base = format!("{}/", base.trim().trim_end_matches('/'));
    [
        "https://opencode.ai/inference/go/",
        "https://integrate.api.nvidia.com/",
    ]
    .iter()
    .any(|p| base.starts_with(p))
}

/// `{base}/chat/completions`. The key travels in a header, so a plain-http address must be this machine.
fn endpoint(base: &str) -> io::Result<String> {
    let base = base.trim().trim_end_matches('/');
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|h| {
            base.strip_prefix(h)
                .is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))
        });
    if !(base.starts_with("https://") || local) || base.contains(char::is_whitespace) {
        return Err(invalid(
            "set base_url in config.toml to the endpoint's https:// address (plain http only for localhost)",
        ));
    }
    Ok(format!("{base}/chat/completions"))
}

impl Chat {
    pub fn new(model: &str, key: Option<Key>, instructions: &str, base: &str) -> io::Result<Self> {
        Ok(Self {
            model: model.into(),
            key,
            instructions: instructions.into(),
            url: endpoint(base)?,
            session: base.trim().starts_with("https://opencode.ai/").then(|| {
                let nanos = std::time::SystemTime::UNIX_EPOCH
                    .elapsed()
                    .unwrap_or_default()
                    .as_nanos();
                format!("ses_highdive{}{nanos}", std::process::id())
            }),
        })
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

    fn reset(&mut self) {}

    fn request(&self, tools: &[ToolSpec], history: &[Msg]) -> Request {
        let mut messages = vec![json!({"role": "system", "content": self.instructions})];
        for msg in history {
            match msg {
                Msg::User(text) => messages.push(json!({"role": "user", "content": text})),
                Msg::Model(m) => {
                    let mut message = json!({"role": "assistant", "content": (!m.text.is_empty()).then_some(&m.text)});
                    if !m.calls.is_empty() {
                        message["tool_calls"] = m
                            .calls
                            .iter()
                            .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args}}))
                            .collect();
                    }
                    messages.push(message);
                }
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
                            {"type": "text", "text": "The screen after those calls:"},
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
        Request {
            url: self.url.clone(),
            headers: self
                .key
                .iter()
                .map(|k| ("authorization", format!("Bearer {}", k.reveal())))
                .chain(
                    self.session
                        .iter()
                        .map(|s| ("x-opencode-session", s.clone())),
                )
                .collect(),
            body: json!({
                "model": self.model,
                "messages": messages,
                "tools": tools,
                "stream": true,
                "stream_options": {"include_usage": true},
            }),
        }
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
        let get = |x: &Value| x.as_u64().unwrap_or_default();
        let choice = &v["choices"][0];
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str() {
            round.text.push_str(text);
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let at = call["index"].as_u64().unwrap_or_default() as usize;
            let function = &call["function"];
            // The first piece of a call carries its id and name; later pieces only argument text.
            if at >= round.calls.len() {
                let id = call["id"]
                    .as_str()
                    .map_or_else(|| format!("call-{at}"), str::to_owned);
                round.start(&id, function["name"].as_str().unwrap_or_default(), emit)?;
            }
            if let Some(args) = function["arguments"].as_str() {
                round.args(at, args, emit)?;
            }
        }
        match choice["finish_reason"].as_str() {
            Some("length") => return Err(io::Error::other("the response was cut off (length)")),
            Some(_) => round.done = true,
            None => {}
        }
        if v["usage"].is_object() {
            let u = &v["usage"];
            let cached = get(&u["prompt_tokens_details"]["cached_tokens"]);
            usage.input += get(&u["prompt_tokens"]).saturating_sub(cached);
            usage.cached_input += cached;
            usage.output += get(&u["completion_tokens"]);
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

#[cfg(test)]
mod tests {
    use super::{endpoint, flat_rate};

    #[test]
    fn only_opencode_go_and_nvidia_nim_are_counted_as_flat_rate() {
        for ok in [
            "https://opencode.ai/inference/go/openai/v1",
            "https://integrate.api.nvidia.com/v1/",
        ] {
            assert!(flat_rate(ok), "{ok}");
        }
        for paid in [
            "https://opencode.ai/inference/openai/v1",
            "https://opencode.ai/inference/gopher/v1",
            "https://integrate.api.nvidia.com.evil.com/v1",
            "https://openrouter.ai/api/v1",
            "http://integrate.api.nvidia.com/v1",
        ] {
            assert!(!flat_rate(paid), "{paid}");
        }
    }

    #[test]
    fn a_key_never_goes_over_plain_http_to_another_machine() {
        assert_eq!(
            endpoint("https://openrouter.ai/api/v1/").unwrap(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert!(endpoint("http://localhost:11434/v1").is_ok());
        assert!(endpoint("http://127.0.0.1/v1").is_ok());
        for bad in [
            "",
            "http://example.com/v1",
            "http://localhost.evil.com/v1",
            "ftp://x",
            "https://a b",
            "api.x.com",
        ] {
            assert!(endpoint(bad).is_err(), "{bad}");
        }
    }
}
