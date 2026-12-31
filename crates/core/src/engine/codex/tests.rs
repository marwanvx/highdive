// Its stand-in programs are shell scripts.
#[cfg(unix)]
mod installed;

use super::*;
use crate::action::{Action, Control, Effect, Executor, Target};
use tokio::{
    io::{DuplexStream, duplex},
    task::JoinHandle,
};

const HANDSHAKE: &str = include_str!("transcripts/handshake.jsonl");

type Fake = Codex<DuplexStream, DuplexStream>;

fn subset(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => w
            .iter()
            // A wanted null means the key must not be sent.
            .all(|(k, v)| g.get(k).map_or(v.is_null(), |x| subset(v, x))),
        (Value::Array(w), Value::Array(g)) => {
            w.len() == g.len() && w.iter().zip(g).all(|(a, b)| subset(a, b))
        }
        _ => want == got,
    }
}

/// Replays a recorded transcript: `in` lines must match what the client sends, in order,
/// `out` lines are what app-server sends. The client sending anything else fails the test.
fn fake_server(transcript: String) -> (Fake, JoinHandle<()>) {
    let (client_tx, server_rx) = duplex(1 << 20);
    let (server_tx, client_rx) = duplex(1 << 20);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_rx).lines();
        let mut tx = server_tx;
        for (n, step) in transcript.lines().filter(|l| !l.is_empty()).enumerate() {
            let step: Value = serde_json::from_str(step).unwrap();
            if let Some(want) = step.get("in") {
                let got = lines
                    .next_line()
                    .await
                    .unwrap()
                    .unwrap_or_else(|| panic!("step {n}: client closed, wanted {want}"));
                let got: Value = serde_json::from_str(&got).unwrap();
                assert!(
                    subset(want, &got),
                    "step {n}: wanted {want}, client sent {got}"
                );
            } else {
                tx.write_all(format!("{}\n", step["out"]).as_bytes())
                    .await
                    .unwrap();
            }
        }
        assert_eq!(
            lines.next_line().await.unwrap(),
            None,
            "client sent a line after the transcript"
        );
    });
    (Codex::connect(client_rx, client_tx, None), server)
}

fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "scroll".into(),
        description: "Scroll the focused window.".into(),
        input_schema: json!({"type": "object"}),
    }]
}

async fn session(transcript: &str) -> (Fake, JoinHandle<()>) {
    let (mut codex, server) = fake_server(format!("{HANDSHAKE}{transcript}"));
    let models = codex.handshake().await.unwrap();
    codex
        .open_thread(&models, &tools(), "You operate a computer.", None)
        .await
        .unwrap();
    (codex, server)
}

#[tokio::test]
async fn a_recording_is_the_one_turn_input_beside_the_screen_only_for_a_model_that_hears() {
    let (codex, server) = session("").await;
    assert!(!codex.hears());
    drop(codex);
    server.await.unwrap();

    let said = crate::recording::Recording::from_pcm(&[7; 160]).unwrap();
    let hearing = HANDSHAKE.replace(r#"["text","image"]"#, r#"["text","image","audio"]"#);
    // The server fails on any line not listed, so this is the only request and it runs the tool.
    let turn = [
        json!({"in": {"method": "turn/start", "params": {"input": [
            {"type": "image", "url": "data:image/png;base64,cG5n"},
            {"type": "text", "text": "listen"},
            {"type": "audio", "url": said.data_url()},
        ]}}}),
        json!({"out": {"id": 5, "result": {"turn": {"id": "t1"}}}}),
        json!({"out": {"id": "c1", "method": "item/tool/call", "params": {"threadId": "th1",
            "turnId": "t1", "tool": "scroll", "arguments": {"direction": "down"}}}}),
        json!({"in": {"id": "c1", "result": {"success": true}}}),
        json!({"out": {"method": "turn/completed", "params": {"threadId": "th1",
            "turn": {"id": "t1", "status": "completed"}}}}),
    ]
    .map(|step| step.to_string())
    .join("\n");
    let (mut codex, server) = fake_server(format!("{hearing}{turn}"));
    let models = codex.handshake().await.unwrap();
    codex
        .open_thread(&models, &tools(), "You operate a computer.", None)
        .await
        .unwrap();
    assert!(codex.hears());
    codex.hear(vec![said]);
    let mut host = Host::new();
    let frame = Image {
        mime: "image/png",
        bytes: b"png".to_vec(),
    };
    codex.run("listen", Some(&frame), &mut host).await.unwrap();
    assert_eq!(host.calls, ["scroll"]);
    drop(codex);
    server.await.unwrap();
}

/// Stands in for the registry: the one scroll the task allows passes, anything else is denied.
struct Host {
    executor: Executor,
    calls: Vec<String>,
    phases: Vec<crate::task::Phase>,
}

impl Host {
    fn new() -> Self {
        Self {
            executor: Executor::new(Target::Focused, Effect::Control(Control::VolumeDown)),
            calls: Vec::new(),
            phases: Vec::new(),
        }
    }
}

impl ToolHost for Host {
    fn progress(&mut self, phase: crate::task::Phase) {
        self.phases.push(phase);
    }
    async fn call(&mut self, name: &str, args: Value) -> super::super::ToolOutput {
        self.calls.push(name.into());
        let control = if args["direction"] == "down" {
            Control::VolumeDown
        } else {
            Control::VolumeUp
        };
        let action = Action {
            target: Target::Focused,
            effect: Effect::Control(control),
        };
        match self.executor.execute(action, |_| ()) {
            Ok(()) => super::super::ToolOutput {
                ok: true,
                text: "scrolled".into(),
                image: Some(Image {
                    mime: "image/png",
                    bytes: b"png".to_vec(),
                }),
            },
            Err(_) => super::super::ToolOutput {
                ok: false,
                text: "blocked by action safety".into(),
                image: None,
            },
        }
    }
}

fn frame() -> Image {
    Image {
        mime: "image/png",
        bytes: b"png".to_vec(),
    }
}

#[tokio::test]
async fn frame_is_attached_as_image_input() {
    let (mut codex, server) = session(include_str!("transcripts/image_reply.jsonl")).await;
    let reply = codex
        .run("scroll down", Some(&frame()), &mut Host::new())
        .await
        .unwrap();
    assert_eq!(reply, "Scrolled.");
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn thread_registers_only_the_catalogue_and_is_reused() {
    let (mut codex, server) = session(include_str!("transcripts/two_turns.jsonl")).await;
    let mut host = Host::new();
    assert_eq!(
        codex
            .run("scroll down", Some(&frame()), &mut host)
            .await
            .unwrap(),
        "one"
    );
    // The tier is read per turn: the warm thread is kept and the next turn thinks harder.
    codex.set_thinking(crate::Thinking::High);
    assert_eq!(codex.run("again", None, &mut host).await.unwrap(), "two");
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn known_calls_use_the_executor_and_unknown_ones_never_reach_the_host() {
    let (mut codex, server) = session(include_str!("transcripts/tools.jsonl")).await;
    let mut host = Host::new();
    codex
        .run("scroll down", Some(&frame()), &mut host)
        .await
        .unwrap();
    assert_eq!(host.calls, ["scroll", "scroll"]);
    use crate::task::Phase::*;
    let (replies, phases): (Vec<_>, Vec<_>) = std::mem::take(&mut host.phases)
        .into_iter()
        .partition(|p| matches!(p, Reply(_)));
    let tokens = |p: &crate::task::Phase| match p {
        Reply(r) => (r.input, r.cached, r.output, r.thinking),
        _ => unreachable!(),
    };
    // The first reply reported its tokens; the rest of the turn never did, so they stay unknown.
    assert_eq!(
        replies.iter().map(tokens).collect::<Vec<_>>(),
        [
            (Some(1000), Some(800), Some(50), Some(20)),
            (None, None, None, None)
        ]
    );
    assert!(
        matches!(replies[0], Reply(r) if r.first_ms.is_some() && r.end_ms.is_some()),
        "{replies:?}"
    );
    assert_eq!(
        phases,
        [
            FirstInbound,
            CallbackReceived,
            ResponseFlushed,
            FirstInbound,
            CallbackReceived,
            ResponseFlushed,
            FirstInbound,
            CallbackReceived,
            UnknownTool,
            ResponseFlushed,
            FirstInbound,
            CallbackReceived,
            InvalidToolArguments,
            ResponseFlushed,
            FirstInbound,
        ]
    );
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn the_last_reply_is_counted_before_the_finished_turn_is_interrupted() {
    struct Finishing(Host);
    impl ToolHost for Finishing {
        fn progress(&mut self, phase: crate::task::Phase) {
            self.0.progress(phase);
        }
        fn finished(&self) -> bool {
            !self.0.calls.is_empty()
        }
        async fn call(&mut self, name: &str, args: Value) -> super::super::ToolOutput {
            self.0.call(name, args).await
        }
    }
    let lines = [
        json!({"in": {"id": 5, "method": "turn/start"}}),
        json!({"out": {"id": 5, "result": {"turn": {"id": "t1"}}}}),
        json!({"out": {"id": "c1", "method": "item/tool/call", "params": {"threadId": "th1", "turnId": "t1", "tool": "scroll", "arguments": {"direction": "down"}}}}),
        json!({"in": {"id": "c1"}}),
        json!({"out": {"method": "thread/tokenUsage/updated", "params": {"threadId": "th1", "turnId": "t1", "tokenUsage": {"last": {"inputTokens": 7}}}}}),
        json!({"in": {"id": 6, "method": "turn/interrupt"}}),
        json!({"out": {"id": 6, "result": {}}}),
    ];
    let (mut codex, server) = session(&lines.map(|l| l.to_string()).join("\n")).await;
    let mut host = Finishing(Host::new());
    codex.run("scroll down", None, &mut host).await.unwrap();
    let counted = host.0.phases.iter().any(
        |p| matches!(p, crate::task::Phase::Reply(r) if r.input == Some(7) && r.output.is_none()),
    );
    assert!(counted, "{:?}", host.0.phases);
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn revoking_sharing_during_a_codex_tool_does_not_send_its_result() {
    struct RevokingHost(bool);

    impl ToolHost for RevokingHost {
        fn sharing_allowed(&self) -> bool {
            self.0
        }

        async fn call(&mut self, _: &str, _: Value) -> super::super::ToolOutput {
            self.0 = false;
            super::super::ToolOutput {
                ok: true,
                text: "fixture data".into(),
                image: Some(frame()),
            }
        }
    }

    let mut transcript = include_str!("transcripts/tools.jsonl")
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join("\n");
    transcript.push_str(
        r#"
{"in":{"id":6,"method":"turn/interrupt","params":{"threadId":"th1","turnId":"t1"}}}
{"out":{"id":6,"result":{}}}
"#,
    );
    let (mut codex, server) = session(&transcript).await;
    assert!(matches!(
        codex
            .run("scroll down", Some(&frame()), &mut RevokingHost(true))
            .await,
        Err(EngineError::SharingChanged)
    ));
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn plan_usage_reports_the_windows_the_app_server_exposes() {
    let (mut codex, server) = session(include_str!("transcripts/rate_limits.jsonl")).await;
    let usage = codex.plan_usage().await.unwrap();
    assert_eq!(usage.plan.as_deref(), Some("plus"));
    assert_eq!(
        usage.windows,
        [
            UsageWindow {
                used_percent: 42,
                minutes: Some(300),
                resets_at: Some(1_781_000_000)
            },
            UsageWindow {
                used_percent: 7,
                minutes: Some(10_080),
                resets_at: None
            }
        ]
    );
    // A plan that reports nothing is an empty answer, not an error.
    let none = codex.plan_usage().await.unwrap();
    assert_eq!((none.plan, none.windows.len()), (None, 0));
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn a_cli_that_rejects_the_direct_tools_setting_gets_a_thread_without_it() {
    // The handshake recording ends with its own thread/start, which this one replaces.
    let before: Vec<_> = HANDSHAKE.lines().take(7).collect();
    let rejected = concat!(
        r#"{"in":{"id":4,"method":"thread/start","params":{"config":{"features.code_mode.direct_only_tool_namespaces":["functions"]}}}}"#,
        "\n",
        r#"{"out":{"id":4,"error":{"code":-32600,"message":"invalid type: map, expected a boolean in `features.code_mode`"}}}"#,
        "\n",
        r#"{"in":{"id":5,"method":"thread/start","params":{"sandbox":"read-only","config":{"web_search":"disabled","features.code_mode.direct_only_tool_namespaces":null,"features.goals":null,"agents.enabled":null,"agents.interrupt_message":null}}}}"#,
        "\n",
        r#"{"out":{"id":5,"result":{"thread":{"id":"th2"}}}}"#,
        "\n",
    );
    let (mut codex, server) = fake_server(format!("{}\n{rejected}", before.join("\n")));
    let models = codex.handshake().await.unwrap();
    codex
        .open_thread(&models, &tools(), "You operate a computer.", None)
        .await
        .unwrap();
    assert_eq!(codex.thread, "th2");
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn shell_approval_is_refused_and_cancels_the_turn() {
    let (mut codex, server) = session(include_str!("transcripts/approval.jsonl")).await;
    let err = codex
        .run("scroll down", Some(&frame()), &mut Host::new())
        .await
        .unwrap_err();
    assert!(
        matches!(err, EngineError::Forbidden(m) if m == "item/commandExecution/requestApproval")
    );
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn items_that_run_commands_edit_files_or_browse_cancel_the_turn() {
    for item in [
        "commandExecution",
        "fileChange",
        "mcpToolCall",
        "webSearch",
        "collabAgentToolCall",
    ] {
        let transcript = include_str!("transcripts/forbidden_item.jsonl").replace("__ITEM__", item);
        for method in ["item/started", "item/completed"] {
            let (mut codex, server) = session(&transcript.replace("item/started", method)).await;
            let err = codex
                .run("scroll down", Some(&frame()), &mut Host::new())
                .await
                .unwrap_err();
            assert!(
                matches!(err, EngineError::Forbidden(m) if m == item),
                "{item}"
            );
            drop(codex);
            server.await.unwrap();
        }
    }
}

#[tokio::test]
async fn mcp_startup_during_handshake_is_forbidden() {
    let (mut codex, server) = fake_server(format!(
        "{}\n{}",
        HANDSHAKE.lines().next().unwrap(),
        r#"{"out":{"method":"mcpServer/startupStatus/updated","params":{"status":"starting"}}}"#
    ));
    assert!(matches!(
        codex.handshake().await,
        Err(EngineError::Forbidden(_))
    ));
    drop(codex);
    server.await.unwrap();
}

struct Waiting(crate::supervisor::Supervisor);

impl ToolHost for Waiting {
    async fn call(&mut self, _: &str, _: Value) -> super::super::ToolOutput {
        unreachable!("the model never answers")
    }

    async fn stopped(&self) {
        self.0.stopped().await
    }
}

#[tokio::test]
async fn stop_ends_a_turn_the_model_never_answers_and_the_thread_stays_usable() {
    let (mut codex, server) = session(include_str!("transcripts/hung_turn.jsonl")).await;
    let supervisor = crate::supervisor::Supervisor::default();
    let mut host = Waiting(supervisor.clone());
    let stop = supervisor.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        stop.stop();
    });
    let started = std::time::Instant::now();
    assert_eq!(codex.run("scroll down", None, &mut host).await.unwrap(), "");
    assert!(
        started.elapsed() < Duration::from_millis(200),
        "{:?}",
        started.elapsed()
    );
    // The interrupted turn's late "completed" is not the next turn's.
    struct Plain;
    impl ToolHost for Plain {
        async fn call(&mut self, _: &str, _: Value) -> super::super::ToolOutput {
            unreachable!()
        }
    }
    assert_eq!(codex.run("again", None, &mut Plain).await.unwrap(), "two");
    drop(codex);
    server.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_silent_model_is_asked_once_more_and_then_given_up_on() {
    #[derive(Default)]
    struct Plain(Vec<crate::task::Phase>);
    impl ToolHost for Plain {
        fn progress(&mut self, phase: crate::task::Phase) {
            self.0.push(phase);
        }
        async fn call(&mut self, _: &str, _: Value) -> super::super::ToolOutput {
            unreachable!()
        }
    }
    let (mut codex, server) = session(include_str!("transcripts/silent_turn.jsonl")).await;
    let mut host = Plain::default();
    let reply = codex.run("scroll down", None, &mut host).await;
    assert_eq!(reply.unwrap(), "two", "the second try answered");
    assert!(
        host.0.contains(&crate::task::Phase::NoAnswer),
        "{:?}",
        host.0
    );
    let error = codex
        .run("scroll down", None, &mut Plain::default())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("did not answer"), "{error}");
    drop(codex);
    server.await.unwrap();
}

#[tokio::test]
async fn signed_out_codex_sends_nothing_further() {
    let signed_out = HANDSHAKE
        .lines()
        .take(5)
        .collect::<Vec<_>>()
        .join("\n")
        .replace(
            r#"{"type":"chatgpt","email":null,"planType":"plus"}"#,
            "null",
        );
    let (mut codex, server) = fake_server(signed_out);
    assert!(matches!(
        codex.handshake().await,
        Err(EngineError::NotSignedIn)
    ));
    drop(codex);
    server.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_codex_started_ahead_opens_no_thread_until_the_request_and_is_the_one_it_uses() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("codex");
    let heard = dir.path().join("heard");
    let body = r#"#!/bin/sh
case "$*" in
*"mcp list"*) echo '[]' ;;
*"debug models"*) exit 1 ;;
*)
    n=0
    while read -r line; do
        printf '%s\n' "$line" >> 'HEARD'
        case "$line" in
        *'"initialize"'*) echo '{"id":1,"result":{}}' ;;
        *'"account/read"'*) echo '{"id":2,"result":{"account":{"type":"chatgpt"}}}' ;;
        *'"model/list"'*) echo '{"id":3,"result":{"data":[{"id":"m","isDefault":true}]}}' ;;
        *'"thread/start"'*) echo '{"id":4,"result":{"thread":{"id":"t"}}}' ;;
        esac
    done ;;
esac
"#;
    std::fs::write(&fake, body.replace("HEARD", &heard.display().to_string())).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let sent = || std::fs::read_to_string(&heard).unwrap();
    let consent = Consent::granted(Some(fake.clone()), None);
    let ahead = Codex::ahead(consent.clone()).await.unwrap();
    assert!(!sent().contains("thread/start"), "{}", sent());
    assert!(ahead.fits(&consent));
    assert!(!ahead.fits(&Consent::granted(Some(fake), Some("other".into()))));
    let codex = ahead
        .open(&tools(), "my instructions", crate::Thinking::Low)
        .await
        .unwrap();
    assert_eq!(codex.thread, "t");
    // One app-server: it was initialized once.
    assert_eq!(sent().matches(r#""initialize""#).count(), 1);
    assert!(sent().contains("my instructions"));
}

/// Live smoke on the user's Codex: `model/list`, then an ephemeral thread (no model request)
/// that must not start any of the user's MCP servers.
#[tokio::test]
#[ignore = "needs the user's signed-in Codex"]
async fn live_model_list() {
    if std::env::var("HIGHDIVE_LIVE_CODEX").as_deref() != Ok("1") {
        return;
    }
    let mut codex = Codex::launch(&Consent::granted(None, None)).await.unwrap();
    let models = codex.handshake().await.unwrap();
    assert!(!models.is_empty());
    codex
        .open_thread(&models, &tools(), "test", None)
        .await
        .unwrap();
    let quiet = Duration::from_secs(6);
    while let Ok(msg) = timeout(quiet, codex.read()).await {
        msg.unwrap();
    }
}

#[test]
fn latency_preference_requires_visible_image_model_and_low_effort() {
    let model = json!({
        "id": PREFERRED_MODEL, "inputModalities":["image"],
        "supportedReasoningEfforts":[{"reasoningEffort":"low"}]
    });
    let offered = |m| offers_low_vision(&[m], PREFERRED_MODEL);
    assert!(offered(model.clone()));
    for (field, value) in [
        ("hidden", json!(true)),
        ("id", json!("other")),
        ("inputModalities", json!(["text"])),
        (
            "supportedReasoningEfforts",
            json!([{"reasoningEffort":"medium"}]),
        ),
    ] {
        let mut unavailable = model.clone();
        unavailable[field] = value;
        assert!(!offered(unavailable), "{field}");
    }
}

#[test]
fn the_users_pick_wins_while_codex_offers_it() {
    let models = [
        json!({"id": "gpt-6-luna", "inputModalities": ["text", "image"]}),
        json!({"id": "gpt-6.2-sol", "inputModalities": ["text", "image"], "isDefault": true}),
        json!({"id": "text-only", "inputModalities": ["text"]}),
        json!({"id": "secret", "hidden": true}),
    ];
    assert_eq!(super::pick(&models, Some("gpt-6-luna")), Some("gpt-6-luna"));
    assert_eq!(
        super::pick(&models, None),
        Some("gpt-6.2-sol"),
        "Codex's default"
    );
    for unusable in ["text-only", "secret", "retired-model"] {
        assert_eq!(
            super::pick(&models, Some(unusable)),
            Some("gpt-6.2-sol"),
            "{unusable}"
        );
    }
    assert_eq!(
        super::pick(&models[..1], None),
        Some("gpt-6-luna"),
        "the only usable one"
    );
    assert_eq!(super::pick(&models[2..], None), None);
}

#[test]
fn only_models_listed_with_audio_hear() {
    let models = [
        json!({"id": "hears", "inputModalities": ["text", "image", "audio"]}),
        json!({"id": "sees", "inputModalities": ["text", "image"]}),
        json!({"id": "unsaid"}),
    ];
    assert_eq!(audio(&models).collect::<Vec<_>>(), ["hears"]);
}
