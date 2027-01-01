use super::*;
use crate::{
    agent::{Agent, Outcome},
    engine::{Input, ToolResult},
    fake,
    image::Image,
    spend::{Meter, Spend},
    tools::{ToolSpec, catalogue, parse},
};
use highdive_core::action::InputEvent;
use serde_json::json;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, AtomicU32, Ordering, Ordering::SeqCst},
    time::{Duration, Instant},
};

const SECRET: &str = "sk-test-key-123";

const MOVE: &str = r#"{"at":{"x":100,"y":60}}"#;

struct Provider1 {
    engine: &'static str,
    rounds: [&'static str; 2],
    ids: [&'static str; 2],
    /// A line only the second call's start carries: the replay holds there until the first call ran.
    second: &'static str,
    /// The line where the turn completes; cutting the stream before it must be an error.
    end: &'static str,
    /// Where the key travels.
    header: (&'static str, String),
    url: &'static str,
}

fn providers() -> Vec<Provider1> {
    vec![
        Provider1 {
            engine: "openai",
            rounds: [
                include_str!("fixtures/openai_1.sse"),
                include_str!("fixtures/openai_2.sse"),
            ],
            ids: ["call_1", "call_2"],
            second: r#""call_id":"call_2""#,
            end: "response.completed",
            header: ("authorization", format!("Bearer {SECRET}")),
            url: "https://api.openai.com/v1/responses",
        },
        Provider1 {
            engine: "anthropic",
            rounds: [
                include_str!("fixtures/anthropic_1.sse"),
                include_str!("fixtures/anthropic_2.sse"),
            ],
            ids: ["toolu_1", "toolu_2"],
            second: "toolu_2",
            end: r#""message_stop""#,
            header: ("x-api-key", SECRET.into()),
            url: "https://api.anthropic.com/v1/messages",
        },
        Provider1 {
            engine: "gemini",
            rounds: [
                include_str!("fixtures/gemini_1.sse"),
                include_str!("fixtures/gemini_2.sse"),
            ],
            ids: ["gc1", "gemini-call-1"],
            second: r#""name":"screenshot""#,
            end: "finishReason",
            header: ("x-goog-api-key", SECRET.into()),
            url: "https://generativelanguage.googleapis.com/v1beta/models/gemini-helium:streamGenerateContent?alt=sse",
        },
        Provider1 {
            engine: "compatible",
            rounds: [
                include_str!("fixtures/compat_1.sse"),
                include_str!("fixtures/compat_2.sse"),
            ],
            ids: ["call_1", "call_2"],
            second: r#""id":"call_2""#,
            end: r#""finish_reason":"tool_calls""#,
            header: ("authorization", format!("Bearer {SECRET}")),
            url: "https://llm.example/v1/chat/completions",
        },
    ]
}

struct Hold {
    marker: &'static str,
    events: Arc<Mutex<Vec<InputEvent>>>,
}

/// Address, headers and body of one request.
type Sent = (String, Vec<(String, String)>, Value);

#[derive(Default)]
struct Replay {
    rounds: Mutex<VecDeque<String>>,
    sent: Mutex<Vec<Sent>>,
    hold: Option<Hold>,
}

impl Replay {
    fn new(rounds: impl IntoIterator<Item = String>) -> Arc<Self> {
        Arc::new(Self {
            rounds: Mutex::new(rounds.into_iter().collect()),
            ..Self::default()
        })
    }

    fn bodies(&self) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.2.clone())
            .collect()
    }
}

impl Post for Replay {
    fn post(&self, r: &Request, data: &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()> {
        let headers = r
            .headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        self.sent
            .lock()
            .unwrap()
            .push((r.url.clone(), headers, r.body.clone()));
        let text = self
            .rounds
            .lock()
            .unwrap()
            .pop_front()
            .expect("a recorded round");
        for line in text.lines() {
            let Some(payload) = line.strip_prefix("data:") else {
                continue;
            };
            if let Some(hold) = self.hold.as_ref().filter(|h| payload.contains(h.marker)) {
                let until = Instant::now() + Duration::from_secs(2);
                while hold.events.lock().unwrap().is_empty() {
                    if Instant::now() > until {
                        return Err(io::Error::other(
                            "no action started while the model was still writing",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            data(payload.trim_start())?;
        }
        Ok(())
    }
}

fn row(engine: &str) -> &'static providers::Provider {
    providers::find(engine).unwrap()
}

fn consent(engine: &str) -> ProviderConsent {
    ProviderConsent {
        engine: engine.into(),
        model: None,
        base_url: (engine == "compatible").then(|| "https://llm.example/v1".into()),
    }
}

fn keyed(p: &Provider1, http: Arc<dyn Post>) -> Keyed {
    let model = (p.engine == "compatible").then(|| "local-model".to_owned());
    let consent = ProviderConsent {
        model,
        ..consent(p.engine)
    };
    Keyed::with_transport(&consent, Key::new(SECRET), "Use the tools.", http).unwrap()
}

async fn stream(engine: &mut Keyed, input: Input) -> io::Result<Vec<Chunk>> {
    let (tx, mut rx) = mpsc::channel(64);
    let mut chunks = vec![];
    let (sent, ()) = tokio::join!(engine.stream(catalogue(), input, tx), async {
        while let Some(c) = rx.recv().await {
            chunks.push(c);
        }
    });
    sent.map(|()| chunks)
}

fn start(index: usize, id: &str, name: &str) -> Chunk {
    Chunk::Start {
        index,
        id: id.into(),
        name: name.into(),
    }
}

fn args(chunks: &[Chunk]) -> Vec<String> {
    let mut all = vec![String::new(); 3];
    for c in chunks {
        if let Chunk::Args { index, fragment } = c {
            all[*index].push_str(fragment);
        }
    }
    all.retain(|a| !a.is_empty());
    all
}

fn result(id: &str, image: Option<Image>) -> ToolResult {
    ToolResult {
        id: id.into(),
        ok: true,
        text: "done it".into(),
        image,
    }
}

fn frame(blue: u8) -> Image {
    Image {
        width: 2,
        height: 2,
        bgr: [blue, 0, 255].repeat(4),
    }
}

/// How many frames a body carries: every PNG and every JPEG starts with one of these in base64.
fn frames(body: &str) -> usize {
    body.matches("iVBORw0KGgo").count() + body.matches("/9j/4AAQ").count()
}

#[tokio::test]
async fn every_provider_streams_its_calls_and_replays_the_conversation() {
    for p in providers() {
        let rounds = [p.rounds[0], p.rounds[1], p.rounds[1], p.rounds[1]];
        let http = Replay::new(rounds.map(String::from));
        let mut engine = keyed(&p, http.clone());
        let name = p.engine;

        // Round 1: two calls, the first one's arguments in pieces.
        let chunks = stream(&mut engine, Input::Request("open youtube".into()))
            .await
            .unwrap();
        let first = chunks.iter().find(|c| !matches!(c, Chunk::Text(_)));
        assert_eq!(first, Some(&start(0, p.ids[0], "move")), "{name}");
        assert!(chunks.contains(&start(1, p.ids[1], "screenshot")), "{name}");
        let pieces = chunks
            .iter()
            .filter(|c| matches!(c, Chunk::Args { index: 0, .. }))
            .count();
        assert!(pieces >= 1, "{name}");
        assert_eq!(args(&chunks), [MOVE, "{}"], "{name}");
        let reply = engine.take_reply();
        assert_eq!(
            (reply.input, reply.cached, reply.output, reply.thinking),
            (
                Some(1200),
                Some(1000),
                Some(80),
                (name == "gemini").then_some(10)
            ),
            "{name}"
        );
        assert!(reply.first_ms.is_some() && reply.end_ms.is_some(), "{name}");
        assert_eq!(
            engine.take_reply(),
            Default::default(),
            "{name}: taken once"
        );
        assert_eq!(
            engine.take_usage(),
            Tokens {
                input: 200,
                cached_input: 1000,
                cache_written: 0,
                output: 80,
                // OpenRouter's cost in credits (1 credit = 1 USD), as nano-USD.
                reported_nano_usd: (name == "compatible").then_some(2_100_000),
            },
            "{name}"
        );
        assert_eq!(
            engine.take_usage(),
            Tokens::default(),
            "{name}: usage is taken once"
        );

        {
            let sent = http.sent.lock().unwrap();
            let (url, headers, body) = &sent[0];
            assert_eq!(url, p.url, "{name}");
            assert!(
                headers.contains(&(p.header.0.to_owned(), p.header.1.clone())),
                "{name}"
            );
            assert!(
                !body.to_string().contains(SECRET),
                "{name}: the key is never in the body"
            );
            assert!(body.to_string().contains("open youtube"), "{name}");
            let tools = body["tools"].to_string();
            for t in catalogue() {
                assert!(
                    tools.contains(&format!("\"{}\"", t.name)),
                    "{name} lacks {}",
                    t.name
                );
            }
        }

        // Round 2: results with the first frame. The request replays the model's own turn.
        let results = vec![result(p.ids[0], None), result(p.ids[1], Some(frame(10)))];
        let chunks = stream(&mut engine, Input::Results(results)).await.unwrap();
        let last = chunks_id(&chunks).to_owned();
        assert_eq!(chunks[0], start(0, &last, "done"), "{name}");
        let second = http.bodies()[1].to_string();
        assert_eq!(frames(&second), 1, "{name}");
        for id in p.ids {
            assert!(
                second.contains(id) || p.engine == "gemini",
                "{name} lost {id}"
            );
        }
        for (engine_name, kept) in [
            ("openai", "gAAAA-opaque"),
            ("anthropic", "Moving the pointer."),
            ("gemini", "sig-a"),
            ("compatible", "tool_calls"),
        ] {
            assert_eq!(
                second.contains(kept),
                engine_name == name,
                "{name} replays {kept}"
            );
        }

        // Round 3: only the newest frame is still in the conversation.
        stream(
            &mut engine,
            Input::Results(vec![result(&last, Some(frame(200)))]),
        )
        .await
        .unwrap();
        let third = http.bodies()[2].to_string();
        assert_eq!(frames(&third), 1, "{name}: older frames are dropped");

        // A new request after a turn that ended on a call (done, ask_user): the call is answered first.
        stream(&mut engine, Input::Request("again".into()))
            .await
            .unwrap();
        let fourth = http.bodies()[3].to_string();
        assert!(fourth.contains("again"), "{name}");
        assert!(
            frames(&fourth) == 0,
            "{name}: a new request must not resend a previous desktop"
        );
        assert!(
            fourth.matches(&last).count() >= 2,
            "{name}: {last} unanswered"
        );
    }
}

#[tokio::test]
async fn a_correction_skips_the_calls_and_follows_their_results_as_the_user() {
    for p in providers() {
        let name = p.engine;
        let http = Replay::new(p.rounds.map(String::from));
        let (desktop, shared) = fake::desktop();
        let tools = crate::run::Tools::new(desktop, |_| std::future::ready(true));
        let supervisor = tools.supervisor();
        supervisor.open();
        assert!(supervisor.steer("use the other window"));
        Agent::new(keyed(&p, http.clone()), tools)
            .run("open youtube")
            .await
            .unwrap();
        assert!(shared.events.lock().unwrap().is_empty(), "{name}: acted");
        let second = http.bodies()[1].to_string();
        let skipped = second.rfind("skipped: the user sent a correction").unwrap();
        let said = second.find("use the other window").unwrap();
        assert!(skipped < said, "{name}");
        assert_eq!(second.matches("use the other window").count(), 1, "{name}");
        if name == "gemini" {
            let contents = http.bodies()[1]["contents"].clone();
            let parts = contents.as_array().unwrap().last().unwrap()["parts"].to_string();
            assert!(parts.contains("functionResponse") && parts.contains("other window"));
        }
    }
}

/// A provider's prompt cache serves the part of a request that is byte for byte the start of the
/// one before. Only the newest picture is sent, so that part has to reach as far as the message
/// that held the previous one.
#[tokio::test]
async fn each_request_starts_with_the_one_before_it() {
    for p in providers() {
        let name = p.engine;
        let rounds = [p.rounds[0], p.rounds[1], p.rounds[1], p.rounds[1]];
        let http = Replay::new(rounds.map(String::from));
        let mut engine = keyed(&p, http.clone());
        engine.set_view(Some(frame(1))).unwrap();
        stream(&mut engine, Input::Request("open youtube".into()))
            .await
            .unwrap();
        let mut ids = p.ids.map(str::to_owned).to_vec();
        for blue in [2, 3, 4] {
            let results = ids.iter().map(|id| result(id, Some(frame(blue)))).collect();
            let chunks = stream(&mut engine, Input::Results(results)).await.unwrap();
            ids = vec![chunks_id(&chunks).to_owned()];
        }
        let bodies = http.bodies();
        let list = ["input", "messages", "contents"]
            .into_iter()
            .find(|k| bodies[0][k].is_array())
            .unwrap();
        for (n, pair) in bodies.windows(2).enumerate() {
            // Tools, instructions and settings never change.
            let rest = |b: &Value| {
                let mut b = b.clone();
                b.as_object_mut().unwrap().remove(list);
                b.to_string()
            };
            assert_eq!(rest(&pair[0]), rest(&pair[1]), "{name}");
            // A cache marker moves forward between requests; it is not part of what is cached.
            let [old, new] = [&pair[0], &pair[1]].map(|b| {
                let mut list = b[list].as_array().unwrap().clone();
                for block in list
                    .iter_mut()
                    .filter_map(|m| m["content"].as_array_mut())
                    .flatten()
                {
                    block.as_object_mut().unwrap().remove("cache_control");
                }
                list
            });
            if name == "anthropic" {
                // Cached: tools and system, then everything up to the newest call, all of which
                // the next request sends again unchanged.
                let cache = serde_json::json!({"type": "ephemeral"});
                assert_eq!(pair[0]["system"][0]["cache_control"], cache);
                let marks = pair[0][list].to_string().matches("cache_control").count();
                if let Some(at) = old.iter().rposition(|m| m["role"] == "assistant") {
                    let mut blocks = pair[0][list][at]["content"].as_array().unwrap().iter();
                    assert_eq!(blocks.next_back().unwrap()["cache_control"], cache);
                    assert_eq!(marks, 1, "request {}", n + 1);
                    assert_eq!(old[..=at], new[..=at], "request {}", n + 2);
                } else {
                    assert_eq!(marks, 0, "request {}", n + 1);
                }
            }
            let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let picture = old.iter().position(|m| frames(&m.to_string()) > 0).unwrap();
            // The first change is where the old picture was taken out (or, for a chat tool
            // message, the line naming it): nothing earlier is rewritten.
            assert!(
                same + usize::from(name == "compatible") * 2 >= picture,
                "{name}, request {}: first change at {same}, picture at {picture}",
                n + 2
            );
        }
    }
}

#[tokio::test]
async fn every_provider_is_told_the_users_own_words_as_part_of_its_instructions() {
    let memory = highdive_core::memory::Entry {
        id: 1,
        text: "écrit en français".into(),
        saved: 0,
    };
    let told = crate::host::instructions("أجب باختصار", &[memory]);
    fn holds(v: &Value, text: &str) -> bool {
        match v {
            Value::String(s) => s == text,
            Value::Array(a) => a.iter().any(|v| holds(v, text)),
            Value::Object(o) => o.values().any(|v| holds(v, text)),
            _ => false,
        }
    }
    for p in providers() {
        let http = Replay::new([p.rounds[0].to_owned()]);
        let consent = ProviderConsent {
            model: (p.engine == "compatible").then(|| "local-model".to_owned()),
            ..consent(p.engine)
        };
        let mut engine =
            Keyed::with_transport(&consent, Key::new(SECRET), &told, http.clone()).unwrap();
        stream(&mut engine, Input::Request("hello".into()))
            .await
            .unwrap();
        let told = match p.engine {
            "gemini" => told.replace(crate::host::IN_PIXELS, crate::host::ON_GRID),
            _ => told.clone(),
        };
        // Whole and in one place, which is the part each provider's cache starts from.
        assert!(holds(&http.bodies()[0], &told), "{}", p.engine);
    }
}

fn chunks_id(chunks: &[Chunk]) -> &str {
    match &chunks[0] {
        Chunk::Start { id, .. } => id,
        _ => "",
    }
}

#[test]
fn provider_specific_requests_follow_the_vendor_formats() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let run = |p: &Provider1| {
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let mut engine = keyed(p, http.clone());
        rt.block_on(async {
            stream(&mut engine, Input::Request("hi".into()))
                .await
                .unwrap();
            let results = vec![result(p.ids[0], None), result(p.ids[1], Some(frame(1)))];
            stream(&mut engine, Input::Results(results)).await.unwrap();
        });
        http.bodies()
    };
    let all = providers();

    // OpenAI: stateless, the frame inside the function output.
    let b = run(&all[0]);
    assert_eq!(b[0]["store"], false);
    assert_eq!(b[0]["stream"], true);
    assert_eq!(b[0]["model"], "gpt-6.2-sol");
    let out = b[1]["input"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["call_id"] == "call_2" && i["type"] == "function_call_output")
        .unwrap();
    assert_eq!(out["output"][1]["type"], "input_image");
    assert!(
        out["output"][1]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );

    // Anthropic: tool_use input is the parsed object; the frame is inside the tool_result.
    let b = run(&all[1]);
    let msgs = b[1]["messages"].as_array().unwrap();
    assert_eq!(
        msgs[1]["content"][1]["input"],
        serde_json::from_str::<Value>(MOVE).unwrap()
    );
    assert_eq!(
        msgs[2]["content"][1]["content"][1]["source"]["media_type"],
        "image/png"
    );
    assert_eq!(msgs[2]["content"][0]["tool_use_id"], "toolu_1");

    // Gemini: the signed part goes back as it came; a made-up id is not sent; the frame is nested.
    let b = run(&all[2]);
    assert_eq!(b[1]["contents"][1]["parts"][1]["thoughtSignature"], "sig-a");
    let responses = &b[1]["contents"][2]["parts"];
    assert_eq!(responses[0]["functionResponse"]["id"], "gc1");
    assert!(responses[1]["functionResponse"].get("id").is_none());
    assert_eq!(responses[1]["functionResponse"]["name"], "screenshot");
    assert_eq!(
        responses[1]["functionResponse"]["parts"][0]["inlineData"]["mimeType"],
        "image/png"
    );

    // Compatible: tool messages are text; the frame follows as a user message.
    let b = run(&all[3]);
    let msgs = b[1]["messages"].as_array().unwrap();
    assert_eq!(b[1]["model"], "local-model");
    assert_eq!(msgs[2]["tool_calls"][0]["function"]["arguments"], MOVE);
    assert_eq!(msgs[3]["role"], "tool");
    // The pixels travel alone; their caption is in the matching tool message.
    assert_eq!(msgs[5]["content"][0]["type"], "image_url");
    assert_eq!(b[1].to_string().matches("Image attached (").count(), 1);
}

async fn thinking_bodies(engine: &str, model: &str, base: &str, thinking: Thinking) -> Vec<Value> {
    let all = providers();
    let p = all.iter().find(|p| p.engine == engine).unwrap();
    let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
    let consent = ProviderConsent {
        model: Some(model.into()),
        base_url: (engine == "compatible").then(|| base.into()),
        ..consent(engine)
    };
    let mut keyed =
        Keyed::with_transport(&consent, Key::new(SECRET), "Use the tools.", http.clone()).unwrap();
    keyed.set_thinking(thinking);
    stream(&mut keyed, Input::Request("hi".into()))
        .await
        .unwrap();
    let results = vec![result(p.ids[0], None), result(p.ids[1], None)];
    stream(&mut keyed, Input::Results(results)).await.unwrap();
    http.bodies()
}

/// `field` of every body is `want` of the level's name; None: not sent at any level.
async fn assert_thinking(
    engine: &str,
    model: &str,
    base: &str,
    field: &str,
    want: Option<fn(&str) -> Value>,
) {
    for level in Thinking::ALL {
        for body in thinking_bodies(engine, model, base, level).await {
            let sent = body.get(field).cloned();
            assert_eq!(
                sent,
                want.map(|want| want(level.name())),
                "{engine} {model} {field}"
            );
        }
    }
}

#[tokio::test]
async fn requests_carry_the_chosen_level_where_the_model_takes_one() {
    let effort: fn(&str) -> Value = |level| json!({"effort": level});
    let google: fn(&str) -> Value = |level| json!({"thinkingConfig": {"thinkingLevel": level}});
    for (engine, model, field, want) in [
        ("openai", "gpt-6.2-sol", "reasoning", Some(effort)),
        ("openai", "gpt-6-luna", "reasoning", Some(effort)),
        ("openai", "gpt-4.1", "reasoning", None),
        (
            "anthropic",
            "claude-sonnet-5-5",
            "output_config",
            Some(effort),
        ),
        // Thinking is never turned off.
        ("anthropic", "claude-sonnet-5-5", "thinking", None),
        ("anthropic", "claude-haiku-4-5", "output_config", None),
        (
            "gemini",
            "gemini-3.5-flash-lite",
            "generationConfig",
            Some(google),
        ),
        ("gemini", "gemini-2.5-flash", "generationConfig", None),
    ] {
        assert_thinking(engine, model, "", field, want).await;
    }
}

#[tokio::test]
async fn only_known_compatible_endpoints_get_a_thinking_field() {
    // DeepSeek has no medium.
    let deepseek: fn(&str) -> Value = |level| match level {
        "low" => json!("low"),
        _ => json!("high"),
    };
    let effort: fn(&str) -> Value = |level| json!({"effort": level});
    let router = "https://openrouter.ai/api/v1";
    for (model, base, field, want) in [
        (
            "deepseek-flash",
            "https://api.deepseek.com",
            "reasoning_effort",
            Some(deepseek),
        ),
        (
            "deepseek-flash",
            "https://api.deepseek.com/v1/",
            "reasoning_effort",
            Some(deepseek),
        ),
        (
            "deepseek-flash",
            "https://api.deepseek.com.example/v1",
            "reasoning_effort",
            None,
        ),
        (
            "deepseek-flash",
            "https://llm.example/v1",
            "reasoning_effort",
            None,
        ),
        ("openai/gpt-6.2-sol", router, "reasoning", Some(effort)),
        ("unknown/model", router, "reasoning", None),
    ] {
        assert_thinking("compatible", model, base, field, want).await;
    }
    // A turn in which the model did not think still carries the field.
    let base = "https://api.deepseek.com";
    for level in Thinking::ALL {
        let bodies = thinking_bodies("compatible", "deepseek-flash", base, level).await;
        assert_eq!(bodies[1]["messages"][2]["reasoning_content"], "");
    }
}

#[tokio::test]
async fn a_stream_cut_before_the_turn_is_complete_is_an_error_and_never_finishes_a_call() {
    for p in providers() {
        let cut: String = p.rounds[0]
            .lines()
            .take_while(|l| !l.contains(p.end))
            .collect::<Vec<_>>()
            .join("\n");
        let mut engine = keyed(&p, Replay::new([cut]));
        let err = stream(&mut engine, Input::Request("go".into()))
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof, "{}", p.engine);
        assert!(!err.to_string().contains(SECRET));
    }
}

#[tokio::test]
async fn through_the_agent_the_first_action_starts_before_the_second_call_arrives() {
    for p in providers() {
        let (tools, shared) = fake::tools(true);
        let http = Arc::new(Replay {
            // The recorded pointer move, as the `do` call a model makes now.
            rounds: Mutex::new(
                [p.rounds[0], p.rounds[1]]
                    .map(|r| {
                        r.replace(r#""name":"move""#, r#""name":"do""#)
                            .replace(r#"{\"at\":{"#, r#"{\"steps\":[{\"op\":\"hover\",\"at\":{"#)
                            .replace(r#"\"y\":60}}"#, r#"\"y\":60}}]}"#)
                            .replace(
                                r#""args":{"at":{"x":100,"y":60}}"#,
                                r#""args":{"steps":[{"op":"hover","at":{"x":100,"y":60}}]}"#,
                            )
                    })
                    .into(),
            ),
            hold: Some(Hold {
                marker: p.second,
                events: shared.events.clone(),
            }),
            ..Replay::default()
        });
        let mut tools = tools;
        assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
        let mut agent = Agent::new(keyed(&p, http.clone()), tools);
        let outcome = agent.run("go").await.unwrap();
        assert_eq!(
            outcome,
            Outcome::Done {
                summary: "all set".into(),
                success: true
            },
            "{}",
            p.engine
        );
        assert_eq!(
            shared.events.lock().unwrap().len(),
            1,
            "{}: the move ran once",
            p.engine
        );
        // The second round carries the fresh frame the loop attached to the last result, captioned once.
        let second = http.bodies()[1].to_string();
        assert_eq!(frames(&second), 1, "{}", p.engine);
        assert_eq!(second.matches("attached (").count(), 1, "{}", p.engine);
    }
}

#[tokio::test]
async fn withdrawing_sharing_after_one_provider_round_blocks_the_next_post() {
    struct RevokingProvider {
        replay: Arc<Replay>,
        allowed: Arc<AtomicBool>,
    }

    impl Post for RevokingProvider {
        fn post(
            &self,
            request: &Request,
            data: &mut dyn FnMut(&str) -> io::Result<()>,
        ) -> io::Result<()> {
            let result = self.replay.post(request, data);
            self.allowed.store(false, Ordering::SeqCst);
            result
        }
    }

    let provider = &providers()[0];
    let replay = Replay::new(provider.rounds.map(String::from));
    let allowed = Arc::new(AtomicBool::new(true));
    let http = Arc::new(RevokingProvider {
        replay: replay.clone(),
        allowed: allowed.clone(),
    });
    let mut engine = Keyed::with_transport(
        &consent(provider.engine),
        Key::new(SECRET),
        "Use the tools.",
        http,
    )
    .unwrap();
    engine.sharing = Some(Arc::new(move || allowed.load(Ordering::SeqCst)));
    let (mut tools, _) = fake::tools(true);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    let mut agent = Agent::new(engine, tools);
    let error = agent.run("go").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(replay.bodies().len(), 1, "round two must not be sent");
}

#[test]
fn a_canceled_round_records_late_usage_without_overwriting_new_session_totals() {
    use tokio::sync::oneshot;

    struct DelayedReply {
        started: Mutex<Option<oneshot::Sender<()>>>,
        release: Mutex<Option<oneshot::Receiver<()>>>,
        replay: Arc<Replay>,
    }

    impl Post for DelayedReply {
        fn post(
            &self,
            request: &Request,
            data: &mut dyn FnMut(&str) -> io::Result<()>,
        ) -> io::Result<()> {
            self.started
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .unwrap();
            self.release
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .blocking_recv()
                .unwrap();
            self.replay.post(request, data)
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spend.json");
    let spend = Spend::new(Meter::open(Some(path.clone()), 100, 20_000).unwrap());
    let provider = &providers()[3];
    let replay = Replay::new([provider.rounds[0].into()]);
    let (started, request_sent) = oneshot::channel();
    let (release, finish_reply) = oneshot::channel();
    let transport = Arc::new(DelayedReply {
        started: Mutex::new(Some(started)),
        release: Mutex::new(Some(finish_reply)),
        replay: replay.clone(),
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (tools, _) = fake::tools(true);
        let mut agent = Agent::new(keyed(provider, transport), tools).with_spend(spend.clone());
        tokio::select! {
            result = agent.run("go") => panic!("run finished before cancellation: {result:?}"),
            result = request_sent => result.unwrap(),
        }
        drop(agent);
        assert_eq!(spend.today().paid_requests, 0);
        // A replacement session may count a turn before the canceled provider reports.
        spend
            .clone()
            .record(&Billing::Plan, Tokens::default())
            .unwrap();
        release.send(()).unwrap();
    });
    drop(runtime); // Wait for the outstanding blocking transfer, not the canceled agent.

    assert_eq!(replay.bodies().len(), 1);
    let totals = spend.today();
    assert_eq!(
        (totals.paid_requests, totals.plan_turns, totals.nano_usd),
        (1, 1, 2_100_000)
    );
    assert_eq!(
        Meter::open(Some(path), 100, totals.day).unwrap().today(),
        &totals
    );
}

#[tokio::test]
async fn a_sharing_refusal_before_the_post_records_no_usage() {
    let provider = &providers()[3];
    let replay = Replay::new([]);
    let mut engine = keyed(provider, replay.clone());
    engine.sharing = Some(Arc::new(|| false));
    let (tools, _) = fake::tools(true);
    let spend = Spend::new(Meter::open(None, 100, 20_000).unwrap());
    let mut agent = Agent::new(engine, tools).with_spend(spend.clone());
    assert_eq!(
        agent.run("go").await.unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    let totals = spend.today();
    assert_eq!(
        (totals.paid_requests, totals.plan_turns, totals.nano_usd),
        (0, 0, 0)
    );
    assert!(replay.bodies().is_empty());
}

#[tokio::test]
async fn a_priced_model_is_billed_by_table_and_an_endpoint_by_the_cost_it_reports() {
    let all = providers();
    let day = 20_000;
    // gpt-6.2-sol: 200 in, 1000 cached, 80 out at table rates, twice. OpenRouter: 0.0021 + 0.0004 credits.
    let table = 2 * (200 * 2_000 + 1_000 * 100 + 80 * 10_000);
    for (p, want) in [(&all[0], table), (&all[3], 2_500_000)] {
        let (mut tools, _) = fake::tools(true);
        assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let spend = Spend::new(Meter::open(None, 100_000, day).unwrap());
        let mut agent = Agent::new(keyed(p, http.clone()), tools).with_spend(spend.clone());
        let outcome = agent.run("go").await.unwrap();
        assert!(matches!(outcome, Outcome::Done { .. }), "{}", p.engine);
        let totals = spend.today();
        assert_eq!(
            (totals.paid_requests, totals.plan_turns, totals.nano_usd),
            (2, 0, want),
            "{}",
            p.engine
        );
    }
}

#[tokio::test]
async fn an_endpoint_that_reports_no_cost_is_counted_and_keeps_working() {
    let p = &providers()[3];
    let (mut tools, _) = fake::tools(true);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    let rounds = p.rounds.map(|r| {
        r.replace("\"cost\":0.0021,", "")
            .replace("\"cost\":0.0004,", "")
    });
    let http = Replay::new(rounds);
    let spend = Spend::new(Meter::open(None, 100_000, 20_000).unwrap());
    let mut agent = Agent::new(keyed(p, http.clone()), tools).with_spend(spend.clone());
    let outcome = agent.run("go").await.unwrap();
    assert!(matches!(outcome, Outcome::Done { .. }));
    assert_eq!(http.bodies().len(), 2);
    let today = spend.today();
    assert_eq!(
        (today.plan_turns, today.paid_requests, today.nano_usd),
        (2, 0, 0)
    );
}

#[tokio::test]
async fn a_cap_of_zero_sends_nothing_to_a_reporting_endpoint() {
    let p = &providers()[3];
    let (tools, _) = fake::tools(true);
    let http = Replay::new([]);
    let spend = Spend::new(Meter::open(None, 0, 20_000).unwrap());
    let mut agent = Agent::new(keyed(p, http.clone()), tools).with_spend(spend);
    assert!(matches!(
        agent.run("go").await.unwrap(),
        Outcome::Refused(_)
    ));
    assert!(http.bodies().is_empty());
}

/// What the user sets for OpenRouter: engine, base_url, a model id and a key.
#[tokio::test]
async fn openrouter_gets_the_chat_request_with_the_key_the_model_and_the_frame() {
    let all = providers();
    let p = &all[3];
    let model = "google/gemini-2.5-flash:free";
    let consent = ProviderConsent {
        engine: "compatible".into(),
        model: Some(model.into()),
        base_url: Some("https://openrouter.ai/api/v1".into()),
    };
    let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
    let mut engine = Keyed::with_transport(
        &consent,
        Key::new("sk-or-v1-abc"),
        "Use the tools.",
        http.clone(),
    )
    .unwrap();
    stream(&mut engine, Input::Request("open youtube".into()))
        .await
        .unwrap();
    let results = vec![result(p.ids[0], None), result(p.ids[1], Some(frame(1)))];
    stream(&mut engine, Input::Results(results)).await.unwrap();

    let sent = http.sent.lock().unwrap();
    let (url, headers, body) = &sent[1];
    assert_eq!(url, "https://openrouter.ai/api/v1/chat/completions");
    assert_eq!(
        headers[0],
        ("authorization".to_owned(), "Bearer sk-or-v1-abc".to_owned())
    );
    assert_eq!(headers[1].0, "x-opencode-session");
    assert_eq!(
        sent[0].1[1], headers[1],
        "one id for the whole conversation"
    );
    assert_eq!(body["model"], model);
    assert_eq!(body["stream"], true);
    assert!(body["tools"].as_array().unwrap().len() >= catalogue().len());
    let frame = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| {
            m["content"]
                .as_array()?
                .iter()
                .find(|c| c["type"] == "image_url")
        })
        .expect("the frame is sent as an image");
    assert!(
        frame["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
}

#[tokio::test]
async fn a_model_that_answers_in_plain_text_gives_the_user_that_reply() {
    let say = r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"Yes, I "},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{"content":"can hear you."},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5,"cost":0.0001}}

data: [DONE]
"#;
    let (tools, _) = fake::tools(true);
    let http = Replay::new([say.to_owned()]);
    let mut agent = Agent::new(keyed(&providers()[3], http), tools);
    assert_eq!(
        agent.run("do you hear me?").await.unwrap(),
        Outcome::Said("Yes, I can hear you.".into())
    );
}

#[test]
fn a_saved_key_wins_over_the_environment_and_a_missing_one_is_none() {
    let p = row("compatible");
    let base = Some("https://llm.example/v1");
    let keep = |_: &str, _: &str| Ok(());
    let saved = Key::read_with(
        p,
        base,
        |name| {
            assert_eq!(
                name, "compatible",
                "the settings page saves under the engine name"
            );
            Ok(Some(" sk-or-saved\n".into()))
        },
        keep,
    );
    assert_eq!(saved.unwrap().reveal(), "sk-or-saved");
    let env = std::env::var(p.env_key).is_ok();
    assert!(Key::read_with(p, base, |_| Ok(None), keep).is_none() || env);
    let broken = |_: &str| Err(io::Error::other("no keyring"));
    assert!(Key::read_with(p, base, broken, keep).is_none() || env);
}

#[test]
fn a_saved_key_is_read_only_for_the_server_it_was_saved_for() {
    let written = std::sync::Mutex::new(vec![]);
    let read = |engine: &str, base: Option<&str>, stored: &str| {
        Key::read_with(
            row(engine),
            base,
            |_| Ok(Some(stored.to_owned())),
            |id, value| {
                written
                    .lock()
                    .unwrap()
                    .push((id.to_owned(), value.to_owned()));
                Ok(())
            },
        )
        .map(|key| key.reveal().to_owned())
    };
    let bound = "sk-one\nhttps://one.example";
    let same = read("compatible", Some("https://one.example/api/v2"), bound);
    assert_eq!(same.as_deref(), Some("sk-one"));
    if std::env::var(row("compatible").env_key).is_err() {
        for other in [
            "https://two.example",
            "https://one.example.evil.example",
            "https://one.example:8443",
            "http://localhost:11434/v1",
        ] {
            assert_eq!(read("compatible", Some(other), bound), None, "{other}");
        }
    }
    // An address that may not take a key reads none, saved or from the environment.
    for bad in [None, Some(""), Some("http://one.example")] {
        assert_eq!(read("compatible", bad, "sk-old"), None, "{bad:?}");
    }
    assert!(written.lock().unwrap().is_empty());
    // An older release saved the key alone: it goes on working, and now names its server.
    let old = read("compatible", Some("https://one.example/v1"), "sk-old");
    assert_eq!(old.as_deref(), Some("sk-old"));
    assert_eq!(
        *written.lock().unwrap(),
        [(
            "compatible".to_owned(),
            "sk-old\nhttps://one.example".to_owned()
        )]
    );
    // A listed provider's address is in the table, whatever base_url says.
    let named = read("openrouter", Some("https://evil.example"), "sk-or");
    assert_eq!(named.as_deref(), Some("sk-or"));
    assert_eq!(written.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn every_listed_chat_provider_is_sent_to_its_own_address_with_its_own_key() {
    let p = &providers()[3];
    for listed in providers::PROVIDERS.iter() {
        if listed.protocol != Protocol::Chat || listed.custom() {
            continue;
        }
        let consent = ProviderConsent {
            engine: listed.id.into(),
            model: Some("maker/some-model:free".into()),
            // Left over from the user's own server: never where this key goes.
            base_url: Some("https://evil.example/v1".into()),
        };
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let mut engine =
            Keyed::with_transport(&consent, Key::new(SECRET), "Use the tools.", http.clone())
                .unwrap();
        stream(&mut engine, Input::Request("hi".into()))
            .await
            .unwrap();
        let results = vec![result(p.ids[0], None), result(p.ids[1], None)];
        stream(&mut engine, Input::Results(results)).await.unwrap();
        let sent = http.sent.lock().unwrap();
        let (url, headers, body) = &sent[1];
        assert_eq!(url, &format!("{}/chat/completions", listed.address));
        assert_eq!(headers[0].1, format!("Bearer {SECRET}"), "{}", listed.id);
        let assistant = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "assistant")
            .unwrap();
        assert_eq!(
            assistant.get("reasoning_content").is_some(),
            listed.id == "deepseek",
            "{}",
            listed.id
        );
        let billed = if !listed.priced() {
            Billing::Reported {
                model: "maker/some-model:free".into(),
            }
        } else {
            Billing::Paid {
                provider: listed.list.into(),
                model: "maker/some-model:free".into(),
            }
        };
        assert_eq!(engine.billing(), billed, "{}", listed.id);
        let without = Keyed::with_transport(&consent, None, "x", http.clone());
        assert!(
            without.err().unwrap().to_string().contains("no API key"),
            "{}",
            listed.id
        );
    }
    // Every priced provider has its default model in the price table.
    for listed in providers::PROVIDERS.iter() {
        if listed.priced() && !listed.model.is_empty() {
            let price = crate::spend::price(listed.list, listed.model);
            assert!(
                price.is_some_and(|(_, estimate)| !estimate),
                "{}",
                listed.id
            );
        }
    }
}

#[tokio::test]
async fn an_anthropic_compatible_server_gets_messages_at_its_own_address() {
    let p = &providers()[1];
    for (base, key) in [
        ("https://llm.example/anthropic", Some(SECRET)),
        ("https://llm.example/anthropic/v1/", Some(SECRET)),
        ("http://localhost:4000", None),
    ] {
        let consent = ProviderConsent {
            engine: "compatible-anthropic".into(),
            // A name Anthropic would take the effort setting for.
            model: Some("claude-sonnet-5-5".into()),
            base_url: Some(base.into()),
        };
        let http = Replay::new([p.rounds[0].into()]);
        let mut engine = Keyed::with_transport(
            &consent,
            key.and_then(Key::new),
            "Use the tools.",
            http.clone(),
        )
        .unwrap();
        stream(&mut engine, Input::Request("hi".into()))
            .await
            .unwrap();
        let sent = http.sent.lock().unwrap();
        let (url, headers, body) = &sent[0];
        let root = base.trim_end_matches('/').trim_end_matches("/v1");
        assert_eq!(url, &format!("{root}/v1/messages"));
        let header = |name| headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str());
        assert_eq!(header("x-api-key"), key);
        assert_eq!(header("anthropic-version"), Some("2023-06-01"));
        assert!(header("x-opencode-session").is_some());
        assert!(body.get("output_config").is_none() && body.get("thinking").is_none());
        let local = base.starts_with("http://");
        assert_eq!(engine.billing() == Billing::Plan, local, "{base}");
        assert!(!matches!(engine.billing(), Billing::Paid { .. }), "{base}");
    }
    let bad = ProviderConsent {
        engine: "compatible-anthropic".into(),
        model: Some("m".into()),
        base_url: Some("http://llm.example".into()),
    };
    assert!(Keyed::with_transport(&bad, Key::new(SECRET), "x", Replay::new([])).is_err());
}

#[test]
fn a_refusal_says_what_the_user_can_do() {
    for (status, body, wants) in [
        (
            401,
            r#"{"error":{"message":"bad key"}}"#,
            "check the API key",
        ),
        (
            402,
            r#"{"error":{"message":"Insufficient credits"}}"#,
            "no credit",
        ),
        (
            429,
            r#"{"error":{"message":"x","code":"insufficient_quota"}}"#,
            "no credit",
        ),
        (
            429,
            r#"{"error":{"message":"x","code":"credit_balance_exhausted"}}"#,
            "no credit",
        ),
        (
            400,
            r#"{"type":"error","error":{"type":"billing_error","message":"x"}}"#,
            "no credit",
        ),
        (
            429,
            r#"{"error":{"message":"slow down"}}"#,
            "rate or usage limit",
        ),
        (
            404,
            r#"{"error":{"message":"model not found"}}"#,
            "check the model",
        ),
        (
            404,
            r#"{"error":{"message":"No endpoints found that support image input"}}"#,
            "see pictures",
        ),
        (
            400,
            r#"{"error":{"message":"this model does not support tools"}}"#,
            "use tools",
        ),
    ] {
        let said = http::answer(status, body).to_string();
        assert!(said.contains(wants), "{status}: {said}");
    }
    // A broken conversation that names tools is not a model without them.
    let other = http::answer(
        400,
        r#"{"error":{"message":"tool_use ids without tool_result"}}"#,
    );
    assert!(!other.to_string().contains('('), "{other}");
    let echoed = http::answer(
        401,
        &format!(r#"{{"error":{{"message":"no such key {SECRET}"}}}}"#),
    );
    let headers = [("authorization", format!("Bearer {SECRET}"))];
    let said = http::redacted(echoed, &headers);
    assert_eq!(said.kind(), io::ErrorKind::PermissionDenied);
    assert!(said.to_string().contains("[key]") && !said.to_string().contains(SECRET));
}

#[tokio::test]
async fn a_failure_inside_the_stream_is_reported_without_the_key() {
    for (event, wants) in [
        (
            format!(r#"data: {{"error":{{"code":402,"message":"out of credits for {SECRET}"}}}}"#),
            "no credit",
        ),
        (
            r#"data: {"choices":[{"index":0,"error":{"code":429,"message":"busy"}}]}"#.to_owned(),
            "rate or usage limit",
        ),
    ] {
        let mut engine = keyed(&providers()[3], Replay::new([event]));
        let error = stream(&mut engine, Input::Request("hi".into()))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(wants) && !error.contains(SECRET), "{error}");
    }
}

#[test]
fn a_key_never_goes_over_plain_http_to_another_machine() {
    assert_eq!(
        super::endpoint("https://openrouter.ai/api/v1/", "/chat/completions").unwrap(),
        "https://openrouter.ai/api/v1/chat/completions"
    );
    assert!(super::endpoint("http://localhost:11434/v1", "/models").is_ok());
    assert!(super::endpoint("http://127.0.0.1/v1", "/models").is_ok());
    for bad in [
        "",
        "http://example.com/v1",
        "http://localhost.evil.com/v1",
        "http://localhost:80@evil.com/v1",
        "ftp://x",
        "https://a b",
        "api.x.com",
    ] {
        assert!(super::endpoint(bad, "/models").is_err(), "{bad}");
    }
}

#[test]
fn a_provider_needs_its_key_a_known_engine_and_a_sane_model() {
    let http: Arc<dyn Post> = Replay::new([]);
    let build = |c: &ProviderConsent, key| Keyed::with_transport(c, key, "x", http.clone());
    for engine in ["openai", "anthropic", "gemini"] {
        let err = build(&consent(engine), None).err().unwrap();
        assert!(err.to_string().contains("no API key"), "{engine}");
    }
    assert!(build(&consent("codex"), Key::new("k")).is_err());
    let model = |m: &str| ProviderConsent {
        model: Some(m.into()),
        ..consent("gemini")
    };
    for bad in ["../x", "m?key=1", "a b", ""] {
        assert!(build(&model(bad), Key::new("k")).is_err(), "{bad:?}");
    }
    assert!(build(&model("gemini-3.8-flash"), Key::new("k")).is_ok());
    assert!(build(&model("gemini/x"), Key::new("k")).is_err());
    // A compatible endpoint has no default model, needs an address and may go without a key.
    let compat = |model: Option<&str>, base: Option<&str>| ProviderConsent {
        engine: "compatible".into(),
        model: model.map(Into::into),
        base_url: base.map(Into::into),
    };
    assert!(build(&compat(None, Some("https://h/v1")), None).is_err());
    assert!(build(&compat(Some("m"), None), None).is_err());
    assert!(build(&compat(Some("m"), Some("http://localhost:11434/v1")), None).is_ok());
}

#[test]
fn a_key_never_shows_in_debug_output_or_errors() {
    let key = Key::new(format!("  {SECRET}\n")).unwrap();
    assert_eq!(key.reveal(), SECRET);
    assert!(!format!("{key:?}").contains(SECRET));
    assert!(Key::new(" \n").is_none());
    let request = Request {
        url: "https://x".into(),
        headers: vec![("authorization", format!("Bearer {SECRET}"))],
        body: Value::Null,
    };
    assert!(!format!("{request:?}").contains(SECRET));
}

#[test]
fn the_provider_message_comes_through_and_a_bad_key_is_permission_denied() {
    let e = http::answer(
        401,
        r#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error"}}"#,
    );
    assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    assert!(e.to_string().contains("401") && e.to_string().contains("Incorrect API key"));
    let e = http::answer(429, "slow down");
    assert_eq!(e.kind(), TRANSIENT);
    assert!(e.to_string().contains("slow down"));
    // A request the provider will refuse again must not stay in the conversation.
    assert!(!transient(&http::answer(400, "bad history")));
    for (event, again) in [
        (json!({"error": {"type": "overloaded_error"}}), true),
        (json!({"error": {"code": 429}}), true),
        (json!({"error": {"type": "invalid_request_error"}}), false),
    ] {
        assert_eq!(transient(&failure(&event)), again, "{event}");
    }
}

#[test]
fn only_the_catalogue_is_offered_and_nothing_is_sent_until_a_round_starts() {
    let http = Replay::new([]);
    let p = &providers()[0];
    let _engine = keyed(p, http.clone());
    assert!(
        http.sent.lock().unwrap().is_empty(),
        "building an engine sends nothing"
    );
    let names: Vec<&str> = catalogue().iter().map(|t: &ToolSpec| t.name).collect();
    for banned in ["bash", "shell", "apply_patch", "web_search"] {
        assert!(!names.contains(&banned));
    }
}

fn allowed_fields(engine: &str) -> &'static [&'static str] {
    match engine {
        "openai" => &[
            "input",
            "instructions",
            "model",
            "reasoning",
            "store",
            "stream",
            "tools",
        ],
        "anthropic" => &[
            "max_tokens",
            "messages",
            "model",
            "output_config",
            "stream",
            "system",
            "tools",
        ],
        "gemini" => &["contents", "generationConfig", "systemInstruction", "tools"],
        _ => &["messages", "model", "stream", "stream_options", "tools"],
    }
}

fn images(v: &Value, found: &mut Vec<String>) {
    match v {
        Value::String(s) if s.starts_with("data:image/") || frames(s) == 1 => {
            found.push(base64(s).to_owned());
        }
        Value::Array(items) => items.iter().for_each(|i| images(i, found)),
        Value::Object(map) => map.values().for_each(|i| images(i, found)),
        _ => {}
    }
}

async fn local_tools() -> (crate::run::Tools<fake::Fake>, fake::Shared) {
    let (mut tools, shared) = fake::tools(true);
    // Looking at the screen is local: it must not send anything.
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    (tools, shared)
}

#[tokio::test]
async fn nothing_leaves_before_a_request_is_sent_and_then_only_the_allowed_fields() {
    for p in providers() {
        let (tools, shared) = local_tools().await;
        *shared.field.lock().unwrap() = Some("hunter2 private draft".into());
        *shared.under.lock().unwrap() = Some("text on the screen".into());
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let mut agent = Agent::new(keyed(&p, http.clone()), tools);
        assert_eq!(
            http.sent.lock().unwrap().len(),
            0,
            "{}: before the request",
            p.engine
        );
        agent.run("go").await.unwrap();

        let first = &http.bodies()[0];
        let mut fields: Vec<_> = first
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, allowed_fields(p.engine), "{}", p.engine);
        let text = first.to_string();
        // The first request carries one view of the desktop, and none of the local state.
        assert_eq!(frames(&text), 1, "{}", p.engine);
        assert!(text.contains("Image attached"), "{}", p.engine);
        assert!(!text.contains("read-only"), "{}", p.engine);
        for local in ["hunter2", "text on the screen"] {
            assert!(!text.contains(local), "{} leaked {local}", p.engine);
        }
    }
}

#[tokio::test]
async fn a_reached_cap_sends_zero_bytes() {
    let p = &providers()[0];
    let (tools, _) = local_tools().await;
    let http = Replay::new([]);
    // A cap of 0 allows no paid request.
    let spend = Spend::new(Meter::open(None, 0, 20_000).unwrap());
    let mut agent = Agent::new(keyed(p, http.clone()), tools).with_spend(spend);
    assert!(matches!(
        agent.run("go").await.unwrap(),
        Outcome::Refused(_)
    ));
    assert!(http.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn every_image_sent_is_the_frame_the_desktop_produced() {
    for p in providers() {
        let (tools, _) = local_tools().await;
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let mut agent = Agent::new(keyed(&p, http.clone()), tools);
        let url = |frame: crate::image::Image| frame.url().unwrap();
        let first = url(agent.tools.frame().await.unwrap());
        agent.run("go").await.unwrap();
        let after = url(agent.tools.frame().await.unwrap());
        let mut sent = vec![];
        http.bodies().iter().for_each(|b| images(b, &mut sent));
        assert!(!sent.is_empty(), "{}: the loop attaches a frame", p.engine);
        assert!(
            sent.iter()
                .all(|s| s == base64(&first) || s == base64(&after)),
            "{}: not the desktop's frame",
            p.engine
        );
    }
}

#[test]
fn every_key_based_provider_has_a_retention_row_and_openai_opts_out_of_storage() {
    let privacy = include_str!("../../../../../docs/PRIVACY.md");
    for row in [
        "| [OpenAI API]",
        "| [Claude API]",
        "| [Gemini API]",
        "| OpenAI-compatible endpoint",
    ] {
        assert!(privacy.contains(row), "docs/PRIVACY.md lacks {row}");
    }
    assert!(privacy.contains("store=false"));
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let p = &providers()[0];
    let http = Replay::new([p.rounds[0].into()]);
    let mut engine = keyed(p, http.clone());
    rt.block_on(stream(&mut engine, Input::Request("hi".into())))
        .unwrap();
    assert_eq!(http.bodies()[0]["store"], false);
}

#[test]
fn each_provider_can_check_a_fresh_key_without_sending_or_logging_it() {
    let unchanged = Key::new(SECRET).unwrap();
    let replaced = Key::new("sk-new-key").unwrap();
    for provider in providers() {
        let engine = keyed(&provider, Replay::new(std::iter::empty()));
        assert!(engine.matches_key(Some(&unchanged)), "{}", provider.engine);
        assert!(!engine.matches_key(Some(&replaced)), "{}", provider.engine);
        assert!(!engine.matches_key(None), "{}", provider.engine);
    }

    let no_key_consent = ProviderConsent {
        engine: "compatible".into(),
        model: Some("local-model".into()),
        base_url: Some("http://localhost:11434/v1".into()),
    };
    let engine = Keyed::with_transport(
        &no_key_consent,
        None,
        "Use the tools.",
        Replay::new(std::iter::empty()),
    )
    .unwrap();
    assert!(engine.matches_key(None));
    assert!(!engine.matches_key(Some(&unchanged)));
}

/// `HIGHDIVE_LIVE_KEYS=1 cargo test -p highdive-agent --lib live_keys -- --ignored`: one tiny real request
/// for each provider whose key is stored or in the environment (a compatible endpoint also needs
/// HIGHDIVE_LIVE_BASE_URL and HIGHDIVE_LIVE_MODEL). It costs a few cents and sends no screenshot.
#[tokio::test]
#[ignore = "sends a real request with the user's key"]
async fn live_keys_call_a_catalogue_tool() {
    assert!(
        std::env::var_os("HIGHDIVE_LIVE_KEYS").is_some(),
        "set HIGHDIVE_LIVE_KEYS=1"
    );
    let env = |name| std::env::var(name).ok();
    let mut tried = 0;
    for provider in providers::PROVIDERS.iter() {
        if provider.protocol == Protocol::Codex {
            continue;
        }
        let own = provider.custom() || provider.model.is_empty();
        let consent = ProviderConsent {
            engine: provider.id.into(),
            model: env("HIGHDIVE_LIVE_MODEL").filter(|_| own),
            base_url: env("HIGHDIVE_LIVE_BASE_URL").filter(|_| provider.custom()),
        };
        let key = Key::read(provider, consent.base_url.as_deref());
        if key.is_none() || (own && consent.model.is_none()) {
            continue;
        }
        tried += 1;
        let mut engine = Keyed::new(&consent, key, "Use the tools.").unwrap();
        let ask = "Call the done tool with summary ok and success true.";
        let chunks = stream(&mut engine, Input::Request(ask.into()))
            .await
            .unwrap();
        let named = |c: &Chunk| matches!(c, Chunk::Start { name, .. } if name == "done");
        assert!(
            chunks.iter().any(named),
            "{} did not call done",
            provider.id
        );
    }
    assert!(tried > 0, "no key found");
}

fn model_listing_consent() -> ProviderConsent {
    ProviderConsent {
        engine: "compatible".into(),
        model: Some("fixture-model".into()),
        base_url: Some("http://127.0.0.1:12345/v1".into()),
    }
}

#[test]
fn a_queued_model_listing_never_reads_a_key_after_consent_is_revoked() {
    let result = super::models_with(
        &model_listing_consent(),
        || Ok(None),
        |_, _| panic!("read a key after consent was revoked"),
        |_, _| panic!("called transport without consent"),
    );
    assert_eq!(
        result.unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
fn a_model_listing_rechecks_consent_after_key_lookup() {
    let consent = model_listing_consent();
    let changed_provider = ProviderConsent {
        engine: "openai".into(),
        ..consent.clone()
    };
    let changed_endpoint = ProviderConsent {
        base_url: Some("http://127.0.0.1:54321/v1".into()),
        ..consent.clone()
    };
    for changed in [None, Some(changed_provider), Some(changed_endpoint)] {
        let current = std::cell::RefCell::new(Some(consent.clone()));
        let result = super::models_with(
            &consent,
            || Ok(current.borrow().clone()),
            |provider, _| {
                assert_eq!(provider.id, "compatible");
                current.replace(changed);
                Key::new("fixture-secret")
            },
            |_, _| panic!("called transport for a revoked or changed destination"),
        );
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
}

#[test]
fn a_model_change_alone_does_not_cancel_listing_for_the_same_destination() {
    let consent = model_listing_consent();
    let updated = ProviderConsent {
        model: Some("different-model".into()),
        ..consent.clone()
    };
    let models = super::models_with(
        &consent,
        || Ok(Some(updated.clone())),
        |_, _| Key::new("fixture-secret"),
        |url, headers| {
            assert_eq!(url, "http://127.0.0.1:12345/v1/models");
            assert_eq!(
                headers,
                &[("authorization", "Bearer fixture-secret".into())]
            );
            Ok(serde_json::json!({"data":[{"id":"model-b"},{"id":"model-a"}]}))
        },
    )
    .unwrap();
    assert_eq!(models.ids, ["model-a", "model-b"]);
    assert!(
        models.unknown,
        "the listing says nothing of pictures or tools"
    );
}

#[test]
fn the_newest_models_come_first_where_the_provider_dates_them() {
    for field in ["released", "created"] {
        let listing = serde_json::json!({"data": [
            {"id": "old", field: 999_999_999},
            {"id": "new", field: 1_800_000_000},
            {"id": "undated"},
        ]});
        assert_eq!(
            super::listed(&listing, row("compatible")).ids,
            ["new", "old", "undated"]
        );
    }
    let anthropic = serde_json::json!({"data": [
        {"id": "a-old", "created_at": "2025-02-19T00:00:00Z"},
        {"id": "b-new", "created_at": "2026-12-21T00:00:00Z"},
    ]});
    assert_eq!(
        super::listed(&anthropic, row("compatible")).ids,
        ["b-new", "a-old"]
    );
}

#[test]
fn model_listings_of_every_provider_become_ids_the_agent_can_use() {
    let openrouter = serde_json::json!({"data": [
        {"id": "b/vision", "architecture": {"input_modalities": ["text", "image"]}},
        {"id": "a/text-only", "architecture": {"input_modalities": ["text"]}},
        {"id": "c/plain"},
        {"id": "d/no-tools", "supported_parameters": ["temperature"]},
    ]});
    assert_eq!(
        super::listed(&openrouter, row("compatible")).ids,
        ["b/vision", "c/plain"]
    );
    let gemini = serde_json::json!({"models": [
        {"name": "models/gemini-x", "supportedGenerationMethods": ["generateContent"]},
        {"name": "models/embed", "supportedGenerationMethods": ["embedContent"]},
        {"name": "models/gemini-live-1", "supportedGenerationMethods": ["generateContent"]},
        {"name": "models/gemini-lively", "supportedGenerationMethods": ["generateContent"]},
    ]});
    let gemini = super::listed(&gemini, row("compatible"));
    assert_eq!(gemini.ids, ["gemini-lively", "gemini-x"]);
    assert_eq!(gemini.hidden.not_chat, 2);
    assert!(
        super::listed(&serde_json::json!({"error": "x"}), row("compatible"))
            .ids
            .is_empty()
    );
    // Vercel: a type, modalities and parameters.
    let vercel = serde_json::json!({"data": [
        {"id": "a/sees", "type": "language", "modalities": {"input": ["text", "image"]}, "supported_parameters": ["tools"]},
        {"id": "b/blind", "type": "language", "modalities": {"input": ["text"]}, "supported_parameters": ["tools"]},
        {"id": "c/painter", "type": "image", "modalities": {"input": ["text", "image"]}},
    ]});
    let vercel = super::listed(&vercel, row("compatible"));
    assert_eq!(
        (vercel.ids, vercel.unknown),
        (vec!["a/sees".to_owned()], false)
    );
    // OpenCode: media types and a tools flag.
    let opencode = serde_json::json!({"data": [
        {"id": "sees", "type": "chat", "modalities": {"input": ["text", "image/png"]}, "capabilities": {"tools": {"supported": true}}},
        {"id": "no-tools", "type": "chat", "modalities": {"input": ["image/png"]}, "capabilities": {"tools": {"supported": false}}},
        {"id": "judge", "type": "decision"},
    ]});
    let opencode = super::listed(&opencode, row("compatible"));
    assert_eq!(opencode.ids, ["sees"]);
    assert_eq!(
        opencode.note().unwrap(),
        "Models not shown: 2 (1 without tools, 1 not for chat). You can still type an id."
    );
    // Anthropic says only which see pictures, DeepSeek only what each takes: tools stay unknown.
    let anthropic = serde_json::json!({"data": [
        {"id": "sees", "type": "model", "capabilities": {"image_input": {"supported": true}}},
        {"id": "blind", "type": "model", "capabilities": {"image_input": {"supported": false}}},
    ]});
    let deepseek = serde_json::json!({"data": [
        {"id": "sees", "input_modalities": ["text", "image"]},
        {"id": "blind", "input_modalities": ["text"]},
    ]});
    for listing in [anthropic, deepseek] {
        let models = super::listed(&listing, row("compatible"));
        assert_eq!(
            (models.ids, models.unknown),
            (vec!["sees".to_owned()], true)
        );
    }
}

#[test]
fn stop_can_bill_while_the_provider_is_still_reading() {
    let mut engine = keyed(&providers()[0], Replay::new([]));
    let state = engine.state.clone();
    let reading = state.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || tx.send(engine.take_usage()));
    let result = rx.recv_timeout(Duration::from_secs(1));
    drop(reading);
    worker.join().unwrap().unwrap();
    assert_eq!(result.unwrap(), Tokens::default());
}

#[test]
fn compatible_initial_image_is_only_advertised_on_a_request_with_pixels() {
    let chat = compat::Chat::new(
        "local",
        None,
        crate::host::INSTRUCTIONS,
        "http://localhost:9000",
    )
    .unwrap();
    for attached in [false, true, false] {
        let view = attached.then(|| (2, 2, frame(10).url().unwrap()));
        let body = chat
            .request(catalogue(), &[Msg::User("observe".into(), view)], None)
            .body;
        let mut found = vec![];
        images(&body, &mut found);
        assert_eq!(found.len(), usize::from(attached));
        assert_eq!(body.to_string().contains("Image attached ("), attached);
        assert!(!body.to_string().contains("read-only"));
    }
}

#[test]
fn only_claude_through_openrouter_gets_a_cache_mark() {
    let request = |model: &str, base: &str| {
        let chat = compat::Chat::new(model, None, "rules", base).unwrap();
        chat.request(catalogue(), &[], None)
    };
    let session = |r: &Request| r.headers.iter().any(|(name, _)| *name == "x-session-id");
    let router = "https://openrouter.ai/api/v1";
    let claude = request("anthropic/claude-sonnet-5", router);
    let system = &claude.body["messages"][0]["content"];
    assert_eq!(
        *system,
        json!([{"type": "text", "text": "rules", "cache_control": {"type": "ephemeral"}}])
    );
    assert!(session(&claude));
    // Others may refuse a field they do not know.
    let other = request("qwen/qwen4", router);
    assert_eq!(other.body["messages"][0]["content"], "rules");
    assert!(session(&other));
    let own = request("anthropic/claude-sonnet-5", "http://localhost:9000");
    assert_eq!(own.body["messages"][0]["content"], "rules");
    assert!(!session(&own));
}

/// Times out without a byte, as often as asked, then plays the recording.
struct Silent(AtomicU32, Arc<Replay>);

impl Post for Silent {
    fn post(&self, r: &Request, data: &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()> {
        if self
            .0
            .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.1.post(r, data)
    }
}

#[tokio::test]
async fn a_silent_provider_is_asked_once_more_and_then_given_up_on() {
    let p = &providers()[0];
    for (silences, answered) in [(1, true), (2, false)] {
        let http = Arc::new(Silent(
            AtomicU32::new(silences),
            Replay::new([p.rounds[0].into()]),
        ));
        let sent = stream(&mut keyed(p, http), Input::Request("go".into())).await;
        match sent {
            Ok(chunks) => assert!(answered && !chunks.is_empty()),
            Err(e) => assert!(
                !answered && e.to_string().contains("did not answer, twice"),
                "{e}"
            ),
        }
    }
}

#[tokio::test]
async fn results_without_a_picture_leave_the_last_one_in_the_conversation() {
    for p in providers() {
        let round = || p.rounds[0].to_owned();
        let http = Replay::new([round(), round(), round(), round()]);
        let mut engine = keyed(&p, http.clone());
        engine.set_view(Some(frame(0))).unwrap();
        let results = |image| Input::Results(vec![result(p.ids[0], None), result(p.ids[1], image)]);
        // The request's own view, then a click's view, then text only, then a newer view.
        for input in [
            Input::Request("test".into()),
            results(Some(frame(10))),
            results(None),
            results(Some(frame(20))),
        ] {
            stream(&mut engine, input).await.unwrap();
        }
        let shown = [0, 10, 10, 20].map(|n| base64(&frame(n).url().unwrap()).to_owned());
        for (body, picture) in http.bodies().iter().map(Value::to_string).zip(shown) {
            assert_eq!(frames(&body), 1, "{}", p.engine);
            assert!(body.contains(&picture), "{}", p.engine);
        }
    }
}

#[tokio::test]
async fn an_image_caption_lives_only_as_long_as_its_pixels() {
    for p in providers() {
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into(), p.rounds[1].into()]);
        let mut engine = keyed(&p, http.clone());
        stream(&mut engine, Input::Request("test".into()))
            .await
            .unwrap();
        let results = vec![result(p.ids[0], None), result(p.ids[1], Some(frame(10)))];
        stream(&mut engine, Input::Results(results)).await.unwrap();
        stream(&mut engine, Input::Request("next".into()))
            .await
            .unwrap();
        let bodies: Vec<String> = http.bodies().iter().map(Value::to_string).collect();
        assert_eq!(bodies.len(), 3, "{}", p.engine);
        assert!(bodies[0].contains("[No view attached"), "{}", p.engine);
        assert_eq!(frames(&bodies[1]), 1, "{}", p.engine);
        assert_eq!(
            bodies[1].matches("Image attached (2x2)").count(),
            1,
            "{}",
            p.engine
        );
        // The next request drops the old picture and with it every claim that it is attached.
        assert!(frames(&bodies[2]) == 0, "{}", p.engine);
        assert!(!bodies[2].contains("Image attached"), "{}", p.engine);
    }
}

#[tokio::test]
async fn a_compatible_model_gets_its_own_thinking_back_in_every_later_request() {
    let p = providers().pop().unwrap();
    for field in ["reasoning_content", "reasoning"] {
        let thought = |a: &str, b: &str| {
            let piece =
                |t| serde_json::json!({"choices": [{"delta": {"content": null, (field): t}}]});
            format!("data: {}\n\ndata: {}\n\n", piece(a), piece(b))
        };
        let http = Replay::new([
            thought("Shop A asks 90,", " B next.") + p.rounds[0],
            thought("Shop B", " asks 80.") + p.rounds[1],
            p.rounds[1].into(),
        ]);
        let mut engine = keyed(&p, http.clone());
        stream(&mut engine, Input::Request("compare".into()))
            .await
            .unwrap();
        let results = vec![result(p.ids[0], None), result(p.ids[1], Some(frame(10)))];
        let chunks = stream(&mut engine, Input::Results(results)).await.unwrap();
        let next = vec![result(chunks_id(&chunks), Some(frame(200)))];
        stream(&mut engine, Input::Results(next)).await.unwrap();
        let bodies = http.bodies();
        let kept = |body: &Value| -> Vec<String> {
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|m| m[field].as_str().map(str::to_owned))
                .collect()
        };
        assert!(kept(&bodies[0]).is_empty(), "{field}");
        assert_eq!(kept(&bodies[1]), ["Shop A asks 90, B next."], "{field}");
        assert_eq!(
            kept(&bodies[2]),
            ["Shop A asks 90, B next.", "Shop B asks 80."],
            "{field}"
        );
    }
}

#[tokio::test]
async fn a_compatible_model_gets_its_signatures_back() {
    let p = providers().pop().unwrap();
    let chunk = |delta: Value| format!("data: {}\n\n", json!({"choices": [{"delta": delta}]}));
    // Google's own endpoint: whole calls without an index, the first one signed, then "stop".
    let call = |id: &str| json!({"id": id, "type": "function", "function": {"name": "move", "arguments": MOVE}});
    let signature = json!({"google": {"thought_signature": "sig-a"}});
    let mut signed = call("a");
    signed["extra_content"] = signature.clone();
    let google = chunk(json!({"tool_calls": [signed, call("b")]}));
    // The gateways: text in pieces, the signature in a block of its own.
    let text = |t: &str, signature: Value| {
        chunk(json!({"reasoning_details": [
            {"type": "reasoning.text", "text": t, "signature": signature, "index": 0},
        ]}))
    };
    let sealed = json!({"type": "reasoning.encrypted", "data": "sig-b", "id": "c", "index": 0});
    let gateway = [
        text("Press", Value::Null),
        text(" Save.", json!("sig-t")),
        chunk(json!({"reasoning_details": [sealed]})),
        chunk(json!({"tool_calls": [call("c")]})),
    ]
    .concat();
    let end = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let http = Replay::new([google + end, gateway + end, p.rounds[1].into()]);
    let mut engine = keyed(&p, http.clone());
    stream(&mut engine, Input::Request("save it".into()))
        .await
        .unwrap();
    let results = vec![result("a", None), result("b", None)];
    stream(&mut engine, Input::Results(results)).await.unwrap();
    stream(&mut engine, Input::Results(vec![result("c", None)]))
        .await
        .unwrap();

    let bodies = http.bodies();
    let turns: Vec<&Value> = bodies[2]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "assistant")
        .collect();
    assert_eq!(turns[0]["tool_calls"][0]["extra_content"], signature);
    assert!(turns[0]["tool_calls"][1].get("extra_content").is_none());
    assert_eq!(
        turns[1]["reasoning_details"],
        json!([
            {"type": "reasoning.text", "text": "Press Save.", "signature": "sig-t", "index": 0},
            sealed,
        ])
    );
}

#[tokio::test]
async fn broken_observations_never_start_another_provider_request() {
    for p in providers() {
        let http = Replay::new([p.rounds[0].into(), p.rounds[1].into()]);
        let mut engine = keyed(&p, http.clone());
        stream(&mut engine, Input::Request("test".into()))
            .await
            .unwrap();
        let mut broken = frame(10);
        broken.bgr.pop();
        let results = vec![result(p.ids[0], None), result(p.ids[1], Some(broken))];
        assert!(stream(&mut engine, Input::Results(results)).await.is_err());
        assert_eq!(http.sent.lock().unwrap().len(), 1);
    }
}

#[test]
fn a_note_stays_in_every_later_request_while_its_picture_does_not() {
    const FACT: &str = "Kestrel-4471";
    for p in providers() {
        let mut engine = keyed(&p, Replay::new([]));
        engine.set_view(Some(frame(0))).unwrap();
        let mut state = engine.state.lock().unwrap();
        state.begin(Input::Request("compare them".into())).unwrap();
        // Round n asks for a click, round 2 notes what it saw first; each result has a new picture.
        for n in 1..10u8 {
            let mut calls = vec![RawCall {
                id: format!("c{n}"),
                name: "click".into(),
                args: r#"{"at":{"x":1,"y":1}}"#.into(),
            }];
            if n == 2 {
                calls.insert(
                    0,
                    RawCall {
                        id: "n".into(),
                        name: "note".into(),
                        args: format!(r#"{{"name":"price","value":"{FACT}","source":"page 1"}}"#),
                    },
                );
            }
            let results = calls
                .iter()
                .map(|c| result(&c.id, (c.name == "click").then(|| frame(n))))
                .collect();
            // OpenAI and Gemini replay what they sent; the others are rebuilt from the calls.
            let raw = calls
                .iter()
                .filter_map(|c| match p.engine {
                    "openai" => Some(serde_json::json!({
                        "type": "function_call", "call_id": c.id, "name": c.name, "arguments": c.args
                    })),
                    "gemini" => Some(serde_json::json!({"functionCall": {
                        "id": c.id, "name": c.name,
                        "args": serde_json::from_str::<Value>(&c.args).unwrap()
                    }})),
                    _ => None,
                })
                .collect();
            state.history.push(Msg::Model(Model {
                text: String::new(),
                calls,
                raw,
            }));
            state.begin(Input::Results(results)).unwrap();
        }
        let body = state
            .wire
            .request(catalogue(), &state.history, None)
            .body
            .to_string();
        let pixels = |n| base64(&frame(n).url().unwrap()).to_owned();
        assert_eq!(body.matches(FACT).count(), 1, "{}", p.engine);
        assert!(body.contains(&pixels(9)), "{}", p.engine);
        assert!((0..9).all(|n| !body.contains(&pixels(n))), "{}", p.engine);

        // Nothing of it is anywhere but in that conversation.
        let other = keyed(&p, Replay::new([]));
        let other = other.state.lock().unwrap();
        let fresh = other.wire.request(catalogue(), &other.history, None).body;
        assert!(!fresh.to_string().contains(FACT), "{}", p.engine);
    }
}

#[test]
fn a_long_task_is_still_there_for_the_request_that_follows_it() {
    let engine = keyed(&providers()[0], Replay::new([]));
    let mut state = engine.state.lock().unwrap();
    let step = |state: &mut State, n: usize| {
        let id = format!("c{n}");
        state.history.push(Msg::Model(Model {
            text: String::new(),
            calls: vec![RawCall {
                id: id.clone(),
                name: "click".into(),
                args: "{}".into(),
            }],
            raw: vec![],
        }));
        state
            .begin(Input::Results(vec![result(&id, None)]))
            .unwrap();
    };
    state.begin(Input::Request("older task".into())).unwrap();
    step(&mut state, 0);
    state.begin(Input::Request("long task".into())).unwrap();
    (1..=MAX_HISTORY).for_each(|n| step(&mut state, n));
    state.begin(Input::Request("continue".into())).unwrap();
    // The long task is whole, only what came before it is gone.
    assert_eq!(state.history.len(), 2 * MAX_HISTORY + 2);
    assert!(matches!(&state.history[0], Msg::User(text, _) if text.starts_with("long task")));
    // Nor does a second short answer push it out.
    step(&mut state, 0);
    state.begin(Input::Request("the red one".into())).unwrap();
    assert!(matches!(&state.history[0], Msg::User(text, _) if text.starts_with("long task")));
}

#[test]
fn a_new_request_after_a_costly_conversation_keeps_only_the_task_before_it() {
    let engine = keyed(&providers()[0], Replay::new([]));
    let mut state = engine.state.lock().unwrap();
    let said = |state: &mut State| {
        state.history.push(Msg::Model(Model {
            text: "Done.".into(),
            calls: vec![],
            raw: vec![],
        }));
    };
    for task in ["first task", "second task", "third task"] {
        state.begin(Input::Request(task.into())).unwrap();
        said(&mut state);
    }
    assert_eq!(state.history.len(), 6, "a cheap conversation is whole");
    state.size = LONG + 1;
    state.begin(Input::Request("fourth task".into())).unwrap();
    assert!(matches!(&state.history[0], Msg::User(text, _) if text.starts_with("third task")));
    assert_eq!(state.history.len(), 3);
}

#[tokio::test]
async fn a_reply_that_ends_early_is_still_billed_and_still_an_error() {
    let cases: [(usize, &str, &str); 6] = [
        (
            2,
            r#"data: {"candidates":[{"content":{"parts":[]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3,"thoughtsTokenCount":4}}"#,
            "MAX_TOKENS",
        ),
        (
            2,
            r#"data: {"promptFeedback":{"blockReason":"SAFETY"},"usageMetadata":{"promptTokenCount":10,"thoughtsTokenCount":7}}"#,
            "SAFETY",
        ),
        (
            0,
            r#"data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":10,"output_tokens":7}}}"#,
            "max_output_tokens",
        ),
        (
            0,
            r#"data: {"type":"response.failed","response":{"error":{"message":"boom"},"usage":{"input_tokens":10,"output_tokens":7}}}"#,
            "boom",
        ),
        // The usage of a compatible endpoint follows the chunk that says the reply was cut.
        (
            3,
            r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}
data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":7}}
data: [DONE]"#,
            "length",
        ),
        // xAI counts the thinking in the total only.
        (
            3,
            r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}
data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2,"completion_tokens_details":{"reasoning_tokens":5},"total_tokens":17}}
data: [DONE]"#,
            "length",
        ),
    ];
    for (provider, reply, why) in cases {
        let p = &providers()[provider];
        let mut engine = keyed(p, Replay::new([reply.into()]));
        let e = stream(&mut engine, Input::Request("go".into()))
            .await
            .expect_err(why);
        assert!(e.to_string().contains(why), "{e}");
        let usage = *engine.usage.lock().unwrap();
        assert_eq!((usage.input, usage.output), (10, 7), "{why}");
    }
    // Cut, and then the stream just ends: still the cut, never a finished reply.
    let mut engine = keyed(
        &providers()[3],
        Replay::new([r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#.into()]),
    );
    let e = stream(&mut engine, Input::Request("go".into()))
        .await
        .expect_err("cut");
    assert!(e.to_string().contains("length"), "{e}");
}

#[tokio::test]
async fn compatible_calls_are_told_apart_by_their_index_or_id_not_by_position() {
    let p = &providers()[3];
    let piece = |call: Value| {
        format!(
            "data: {}\n",
            serde_json::json!({"choices": [{"delta": {"tool_calls": [call]}}]})
        )
    };
    let named = |id: &str, args: &str| serde_json::json!({"id": id, "function": {"name": "move", "arguments": args}});
    let more = |args: &str| serde_json::json!({"function": {"arguments": args}});
    let at = |mut call: Value, index: u64| {
        call["index"] = index.into();
        call
    };
    for pieces in [
        // Numbering that does not start at zero.
        vec![
            at(named("a", "{"), 1),
            at(more("}"), 1),
            at(named("b", "["), 2),
            at(more("]"), 2),
        ],
        // No numbering at all.
        vec![named("a", "{"), more("}"), named("b", "["), more("]")],
    ] {
        let reply = pieces.into_iter().map(piece).collect::<String>() + "data: [DONE]\n";
        let chunks = stream(
            &mut keyed(p, Replay::new([reply])),
            Input::Request("go".into()),
        )
        .await
        .unwrap();
        assert_eq!(args(&chunks)[..2], ["{}", "[]"]);
        assert!(chunks.contains(&start(1, "b", "move")));
    }
}

#[test]
fn a_lost_connection_is_retried_only_before_the_answer_begins() {
    let request = Request {
        url: String::new(),
        headers: vec![],
        body: Value::Null,
    };
    for heard_first in [false, true] {
        let mut sends = 0;
        let sent = super::answered(
            &request,
            |_, data| {
                sends += 1;
                if heard_first {
                    data("x")?;
                }
                if sends == 1 {
                    return Err(super::http::UNREACHABLE.into());
                }
                data("y")
            },
            &mut |_| Ok(()),
        );
        assert_eq!(
            (sent.is_ok(), sends),
            if heard_first { (false, 1) } else { (true, 2) }
        );
    }
}

#[tokio::test]
async fn a_finished_conversation_ends_after_a_quiet_time_and_an_unfinished_one_does_not() {
    for (last, kept) in [("done", false), ("ask_user", true)] {
        let engine = keyed(&providers()[3], Replay::new([]));
        let mut state = engine.state.lock().unwrap();
        let ask = |state: &mut State, text: &str| state.begin(Input::Request(text.into())).unwrap();
        let known = |state: &State| {
            let old = |m: &Msg| matches!(m, Msg::User(t, _) if t.starts_with("first"));
            state.history.iter().any(old)
        };
        ask(&mut state, "first");
        let call = RawCall {
            id: "1".into(),
            name: last.into(),
            args: "{}".into(),
        };
        state.history.push(Msg::Model(Model {
            text: String::new(),
            calls: vec![call],
            raw: vec![],
        }));
        ask(&mut state, "soon after");
        assert!(known(&state));
        state.history.truncate(2);
        state.used = Some(Instant::now() - FRESH - Duration::from_secs(1));
        ask(&mut state, "much later");
        assert_eq!(known(&state), kept, "after {last}");
        // Silence left that request without an answer, so "continue" is about it.
        state.used = Some(Instant::now() - FRESH - Duration::from_secs(1));
        ask(&mut state, "continue");
        let unanswered = |m: &Msg| matches!(m, Msg::User(t, _) if t.starts_with("much later"));
        assert!(state.history.iter().any(unanswered));
    }
}

#[tokio::test]
async fn opening_the_text_box_connects_without_a_key_or_content() {
    struct Warm(std::sync::mpsc::Sender<String>);
    impl Post for Warm {
        fn post(&self, _: &Request, _: &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()> {
            panic!("nothing may be sent")
        }
        fn warm(&self, origin: &str) {
            self.0.send(origin.into()).unwrap();
        }
    }
    let (sender, origins) = std::sync::mpsc::channel();
    let mut engine = keyed(&providers()[3], Arc::new(Warm(sender)));
    engine.warm();
    let origin = origins.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(origin, "https://llm.example/");
    // The user withdrew their consent: not even a connection.
    engine.sharing = Some(Arc::new(|| false));
    engine.warm();
    assert!(origins.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn only_gemini_is_told_to_give_positions_from_0_to_1000() {
    use crate::host::{IN_PIXELS, INSTRUCTIONS, ON_GRID};
    assert!(INSTRUCTIONS.contains(IN_PIXELS));
    for (engine, model, grid) in [
        ("gemini", "gemini-3.5-flash-lite", true),
        ("openrouter", "google/gemini-helium", true),
        ("openrouter", "openai/gpt-6.2-sol", false),
        ("openai", "gpt-6.2-sol", false),
    ] {
        let consent = ProviderConsent {
            model: Some(model.into()),
            ..consent(engine)
        };
        let http = Arc::new(Ureq::new());
        let engine = Keyed::with_transport(&consent, Key::new(SECRET), INSTRUCTIONS, http).unwrap();
        assert_eq!(engine.grid, grid, "{model}");
        let state = engine.state.lock().unwrap();
        let body = (state.wire.request(&[], &[], None).body).to_string();
        assert_eq!(body.contains(ON_GRID), grid, "{model}");
        assert_eq!(body.contains(IN_PIXELS), !grid, "{model}");
    }
}

#[test]
fn a_picture_limit_is_the_models_documented_one() {
    let size =
        |provider, model| picture_limit(row(provider), model).map(|limit| limit.size(3840, 2160));
    for (provider, model, sent) in [
        ("anthropic", "claude-sonnet-5-5", Some((2576, 1449))),
        ("anthropic", "claude-opus-4-7", Some((2576, 1449))),
        ("anthropic", "claude-opus-5", Some((2576, 1449))),
        ("anthropic", "claude-sonnet-4-6", Some((1456, 819))),
        ("anthropic", "claude-haiku-4-5-20251001", Some((1456, 819))),
        ("anthropic", "claude-opus-4-20250514", Some((1456, 819))),
        ("anthropic", "claude-mythos-preview", None),
        ("openai", "gpt-6.2-sol", Some((3200, 1800))),
        ("openai", "gpt-5.5", Some((3200, 1800))),
        ("openai", "gpt-5.4-2026-03-05", Some((2048, 1152))),
        ("gemini", "gemini-3.8-flash", None),
        ("compatible", "claude-sonnet-5-5", None),
    ] {
        assert_eq!(
            size(provider, model).filter(|&s| s != (3840, 2160)),
            sent,
            "{model}"
        );
    }
}

#[test]
fn old_recordings_leave_the_history_before_the_api_would_refuse_their_total() {
    let engine = Keyed::with_transport(
        &consent("openai"),
        Key::new(SECRET),
        "Use the tools.",
        Replay::new([]),
    )
    .unwrap();
    let mut state = engine.state.lock().unwrap();
    for request in ["first", "second", "third"] {
        state.heard = vec!["a".repeat(MAX_AUDIO / 2)];
        state.begin(Input::Request(request.into())).unwrap();
    }
    let asked: Vec<_> = state
        .history
        .iter()
        .filter_map(|m| match m {
            Msg::User(text, _) => text.split('\n').next(),
            _ => None,
        })
        .collect();
    assert_eq!(asked, ["second", "third"]);
}

#[tokio::test]
async fn openai_cache_writes_are_metered_apart_from_plain_input() {
    let p = providers()
        .into_iter()
        .find(|p| p.engine == "openai")
        .unwrap();
    let used = r#""cached_tokens":1000"#;
    assert!(p.rounds[0].replace(' ', "").contains(used));
    let round = p.rounds[0]
        .replace(r#""cached_tokens": 1000"#, used)
        .replace(used, r#""cached_tokens":1000,"cache_write_tokens":150"#);
    let mut engine = keyed(&p, Replay::new([round]));
    stream(&mut engine, Input::Request("hi".into()))
        .await
        .unwrap();
    let t = engine.take_usage();
    assert_eq!((t.input, t.cached_input, t.cache_written), (50, 1000, 150));
}

/// One reply of a compatible endpoint: words, a call, or both.
fn reply(text: &str, call: Option<(&str, &str)>) -> String {
    let mut out = String::new();
    let mut line = |delta: Value| {
        out.push_str(&format!(
            "data: {}\n",
            json!({"choices": [{"delta": delta}]})
        ));
    };
    if !text.is_empty() {
        line(json!({"content": text}));
    }
    if let Some((name, args)) = call {
        line(
            json!({"tool_calls": [{"index": 0, "id": format!("id-{name}"),
            "function": {"name": name, "arguments": args}}]}),
        );
    }
    let end = if call.is_some() { "tool_calls" } else { "stop" };
    out.push_str(&format!(
        "data: {}\ndata: [DONE]\n",
        json!({"choices": [{"delta": {}, "finish_reason": end}]})
    ));
    out
}

const DONE: (&str, &str) = ("done", r#"{"summary":"Reached 1000.","success":true}"#);
const CLICK: (&str, &str) = ("do", r#"{"steps":[{"op":"click","at":{"x":100,"y":60}}]}"#);

/// A task during which the user asked something before the first call ran. Returns how it ended,
/// what was shown to the user and what was sent.
async fn asked(rounds: Vec<String>) -> (Outcome, Vec<String>, Vec<Value>) {
    let http = Replay::new(rounds);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let seen = answers.clone();
    let tools = crate::run::Tools::new(fake::desktop().0, |_| std::future::ready(true))
        .with_answer(move |text| seen.lock().unwrap().push(text.to_owned()));
    let supervisor = tools.supervisor();
    supervisor.open();
    assert!(supervisor.steer("what is your goal?"));
    let outcome = Agent::new(keyed(&providers()[3], http.clone()), tools)
        .run("play to 1000 points")
        .await
        .unwrap();
    let answers = answers.lock().unwrap().clone();
    (outcome, answers, http.bodies())
}

fn done() -> Outcome {
    Outcome::Done {
        summary: "Reached 1000.".into(),
        success: true,
    }
}

#[tokio::test]
async fn a_question_during_a_task_is_answered_and_the_task_goes_on() {
    let (outcome, answers, bodies) = asked(vec![
        reply("", Some(CLICK)),
        reply("To reach 1000 points.", None),
        reply("", Some(DONE)),
    ])
    .await;
    assert_eq!(outcome, done());
    assert_eq!(answers, ["To reach 1000 points."]);
    let told = bodies[1].to_string();
    assert!(told.contains("If it is a question") && told.contains("what is your goal?"));
    let last = bodies[2]["messages"].as_array().unwrap();
    let [.., answer, note] = &last[..] else {
        panic!("{last:?}")
    };
    assert_eq!(answer["content"], "To reach 1000 points.");
    assert_eq!(note["content"], highdive_core::engine::ANSWER_SHOWN);
}

#[tokio::test]
async fn an_answer_beside_a_call_is_shown_and_later_words_are_not() {
    let (outcome, answers, _) = asked(vec![
        reply("", Some(CLICK)),
        reply("To reach 1000.", Some(CLICK)),
        reply("Clicking again.", Some(DONE)),
    ])
    .await;
    assert_eq!(outcome, done());
    assert_eq!(answers, ["To reach 1000."]);
}

#[tokio::test]
async fn a_model_that_only_talks_still_ends() {
    let (outcome, answers, bodies) = asked(vec![
        reply("", Some(CLICK)),
        reply("To reach 1000.", None),
        reply("I would rather talk.", None),
    ])
    .await;
    assert_eq!(outcome, Outcome::Said("I would rather talk.".into()));
    assert_eq!(answers, ["To reach 1000."]);
    assert_eq!(bodies.len(), 3);
}

#[tokio::test]
async fn a_stop_wins_over_an_answer_on_its_way() {
    struct Stops(Arc<Replay>, crate::supervisor::Supervisor);
    impl Post for Stops {
        fn post(
            &self,
            r: &Request,
            data: &mut dyn FnMut(&str) -> io::Result<()>,
        ) -> io::Result<()> {
            if !self.0.sent.lock().unwrap().is_empty() {
                self.1.stop();
            }
            self.0.post(r, data)
        }
    }
    let http = Replay::new([reply("", Some(CLICK)), reply("To reach 1000.", None)]);
    let tools = crate::run::Tools::new(fake::desktop().0, |_| std::future::ready(true))
        .with_answer(|text| panic!("shown after a stop: {text}"));
    let supervisor = tools.supervisor();
    supervisor.open();
    assert!(supervisor.steer("what is your goal?"));
    let engine = keyed(&providers()[3], Arc::new(Stops(http, supervisor.clone())));
    let outcome = Agent::new(engine, tools).run("play").await.unwrap();
    assert_eq!(outcome, Outcome::Stopped);
}

#[tokio::test]
async fn an_empty_reply_is_asked_for_once_more_and_left_out_of_the_conversation() {
    for (second, said) in [("Here you are.", "Here you are."), ("", "")] {
        // Reasoning alone: hidden, so never shown as the answer.
        let thought = json!({"choices": [{"delta": {"reasoning_content": "secret thought"},
            "finish_reason": "stop"}]});
        let empty = format!("data: {thought}\ndata: [DONE]\n");
        let next = if second.is_empty() {
            empty.clone()
        } else {
            reply(second, None)
        };
        let http = Replay::new([empty, next]);
        let tools = crate::run::Tools::new(fake::desktop().0, |_| std::future::ready(true));
        let outcome = Agent::new(keyed(&providers()[3], http.clone()), tools)
            .run("what is the time?")
            .await
            .unwrap();
        assert_eq!(outcome, Outcome::Said(said.into()));
        let bodies = http.bodies();
        assert_eq!(bodies.len(), 2);
        let sent = bodies[1]["messages"].as_array().unwrap();
        assert!(sent.iter().all(|m| m["role"] != "assistant"), "{sent:?}");
        assert_eq!(
            sent.last().unwrap()["content"],
            highdive_core::engine::EMPTY_REPLY
        );
    }
}

#[tokio::test]
async fn words_that_were_cut_short_or_refused_are_shown() {
    let line = |v: Value| format!("data: {v}\n");
    let lines = |all: &[Value]| all.iter().cloned().map(line).collect::<String>();
    let cut = |engine: &str, text: &str| match engine {
        "openai" => lines(&[
            json!({"type": "response.output_text.delta", "delta": text}),
            json!({"type": "response.incomplete", "response":
                {"incomplete_details": {"reason": "max_output_tokens"}}}),
        ]),
        "anthropic" => lines(&[
            json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": text}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}}),
            json!({"type": "message_stop"}),
        ]),
        "gemini" => line(
            json!({"candidates": [{"content": {"parts": [{"text": text}]},
            "finishReason": "MAX_TOKENS"}]}),
        ),
        _ => {
            line(json!({"choices": [{"delta": {"content": text}, "finish_reason": "length"}]}))
                + "data: [DONE]\n"
        }
    };
    for p in providers() {
        let mut engine = keyed(&p, Replay::new([cut(p.engine, "Half a story")]));
        stream(&mut engine, Input::Request("tell".into()))
            .await
            .unwrap();
        assert_eq!(
            engine.take_text(),
            "(This reply was cut off.) Half a story",
            "{}",
            p.engine
        );
    }
    let refusal = lines(&[
        json!({"type": "response.refusal.delta", "delta": "I will not."}),
        json!({"type": "response.completed", "response": {}}),
    ]);
    let chat = line(json!({"choices": [{"delta": {"refusal": "I will not."},
        "finish_reason": "stop"}]}))
        + "data: [DONE]\n";
    for (p, round) in [(0, refusal), (3, chat)] {
        let mut engine = keyed(&providers()[p], Replay::new([round]));
        stream(&mut engine, Input::Request("do it".into()))
            .await
            .unwrap();
        assert_eq!(engine.take_text(), "I will not.");
    }
}

/// A provider that goes on writing until it is told to finish.
struct Endless {
    started: std::sync::mpsc::Sender<()>,
    finish: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Post for Endless {
    fn post(&self, _: &Request, _: &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()> {
        self.started.send(()).unwrap();
        let _ = self
            .finish
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

#[tokio::test]
async fn a_dropped_round_hands_its_conversation_on_while_the_provider_still_writes() {
    let (started, waiting) = std::sync::mpsc::channel();
    let (finish, finished) = std::sync::mpsc::channel();
    let endless = Endless {
        started,
        finish: Mutex::new(finished),
    };
    let p = &providers()[3];
    let mut old = keyed(p, Arc::new(endless));
    tokio::select! {
        _ = stream(&mut old, Input::Request("open the report".into())) => panic!("it ended"),
        () = async {
            while waiting.try_recv().is_err() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        } => {}
    }
    let asked = Instant::now();
    let past = old.past();
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "waited for the dropped round"
    );
    finish.send(()).unwrap();

    let http = Replay::new([reply("Done.", None)]);
    let mut new = keyed(p, http.clone());
    assert!(new.resume(past));
    stream(&mut new, Input::Request("continue".into()))
        .await
        .unwrap();
    let body = http.bodies()[0].to_string();
    assert!(
        body.contains("open the report") && body.contains("continue"),
        "{body}"
    );
    assert!(body.contains("was interrupted"), "{body}");
}

#[test]
fn a_conversation_goes_only_where_it_was_made_for() {
    let spoken = |engine: &mut Keyed| {
        let mut state = engine.state.lock().unwrap();
        state
            .begin(Input::Request("the secret plan".into()))
            .unwrap();
        state.history.push(Msg::Model(Model {
            text: "Noted.".into(),
            calls: vec![],
            raw: vec![json!({"reasoning_content": "bound to its model"})],
        }));
    };
    let make = |engine: &str, model: &str, url: Option<&str>, key: &str| {
        let consent = ProviderConsent {
            engine: engine.into(),
            model: Some(model.into()),
            base_url: url.map(Into::into),
        };
        Keyed::with_transport(&consent, Key::new(key), "Use the tools.", Replay::new([])).unwrap()
    };
    let server = Some("https://llm.example/v1");
    let from = ("compatible", "a", server, SECRET);
    for (to, taken) in [
        (from, true),
        // The same service takes another of its models, without what the first one signed.
        (("compatible", "b", server, SECRET), true),
        (
            ("compatible", "a", Some("https://other.example/v1"), SECRET),
            false,
        ),
        (("compatible", "a", server, "another key"), false),
        (("openai", "gpt-6-luna", None, SECRET), false),
    ] {
        let mut old = make(from.0, from.1, from.2, from.3);
        spoken(&mut old);
        let mut new = make(to.0, to.1, to.2, to.3);
        assert_eq!(new.resume(old.past()), taken, "{to:?}");
        let state = new.state.lock().unwrap();
        assert_eq!(!state.history.is_empty(), taken, "{to:?}");
        if let Some(Msg::Model(m)) = state.history.last() {
            assert_eq!(m.raw.is_empty(), to.1 != from.1, "{to:?}");
        }
    }
    // OpenAI's reasoning items belong to the model that wrote them.
    let mut old = make("openai", "gpt-6-luna", None, SECRET);
    spoken(&mut old);
    assert!(!make("openai", "gpt-6.3-astra", None, SECRET).resume(old.past()));
}

#[test]
fn a_long_quiet_starts_a_new_conversation_and_says_so_once() {
    let mut engine = keyed(&providers()[3], Replay::new([]));
    {
        let mut state = engine.state.lock().unwrap();
        state.begin(Input::Request("hello".into())).unwrap();
        state.history.push(Msg::Model(Model {
            text: "Hello.".into(),
            calls: vec![],
            raw: vec![],
        }));
        state.used = Some(Instant::now() - Duration::from_secs(90 * 60));
        state.begin(Input::Request("and again".into())).unwrap();
        assert_eq!(state.history.len(), 3, "an hour and a half is not long");
        state.history.push(Msg::Model(Model {
            text: "Yes?".into(),
            calls: vec![],
            raw: vec![],
        }));
        state.used = Some(Instant::now() - FRESH - Duration::from_secs(1));
        state.begin(Input::Request("new day".into())).unwrap();
        assert_eq!(state.history.len(), 1);
    }
    assert!(engine.take_forgot());
    assert!(!engine.take_forgot());
}

#[test]
fn a_model_that_cannot_work_is_named_as_such() {
    let said = |status, message: &str| {
        http::answer(status, &json!({"error": {"message": message}}).to_string()).to_string()
    };
    for (status, message) in [
        (
            400,
            "models/gemini-live-1 is only available through the Interactions API",
        ),
        (404, "models/x is not supported for generateContent."),
        (404, "This is not a chat model and thus not supported here."),
    ] {
        assert!(
            said(status, message).contains("choose another model"),
            "{message}"
        );
    }
    assert!(!said(400, "bad request").contains("choose another model"));
}

/// People paste the address their browser shows. The key still goes only to that host.
#[test]
fn what_a_listing_leaves_out_is_known_from_the_shipped_list() {
    // As Together AI sends it: a bare list that says nothing of pictures or tools.
    let known = providers::models("togetherai");
    let one = |sees: bool| known.iter().find(|m| m.sees == sees && m.calls).unwrap().id;
    let listing = json!([{"id": one(true)}, {"id": one(false)}, {"id": "new/unheard-of"}]);
    let models = super::listed(&listing, row("togetherai"));
    assert!(models.ids.iter().any(|id| id == one(true)));
    assert!(models.ids.iter().any(|id| id == "new/unheard-of"));
    assert_eq!((models.ids.len(), models.hidden.no_pictures), (2, 1));
    assert!(models.unknown);
}

#[tokio::test]
async fn opencode_models_are_asked_in_the_protocol_of_their_maker() {
    let all = providers();
    for engine in ["opencode-zen", "opencode-go"] {
        for protocol in [Protocol::Responses, Protocol::Anthropic, Protocol::Gemini] {
            let models = providers::models(row(engine).list).iter();
            let Some((model, base)) = models
                .filter_map(|m| m.at.map(|at| (m.id, at)))
                .find_map(|(id, (p, base))| (p == protocol).then_some((id, base)))
            else {
                panic!("{engine} has no model for {protocol:?}");
            };
            let (p, path) = match protocol {
                Protocol::Responses => (&all[0], "/responses".to_owned()),
                Protocol::Anthropic => (&all[1], "/messages".to_owned()),
                _ => (
                    &all[2],
                    format!("/models/{model}:streamGenerateContent?alt=sse"),
                ),
            };
            let http = Replay::new([p.rounds[0].to_owned()]);
            let consent = ProviderConsent {
                engine: engine.into(),
                model: Some(model.into()),
                base_url: None,
            };
            let mut engine =
                Keyed::with_transport(&consent, Key::new(SECRET), "Use it.", http.clone()).unwrap();
            stream(&mut engine, Input::Request("hi".into()))
                .await
                .unwrap();
            let sent = http.sent.lock().unwrap();
            let (url, headers, _) = &sent[0];
            assert_eq!(*url, format!("{base}{path}"));
            assert!(url.starts_with("https://opencode.ai/"), "{url}");
            let named = |wanted: &str| headers.iter().filter(|(name, _)| name == wanted).count();
            assert_eq!(named("x-opencode-session"), 1, "{url}");
        }
    }
}

#[tokio::test]
async fn a_listed_service_gets_the_level_its_model_takes_and_nothing_it_refuses() {
    for (engine, options) in [("groq", true), ("mistral", false)] {
        let of = |m: &&providers::Model| m.sees && m.calls && m.levels.contains(&Thinking::High);
        let model = providers::models(engine).iter().find(of).unwrap().id;
        let http = Replay::new([providers()[3].rounds[0].to_owned()]);
        let consent = ProviderConsent {
            engine: engine.into(),
            model: Some(model.into()),
            base_url: None,
        };
        let mut keyed =
            Keyed::with_transport(&consent, Key::new(SECRET), "Use it.", http.clone()).unwrap();
        keyed.set_thinking(Thinking::High);
        stream(&mut keyed, Input::Request("hi".into()))
            .await
            .unwrap();
        let body = &http.bodies()[0];
        assert_eq!(body["reasoning_effort"], "high", "{engine}");
        assert_eq!(body.get("stream_options").is_some(), options, "{engine}");
    }
}

#[test]
fn google_cloud_takes_an_api_key_at_its_own_address() {
    let consent = ProviderConsent {
        engine: "google-cloud".into(),
        model: None,
        base_url: None,
    };
    let models = super::models_with(
        &consent,
        || Ok(Some(consent.clone())),
        |_, _| Key::new(SECRET),
        |_, _| panic!("an API key cannot list its models"),
    )
    .unwrap();
    assert!(models.ids.iter().any(|id| id == "gemini-4-hydrogen"));
    let engine =
        Keyed::with_transport(&consent, Key::new(SECRET), "Use it.", Replay::new([])).unwrap();
    assert!(engine.grid);
    let state = engine.state.lock().unwrap();
    let request = state.wire.request(&[], &[], None);
    assert_eq!(
        request.url,
        "https://aiplatform.googleapis.com/v1/publishers/google/models/gemini-helium:streamGenerateContent?alt=sse"
    );
    assert_eq!(request.headers, [("x-goog-api-key", SECRET.to_owned())]);
}

#[test]
fn a_databricks_workspace_is_asked_at_its_gateway_whatever_was_pasted() {
    for pasted in [
        "https://dbc-1.cloud.databricks.com",
        "https://dbc-1.cloud.databricks.com/?o=42#home",
        "https://dbc-1.cloud.databricks.com/ai-gateway/mlflow/v1/",
    ] {
        let consent = ProviderConsent {
            engine: "databricks".into(),
            model: None,
            base_url: Some(pasted.into()),
        };
        let models = super::models_with(
            &consent,
            || Ok(Some(consent.clone())),
            |_, _| Key::new("fixture-secret"),
            |url, _| {
                assert_eq!(
                    url,
                    "https://dbc-1.cloud.databricks.com/ai-gateway/mlflow/v1/models"
                );
                Ok(serde_json::json!({"data":[{"id":"system.ai.claude-sonnet-5-6"}]}))
            },
        );
        assert_eq!(models.unwrap().ids, ["system.ai.claude-sonnet-5-6"]);
        let without_key = super::models_with(
            &consent,
            || Ok(Some(consent.clone())),
            |_, _| None,
            |_, _| panic!("asked without a key"),
        );
        assert!(without_key.is_err());
        assert!(super::Keyed::new(&consent, Key::new("fixture-secret"), "").is_ok());
    }
}
