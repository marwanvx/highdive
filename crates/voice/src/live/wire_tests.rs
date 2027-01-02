//! Both wires against a local server that speaks from the makers' own examples
//! (tests/fixtures/live/*/SOURCES.md). What we send is checked strictly: a field that is in no
//! example and not listed here by name fails, and so does a missing one.
use super::{
    Call, Command, Event, Failed, Failure, Protocol, prompt, protocol,
    session::{Link, Session},
    socket::open,
    tests::{Fake, daemon, daemon_showing},
};
use futures_util::{SinkExt, StreamExt};
use highdive_core::commands::Phrases;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{Instant, sleep, timeout},
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
        protocol::{CloseFrame, frame::coding::CloseCode},
    },
};

macro_rules! fixture {
    ($path:literal) => {
        include_str!(concat!("../../tests/fixtures/live/", $path))
    };
}

pub(super) const KEY: &str = "made-up-key";

/// With one tool that acts, as the agent's would come.
fn setup(model: &highdive_core::live::Model) -> super::Setup {
    let act = json!({
        "type": "function", "name": "do", "description": "Act.",
        "parameters": {"type": "object", "properties": {"steps": {"type": "array"}}},
    });
    prompt::setup(model, "", vec![act])
}

/// What the server does next.
pub(super) enum Say {
    Text(String),
    Close(u16, &'static str),
    Drop,
}

/// What it saw.
#[derive(Debug)]
pub(super) enum Saw {
    Post {
        path: String,
        head: String,
        body: Value,
    },
    Socket {
        path: String,
        headers: Vec<(String, String)>,
    },
    Message(Value),
    Gone,
}

struct Server {
    base: String,
    saw: mpsc::UnboundedReceiver<Saw>,
    say: mpsc::UnboundedSender<Say>,
}

/// How a server turns a client away: an HTTP status and error body, for the request that opens.
#[derive(Clone, Copy)]
struct Refuse(u16, &'static str);

impl Server {
    async fn start(refuse: Option<Refuse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("ws://{}", listener.local_addr().unwrap());
        let (saw, seen) = mpsc::unbounded_channel();
        let (say, mut told) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut start = [0; 4];
                while stream.peek(&mut start).await.unwrap_or(4) < 4 {}
                if let Some(Refuse(status, code)) = refuse {
                    let body = json!({"error": {"code": code, "message": "no"}}).to_string();
                    let _ = read_request(&mut stream).await;
                    reply(&mut stream, status, &body).await;
                } else if &start == b"POST" {
                    let (head, body) = read_request(&mut stream).await;
                    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                    let body = serde_json::from_slice(&body).unwrap();
                    saw.send(Saw::Post { path, head, body }).unwrap();
                    reply(&mut stream, 200, &json!({"id": "int_test"}).to_string()).await;
                } else {
                    talk(stream, &saw, &mut told).await;
                }
            }
        });
        Self {
            base,
            saw: seen,
            say,
        }
    }

    async fn next(&mut self) -> Saw {
        timeout(Duration::from_secs(15), self.saw.recv())
            .await
            .expect("the client does something")
            .unwrap()
    }

    /// The next message that is not audio.
    async fn message(&mut self) -> Value {
        loop {
            match self.next().await {
                Saw::Message(m) if !is_audio(&m) => return m,
                Saw::Message(_) => {}
                other => panic!("{other:?}"),
            }
        }
    }

    fn say(&self, text: impl Into<String>) {
        self.say.send(Say::Text(text.into())).unwrap();
    }
}

fn is_audio(m: &Value) -> bool {
    m["type"] == "session.input_audio.append"
        || m["type"] == "input.append"
        || m["event_type"] == "input.audio.append"
        || m["realtimeInput"]["audio"].is_object()
}

pub(super) async fn read_request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut all = Vec::new();
    let mut part = [0; 4096];
    loop {
        let n = stream.read(&mut part).await.unwrap_or(0);
        all.extend_from_slice(&part[..n]);
        if let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&all[..end]).into_owned();
            let length = head
                .lines()
                .filter_map(|l| l.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse().ok())
                .unwrap_or(0);
            if all.len() >= end + 4 + length {
                return (head, all.split_off(end + 4));
            }
        }
        if n == 0 {
            return (String::new(), Vec::new());
        }
    }
}

pub(super) async fn reply(stream: &mut TcpStream, status: u16, body: &str) {
    let text = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
         connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[allow(clippy::result_large_err)]
pub(super) async fn talk(
    stream: TcpStream,
    saw: &mpsc::UnboundedSender<Saw>,
    told: &mut mpsc::UnboundedReceiver<Say>,
) {
    let mut opened = None;
    let look = |request: &Request, mut response: Response| {
        let headers = (request.headers().iter())
            .map(|(n, v)| (n.to_string(), v.to_str().unwrap_or_default().to_owned()))
            .collect();
        opened = Some(Saw::Socket {
            path: request.uri().path().to_owned(),
            headers,
        });
        // As ModelBest answers: the platform's request id of the connection.
        if let Ok(value) = "req_test123".parse() {
            response.headers_mut().insert("x-request-id", value);
        }
        Ok(response)
    };
    let Ok(mut socket) = accept_hdr_async(stream, look).await else {
        return;
    };
    let _ = saw.send(opened.unwrap());
    loop {
        tokio::select! {
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let _ = saw.send(Saw::Message(serde_json::from_str(&text).unwrap()));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => break,
            },
            say = told.recv() => match say {
                Some(Say::Text(text)) => {
                    let _ = socket.send(Message::Text(text.into())).await;
                }
                Some(Say::Close(code, reason)) => {
                    let frame = CloseFrame {
                        code: CloseCode::from(code),
                        reason: reason.into(),
                    };
                    let _ = socket.close(Some(frame)).await;
                }
                Some(Say::Drop) | None => break,
            },
        }
    }
    let _ = saw.send(Saw::Gone);
}

/// Every field path in a message.
fn paths(value: &Value, at: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let at = format!("{at}.{key}");
                // A tool's own schema is JSON Schema, not a field of the wire.
                if key != "parameters" && key != "parametersJsonSchema" {
                    paths(value, &at, out);
                }
                out.insert(at);
            }
        }
        Value::Array(all) => all.iter().for_each(|v| paths(v, at, out)),
        _ => {}
    }
}

/// `sent` has every field of `required`, and none that no example and no `also` has.
#[track_caller]
fn strict(sent: &Value, examples: &[&str], also: &[&str], required: &[&str]) {
    let mut known = BTreeSet::new();
    for example in examples {
        paths(&serde_json::from_str(example).unwrap(), "", &mut known);
    }
    known.extend(also.iter().map(|s| (*s).to_owned()));
    let mut ours = BTreeSet::new();
    paths(sent, "", &mut ours);
    let unknown: Vec<_> = ours.difference(&known).collect();
    assert!(unknown.is_empty(), "unknown {unknown:?} in {sent}");
    for field in required {
        assert!(ours.contains(*field), "missing {field} in {sent}");
    }
}

fn model(id: &str, base: &str) -> Box<dyn Protocol> {
    let model = highdive_core::live::model(id).unwrap();
    protocol(model, KEY.into(), setup(model), false, Some(base))
}

/// MiniCPM-o 5.5, with the screen shared or not: the mode is fixed at the connection.
fn minicpm(screen: bool, base: &str) -> Box<dyn Protocol> {
    let model = highdive_core::live::model("minicpm-o-5.5").unwrap();
    protocol(model, KEY.into(), setup(model), screen, Some(base))
}

async fn event(link: &mut Link) -> Event {
    timeout(Duration::from_secs(15), link.events.recv())
        .await
        .expect("an event")
        .expect("the session goes on")
}

async fn failed(link: Link) -> Failure {
    let mut link = link;
    while timeout(Duration::from_secs(20), link.events.recv())
        .await
        .expect("it ends")
        .is_some()
    {}
    link.done.await.unwrap().expect_err("a failure").why
}

/// Create, connect, and the server's word that it started.
async fn gemini(id: &str) -> (Server, Link) {
    let mut server = Server::start(None).await;
    let mut link = open(model(id, &server.base));
    let Saw::Post { path, head, body } = server.next().await else {
        panic!("the interaction is created first");
    };
    assert_eq!(path, "/v1beta/interactions");
    assert!(
        head.to_lowercase()
            .contains(&format!("x-goog-api-key: {KEY}"))
    );
    strict(
        &body,
        &[
            fixture!("gemini/client-create-rest-body.json"),
            fixture!("gemini/client-tool-declaration.json"),
        ],
        // The Live Interactions guide: input_stream is required for raw audio.
        &[
            ".generation_config.audio_config",
            ".generation_config.audio_config.input_stream",
            ".tools",
            ".tools.type",
            ".tools.name",
            ".tools.description",
            ".tools.parameters",
        ],
        &[".model", ".store", ".system_instruction", ".tools"],
    );
    assert_eq!(body["model"], id);
    assert_eq!(body["store"], false);
    // Ours, look and stop.
    assert_eq!(body["tools"].as_array().unwrap().len(), 3);
    let Saw::Socket { path, headers } = server.next().await else {
        panic!("then the socket");
    };
    assert_eq!(path, "/v1beta/interactions/live");
    assert!(headers.contains(&("x-goog-api-key".into(), KEY.into())));
    assert!(headers.iter().any(|(n, _)| n == "api-revision"));
    let connect = server.message().await;
    strict(
        &connect,
        &[fixture!("gemini/client-connect.json")],
        &[],
        &[".event_type", ".id"],
    );
    assert_eq!(connect["id"], "int_test");
    server.say(fixture!("gemini/server-connected.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    (server, link)
}

async fn gpt() -> (Server, Link) {
    let mut server = Server::start(None).await;
    let mut link = open(model("gpt-live-1.2", &server.base));
    let Saw::Socket { path, headers } = server.next().await else {
        panic!("the socket");
    };
    assert_eq!(path, "/v1/live/sessions");
    assert!(headers.contains(&("authorization".into(), format!("Bearer {KEY}"))));
    let start = server.message().await;
    strict(
        &start,
        &[fixture!("openai/client.session.start.json")],
        // WIRE-openai.md: the SDK's session.start has store.
        &[".session.store"],
        &[
            ".type",
            ".session.model",
            ".session.instructions",
            ".session.audio.format.type",
            ".session.audio.format.rate",
            ".session.delegation.type",
        ],
    );
    assert_eq!(start["type"], "session.start");
    assert_eq!(start["session"]["delegation"]["type"], "client");
    server.say(fixture!("openai/server.session.started.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    (server, link)
}

fn result(text: &str, call: super::Call) -> Command {
    Command::Result {
        shows: false,
        call,
        ok: true,
        text: text.into(),
    }
}

fn report(name: &str, mut all: Vec<Duration>) -> (Duration, Duration) {
    all.sort_unstable();
    let (median, p90) = (all[all.len() / 2], all[all.len() * 9 / 10]);
    println!("{name}: median {median:?}, p90 {p90:?}, n {}", all.len());
    (median, p90)
}

/// The whole way through the session, a real socket and the daemon, for docs and the report:
/// `cargo test -p highdive-voice --lib latency -- --nocapture`.
#[tokio::test]
async fn latency_of_our_part_of_each_way() {
    let (_dir, path, _) = daemon();
    let mut server = Server::start(None).await;
    let link = open(model("gemini-live-1", &server.base));
    let (mic, heard) = mpsc::channel(64);
    let speaker = Fake::default();
    let session = Session {
        model: highdive_core::live::model("gemini-live-1").unwrap(),
        screen: false,
        daemon: path,
        mic: heard,
        hears: true,
        typed: mpsc::unbounded_channel().1,
        talk: Arc::default(),
        speaker: Box::new(speaker.clone()),
        aloud: true,
        level: Box::new(|_| {}),
        charge: Box::new(|_| Ok(())),
        status: Box::new(|_, _, _| {}),
        words: Box::new(|_, _| {}),
        phrases: highdive_core::commands::Phrases::english(),
    };
    let session = tokio::spawn(session.run(link));
    while !matches!(server.next().await, Saw::Socket { .. }) {}
    server.message().await;
    server.say(fixture!("gemini/server-connected.json"));
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Microphone to server: 16 ms frames at their own pace, each chunk timed from the frame that
    // held its first sample.
    let mut pushed = Vec::new();
    let mut arrived = Vec::new();
    let mut pace = tokio::time::interval(Duration::from_millis(16));
    while arrived.len() < 100 {
        tokio::select! {
            _ = pace.tick() => {
                pushed.push(std::time::Instant::now());
                mic.send(Ok(vec![0.; 256])).await.unwrap();
            }
            saw = server.next() => if let Saw::Message(m) = saw && is_audio(&m) {
                let frame = arrived.len() * 320 / 256;
                arrived.push(pushed[frame].elapsed());
            },
        }
    }
    let mic_to_server = report("microphone frame to server", arrived);

    let mut tool = Vec::new();
    for n in 0..40 {
        let call = json!({
            "event_type": "function_call", "call_id": n.to_string(), "name": "do",
            "arguments": {"steps": [{"op": "key", "keys": ["Down"]}]},
        });
        let began = std::time::Instant::now();
        server.say(call.to_string());
        while server.message().await["event_type"] != "function_result" {}
        tool.push(began.elapsed());
    }
    let tool = report("tool call to result, daemon included, input not", tool);

    let mut cut = Vec::new();
    for _ in 0..40 {
        speaker.0.lock().unwrap().queued = 24_000;
        let before = speaker.0.lock().unwrap().cuts;
        let began = std::time::Instant::now();
        server.say(fixture!("gemini/server-interrupted.json"));
        while speaker.0.lock().unwrap().cuts == before {
            tokio::task::yield_now().await;
        }
        cut.push(began.elapsed());
    }
    let cut = report("server's interruption to silence", cut);

    // Generous: a loaded build machine must pass.
    assert!(
        mic_to_server.0 < Duration::from_millis(60),
        "{mic_to_server:?}"
    );
    assert!(tool.0 < Duration::from_millis(150), "{tool:?}");
    assert!(cut.0 < Duration::from_millis(50), "{cut:?}");
    drop(mic);
    while server.message().await["event_type"] != "interaction.complete" {}
    server.say(fixture!("gemini/server-completed.json"));
    session.await.unwrap();
}

#[tokio::test]
async fn gemini_live_from_start_to_close() {
    let (mut server, mut link) = gemini("gemini-live-1").await;
    link.audio.send(vec![1; 320]).await.unwrap();
    let Saw::Message(audio) = server.next().await else {
        panic!("audio");
    };
    // No maker example for it: the guide's event_type and data.
    strict(
        &audio,
        &[],
        &[".event_type", ".data"],
        &[".event_type", ".data"],
    );
    assert_eq!(audio["event_type"], "input.audio.append");

    server.say(fixture!("gemini/server-audio-start.json"));
    server.say(fixture!("gemini/server-audio-append.json"));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
    server.say(fixture!("gemini/server-interrupted.json"));
    assert_eq!(event(&mut link).await, Event::Interrupted);
    server.say(fixture!("gemini/server-transcript-start-user.json"));
    server.say(fixture!("gemini/server-transcript-delta-interim.json"));
    server.say(fixture!("gemini/server-transcript-stop.json"));
    // Whatever is new or odd passes by.
    server.say(r#"{"event_type":"something.new","x":1}"#);
    server.say("not json");
    server.say(fixture!("gemini/server-status-in-progress.json"));
    server.say(fixture!("gemini/server-function-call.json"));
    let Event::Call(call) = event(&mut link).await else {
        panic!("the call");
    };
    assert_eq!(
        (call.id.as_str(), call.args["city"].as_str()),
        ("call_1", Some("Mountain View"))
    );

    link.commands.send(result("done", call)).unwrap();
    let sent = server.message().await;
    strict(
        &sent,
        &[fixture!("gemini/client-function-result.json")],
        &[],
        &[
            ".event_type",
            ".call_id",
            ".name",
            ".is_error",
            ".result.output",
        ],
    );
    link.commands
        .send(Command::News {
            text: "Finished.".into(),
            speak: true,
            delegation: None,
        })
        .unwrap();
    strict(
        &server.message().await,
        &[fixture!("gemini/client-input-text.json")],
        &[],
        &[".event_type", ".content.type", ".content.text"],
    );
    let show = |silent, text: &str| Command::Show {
        jpeg: Some(vec![0xff, 0xd8]),
        text: text.into(),
        silent,
    };
    link.commands.send(show(false, "The screen.")).unwrap();
    let still = server.message().await;
    strict(
        &still,
        &[
            fixture!("gemini/client-input-text.json"),
            fixture!("gemini/client-input-image.json"),
        ],
        &[".content.resolution"],
        &[".event_type", ".content.type", ".content.data"],
    );
    assert_eq!(still["content"][0]["text"], "The screen.");
    assert_eq!(still["content"][1]["type"], "image");
    assert_eq!(still["content"][1]["resolution"], "ultra_high");
    // A result waits for its picture, which goes first and is not to be answered on its own.
    let call = Call {
        id: "c9".into(),
        name: "do".into(),
        args: json!({}),
    };
    link.commands
        .send(Command::Result {
            call,
            ok: true,
            text: "clicked".into(),
            shows: true,
        })
        .unwrap();
    link.commands.send(show(false, "After it.")).unwrap();
    let still = server.message().await;
    assert_eq!(
        (&still["mode"], &still["content"][0]["text"]),
        (&json!("silent"), &json!("After it."))
    );
    assert_eq!(server.message().await["call_id"], "c9");
    link.commands.send(show(true, "")).unwrap();
    let still = server.message().await;
    // Google's SDK (InputDeliveryMode); no document example.
    assert_eq!(still["mode"], "silent");
    assert_eq!(still["content"].as_array().unwrap().len(), 1);
    link.commands
        .send(Command::Picture(vec![0xff, 0xd8]))
        .unwrap();
    let picture = server.message().await;
    strict(
        &picture,
        &[],
        &[".event_type", ".mime_type", ".data"],
        &[".event_type", ".mime_type", ".data"],
    );
    assert_eq!(picture["event_type"], "input.video.append");

    // The server asks for a new connection: the same interaction, not a new one.
    server.say(fixture!("gemini/server-requires-reconnection.json"));
    assert!(matches!(server.next().await, Saw::Gone));
    assert!(matches!(server.next().await, Saw::Socket { .. }));
    assert_eq!(server.message().await["id"], "int_test");
    server.say(fixture!("gemini/server-connected.json"));
    // And a connection that is just gone.
    server.say.send(Say::Drop).unwrap();
    assert!(matches!(server.next().await, Saw::Gone));
    assert!(matches!(server.next().await, Saw::Socket { .. }));
    server.message().await;
    server.say(fixture!("gemini/server-connected.json"));

    link.commands.send(Command::End).unwrap();
    let complete = server.message().await;
    strict(
        &complete,
        &[fixture!("gemini/client-complete.json")],
        &[],
        &[".event_type"],
    );
    server.say(fixture!("gemini/server-completed.json"));
    // Each new connection says Ready again; the last usage counts come after.
    loop {
        match event(&mut link).await {
            Event::Ready | Event::Away(_) => {}
            Event::Cost(cost) => break assert!(cost > 0),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(link.done.await.unwrap(), Ok(()));
}

/// Its reports are totals for the session: adding them up stops at the daily limit far too early.
#[test]
fn gemini_live_usage_is_counted_once_also_across_a_reconnect() {
    let usage = |tokens: u64| {
        let usage = json!({"total_input_tokens": tokens});
        json!({"event_type": "usage_update", "usage": usage}).to_string()
    };
    let mut live = model("gemini-live-1", "ws://x");
    let cost = |live: &mut Box<dyn Protocol>, tokens| match live.decode(&usage(tokens)).pop() {
        Some(super::Decoded::Event(Event::Cost(cost))) => cost,
        other => panic!("{other:?}"),
    };
    // Audio input is $3 a million: 3000 nano-USD a token.
    assert_eq!(cost(&mut live, 100), 300_000);
    assert_eq!(cost(&mut live, 250), 750_000);
    assert!(live.resume() || live.create().is_some());
    assert_eq!(cost(&mut live, 250), 750_000);
    assert_eq!(cost(&mut live, 400), 1_200_000);
    // A new one counts from zero, on top of that.
    assert!(live.restart());
    assert_eq!(cost(&mut live, 100), 1_500_000);
}

/// After a loss Google goes on counting the old connection for a moment and refuses the new one.
#[tokio::test]
async fn a_refused_way_back_is_tried_again_and_then_a_new_conversation_begins() {
    let refusal = fixture!("gemini/server-error-invalid-argument.json");
    let (mut server, mut link) = gemini("gemini-live-1").await;
    server.say.send(Say::Drop).unwrap();
    assert!(matches!(server.next().await, Saw::Gone));
    assert!(matches!(event(&mut link).await, Event::Away(_)));
    // Said while there is no connection.
    let news = Command::News {
        text: "Finished".into(),
        speak: true,
        delegation: None,
    };
    link.commands.send(news).unwrap();
    let step = Command::Show {
        jpeg: None,
        text: "The screen after that step.".into(),
        silent: false,
    };
    link.commands.send(step).unwrap();
    for _ in 0..2 {
        assert!(matches!(server.next().await, Saw::Socket { .. }));
        assert_eq!(server.message().await["id"], "int_test");
        server.say(refusal);
        assert!(matches!(server.next().await, Saw::Gone));
        assert!(matches!(event(&mut link).await, Event::Away(_)));
    }
    // Refused twice: a new one, which is created first and is told what waited.
    assert_eq!(event(&mut link).await, Event::Anew);
    assert!(matches!(server.next().await, Saw::Post { .. }));
    assert!(matches!(server.next().await, Saw::Socket { .. }));
    server.message().await;
    server.say(fixture!("gemini/server-connected.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    assert!(server.message().await.to_string().contains("Finished"));
}

/// The same on Gemini 4 Live, which closes instead. One more try is enough.
#[tokio::test]
async fn gemini_4_live_comes_back_after_already_connected() {
    let mut server = Server::start(None).await;
    let mut link = open(model("gemini-4-live", &server.base));
    server.next().await;
    server.message().await;
    server.say(fixture!("gemini-bidi/server-setup-complete.json"));
    server.say(fixture!("gemini-bidi/server-resumption.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    sleep(Duration::from_millis(100)).await;
    server.say.send(Say::Drop).unwrap();
    assert!(matches!(server.next().await, Saw::Gone));
    for refused in [true, false] {
        assert!(matches!(server.next().await, Saw::Socket { .. }));
        let setup = server.message().await;
        assert_eq!(setup["setup"]["sessionResumption"]["handle"], "handle_1");
        assert!(matches!(event(&mut link).await, Event::Away(_)));
        if refused {
            let why = "already connected to an existing client";
            server.say.send(Say::Close(1008, why)).unwrap();
            assert!(matches!(server.next().await, Saw::Gone));
        } else {
            server.say(fixture!("gemini-bidi/server-setup-complete.json"));
        }
    }
    assert_eq!(event(&mut link).await, Event::Ready);
}

/// The Live API's own socket, from the documents' examples.
#[tokio::test]
async fn gemini_4_live_from_start_to_close() {
    let mut server = Server::start(None).await;
    let mut link = open(model("gemini-4-live", &server.base));
    let Saw::Socket { path, headers } = server.next().await else {
        panic!("no request before the socket");
    };
    assert_eq!(
        path,
        "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
    );
    assert!(headers.contains(&("x-goog-api-key".into(), KEY.into())));
    // Told before the server said it started: it has to wait.
    let news = Command::News {
        text: "Hello!".into(),
        speak: true,
        delegation: None,
    };
    link.commands.send(news).unwrap();
    let setup = server.message().await;
    strict(
        &setup,
        &[fixture!("gemini-bidi/client-setup.json")],
        // The API reference.
        &[
            ".setup.generationConfig.mediaResolution",
            ".setup.systemInstruction",
            ".setup.systemInstruction.parts",
            ".setup.systemInstruction.parts.text",
            ".setup.tools.functionDeclarations.parametersJsonSchema",
            ".setup.inputAudioTranscription",
            ".setup.outputAudioTranscription",
            ".setup.contextWindowCompression",
            ".setup.contextWindowCompression.slidingWindow",
            ".setup.sessionResumption",
        ],
        &[".setup.model", ".setup.tools.functionDeclarations.name"],
    );
    let setup = &setup["setup"];
    assert_eq!(setup["model"], "models/gemini-4-live");
    let config = &setup["generationConfig"];
    assert_eq!(config["thinkingConfig"]["thinkingLevel"], "MINIMAL");
    assert_eq!(config["mediaResolution"], "MEDIA_RESOLUTION_HIGH");
    assert_eq!(setup["sessionResumption"], json!({}));
    server.say(fixture!("gemini-bidi/server-setup-complete.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    let turn = server.message().await;
    assert_eq!(
        turn["clientContent"]["turns"][0]["parts"][0]["text"],
        "Hello!"
    );

    link.audio.send(vec![1; 320]).await.unwrap();
    let Saw::Message(audio) = server.next().await else {
        panic!("audio");
    };
    strict(
        &audio,
        &[fixture!("gemini-bidi/client-audio.json")],
        &[],
        &[".realtimeInput.audio.data", ".realtimeInput.audio.mimeType"],
    );

    // The document's "..." stands for the sound.
    let sound = fixture!("gemini-bidi/server-audio.json").replace("\"...\"", "\"AAA=\"");
    server.say(sound);
    assert_eq!(event(&mut link).await, Event::Audio(vec![0]));
    server.say(fixture!("gemini-bidi/server-interrupted.json"));
    assert_eq!(event(&mut link).await, Event::Interrupted);
    server.say(fixture!("gemini-bidi/server-turn-complete.json"));
    server.say(fixture!("gemini-bidi/server-transcript-user.json"));
    assert!(matches!(event(&mut link).await, Event::Heard(_)));
    server.say(fixture!("gemini-bidi/server-transcript-model.json"));
    assert!(matches!(event(&mut link).await, Event::Said(_)));
    server.say(fixture!("gemini-bidi/server-filler.json").replace("\"...\"", "\"AAA=\""));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
    server.say(fixture!("gemini-bidi/server-tool-call.json"));
    let Event::Call(call) = event(&mut link).await else {
        panic!("the call");
    };
    assert_eq!(
        (call.id.as_str(), call.args["destination"].as_str()),
        ("call_123", Some("Seattle"))
    );

    // A picture follows: the model is not to answer the response, but the picture.
    let answer = |call| Command::Result {
        call,
        ok: true,
        text: "done".into(),
        shows: true,
    };
    link.commands.send(answer(call.clone())).unwrap();
    let sent = server.message().await;
    strict(
        &sent,
        &[fixture!("gemini-bidi/client-tool-response.json")],
        &[
            ".toolResponse.functionResponses.name",
            ".toolResponse.functionResponses.scheduling",
        ],
        &[
            ".toolResponse.functionResponses.id",
            ".toolResponse.functionResponses.response.output",
        ],
    );
    assert_eq!(
        sent["toolResponse"]["functionResponses"][0]["scheduling"],
        "SILENT"
    );
    let show = |silent| Command::Show {
        jpeg: Some(vec![0xff, 0xd8]),
        text: "The screen.".into(),
        silent,
    };
    link.commands.send(show(false)).unwrap();
    let still = server.message().await;
    strict(
        &still,
        &[fixture!("gemini-bidi/client-turn.json")],
        &[],
        &[
            ".clientContent.turns.parts.inlineData.data",
            ".clientContent.turns.parts.text",
            ".clientContent.turnComplete",
        ],
    );
    // A silent one would cut the model off for nothing, so it goes as video, like a frame.
    for command in [show(true), Command::Picture(vec![0xff, 0xd8])] {
        link.commands.send(command).unwrap();
        strict(
            &server.message().await,
            &[fixture!("gemini-bidi/client-video.json")],
            &[],
            &[".realtimeInput.video.data", ".realtimeInput.video.mimeType"],
        );
    }
    // A call taken back gets no response.
    server.say(fixture!("gemini-bidi/server-tool-cancel.json"));
    server.say(fixture!("gemini-bidi/server-usage.json"));
    // 400 text, 600 audio in; 200 audio and 10 thought tokens out. Each report is one turn.
    assert_eq!(event(&mut link).await, Event::Cost(4_545_000));
    server.say(fixture!("gemini-bidi/server-usage.json"));
    assert_eq!(event(&mut link).await, Event::Cost(9_090_000));
    link.commands.send(answer(call)).unwrap();
    link.commands.send(Command::Picture(vec![1])).unwrap();
    assert!(server.message().await["realtimeInput"]["video"].is_object());

    // The turn that was due ends with something; the next, asked and empty, is lost.
    server.say(fixture!("gemini-bidi/server-answer.json").replace("\"...\"", "\"AAA=\""));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
    server.say(fixture!("gemini-bidi/server-transcript-user.json"));
    assert!(matches!(event(&mut link).await, Event::Heard(_)));
    server.say(fixture!("gemini-bidi/server-turn-complete.json"));
    assert_eq!(event(&mut link).await, Event::Lost);

    // No handle yet: the server's warning changes nothing.
    server.say(fixture!("gemini-bidi/server-go-away.json"));
    server.say(fixture!("gemini-bidi/server-resumption.json"));
    server.say(fixture!("gemini-bidi/server-go-away.json"));
    assert!(matches!(server.next().await, Saw::Gone));
    assert!(matches!(server.next().await, Saw::Socket { .. }));
    let setup = server.message().await;
    assert_eq!(setup["setup"]["sessionResumption"]["handle"], "handle_1");
    server.say(fixture!("gemini-bidi/server-setup-complete.json"));
    assert_eq!(event(&mut link).await, Event::Away(Failure::Closed));
    assert_eq!(event(&mut link).await, Event::Ready);

    // Ending is closing: nothing is waited for.
    let began = std::time::Instant::now();
    link.commands.send(Command::End).unwrap();
    assert!(matches!(server.next().await, Saw::Gone));
    link.done.await.unwrap().unwrap();
    assert!(began.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn gemini_duplex_takes_low_thinking_and_no_text_mid_session() {
    let (mut server, link) = gemini("gemini-live-duplex-1").await;
    assert!(!link.takes_news);
    link.commands
        .send(Command::News {
            text: "x".into(),
            speak: true,
            delegation: None,
        })
        .unwrap();
    link.commands.send(Command::End).unwrap();
    // The news was not sent: the close is the next thing.
    assert_eq!(server.message().await["event_type"], "interaction.complete");
    server.say(fixture!("gemini/server-completed.json"));
    assert_eq!(link.done.await.unwrap(), Ok(()));
    let body = model("gemini-live-duplex-1", "ws://x").create().unwrap().1;
    assert_eq!(body["generation_config"]["thinking_level"], "low");
}

/// MiniCPM-o 5.5: FC duplex over ModelBest's realtime socket.
async fn minicpm_live(screen: bool) -> (Server, Link) {
    let mut server = Server::start(None).await;
    let mut link = open(minicpm(screen, &server.base));
    let Saw::Socket { path, headers } = server.next().await else {
        panic!("the socket");
    };
    assert_eq!(path, "/v1/realtime");
    assert!(headers.contains(&("authorization".into(), format!("Bearer {KEY}"))));
    let init = server.message().await;
    strict(
        &init,
        &[fixture!("minicpm/client-session-init.json")],
        &[],
        &[
            ".type",
            ".payload.fc_duplex",
            ".payload.generate_audio",
            ".payload.system.segments",
            ".payload.system.segments.kind",
            ".payload.system.segments.text",
            ".payload.tools",
            ".payload.tools.type",
            ".payload.tools.function.name",
            ".payload.tools.function.description",
            ".payload.tools.function.parameters",
        ],
    );
    assert_eq!(init["payload"]["fc_duplex"], true);
    // Ours, look and stop.
    assert_eq!(init["payload"]["tools"].as_array().unwrap().len(), 3);
    server.say(fixture!("minicpm/server-session-created.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    (server, link)
}

/// The address, the key in a header and never in it, and the mode, fixed at the connection.
#[test]
fn minicpm_connects_in_one_mode_or_the_other() {
    let (url, _) = minicpm(false, "ws://x").socket();
    assert_eq!(url, "ws://x/v1/realtime?model=MiniCPM-o-5.5&mode=audio");
    let (url, _) = minicpm(true, "ws://x").socket();
    assert_eq!(url, "ws://x/v1/realtime?model=MiniCPM-o-5.5&mode=omni");
    let model = highdive_core::live::model("minicpm-o-5.5").unwrap();
    let (url, headers) = protocol(model, KEY.into(), setup(model), false, None).socket();
    assert_eq!(
        url,
        "wss://api.modelbest.ai/v1/realtime?model=MiniCPM-o-5.5&mode=audio"
    );
    assert_eq!(headers, vec![("authorization", format!("Bearer {KEY}"))]);
}

/// One Unit is one second of 16 kHz: 16,000 samples of float32 LE, base64, and nothing else in
/// the message.
#[test]
fn minicpm_sends_whole_units_of_16_000_samples() {
    use base64::Engine as _;
    let mut live = minicpm(false, "ws://x");
    for _ in 0..49 {
        assert!(live.audio(&vec![1; 320]).is_none());
    }
    let first = live
        .audio(&vec![1; 320])
        .expect("the fiftieth chunk fills the Unit");
    let first: Value = serde_json::from_str(&first).unwrap();
    strict(
        &first,
        &[fixture!("minicpm/client-input-append.json")],
        &[],
        &[".type", ".input_id", ".audio_base64"],
    );
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(first["audio_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(bytes.len(), 16_000 * 4, "float32, one second, no header");
    let sample = f32::from_le_bytes(bytes[..4].try_into().unwrap());
    assert!((sample - 1.0 / 32768.0).abs() < 1e-9);
    // The next Unit starts fresh, and its id goes on.
    for _ in 0..49 {
        assert!(live.audio(&vec![2; 320]).is_none());
    }
    let second = live.audio(&vec![2; 320]).expect("the next Unit");
    let second: Value = serde_json::from_str(&second).unwrap();
    assert_ne!(second["input_id"], first["input_id"]);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(second["audio_base64"].as_str().unwrap())
        .unwrap();
    let sample = f32::from_le_bytes(bytes[..4].try_into().unwrap());
    assert!((sample - 2.0 / 32768.0).abs() < 1e-9);
}

/// Omni needs exactly one frame per Unit: the first Unit waits for the first picture, the last
/// picture goes again when no newer one has come, a newer one replaces it, and what is held past
/// a second drops to the present rather than a backlog.
#[test]
fn minicpm_omni_sends_one_frame_per_unit_and_resends_the_last() {
    use base64::Engine as _;
    let mut live = minicpm(true, "ws://x");
    // No picture yet: the Unit waits, however full it is. The sound held is old: 150 chunks of
    // zero, then 120 of seven, and what goes must be the seven, not the zero.
    for _ in 0..150 {
        assert!(live.audio(&vec![0; 320]).is_none());
    }
    for _ in 0..120 {
        assert!(live.audio(&vec![7; 320]).is_none());
    }
    assert!(
        live.encode(&Command::Picture(vec![0xff, 0xd8, 0xfd]))
            .is_empty()
    );
    let first = live
        .audio(&vec![7; 320])
        .expect("the Unit goes with its frame");
    let first: Value = serde_json::from_str(&first).unwrap();
    strict(
        &first,
        &[
            fixture!("minicpm/client-input-append.json"),
            fixture!("minicpm/client-input-append.video.json"),
        ],
        &[],
        &[".type", ".input_id", ".audio_base64", ".video_frames"],
    );
    assert_eq!(first["video_frames"].as_array().unwrap().len(), 1);
    assert_eq!(first["video_frames"][0], "/9j9");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(first["audio_base64"].as_str().unwrap())
        .unwrap();
    let sample = f32::from_le_bytes(bytes[..4].try_into().unwrap());
    assert_eq!(
        sample,
        7.0 / 32768.0,
        "the held backlog was sent, not dropped"
    );
    // No newer picture: the last goes again.
    for _ in 0..49 {
        assert!(live.audio(&vec![7; 320]).is_none());
    }
    let again = live.audio(&vec![7; 320]).unwrap();
    let again: Value = serde_json::from_str(&again).unwrap();
    assert_eq!(again["video_frames"][0], "/9j9");
    // A newer picture replaces it.
    assert!(live.encode(&Command::Picture(vec![0x01])).is_empty());
    for _ in 0..49 {
        assert!(live.audio(&vec![7; 320]).is_none());
    }
    let newer = live.audio(&vec![7; 320]).unwrap();
    let newer: Value = serde_json::from_str(&newer).unwrap();
    assert_eq!(newer["video_frames"][0], "AQ==");
}

/// The whole way through: a Unit of sound, a call and its result, spoken words, thinking that is
/// never the answer, typed words, and the close.
#[tokio::test]
async fn minicpm_from_start_to_close() {
    use base64::Engine as _;
    let (mut server, mut link) = minicpm_live(false).await;
    // A whole Unit is 16,000 samples: 50 chunks of 20 ms, and nothing before the fiftieth.
    for _ in 0..50 {
        link.audio.send(vec![1; 320]).await.unwrap();
    }
    let Saw::Message(audio) = server.next().await else {
        panic!("the Unit");
    };
    assert_eq!(audio["type"], "input.append");
    assert!(
        audio.get("video_frames").is_none(),
        "audio mode carries no frame"
    );
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(audio["audio_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(bytes.len(), 16_000 * 4);

    // A call, assembled over begin, delta and done, answered with its result; the Unit that took
    // it acknowledges, and what follows still flows.
    server.say(fixture!("minicpm/server-unit-started.json"));
    server.say(fixture!("minicpm/server-tool-call-begin.json"));
    server.say(fixture!("minicpm/server-tool-call-delta.json"));
    server.say(fixture!("minicpm/server-tool-call-done.json"));
    let Event::Call(call) = event(&mut link).await else {
        panic!("the call");
    };
    assert_eq!(
        (call.id.as_str(), call.name.as_str()),
        ("tc_000002", "get_weather")
    );
    assert_eq!(call.args["city"], "Paris");
    link.commands.send(result("sunny", call)).unwrap();
    let sent = server.message().await;
    strict(
        &sent,
        &[fixture!("minicpm/client-tool-result.json")],
        &[],
        &[".type", ".tool_call_id", ".content"],
    );
    assert_eq!(
        (
            sent["type"].as_str(),
            sent["tool_call_id"].as_str(),
            sent["content"].as_str()
        ),
        (Some("input.tool_result"), Some("tc_000002"), Some("sunny"))
    );
    server.say(fixture!("minicpm/server-unit-committed.json"));

    // Spoken words: the sound, then the text.
    server.say(fixture!("minicpm/server-spoken-delta.json"));
    assert!(matches!(event(&mut link).await, Event::Audio(pcm) if pcm == vec![32767]));
    assert_eq!(event(&mut link).await, Event::Said("Hello".into()));
    server.say(fixture!("minicpm/server-spoken-end.json"));

    // Thinking is never the answer: what comes next is the next real words, sound and text. A
    // thought shown as words would come first and fail this.
    server.say(fixture!("minicpm/server-think-delta.json"));
    server.say(fixture!("minicpm/server-think-end.json"));
    server.say(fixture!("minicpm/server-non-spoken-end.json"));
    server.say(fixture!("minicpm/server-spoken-delta.json"));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
    assert_eq!(event(&mut link).await, Event::Said("Hello".into()));

    // Typed words travel as an external event, the documents' channel for injecting content.
    link.commands
        .send(Command::Show {
            jpeg: None,
            text: "open firefox".into(),
            silent: false,
        })
        .unwrap();
    let typed = server.message().await;
    strict(
        &typed,
        &[fixture!("minicpm/client-standalone-event.json")],
        &[],
        &[".type", ".event_id", ".content"],
    );
    assert_eq!(
        (typed["type"].as_str(), typed["content"].as_str()),
        (Some("input.standalone_event"), Some("open firefox"))
    );

    // Whatever is new or odd passes by.
    for other in [
        fixture!("minicpm/server-session-queue-done.json"),
        r#"{"type":"something.new","x":1}"#,
        "not json",
    ] {
        server.say(other);
    }

    link.commands.send(Command::End).unwrap();
    let close = server.message().await;
    strict(
        &close,
        &[fixture!("minicpm/client-session-close.json")],
        &[],
        &[".type"],
    );
    assert_eq!(close["type"], "session.close");
    server.say(fixture!("minicpm/server-session-closed.json"));
    assert_eq!(link.done.await.unwrap(), Ok(()));
}

/// The maker's error codes map onto our failures.
#[test]
fn minicpm_errors_map_onto_our_failures() {
    let mut live = minicpm(false, "ws://x");
    let mut why = |frame: &str| match live.decode(frame).pop() {
        Some(super::Decoded::Trouble(failed)) => failed.why,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        why(fixture!("minicpm/server-error-worker-busy.json")),
        Failure::Busy
    );
    assert_eq!(
        why(fixture!("minicpm/server-error-init-timeout.json")),
        Failure::Rejected
    );
    assert_eq!(
        why(fixture!("minicpm/server-error-input-mode.json")),
        Failure::Rejected
    );
}

/// A call the server could not parse is not answered, and never made a call of ours.
#[test]
fn minicpm_a_call_that_does_not_parse_is_not_answered() {
    let mut live = minicpm(false, "ws://x");
    live.decode(fixture!("minicpm/server-tool-call-begin.json"));
    live.decode(fixture!("minicpm/server-tool-call-delta.json"));
    assert!(
        live.decode(fixture!("minicpm/server-tool-call-done.error.json"))
            .is_empty()
    );
    // One that does parse is.
    live.decode(fixture!("minicpm/server-tool-call-begin.json"));
    live.decode(fixture!("minicpm/server-tool-call-delta.json"));
    match live
        .decode(fixture!("minicpm/server-tool-call-done.json"))
        .pop()
    {
        Some(super::Decoded::Event(Event::Call(call))) => {
            assert_eq!(
                (call.id.as_str(), call.name.as_str()),
                ("tc_000002", "get_weather")
            );
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn gpt_live_from_start_to_close() {
    let (mut server, mut link) = gpt().await;
    link.audio.send(vec![1; 320]).await.unwrap();
    let Saw::Message(audio) = server.next().await else {
        panic!("audio");
    };
    strict(
        &audio,
        &[fixture!("openai/client.session.input_audio.append.json")],
        &[],
        &[".type", ".audio"],
    );
    server.say(fixture!("openai/server.session.output_audio.delta.json"));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
    server.say(fixture!(
        "openai/server.session.input_transcript.delta.json"
    ));
    assert!(matches!(event(&mut link).await, Event::Heard(w) if w.starts_with("A table")));
    server.say(fixture!(
        "openai/server.session.output_transcript.delta.json"
    ));
    assert!(matches!(event(&mut link).await, Event::Said(_)));
    for other in [
        fixture!("openai/server.info.json"),
        fixture!("openai/server.session.commentary.appended.json"),
        fixture!("openai/server.session.delegation.video.delta.json"),
        r#"{"type":"session.brand_new","x":{"y":1}}"#,
    ] {
        server.say(other);
    }
    server.say(fixture!("openai/server.session.delegation.created.json"));
    let Event::Delegated(id) = event(&mut link).await else {
        panic!("delegated");
    };
    assert_eq!(id, "del_abc123");
    let news = |speak, delegation: &str| Command::News {
        text: "Done.".into(),
        speak,
        delegation: Some(delegation.into()),
    };
    link.commands.send(news(true, &id)).unwrap();
    let said = server.message().await;
    strict(
        &said,
        &[fixture!("openai/client.session.commentary.append.json")],
        &[],
        &[".type", ".delegation_id", ".content"],
    );
    assert_eq!(said["delegation_id"], "del_abc123");
    link.commands.send(news(false, "gone")).unwrap();
    let thought = server.message().await;
    strict(
        &thought,
        &[fixture!("openai/client.session.thinking.append.json")],
        &[],
        &[".type", ".content"],
    );
    assert_eq!(thought["delegation_id"], Value::Null);
    // At most 500 tokens in any script: about one for each of these characters, of three bytes.
    link.commands
        .send(Command::News {
            text: "屏".repeat(1000),
            speak: false,
            delegation: None,
        })
        .unwrap();
    let long = server.message().await;
    assert_eq!(long["content"], "屏".repeat(500));
    server.say(fixture!("openai/server.session.usage.updated.json"));
    // 32 seconds at $0.05 a minute.
    assert_eq!(event(&mut link).await, Event::Cost(26_666_666));

    server.say.send(Say::Drop).unwrap();
    assert!(matches!(server.next().await, Saw::Gone));
    assert!(matches!(server.next().await, Saw::Socket { .. }));
    let again = server.message().await;
    strict(
        &again,
        &[
            fixture!("openai/client.session.start.json"),
            fixture!("openai/client.session.start.with-history.json"),
        ],
        &[".session.store"],
        &[".session.input.content.text"],
    );
    assert!(again.to_string().contains("A table for two"));
    server.say(fixture!("openai/server.session.started.json"));

    link.commands.send(Command::End).unwrap();
    let close = server.message().await;
    strict(
        &close,
        &[fixture!("openai/client.session.close.json")],
        &[],
        &[".type"],
    );
    server.say(fixture!("openai/server.session.closed.json"));
    assert_eq!(link.done.await.unwrap(), Ok(()));
}

#[tokio::test]
async fn a_refusal_at_the_door_is_one_of_our_sentences() {
    for (status, code, why) in [
        (401, "invalid_api_key", Failure::Key),
        (402, "payment_required", Failure::Credit),
        (403, "unsupported_country_region_territory", Failure::Region),
        (404, "model_not_found", Failure::Model),
        (429, "rate_limit_exceeded", Failure::Limit),
        (429, "insufficient_quota", Failure::Credit),
        (503, "service_unavailable", Failure::Busy),
    ] {
        for id in ["gemini-live-1", "gpt-live-1.2", "minicpm-o-5.5"] {
            let server = Server::start(Some(Refuse(status, code))).await;
            let link = open(model(id, &server.base));
            assert_eq!(failed(link).await, why, "{id} {status} {code}");
        }
    }
    // No network: nobody listens there.
    for id in ["gemini-live-1", "gpt-live-1.2", "minicpm-o-5.5"] {
        let link = open(model(id, "ws://127.0.0.1:1"));
        assert_eq!(failed(link).await, Failure::Network);
    }
}

#[tokio::test]
async fn errors_and_closes_from_the_server_end_it_with_their_reason() {
    for (frame, why) in [
        (
            fixture!("gemini/server-error-authentication.json"),
            Failure::Key,
        ),
        (
            fixture!("gemini/server-error-model-not-found.json"),
            Failure::Model,
        ),
        (
            fixture!("gemini/server-error-too-many-requests.json"),
            Failure::Limit,
        ),
    ] {
        let (server, link) = gemini("gemini-live-1").await;
        server.say(frame);
        assert_eq!(failed(link).await, why, "{frame}");
    }
    let (server, link) = gpt().await;
    server.say.send(Say::Close(1008, "Quota exceeded")).unwrap();
    assert_eq!(failed(link).await, Failure::Limit);
    // One refused message does not end a running session.
    let (server, mut link) = gpt().await;
    server.say(fixture!("openai/server.error.json"));
    server.say(fixture!("openai/server.session.output_audio.delta.json"));
    assert!(matches!(event(&mut link).await, Event::Audio(_)));
}

/// What a session that fails ends with, all of it.
async fn ends_with(mut link: Link) -> Failed {
    while timeout(Duration::from_secs(20), link.events.recv())
        .await
        .expect("it ends")
        .is_some()
    {}
    link.done.await.unwrap().expect_err("a failure")
}

#[tokio::test]
async fn a_failure_tells_the_code_and_number_and_what_went_last_and_none_of_their_text() {
    // A limit at the door, as Google words it.
    for id in ["gemini-live-1", "gemini-4-live"] {
        let server = Server::start(Some(Refuse(429, "too_many_requests"))).await;
        let failed = ends_with(open(model(id, &server.base))).await;
        assert_eq!(
            failed.sentence("Google"),
            "Google's usage limit is reached. Try again later. (too_many_requests, HTTP 429)"
        );
    }
    // In a message, and in the words of a close frame.
    for say in [
        Say::Text(r#"{"error": {"code": "too_many_requests", "message": "Ann"}}"#.into()),
        Say::Close(1011, "too_many_requests: Ann"),
    ] {
        let mut server = Server::start(None).await;
        let link = open(model("gemini-4-live", &server.base));
        server.next().await;
        server.message().await;
        server.say.send(say).unwrap();
        let failed = ends_with(link).await;
        assert_eq!(failed.why, Failure::Limit);
        assert_eq!(failed.code, Some("too_many_requests"));
        assert!(!failed.sentence("Google").contains("Ann"), "{failed:?}");
    }
    // A refusal of what was sent, after some sound.
    let mut server = Server::start(None).await;
    let mut link = open(model("gemini-4-live", &server.base));
    server.next().await;
    server.message().await;
    server.say(fixture!("gemini-bidi/server-setup-complete.json"));
    assert_eq!(event(&mut link).await, Event::Ready);
    link.audio.send(vec![1; 320]).await.unwrap();
    server.next().await;
    server.say(r#"{"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": "Ann"}}"#);
    server.say.send(Say::Close(1007, "Ann said")).unwrap();
    let failed = ends_with(link).await;
    assert_eq!(
        (failed.why, failed.code, failed.number, failed.last),
        (
            Failure::Rejected,
            Some("invalid_argument"),
            Some(400),
            Some("audio")
        )
    );
}

#[tokio::test]
async fn a_socket_that_opens_and_says_nothing_is_given_up() {
    let mut server = Server::start(None).await;
    let link = open(model("gpt-live-1.2", &server.base));
    server.next().await;
    server.message().await;
    tokio::time::pause();
    assert_eq!(failed(link).await, Failure::Silent);
}

#[tokio::test]
async fn the_check_is_ready_or_says_why_and_leaves_no_session() {
    let mut server = Server::start(None).await;
    let check = tokio::spawn(super::socket::check(model("gpt-live-1.2", &server.base)));
    server.next().await;
    server.message().await;
    server.say(fixture!("openai/server.session.started.json"));
    assert_eq!(server.message().await["type"], "session.close");
    server.say(fixture!("openai/server.session.closed.json"));
    check.await.unwrap().unwrap();
    assert!(matches!(server.next().await, Saw::Gone));

    let server = Server::start(Some(Refuse(401, "invalid_api_key"))).await;
    let check = super::socket::check(model("gemini-live-1", &server.base));
    assert_eq!(check.await.map_err(|f| f.why), Err(Failure::Key));
}

#[tokio::test]
async fn an_uneven_line_loses_and_reorders_nothing() {
    let (server, mut link) = gpt().await;
    let say = server.say.clone();
    tokio::spawn(async move {
        for n in 0..60u64 {
            tokio::time::sleep(Duration::from_millis(n * 7919 % 23)).await;
            let delta = json!({"type": "session.input_transcript.delta", "delta": format!("{n} ")});
            say.send(Say::Text(delta.to_string())).unwrap();
        }
    });
    for n in 0..60 {
        assert_eq!(event(&mut link).await, Event::Heard(format!("{n} ")));
    }
}

/// A line to `server` that takes `rate` bytes a second from us, and nothing while `stalled`. What
/// it cannot take yet waits in the buffers on the way, as on a slow line.
async fn slow_line(server: std::net::SocketAddr, rate: u64, stalled: Arc<AtomicBool>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (client, _) = listener.accept().await.unwrap();
        let server = tokio::net::TcpStream::connect(server).await.unwrap();
        let (mut from, mut back) = client.into_split();
        let (mut answers, mut to) = server.into_split();
        tokio::spawn(async move { tokio::io::copy(&mut answers, &mut back).await });
        let mut part = [0; 4096];
        // By the clock, and what a late timer cost is made up: Windows wakes every 16 ms at best.
        let mut free = Instant::now();
        loop {
            while stalled.load(Ordering::Relaxed) {
                sleep(Duration::from_millis(20)).await;
            }
            let Ok(n @ 1..) = from.read(&mut part).await else {
                return;
            };
            let late = Instant::now() - Duration::from_millis(50);
            free = free.max(late) + Duration::from_micros(n as u64 * 1_000_000 / rate);
            tokio::time::sleep_until(free).await;
            if to.write_all(&part[..n]).await.is_err() {
                return;
            }
        }
    });
    base
}

/// A screen with enough on it to make a JPEG as large as a real one.
pub(super) fn busy_screen() -> Vec<u8> {
    let (width, height) = (1600, 900);
    let mut seed = 1u32;
    let bgr: Vec<u8> = (0..width * height * 3)
        .map(|n| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if n / (width * 3) % 12 == 0 {
                (seed >> 24) as u8
            } else {
                200
            }
        })
        .collect();
    highdive_desktop::capture::bgr_to_jpeg(width, height, &bgr).unwrap()
}

/// A connection to an imitation of Gemini 4 Live over such a line, past the setup message.
async fn gemini_4_over_a_line(
    rate: u64,
) -> (
    Link,
    mpsc::UnboundedReceiver<Saw>,
    mpsc::UnboundedSender<Say>,
    Arc<AtomicBool>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (saw, mut seen) = mpsc::unbounded_channel();
    let (say, mut told) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        talk(stream, &saw, &mut told).await;
    });
    let stalled = Arc::new(AtomicBool::new(false));
    let base = slow_line(address, rate, stalled.clone()).await;
    let model = highdive_core::live::model("gemini-4-live").unwrap();
    let setup = setup(model);
    let link = open(protocol(model, KEY.into(), setup, false, Some(&base)));
    while !matches!(seen.recv().await.unwrap(), Saw::Message(_)) {}
    (link, seen, say, stalled)
}

#[tokio::test]
async fn one_picture_waits_the_newest_and_an_answer_stays_behind_its_own() {
    let (mut link, mut seen, say, _) = gemini_4_over_a_line(200_000).await;
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();
    assert_eq!(link.events.recv().await, Some(Event::Ready));
    // Each is told apart by its size.
    let picture = |kb: usize| Command::Picture(vec![0; kb * 1000]);
    let call = Call {
        id: "1".into(),
        name: "look".into(),
        args: json!({}),
    };
    for command in [picture(90), picture(60), picture(30)] {
        link.commands.send(command).unwrap();
    }
    let mut got = Vec::new();
    while got.len() < 4 {
        let next = timeout(Duration::from_secs(10), seen.recv()).await;
        let Saw::Message(message) = next.expect("a message").unwrap() else {
            panic!("the connection was lost");
        };
        match message["realtimeInput"]["video"]["data"].as_str() {
            Some(video) => got.push(video.len() * 3 / 4 / 1000),
            None => got.push(0),
        }
        if got.len() == 2 {
            // The first of the two is on its way, the second waits and the answer is about it.
            link.commands.send(picture(15)).unwrap();
            link.commands.send(picture(12)).unwrap();
            let result = Command::Result {
                call: call.clone(),
                ok: true,
                text: "sent".into(),
                shows: false,
            };
            link.commands.send(result).unwrap();
        }
    }
    assert_eq!(got, [90, 30, 12, 0]);
}

#[tokio::test]
async fn a_line_that_takes_nothing_for_a_while_is_slow_not_lost() {
    let (mut link, mut seen, say, stalled) = gemini_4_over_a_line(50_000_000).await;
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();
    assert_eq!(link.events.recv().await, Some(Event::Ready));
    stalled.store(true, Ordering::Relaxed);
    // More than the buffers on the way hold, so that the send itself has to wait.
    let jpeg = Some(vec![0; 12_000_000]);
    let show = Command::Show {
        jpeg,
        text: "Now.".into(),
        silent: false,
    };
    link.commands.send(show).unwrap();
    // Longer than one send was ever given.
    sleep(Duration::from_secs(7)).await;
    stalled.store(false, Ordering::Relaxed);
    let next = timeout(Duration::from_secs(20), seen.recv()).await;
    let Saw::Message(message) = next.expect("the picture").unwrap() else {
        panic!("the connection was given up");
    };
    assert_eq!(
        message["clientContent"]["turns"][0]["parts"][1]["text"],
        "Now."
    );
}

#[tokio::test]
async fn on_a_slow_line_the_voice_still_arrives_in_time_while_the_screen_is_shared() {
    let screen = busy_screen();
    assert!(
        (350_000..700_000).contains(&screen.len()),
        "{}",
        screen.len()
    );
    // About what the line of the report sends.
    let (link, mut seen, say, _) = gemini_4_over_a_line(100_000).await;
    let model = highdive_core::live::model("gemini-4-live").unwrap();
    let (_dir, daemon, _) = daemon_showing(screen);
    let (mic, heard) = mpsc::channel(64);
    let session = Session {
        model,
        screen: true,
        daemon,
        mic: heard,
        hears: true,
        typed: mpsc::unbounded_channel().1,
        talk: Arc::default(),
        speaker: Box::new(Fake::default()),
        aloud: true,
        level: Box::new(|_| {}),
        charge: Box::new(|_| Ok(())),
        status: Box::new(|_, _, _| {}),
        words: Box::new(|_, _| {}),
        phrases: Phrases::english(),
    };
    let session = tokio::spawn(session.run(link));
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();

    // 20 ms of sound every 20 ms, each chunk numbered in its first sample.
    let began = Instant::now();
    let speaking = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        let mut sent = Vec::new();
        for n in 0..500 {
            tick.tick().await;
            let mut chunk = vec![0.; 320];
            chunk[0] = (n as f32 + 1.5) / 32767.;
            sent.push(Instant::now());
            mic.send(Ok(chunk)).await.unwrap();
        }
        (mic, sent)
    });
    let mut arrived = Vec::new();
    let mut pictures = Vec::new();
    while arrived.len() < 500 {
        let next = timeout(Duration::from_secs(30), seen.recv()).await;
        let Saw::Message(message) = next.expect("the sound arrives").unwrap() else {
            panic!("the connection was lost");
        };
        let input = &message["realtimeInput"];
        if let Some(audio) = input["audio"]["data"].as_str() {
            let first = super::pcm_from(audio)[0];
            arrived.push((first as usize - 1, Instant::now()));
        } else if let Some(video) = input["video"]["data"].as_str() {
            pictures.push(video.len());
        }
    }
    let (mic, sent) = speaking.await.unwrap();
    let late: Vec<Duration> = arrived.iter().map(|&(n, at)| at - sent[n]).collect();
    let worst = late.iter().max().unwrap();
    println!(
        "worst {worst:?} after {:?}, pictures {pictures:?}",
        began.elapsed()
    );
    assert!(
        *worst < Duration::from_millis(2000),
        "the voice was held up {worst:?}; pictures {pictures:?}"
    );
    // Once the line is measured, the sound waits for a small picture at most.
    assert!(
        late[250..].iter().max().unwrap() < &Duration::from_millis(1300),
        "{:?}",
        late[250..].iter().max()
    );
    assert!(pictures.len() >= 3, "{pictures:?}");
    assert!(pictures.iter().all(|&len| len < 150_000), "{pictures:?}");
    drop(mic);
    session.abort();
}
