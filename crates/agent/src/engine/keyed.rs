//! Key-based engines: OpenAI (Responses API), Anthropic (Messages), Gemini (generateContent) and any
//! OpenAI-compatible chat-completions endpoint, on the same [`Engine`] trait as every other engine.
//!
//! One [`Keyed`] engine owns a provider-neutral conversation and a [`Wire`] that renders it into one
//! provider's request and turns that provider's event stream into [`Chunk`]s, so streamed calls reach
//! [`crate::stream::run_turn`] while the model is still writing. Only the newest screenshot stays in
//! the conversation. Nothing is sent until a round starts, and a [`ProviderConsent`] is needed to build one.
use super::{Chunk, Engine, Input, RawCall, ToolResult};
#[cfg(target_os = "linux")]
use crate::portal::DesktopHealth;
use crate::tools::ToolSpec;
use crate::{
    serve::Sharing,
    spend::{Billing, Spend, Tokens},
};
use highdive_core::providers::{self, Protocol, Provider};
use highdive_core::recording::Recording;
use highdive_core::task::{Phase, Reply, TaskEvent};
use highdive_core::{
    ProviderConsent, Thinking,
    engine::{ANSWER_SHOWN, EMPTY_REPLY, EngineError, STEERED, UNFINISHED},
};
use highdive_desktop::coords::Limit;
use serde_json::Value;
use std::{
    borrow::Cow,
    io,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

mod anthropic;
mod compat;
mod gemini;
mod http;
mod openai;

pub use http::{Key, Post, Request, Ureq};

pub(crate) fn provider(engine: &str) -> Option<&'static Provider> {
    providers::find(engine).filter(|p| p.program().is_none())
}

/// Where this consent sends: the table's address for a listed provider, never one from config.toml.
fn address<'a>(provider: &Provider, consent: &'a ProviderConsent) -> Cow<'a, str> {
    let own = consent.base_url.as_deref().unwrap_or_default();
    if !provider.custom() {
        provider.address.into()
    } else if let (false, Some(host)) = (provider.path.is_empty(), providers::origin(own)) {
        format!("{host}{}", provider.path).into()
    } else {
        own.into()
    }
}

/// `{base}{path}`. The key travels in a header, so a plain-http address must be this machine.
fn endpoint(base: &str, path: &str) -> io::Result<String> {
    providers::origin(base).ok_or_else(|| {
        invalid(
            "set base_url in config.toml to the server's https:// address (plain http only for localhost)",
        )
    })?;
    Ok(format!("{}{path}", base.trim().trim_end_matches('/')))
}

/// A stable id per conversation, which routers use to keep one conversation on one cache
/// (OpenCode Go refuses requests without it). Random, so it says nothing about the user.
fn session() -> String {
    let nanos = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_nanos();
    format!("ses_highdive{}{nanos}", std::process::id())
}

/// The models a provider offers, whether it left out for any of them if it can see pictures
/// and use tools, and how many of the listing are not offered.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Models {
    pub ids: Vec<String>,
    pub unknown: bool,
    pub hidden: Hidden,
}

/// Why models of a listing were left out. Each is counted once.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    pub not_chat: usize,
    pub no_pictures: usize,
    pub no_tools: usize,
}

impl Models {
    /// What a picker says beside the list, in one line.
    pub fn note(&self) -> Option<String> {
        let mut said = vec![];
        if self.unknown {
            said.push(
                "The provider does not say which of these can see pictures and use tools."
                    .to_owned(),
            );
        }
        let Hidden {
            not_chat,
            no_pictures,
            no_tools,
        } = self.hidden;
        let why: Vec<_> = [
            (no_pictures, "without sight of pictures"),
            (no_tools, "without tools"),
            (not_chat, "not for chat"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, why)| format!("{count} {why}"))
        .collect();
        if !why.is_empty() {
            let total = not_chat + no_pictures + no_tools;
            said.push(format!(
                "Models not shown: {total} ({}). You can still type an id.",
                why.join(", ")
            ));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }
}

pub(crate) fn models(consent: &ProviderConsent) -> io::Result<Models> {
    let transport = Ureq::new();
    models_with(
        consent,
        highdive_core::provider_consent,
        Key::read,
        |url, headers| transport.get_json(url, headers),
    )
}

fn models_with(
    consent: &ProviderConsent,
    read_consent: impl Fn() -> io::Result<Option<ProviderConsent>>,
    read_key: impl FnOnce(&Provider, Option<&str>) -> Option<Key>,
    get_json: impl FnOnce(&str, &[(&'static str, String)]) -> io::Result<Value>,
) -> io::Result<Models> {
    let provider = provider(&consent.engine)
        .ok_or_else(|| io::Error::other(format!("unknown engine {:?}", consent.engine)))?;
    let check_sharing = || {
        if read_consent()?.is_some_and(|current| {
            current.engine == consent.engine && current.base_url == consent.base_url
        }) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Choose this provider before listing models.",
            ))
        }
    };
    check_sharing()?;
    let key = read_key(provider, consent.base_url.as_deref());
    if key.is_none() && provider.needs_key() {
        return Err(io::Error::other("save a key first"));
    }
    // Google Cloud lists its models only to a login, not to an API key.
    if provider.id == "google-cloud" {
        let listed = providers::models(provider.list).iter();
        return Ok(Models {
            ids: listed
                .filter(|m| m.sees && m.calls && !m.retired)
                .map(|m| m.id.to_owned())
                .collect(),
            ..Models::default()
        });
    }
    let key = key.as_ref().map(Key::reveal);
    let header = |name, value: Option<String>| value.map(|v| (name, v)).into_iter().collect();
    let base = address(provider, consent);
    let base = base.as_ref();
    let (url, headers): (String, Vec<_>) = match provider.protocol {
        Protocol::Anthropic => {
            let mut headers: Vec<_> = header("x-api-key", key.map(str::to_owned));
            headers.push(("anthropic-version", anthropic::VERSION.to_owned()));
            let url = endpoint(anthropic::root(base), "/v1/models?limit=1000")?;
            (url, headers)
        }
        Protocol::Gemini => (
            endpoint(base, "/models?pageSize=1000")?,
            header("x-goog-api-key", key.map(str::to_owned)),
        ),
        _ => (
            endpoint(base, "/models")?,
            header("authorization", key.map(|k| format!("Bearer {k}"))),
        ),
    };
    // Secret Service lookup can block while Settings changes the approved destination.
    check_sharing()?;
    Ok(listed(&get_json(&url, &headers)?, provider))
}

/// Ids of a model listing (`data` of OpenAI, Anthropic and compatible endpoints, `models` of
/// Gemini), newest first where the listing dates them, without the ones it says cannot read an
/// image, call tools or chat. Each service words this its own way, and `models.tsv` knows many
/// models of those that say nothing.
fn listed(listing: &Value, provider: &Provider) -> Models {
    // None: the listing does not say.
    let lists = |field: &Value, want: &str| {
        field.as_array().map(|all| {
            all.iter()
                .any(|v| v.as_str().is_some_and(|v| v.starts_with(want)))
        })
    };
    // Release date or listing time: one listing uses one field, so the text sorts as dates do.
    let date = |m: &Value| {
        ["released", "release_date", "created_at", "created"]
            .iter()
            .find_map(|field| match &m[field] {
                Value::String(date) => Some(date.clone()),
                Value::Number(time) => time.as_u64().map(|time| format!("{time:020}")),
                _ => None,
            })
            .unwrap_or_default()
    };
    let mut found = vec![];
    let mut unknown = false;
    let mut hidden = Hidden::default();
    for m in listing["data"]
        .as_array()
        .or(listing["models"].as_array())
        // Together AI sends the bare list.
        .or(listing.as_array())
        .into_iter()
        .flatten()
    {
        let id = m["id"]
            .as_str()
            .or_else(|| m["name"].as_str()?.strip_prefix("models/"));
        let Some(id) = id else {
            continue;
        };
        let known = provider.known(id);
        let sees = lists(&m["architecture"]["input_modalities"], "image")
            .or_else(|| lists(&m["input_modalities"], "image"))
            .or_else(|| lists(&m["modalities"]["input"], "image"))
            .or_else(|| m["capabilities"]["image_input"]["supported"].as_bool())
            .or(known.map(|m| m.sees));
        let calls = lists(&m["supported_parameters"], "tools")
            .or_else(|| m["capabilities"]["tools"]["supported"].as_bool())
            .or(known.map(|m| m.calls));
        let chats = lists(&m["supportedGenerationMethods"], "generateContent") != Some(false)
            && !matches!(
                m["type"].as_str(),
                Some(
                    "decision"
                        | "embedding"
                        | "evaluation"
                        | "image"
                        | "realtime"
                        | "reranking"
                        | "speech"
                        | "transcription"
                        | "video"
                )
            );
        // Google's listing says nothing that tells its Live models apart where they claim
        // `generateContent`, and they answer it with "only available through the Interactions
        // API" (seen with gemini-live-1, listed as a Live model in its Interactions overview).
        let live = m["supportedGenerationMethods"].is_array() && id.split('-').any(|p| p == "live");
        if !chats || live {
            hidden.not_chat += 1;
        } else if sees == Some(false) {
            hidden.no_pictures += 1;
        } else if calls == Some(false) {
            hidden.no_tools += 1;
        } else {
            unknown |= sees.is_none() || calls.is_none();
            found.push((std::cmp::Reverse(date(m)), id.to_owned()));
        }
    }
    found.sort();
    let mut ids: Vec<_> = found.into_iter().map(|(_, id)| id).collect();
    ids.dedup();
    Models {
        ids,
        unknown,
        hidden,
    }
}

/// Past this many messages, a new request drops the older ones, keeping at least this many.
// shortcut: a cut at a request, not a summary, so one very long task is kept whole; compaction if that overflows
// a model's context.
const MAX_HISTORY: usize = 160;

/// Past this many input tokens, a new request keeps only the task before it: every reply reads the
/// whole conversation again, and pays for it.
const LONG: u64 = 60_000;

/// The most audio a request replays, in base64 characters: 60 MiB decoded. OpenAI refuses more than
/// 64 MiB of it in one request, earlier turns included (its audio guide, read 2026-12-26).
const MAX_AUDIO: usize = 80 << 20;

/// After this long, a request starts a new conversation if the task before it was finished.
/// [`MAX_HISTORY`] bounds what a long one costs.
const FRESH: Duration = Duration::from_secs(2 * 60 * 60);

/// Follows a request whose reply never arrived whole: its calls run while the model still writes,
/// and are not in the conversation.
const INTERRUPTED: &str = "[Your last reply was interrupted before it arrived whole. Some of its actions may have run: check before repeating them.]";

/// The kind of an error that says nothing about the conversation: the same one may be sent again.
pub(crate) const TRANSIENT: io::ErrorKind = io::ErrorKind::ResourceBusy;

/// Whether the conversation is still good after this error.
pub(crate) fn transient(error: &io::Error) -> bool {
    use io::ErrorKind as Kind;
    matches!(
        error.kind(),
        Kind::TimedOut
            | Kind::NotConnected
            | Kind::UnexpectedEof
            | Kind::ConnectionReset
            | Kind::ConnectionAborted
            | TRANSIENT
    )
}

/// A conversation on its way from one engine to the next, held in memory only.
pub(crate) struct Past {
    protocol: Protocol,
    base_url: String,
    model: String,
    key: Option<Key>,
    history: Vec<Msg>,
    used: Option<Instant>,
    pending: bool,
}

/// Width, height and data URL of a picture.
pub(crate) type View = (u32, u32, String);

/// The request as it goes out: its picture is named only while it is attached.
pub(crate) fn request_text(text: &str, view: &Option<View>) -> String {
    match view {
        Some((width, height, _)) => {
            format!("{text}\n{}", crate::engine::image_caption(*width, *height))
        }
        None => text.to_owned(),
    }
}

/// How large a picture a current Claude model sees whole.
pub(crate) const CLAUDE: Limit = Limit {
    edge: 2576,
    short: 2576,
    patch: 28,
    patches: 4784,
};

/// The same for the model of this name; None when it names no version.
pub(crate) fn claude_limit(model: &str) -> Option<Limit> {
    // claude-<family>-<major>[-<minor>][-<date>]; the high tier starts at 4.7.
    let mut version = model
        .strip_prefix("claude-")?
        .split('-')
        .filter(|part| part.len() <= 2)
        .filter_map(|part| part.parse::<u32>().ok());
    let version = (version.next()?, version.next().unwrap_or(0));
    Some(if version >= (4, 7) {
        CLAUDE
    } else {
        Limit {
            edge: 1568,
            short: 1568,
            patches: 1568,
            ..CLAUDE
        }
    })
}

/// The pictures the model's server shrinks, as each provider documents it (read 2026-12-24): the
/// vision guides of Anthropic and OpenAI. Newer OpenAI models keep the size and get [`Limit::GPT`].
/// Gemini (its boxes are not pixels of a shrunk picture) and compatible endpoints get none.
fn picture_limit(provider: &Provider, model: &str) -> Option<Limit> {
    let tiles = |edge, short, patch, patches| Limit {
        edge,
        short,
        patch,
        patches,
    };
    match provider.id {
        "anthropic" => claude_limit(model),
        // We send detail "auto". Models not named here keep the picture's size.
        "openai" => match model.split("-20").next()? {
            "gpt-5.4" | "gpt-5.4-mini" | "gpt-5.4-nano" => Some(tiles(2048, 2048, 32, 2500)),
            "gpt-5.2" | "gpt-4.1-mini" => Some(tiles(2048, 2048, 32, 6144)),
            "gpt-5.1" | "gpt-4.1" | "gpt-4o" | "gpt-4o-mini" => {
                Some(tiles(2048, 768, 32, u32::MAX))
            }
            _ => Some(Limit::GPT),
        },
        _ => None,
    }
}

/// Gemini is trained on positions from 0 to 1000 (its image and computer use guides). Asked for pixels,
/// 3.5 Flash-Lite still gave those: 0 of 8 buttons hit, and 8 of 8 read this way (2026-12-29). The
/// gateways put more before the model's name.
fn on_grid(model: &str) -> bool {
    model.contains("gemini-")
}

/// A tool result as the conversation keeps it: the frame already a data URL, once.
pub(crate) struct Res {
    pub id: String,
    pub ok: bool,
    pub text: String,
    pub image: Option<String>,
    /// Drop the transient caption together with its pixels on the next round.
    receipt_len: usize,
}

pub(crate) struct Model {
    pub text: String,
    pub calls: Vec<RawCall>,
    /// Provider-shaped items to send back untouched (OpenAI reasoning items, Gemini signed
    /// parts, the thinking of a compatible endpoint).
    pub raw: Vec<Value>,
}

pub(crate) enum Msg {
    /// A request, with the view of the desktop it was made on until a newer one replaces it.
    User(String, Option<View>),
    Results(Vec<Res>),
    Model(Model),
    /// The recordings, as data URLs, that are part of the request just before. Only a wire that
    /// hears ever gets one. shortcut: replayed with the history in every later round, as the API
    /// keeps nothing; drop older tasks' audio if the replay costs too much.
    Audio(Vec<String>),
}

#[derive(Default)]
pub(crate) struct Round {
    pub calls: Vec<RawCall>,
    pub text: String,
    pub raw: Vec<Value>,
    /// How much of `text` was passed on.
    told: usize,
    pub done: bool,
    /// The reply was cut off; reported once the usage that follows has been read.
    pub cut: Option<io::Error>,
    pub counts: Reply,
}

impl Round {
    pub fn start(
        &mut self,
        id: &str,
        name: &str,
        emit: &mut dyn FnMut(Chunk) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.tell(emit)?;
        let index = self.calls.len();
        self.calls.push(RawCall {
            id: id.into(),
            name: name.into(),
            args: String::new(),
        });
        emit(Chunk::Start {
            index,
            id: id.into(),
            name: name.into(),
        })?;
        Ok(index)
    }

    /// Pass on what the model wrote so far: ahead of a call, so it is read before the call runs.
    fn tell(&mut self, emit: &mut dyn FnMut(Chunk) -> io::Result<()>) -> io::Result<()> {
        let new = &self.text[self.told..];
        if !new.trim().is_empty() {
            emit(Chunk::Text(new.to_owned()))?;
            self.told = self.text.len();
        }
        Ok(())
    }

    pub fn args(
        &mut self,
        index: usize,
        fragment: &str,
        emit: &mut dyn FnMut(Chunk) -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(call) = self.calls.get_mut(index) {
            call.args.push_str(fragment);
            emit(Chunk::Args {
                index,
                fragment: fragment.into(),
            })?;
        }
        Ok(())
    }
}

pub(crate) trait Wire: Send {
    /// Compare a fresh setting-service lookup without copying the held key into the session.
    fn matches_key(&self, key: Option<&Key>) -> bool;
    /// Whether this model takes audio.
    fn hears(&self) -> bool {
        false
    }
    fn reset(&mut self);
    /// The whole conversation as one request, with the thinking level where the model is known to take one.
    fn request(&self, tools: &[ToolSpec], history: &[Msg], thinking: Option<Thinking>) -> Request;
    /// One event payload of the stream. Usage goes to `usage`; a terminal event sets `round.done`.
    fn event(
        &mut self,
        data: &str,
        round: &mut Round,
        usage: &mut Tokens,
        emit: &mut dyn FnMut(Chunk) -> io::Result<()>,
    ) -> io::Result<()>;
}

pub(crate) fn invalid(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

pub(crate) fn event_json(data: &str) -> io::Result<Value> {
    serde_json::from_str(data).map_err(|e| invalid(format!("unreadable event: {e}")))
}

/// The message of an in-stream error object, whatever the provider calls the fields.
pub(crate) fn failure(v: &Value) -> io::Error {
    let e = &v["error"];
    let text = e["message"]
        .as_str()
        .or_else(|| v["message"].as_str())
        .unwrap_or("the provider reported an error");
    // OpenRouter gives the status as `code`; others name only a kind.
    let status = e["code"]
        .as_u64()
        .and_then(|code| u16::try_from(code).ok())
        .unwrap_or(0);
    let code = format!("{} {}", e["code"], e["type"]);
    let busy = [
        "overloaded",
        "rate_limit",
        "server_error",
        "timeout",
        "api_error",
    ];
    let kind =
        if status == 402 || status == 429 || status >= 500 || busy.iter().any(|b| code.contains(b))
        {
            TRANSIENT
        } else {
            io::ErrorKind::Other
        };
    io::Error::new(kind, format!("{text}{}", http::hint(status, &code, text)))
}

pub(crate) fn mime(data_url: &str) -> &str {
    data_url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(';'))
        .map_or("image/png", |(mime, _)| mime)
}

pub(crate) fn base64(data_url: &str) -> &str {
    data_url.split_once(',').map_or(data_url, |(_, b)| b)
}

struct State {
    wire: Box<dyn Wire>,
    history: Vec<Msg>,
    round: Round,
    view: Option<View>,
    thinking: Thinking,
    /// The levels the model takes.
    levels: &'static [Thinking],
    /// The conversation's id for OpenCode, which wants it on every protocol; `compat` sends its own.
    session: Option<String>,
    reply: Reply,
    /// The input tokens of the last reply.
    size: u64,
    /// A correction that goes after the next results.
    steer: Option<String>,
    /// Recordings that go with the next request or correction.
    heard: Vec<String>,
    /// When the conversation last went on.
    used: Option<Instant>,
    /// The last request has no whole reply yet.
    pending: bool,
    /// A long quiet started a new conversation, and the user has not been told.
    forgot: bool,
}

/// Whether this call says that the task is over. One that was refused is followed by another reply.
fn ends(call: &RawCall) -> bool {
    call.name == "done"
        || call.name == crate::tools::GROUP
            && serde_json::from_str::<Value>(&call.args)
                .is_ok_and(|args| args["done"].as_str().is_some_and(|s| !s.trim().is_empty()))
}

impl State {
    /// Whether the last task ended by itself. "continue" may still follow any other end.
    fn finished(&self) -> bool {
        // A request the provider never answered.
        if matches!(self.history.last(), Some(Msg::User(..) | Msg::Audio(_))) {
            return false;
        }
        let last = self.history.iter().rev().find_map(|m| match m {
            Msg::Model(m) => Some(m),
            _ => None,
        });
        last.is_some_and(|m| m.calls.is_empty() || m.calls.iter().any(ends))
    }

    /// Forget whole older requests until their recordings and the new ones fit.
    // shortcut: one task with over half an hour of spoken corrections is still refused by the API.
    fn shed_audio(&mut self) {
        let chars = |urls: &[String]| urls.iter().map(String::len).sum::<usize>();
        loop {
            let kept = self.history.iter().map(|m| match m {
                Msg::Audio(urls) => chars(urls),
                _ => 0,
            });
            if kept.sum::<usize>() + chars(&self.heard) <= MAX_AUDIO || self.history.is_empty() {
                return;
            }
            let next = self.history[1..]
                .iter()
                .position(|m| matches!(m, Msg::User(t, _) if !follows(t)));
            self.history
                .drain(..next.map_or(self.history.len(), |at| at + 1));
        }
    }

    fn attach_heard(&mut self) {
        if !self.heard.is_empty() {
            self.history
                .push(Msg::Audio(std::mem::take(&mut self.heard)));
        }
    }

    fn begin(&mut self, input: Input) -> io::Result<()> {
        let idle = self.used.replace(Instant::now()).map(|at| at.elapsed());
        // A new request may be for a different window. Never replay a previous picture.
        let newer = !matches!(&input, Input::Results(rs) if rs.iter().all(|r| r.image.is_none()));
        for old in &mut self.history {
            match old {
                // Results without a picture supersede nothing: the model still needs the last one.
                Msg::Results(rs) if newer => {
                    for r in rs {
                        r.image = None;
                        r.text.truncate(r.receipt_len);
                    }
                }
                Msg::User(_, view) if newer => *view = None,
                _ => {}
            }
        }
        match input {
            Input::Request(text) => {
                if idle.is_some_and(|idle| idle > FRESH) && self.finished() {
                    self.forgot = !self.history.is_empty();
                    self.history.clear();
                }
                // The new one may be "continue" or an answer, so the task before it stays whole.
                let kept = if self.size > LONG { 0 } else { MAX_HISTORY };
                let spare = self.history.len().saturating_sub(kept);
                if let Some(start) = self.history[..spare]
                    .iter()
                    .rposition(|m| matches!(m, Msg::User(t, _) if !follows(t)))
                {
                    self.history.drain(..start);
                }
                self.shed_audio();
                // Cancellation can leave open calls with no receipts. Their effects are unknown.
                if let Some(Msg::Model(m)) = self.history.last() {
                    let answers = m
                        .calls
                        .iter()
                        .map(|c| {
                            ToolResult::failed(
                                &c.id,
                                "interrupted; result unknown, verify before retrying".into(),
                            )
                        })
                        .map(res)
                        .collect::<io::Result<Vec<_>>>()?;
                    if !answers.is_empty() {
                        self.history.push(Msg::Results(answers));
                    }
                }
                // Anchored to this request, so it stays true in later rounds.
                let view = self.view.take();
                let mut text = if view.is_some() {
                    text
                } else {
                    format!(
                        "{text}\n[No view attached: no window of another app has the keyboard, or it cannot be shown. Open or focus the one the task needs.]"
                    )
                };
                if self.pending && !self.history.is_empty() {
                    text = format!("{text}\n{INTERRUPTED}");
                }
                self.history.push(Msg::User(text, view));
                self.attach_heard();
            }
            Input::Results(mut results) => {
                // Earlier pictures in a batch can predate an effect. Only the final observation is current.
                if let Some((_, older)) = results.split_last_mut() {
                    older.iter_mut().for_each(|r| r.image = None);
                }
                let asked: Vec<String> = match self.history.last() {
                    Some(Msg::Model(m)) => m.calls.iter().map(|c| c.id.clone()).collect(),
                    _ => results.iter().map(|r| r.id.clone()).collect(),
                };
                // Every call needs an answer in the provider's order, or the request is refused.
                let rs = asked
                    .iter()
                    .map(|id| {
                        results
                            .iter()
                            .position(|r| &r.id == id)
                            .map(|at| results.swap_remove(at))
                            .unwrap_or_else(|| ToolResult::failed(id, "no result".into()))
                    })
                    .map(res)
                    .collect::<io::Result<Vec<_>>>()?;
                // None follow a reply that had no call.
                if !rs.is_empty() {
                    self.history.push(Msg::Results(rs));
                }
                if let Some(text) = self.steer.take() {
                    let text = if follows_note(&text) {
                        text
                    } else {
                        format!("{STEERED}\n{text}")
                    };
                    self.history.push(Msg::User(text, None));
                    self.attach_heard();
                }
            }
        }
        Ok(())
    }
}

/// Whether a user message of the history belongs to the task before it rather than starting one.
fn follows(text: &str) -> bool {
    text.starts_with(STEERED) || follows_note(text)
}

/// Highdive's own words to the model, which are not the user's.
fn follows_note(text: &str) -> bool {
    [ANSWER_SHOWN, EMPTY_REPLY, UNFINISHED].contains(&text)
}

fn res(r: ToolResult) -> io::Result<Res> {
    let mut text = r.text;
    let receipt_len = text.len();
    let image = if let Some(image) = r.image {
        let url = image.url()?;
        text.push(' ');
        text.push_str(&crate::engine::image_caption(image.width, image.height));
        Some(url)
    } else {
        None
    };
    Ok(Res {
        id: r.id,
        ok: r.ok,
        text,
        image,
        receipt_len,
    })
}

/// Waits before asking again after a lost connection: a network blip must not end the task.
const RECONNECT: [Duration; 4] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(2),
];

/// Send, once more if the provider stayed silent, and a few times if it could not be reached. After
/// any data a repeat could run a call twice, so only an answer that never began is asked for again.
fn answered(
    request: &Request,
    mut post: impl FnMut(&Request, &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()>,
    data: &mut dyn FnMut(&str) -> io::Result<()>,
) -> io::Result<()> {
    let mut heard = false;
    let mut waits = RECONNECT.iter();
    let mut last = false;
    loop {
        let sent = post(request, &mut |chunk| {
            heard = true;
            data(chunk)
        });
        match sent {
            Err(e) if e.kind() == io::ErrorKind::TimedOut && !heard => {
                if last {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the provider did not answer, twice",
                    ));
                }
                last = true;
            }
            // A stopped task ends here too: `post` refuses once nobody listens.
            Err(e) if e.kind() == http::UNREACHABLE && !heard => match waits.next() {
                Some(wait) => std::thread::sleep(*wait),
                None => return Err(e),
            },
            sent => return sent,
        }
    }
}

/// OpenAI bills a minute of audio as 1,200 input tokens but counts 600 in the context, and does not say
/// which of the two a reply reports. The cap must not under-count, so the difference is added.
fn audio_surcharge(history: &[Msg]) -> u64 {
    let chars: usize = history
        .iter()
        .map(|m| match m {
            Msg::Audio(urls) => urls.iter().map(String::len).sum(),
            _ => 0,
        })
        .sum();
    // Base64 of 32,000 bytes a second, at ten tokens a second.
    (chars as u64 * 3 / 4).div_ceil(3_200)
}

#[test]
fn a_minute_of_audio_is_metered_at_what_it_is_billed() {
    let minute = "A".repeat(60 * 32_000 / 3 * 4);
    assert_eq!(audio_surcharge(&[Msg::Audio(vec![minute])]), 600);
    assert_eq!(audio_surcharge(&[]), 0);
}

/// Blocking: one HTTP round trip with the conversation so far. The state is not locked while the
/// provider writes, so that a dropped round cannot hold up whoever takes the conversation over.
fn round(
    shared: &Mutex<State>,
    meter: &Mutex<Tokens>,
    post: impl FnMut(&Request, &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()>,
    tools: &[ToolSpec],
    input: Input,
    emit: &mut dyn FnMut(Chunk) -> io::Result<()>,
    progress: impl Fn(Phase),
) -> io::Result<()> {
    let lock = || shared.lock().unwrap_or_else(PoisonError::into_inner);
    let mut state = lock();
    state
        .begin(input)
        .inspect_err(|_| progress(Phase::EncodeFailed))?;
    if let Some(Msg::Results(results)) = state.history.last()
        && results.iter().any(|r| r.image.is_some())
    {
        progress(Phase::PngReady);
    }
    let thinking = state.thinking.among(state.levels);
    let mut request = state.wire.request(tools, &state.history, thinking);
    if let Some(id) = &state.session {
        request.headers.push(("x-opencode-session", id.clone()));
    }
    state.round = Round::default();
    state.wire.reset();
    state.pending = true;
    let mut unreported = audio_surcharge(&state.history);
    drop(state);
    let mut usage = *meter.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = Instant::now();
    let mut first_ms = None;
    let mut data = |data: &str| {
        if first_ms.is_none() && !data.is_empty() {
            progress(Phase::FirstData);
            first_ms = Some(sent.elapsed().as_millis() as u64);
        }
        let before = usage;
        let mut state = lock();
        let State { wire, round, .. } = &mut *state;
        let result = wire.event(data, round, &mut usage, emit);
        if usage != before {
            usage.input += std::mem::take(&mut unreported);
            *meter.lock().unwrap_or_else(PoisonError::into_inner) = usage;
        }
        result
    };
    answered(&request, post, &mut data).map_err(|e| http::redacted(e, &request.headers))?;
    progress(Phase::StreamEnd);
    let mut state = lock();
    if let Some(cut) = state.round.cut.take() {
        // Words that were cut short are still worth reading; half a call is not worth running.
        if !state.round.calls.is_empty() || state.round.text.trim().is_empty() {
            return Err(io::Error::new(TRANSIENT, cut));
        }
        state.round.text.insert_str(0, "(This reply was cut off.) ");
        state.round.done = true;
    }
    if !state.round.done {
        // A cut connection must not look like a finished turn, or half a call could run.
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the provider's stream ended before the turn was complete",
        ));
    }
    state.round.tell(emit)?;
    let r = std::mem::take(&mut state.round);
    state.reply = Reply {
        first_ms,
        end_ms: Some(sent.elapsed().as_millis() as u64),
        ..r.counts
    };
    state.size = state.reply.input.unwrap_or(state.size);
    state.pending = false;
    // An empty turn says nothing to the model either, and several services refuse one.
    if !r.text.trim().is_empty() || !r.calls.is_empty() {
        state.history.push(Msg::Model(Model {
            text: r.text,
            calls: r.calls,
            raw: r.raw,
        }));
    }
    Ok(())
}

pub struct Keyed {
    // For clients that read usage themselves rather than attaching a meter.
    usage: Arc<Mutex<Tokens>>,
    state: Arc<Mutex<State>>,
    /// What the conversation belongs to.
    protocol: Protocol,
    base_url: String,
    model: String,
    key: Option<Key>,
    http: Arc<dyn Post>,
    pub(crate) link: Option<crate::serve::Link>,
    pub(crate) sharing: Option<Sharing>,
    #[cfg(target_os = "linux")]
    pub(crate) desktop_health: Option<DesktopHealth>,
    billing: Billing,
    spend: Option<Spend>,
    /// The largest picture this model sees, for the desktop to fit its captures to.
    #[cfg_attr(windows, allow(dead_code))] // For the Windows desktop adapter.
    pub(crate) limit: Option<Limit>,
    /// This model gives positions as 0 to 1000 across the picture, whatever it is asked for.
    pub(crate) grid: bool,
}

impl Keyed {
    /// The user chose this provider; the key comes from [`Key::read`].
    pub fn new(
        consent: &ProviderConsent,
        key: Option<Key>,
        instructions: &str,
    ) -> io::Result<Self> {
        Self::with_transport(consent, key, instructions, Arc::new(Ureq::new()))
    }

    pub fn with_transport(
        consent: &ProviderConsent,
        key: Option<Key>,
        instructions: &str,
        http: Arc<dyn Post>,
    ) -> io::Result<Self> {
        let provider = provider(&consent.engine)
            .ok_or_else(|| invalid(format!("{:?} is not a key-based engine", consent.engine)))?;
        let model = consent
            .model
            .clone()
            .unwrap_or_else(|| provider.model.into());
        let own = address(provider, consent);
        let (protocol, base) = provider
            .known(&model)
            .and_then(|m| m.at)
            .unwrap_or((provider.protocol, &own));
        // The model is part of Gemini's address, so there it cannot reach another path.
        let extra = if protocol == Protocol::Gemini {
            "._-"
        } else {
            "._-:/~@+"
        };
        if model.is_empty()
            || model.contains("..")
            || !model
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
        {
            return Err(invalid(
                "set model in config.toml to the provider's model id",
            ));
        }
        if key.is_none() && provider.needs_key() {
            return Err(invalid(format!("no API key for {}", provider.id)));
        }
        let grid = on_grid(&model);
        let on_grid = instructions.replace(crate::host::IN_PIXELS, crate::host::ON_GRID);
        let instructions = if grid { &on_grid } else { instructions };
        // A server of the user's own may be a listed provider's; no other is sent a setting it may refuse.
        let maker = match provider.protocol {
            Protocol::Chat if provider.custom() => providers::at(base),
            _ => Some(provider),
        };
        let levels = maker.map_or(&[][..], |p| providers::thinking(p.id, &model));
        let (held, named) = (key.clone(), model.clone());
        let wire: Box<dyn Wire> = match (protocol, key) {
            (Protocol::Responses, Some(key)) => {
                Box::new(openai::Responses::new(&model, key, instructions, base))
            }
            (Protocol::Gemini, Some(key)) => {
                Box::new(gemini::Generate::new(&model, key, instructions, base))
            }
            (Protocol::Anthropic, key) => Box::new(anthropic::Messages::new(
                &model,
                key,
                instructions,
                base,
                provider.custom(),
            )?),
            (_, key) => Box::new(compat::Chat::new(&model, key, instructions, base)?),
        };
        Ok(Self {
            limit: picture_limit(provider, &model),
            grid,
            // Nothing is billed by a server on this computer, so the cap does not apply.
            billing: if provider.custom() && highdive_core::is_loopback(base) {
                Billing::Plan
            } else if provider.priced() {
                Billing::Paid {
                    provider: provider.list.into(),
                    model,
                }
            } else {
                Billing::Reported { model }
            },
            state: Arc::new(Mutex::new(State {
                wire,
                history: vec![],
                round: Round::default(),
                view: None,
                thinking: Thinking::default(),
                levels,
                session: (provider.id.starts_with("opencode") && protocol != Protocol::Chat)
                    .then(session),
                reply: Reply::default(),
                size: 0,
                steer: None,
                heard: Vec::new(),
                used: None,
                pending: false,
                forgot: false,
            })),
            protocol,
            base_url: base.to_owned(),
            model: named,
            key: held,
            link: None,
            sharing: None,
            #[cfg(target_os = "linux")]
            desktop_health: None,
            spend: None,
            usage: Arc::default(),
            http,
        })
    }

    pub fn set_thinking(&mut self, thinking: Thinking) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .thinking = thinking;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Give up what was typed or said for a task that ended without reading it.
    pub(crate) fn drop_pending(&mut self) {
        let mut state = self.lock();
        state.steer = None;
        state.heard.clear();
    }

    /// Whether a long quiet started a new conversation since this was last asked.
    pub(crate) fn take_forgot(&mut self) -> bool {
        std::mem::take(&mut self.lock().forgot)
    }

    /// Take the conversation out, for the engine that replaces this one.
    pub(crate) fn past(&mut self) -> Past {
        let mut state = self.lock();
        let history = std::mem::take(&mut state.history);
        let (used, pending) = (state.used, state.pending);
        drop(state);
        Past {
            protocol: self.protocol,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            key: self.key.clone(),
            history,
            used,
            pending,
        }
    }

    /// Go on with a conversation, if it was made with this provider, address and key. Another model
    /// takes it over only where nothing in it is bound to the model that wrote it.
    pub(crate) fn resume(&mut self, mut past: Past) -> bool {
        let same_key = match (&self.key, &past.key) {
            (Some(a), Some(b)) => a.same_secret(b),
            (None, None) => true,
            _ => false,
        };
        if self.protocol != past.protocol || self.base_url != past.base_url || !same_key {
            return false;
        }
        if self.model != past.model {
            // OpenAI's reasoning items and Gemini's signed parts belong to their model.
            if !matches!(self.protocol, Protocol::Anthropic | Protocol::Chat) {
                return false;
            }
            for message in &mut past.history {
                match message {
                    Msg::Model(m) => m.raw.clear(),
                    Msg::Audio(urls) => urls.clear(),
                    _ => {}
                }
            }
            past.history
                .retain(|m| !matches!(m, Msg::Audio(u) if u.is_empty()));
        }
        let mut state = self.lock();
        state.history = past.history;
        state.used = past.used;
        state.pending = past.pending;
        true
    }

    pub(crate) fn matches_key(&self, key: Option<&Key>) -> bool {
        self.state.lock().unwrap().wire.matches_key(key)
    }

    /// The provider closes an idle connection, and opening one costs a good part of a second:
    /// open it while the user is still typing.
    pub(crate) fn warm(&self) {
        if self.sharing.as_ref().is_some_and(|allowed| !allowed()) {
            return;
        }
        let (state, http) = (self.state.clone(), self.http.clone());
        std::thread::spawn(move || {
            let url = {
                let state = state.lock().unwrap_or_else(PoisonError::into_inner);
                state.wire.request(&[], &[], None).url
            };
            let host = url.find("://").map_or(0, |at| at + 3);
            let end = url[host..].find('/').map_or(url.len(), |at| host + at);
            http.warm(&url[..=end.min(url.len() - 1)]);
        });
    }
}

impl Engine for Keyed {
    fn wants_view(&self) -> bool {
        true
    }
    fn hears(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.wire.hears()
    }
    fn hear(&mut self, recordings: Vec<Recording>) {
        let urls = recordings.iter().map(Recording::data_url);
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .heard
            .extend(urls);
    }
    fn set_view(&mut self, view: Option<crate::image::Image>) -> io::Result<()> {
        let view = view
            .map(|image| image.url().map(|url| (image.width, image.height, url)))
            .transpose()?;
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .view = view;
        Ok(())
    }

    fn billing(&self) -> Billing {
        self.billing.clone()
    }

    fn attach_spend(&mut self, spend: &Spend) -> bool {
        self.spend = Some(spend.clone());
        true
    }

    fn take_usage(&mut self) -> Tokens {
        std::mem::take(&mut *self.usage.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn take_reply(&mut self) -> Reply {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.reply)
    }

    fn steerable(&self) -> bool {
        true
    }

    fn steer(&mut self, text: String) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .steer = Some(text);
    }

    fn finish_turn(&mut self, mut results: Vec<ToolResult>) {
        results.iter_mut().for_each(|r| r.image = None);
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .begin(Input::Results(results))
            .expect("terminal results have no images");
    }

    fn take_text(&mut self) -> String {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match state.history.last() {
            Some(Msg::Model(m)) => m.text.trim().to_owned(),
            _ => String::new(),
        }
    }

    async fn turn(&mut self, tools: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        let (tx, mut rx) = mpsc::channel(64);
        let collect = async {
            let mut calls: Vec<RawCall> = vec![];
            while let Some(chunk) = rx.recv().await {
                match chunk {
                    Chunk::Start { id, name, .. } => calls.push(RawCall {
                        id,
                        name,
                        args: String::new(),
                    }),
                    Chunk::Args { index, fragment } => calls[index].args.push_str(&fragment),
                    Chunk::Text(_) | Chunk::Done => {}
                }
            }
            calls
        };
        let (sent, calls) = tokio::join!(self.stream(tools, input, tx), collect);
        sent?;
        Ok(calls)
    }

    async fn stream(
        &mut self,
        tools: &'static [ToolSpec],
        input: Input,
        out: mpsc::Sender<Chunk>,
    ) -> io::Result<()> {
        let events = self.link.as_ref().and_then(crate::serve::Link::task_sender);
        let meter = self.usage.clone();
        let (state, http, sharing) = (self.state.clone(), self.http.clone(), self.sharing.clone());
        #[cfg(target_os = "linux")]
        let desktop_health = self.desktop_health.clone();
        let account = self
            .spend
            .clone()
            .map(|spend| (spend, self.billing.clone()));
        tokio::task::spawn_blocking(move || {
            let round_usage = Mutex::default();
            let meter = if account.is_some() {
                &round_usage
            } else {
                &*meter
            };
            // After cancellation, drain an already-sent metered request for its final usage
            // event. Dropping the receiver still prevents any further local effects.
            let mut emit = |chunk| match out.blocking_send(chunk) {
                Ok(()) => Ok(()),
                Err(_) if account.is_some() => Ok(()),
                Err(_) => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
            };
            let progress = |phase| {
                if !out.is_closed()
                    && let Some(events) = &events
                {
                    let _ = events.send(TaskEvent::Progress { phase });
                }
            };
            let result = round(
                &state,
                meter,
                |request, data| {
                    if sharing.as_ref().is_some_and(|allowed| !allowed()) {
                        return Err(io::Error::new(
                            io::ErrorKind::PermissionDenied,
                            EngineError::SharingChanged,
                        ));
                    }
                    if out.is_closed() {
                        return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                    }
                    #[cfg(target_os = "linux")]
                    if let Some(health) = &desktop_health {
                        health.check()?;
                    }
                    progress(Phase::Send);
                    http.post(request, data)
                },
                tools,
                input,
                &mut emit,
                progress,
            );
            let accounted = if let Some((spend, billing)) = account {
                let used = round_usage
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner);
                if used != Tokens::default() || (result.is_ok() && !out.is_closed()) {
                    spend.record(&billing, used).inspect_err(|e| {
                        highdive_core::note!("highdive: usage could not be saved: {e}");
                    })
                } else {
                    Ok(())
                }
            } else {
                Ok(())
            };
            result.and(accounted)
        })
        .await
        .map_err(io::Error::other)?
    }
}

#[cfg(test)]
mod tests;
