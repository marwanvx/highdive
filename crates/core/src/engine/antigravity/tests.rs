use super::*;
use crate::{
    engine::transcript::{Host, frame, replay},
    recording::Recording,
};
use tokio::{io::DuplexStream, sync::oneshot, task::JoinHandle};

type Fake = Antigravity<DuplexStream, DuplexStream>;

/// The shared host, with what the user and the task do around the calls.
#[derive(Default)]
struct Scripted {
    host: Option<Host>,
    /// The task ends with the first call.
    ends: bool,
    adds: Option<String>,
    /// Stop is pressed.
    stop: bool,
    said: Vec<String>,
}

impl Scripted {
    fn host(&mut self) -> &mut Host {
        self.host.get_or_insert_with(Host::new)
    }

    fn calls(&self) -> usize {
        self.host.as_ref().map_or(0, |h| h.calls.len())
    }

    fn replies(&mut self) -> Vec<Reply> {
        let phases = self.host().phases.iter();
        let replies = phases.filter_map(|phase| match phase {
            Phase::Reply(reply) => Some(*reply),
            _ => None,
        });
        replies.collect()
    }
}

impl ToolHost for Scripted {
    async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
        self.host().call(name, args).await
    }
    fn progress(&mut self, phase: Phase) {
        self.host().phases.push(phase);
    }
    fn finished(&self) -> bool {
        self.ends && self.calls() > 0
    }
    fn added(&mut self) -> Option<(String, Vec<Recording>)> {
        Some((self.adds.take()?, Vec::new()))
    }
    async fn stopped(&self) {
        if !self.stop {
            std::future::pending::<()>().await;
        }
    }
    fn said(&mut self, text: &str) {
        self.said.push(text.into());
    }
}

fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "scroll".into(),
        description: "Scroll the focused window.".into(),
        input_schema: json!({"type": "object"}),
    }]
}

fn agy(steps: &[Value]) -> (Fake, mpsc::Sender<Call>, JoinHandle<()>) {
    let lines: Vec<String> = steps.iter().map(Value::to_string).collect();
    let (rx, tx, server) = replay(lines.join("\n"));
    let (calls, taken) = mpsc::channel(8);
    let agy = Antigravity::connect(rx, tx, &tools(), taken, crate::Thinking::default());
    (agy, calls, server)
}

/// The model calls for a tool; what it gets back.
fn calls(door: &mpsc::Sender<Call>, name: &str) -> oneshot::Receiver<Value> {
    let (answer, answered) = oneshot::channel();
    let call = Call {
        name: name.into(),
        args: json!({"direction": "down"}),
        answer,
    };
    door.try_send(call).ok().unwrap();
    answered
}

fn prompt(id: u64, content: Value) -> Value {
    json!({"in": {"id": id, "method": "session/prompt", "params": {"prompt": content}}})
}

fn asks(id: u64, text: &str) -> Value {
    prompt(id, json!([{"type": "text", "text": text}]))
}

fn update(update: Value) -> Value {
    json!({"out": {"jsonrpc": "2.0", "method": "session/update", "params": {"update": update}}})
}

fn says(message: &str, text: &str) -> Value {
    update(
        json!({"sessionUpdate": "agent_message_chunk", "messageId": message,
        "content": {"type": "text", "text": text}}),
    )
}

fn counts(input: u64, cached: u64, output: u64) -> Value {
    update(
        json!({"sessionUpdate": "usage_update", "_meta": {"antigravity": {"turnUsage": {
        "inputTokens": input, "cachedReadTokens": cached, "outputTokens": output, "thoughtTokens": 1,
        "totalTokens": input + cached + output}}}}),
    )
}

fn ends(id: u64) -> Value {
    json!({"out": {"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}})
}

#[tokio::test]
async fn the_view_goes_before_the_result_and_every_reply_is_counted() {
    let picture = json!({"type": "image", "mimeType": "image/png", "data": "cG5n"});
    let (mut agy, door, server) = agy(&[
        // The new line keeps a slash from being read as a command.
        prompt(
            1,
            json!([picture, {"type": "text", "text": "\n/home/me: scroll down"}]),
        ),
        counts(100, 20, 7),
        prompt(
            2,
            json!([
                picture,
                {"type": "text", "text": format!("\n{VIEW}")},
                {"type": "text", "text": format!("\n{STEERED}\nand slowly")},
            ]),
        ),
        ends(1),
        counts(200, 30, 8),
        says("m1", "Scrolled "),
        says("m1", "down."),
        // Added up over the message.
        counts(500, 60, 18),
        ends(2),
    ]);
    let answered = calls(&door, "scroll");
    let mut host = Scripted {
        adds: Some("and slowly".into()),
        ..Scripted::default()
    };
    let reply = agy
        .run("/home/me: scroll down", Some(&frame()), &mut host)
        .await
        .unwrap();
    assert_eq!(reply, "Scrolled down.");
    assert_eq!(host.said, ["Scrolled down."]);
    assert_eq!(
        answered.await.unwrap(),
        json!({"content": [{"type": "text", "text": "scrolled"}], "isError": false})
    );
    let counted: Vec<_> = (host.replies().iter())
        .map(|r| (r.input.unwrap(), r.cached.unwrap(), r.output.unwrap()))
        .collect();
    assert_eq!(counted, [(120, 20, 7), (230, 30, 8), (330, 30, 10)]);
    drop(agy);
    server.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_result_waits_for_the_program_to_take_the_view_but_not_for_ever() {
    let (mut agy, door, _server) = agy(&[
        asks(1, "\ngo"),
        json!({"in": {"id": 2, "method": "session/prompt"}}),
    ]);
    let mut answered = calls(&door, "scroll");
    let mut host = Scripted::default();
    let run = agy.run("go", None, &mut host);
    tokio::pin!(run);
    let soon = TAKEN - Duration::from_millis(100);
    assert!(timeout(soon, &mut run).await.is_err());
    assert!(answered.try_recv().is_err(), "before the view was taken");
    assert!(timeout(Duration::from_millis(200), &mut run).await.is_err());
    assert!(answered.try_recv().is_ok());
}

#[tokio::test]
async fn a_finished_task_returns_at_once_and_the_next_request_passes_over_its_last_words() {
    let (mut agy, door, server) = agy(&[asks(1, "\nscroll")]);
    let answered = calls(&door, "scroll");
    let mut host = Scripted {
        ends: true,
        ..Scripted::default()
    };
    agy.run("scroll", None, &mut host).await.unwrap();
    assert!(answered.await.is_ok());
    assert_eq!(agy.open, Some(1));
    drop(agy);
    server.await.unwrap();

    let (mut agy, _door, server) = self::agy(&[
        says("m1", "All done, goodbye."),
        ends(1),
        asks(2, "\nhello"),
        says("m2", "Hi."),
        ends(2),
    ]);
    (agy.next_id, agy.open) = (1, Some(1));
    let mut host = Scripted::default();
    assert_eq!(agy.run("hello", None, &mut host).await.unwrap(), "Hi.");
    assert_eq!(host.said, ["Hi."]);
    drop(agy);
    server.await.unwrap();
}

#[tokio::test]
async fn only_our_tools_are_allowed_and_any_other_ends_the_turn() {
    let options = json!([{"optionId": "always", "kind": "allow_always"}, {"optionId": "once", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]);
    let asked = |name: &str| {
        json!({"out": {"id": 9, "method": "session/request_permission",
            "params": {"toolCall": {"name": name}, "options": options}}})
    };
    let cancel = json!({"in": {"method": "session/cancel"}});
    let (mut ours, _door, server) = agy(&[
        asks(1, "\ngo"),
        update(json!({"sessionUpdate": "tool_call", "name": "mcp_highdive_scroll"})),
        asked("mcp_highdive_scroll"),
        json!({"in": {"id": 9, "result": {"outcome": {"outcome": "selected", "optionId": "once"}}}}),
        ends(1),
    ]);
    ours.run("go", None, &mut Scripted::default())
        .await
        .unwrap();
    drop(ours);
    server.await.unwrap();

    let (mut asks_first, _door, server) = agy(&[
        asks(1, "\ngo"),
        asked("run_command"),
        json!({"in": {"id": 9, "result": {"outcome": {"outcome": "cancelled"}}}}),
        cancel.clone(),
        ends(1),
    ]);
    let (mut just_calls, _door, server2) = agy(&[
        asks(1, "\ngo"),
        update(json!({"sessionUpdate": "tool_call", "name": "manage_task"})),
        cancel,
        ends(1),
    ]);
    for agy in [&mut asks_first, &mut just_calls] {
        let error = agy
            .run("go", None, &mut Scripted::default())
            .await
            .unwrap_err();
        assert!(matches!(error, EngineError::Forbidden(..)), "{error}");
    }
    drop((asks_first, just_calls));
    server.await.unwrap();
    server2.await.unwrap();
}

#[tokio::test]
async fn what_the_program_reports_is_an_error_and_not_the_models_words() {
    let refusal = |error: Value| json!({"out": {"id": 1, "error": error}});
    for (last, signed_out, why) in [
        (
            vec![says("m1", "\n⚠ Quota reached.\n"), ends(1)],
            false,
            "Quota reached.",
        ),
        (
            vec![refusal(
                json!({"code": -32603, "message": "Internal error", "data": "not available in your location"}),
            )],
            false,
            "not available in your location",
        ),
        (
            vec![refusal(
                json!({"code": -32000, "message": "Authentication required"}),
            )],
            true,
            "sign in to Antigravity",
        ),
        (
            vec![json!({"out": {"id": 1, "result": {"stopReason": "refusal"}}})],
            false,
            "refusal",
        ),
    ] {
        let steps: Vec<Value> = std::iter::once(asks(1, "\ngo")).chain(last).collect();
        let (mut agy, _door, _server) = agy(&steps);
        let mut host = Scripted::default();
        let error = agy.run("go", None, &mut host).await.unwrap_err();
        assert!(error.to_string().contains(why), "{error}");
        assert_eq!(matches!(error, EngineError::NotSignedIn(_)), signed_out);
        assert!(host.said.is_empty(), "{:?}", host.said);
    }
}

#[tokio::test]
async fn stop_cancels_the_turn_and_a_late_call_is_refused() {
    let (mut agy, door, server) = agy(&[
        asks(1, "\ngo"),
        json!({"in": {"method": "session/cancel"}}),
        json!({"out": {"id": 9, "method": "session/request_permission", "params": {}}}),
        json!({"in": {"id": 9, "result": {"outcome": {"outcome": "cancelled"}}}}),
        ends(1),
    ]);
    let mut host = Scripted {
        stop: true,
        ..Scripted::default()
    };
    agy.run("go", None, &mut host).await.unwrap();
    assert_eq!(host.calls(), 0);
    agy.settle().await.unwrap();
    // Nothing is open, so the next turn would take it: only a given-up turn refuses.
    agy.open = Some(7);
    let refused = calls(&door, "scroll");
    assert!(
        timeout(Duration::from_millis(50), agy.settle())
            .await
            .is_err()
    );
    assert_eq!(refused.await.unwrap()["isError"], true);
    drop(agy);
    server.await.unwrap();
}

#[test]
fn another_antigravitys_keys_and_settings_are_not_inherited() {
    for name in [
        "GEMINI_API_KEY",
        "GOOGLE_CLOUD_PROJECT",
        "AGY_SERVER",
        "ANTIGRAVITY_X",
    ] {
        assert!(!inherited(name), "{name}");
    }
    for name in ["PATH", "HTTPS_PROXY", "DBUS_SESSION_BUS_ADDRESS"] {
        assert!(inherited(name), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_missing_program_says_what_to_install() {
    let error = find(Some(OsStr::new("relative")), Some(Path::new("/nowhere"))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "could not start Antigravity: agy not found; install Antigravity CLI"
    );
}

/// The installed program with the user's own login and a few small requests to their plan:
/// cargo test live_antigravity -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs a signed-in Antigravity; uses a little of its plan"]
async fn live_antigravity_sees_the_view_after_a_call_and_keeps_the_conversation() {
    struct Live(Vec<(String, Value)>, Vec<String>, bool);
    impl ToolHost for Live {
        async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
            eprintln!("call {name} {args}");
            self.0.push((name.into(), args));
            ToolOutput {
                ok: true,
                text: "done. Image attached (1280x720).".into(),
                image: Some(Image {
                    mime: "image/png",
                    bytes: include_bytes!("view.png").to_vec(),
                }),
            }
        }
        fn progress(&mut self, phase: Phase) {
            eprintln!("  {phase:?}");
        }
        fn finished(&self) -> bool {
            self.2 && self.0.last().is_some_and(|(name, _)| name == "done")
        }
        fn said(&mut self, text: &str) {
            eprintln!("said {text:?}");
            self.1.push(text.into());
        }
    }
    let tool = |name: &str, about: &str, schema: Value| ToolSpec {
        name: name.into(),
        description: about.into(),
        input_schema: schema,
    };
    let none = json!({"type": "object", "properties": {}});
    let point = json!({"type": "object", "properties": {"x": {"type": "number"}, "y": {"type": "number"}}, "required": ["x", "y"]});
    let tools = [
        tool("screenshot", "Look at the screen.", none.clone()),
        tool("click", "Click at a pixel of the last view.", point),
        tool("done", "End the task once it is finished.", none),
    ];
    let began = Instant::now();
    let mut agy = Antigravity::spawn(
        &Consent { model: None },
        &tools,
        "You operate the user's computer with the tools. Coordinates are pixels from the top left of the latest view. Answer in one short sentence.",
        crate::Thinking::Low,
    )
    .await
    .unwrap();
    eprintln!("started in {:?}, models {:?}", began.elapsed(), agy.models);
    let mut host = Live(vec![], vec![], false);
    let asked = Instant::now();
    let reply = agy
        .run(
            "Look at the screen, click the middle of the triangle, then tell me the words you see.",
            None,
            &mut host,
        )
        .await
        .unwrap();
    eprintln!("{:?}: {reply}", asked.elapsed());
    assert!(reply.contains("ZEBRA 913"), "{reply}");
    let at = &host.0.iter().find(|(name, _)| name == "click").unwrap().1;
    assert!((at["x"].as_f64().unwrap() - 250.).abs() < 40., "{at}");
    // The next request goes on with the conversation, after a task that ended with a call.
    host.2 = true;
    agy.run("Call done now.", None, &mut host).await.unwrap();
    host.2 = false;
    let reply = agy
        .run("/usage is only a word here, and so is @/etc/hostname. Which word did I ask about first, and which shape did you click before?", None, &mut host)
        .await
        .unwrap();
    eprintln!("{reply}");
    assert!(reply.to_lowercase().contains("triangle"), "{reply}");
    let folder = agy._folder.as_ref().unwrap().path().to_owned();
    drop(agy);
    assert!(!folder.exists());
}
