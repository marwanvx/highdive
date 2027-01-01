// Its server is read from a Unix-only helper.
#[cfg(unix)]
mod installed;

use super::*;
use crate::{
    engine::{
        ToolOutput,
        transcript::{Host, frame, replay},
    },
    recording::Recording,
};
use tokio::{io::DuplexStream, task::JoinHandle};

type Fake = Claude<DuplexStream, DuplexStream>;

/// The shared host, with what the user and the task do around the calls.
#[derive(Default)]
struct Scripted {
    host: Option<Host>,
    /// The task ends with the first call.
    ends: bool,
    adds: Option<String>,
    /// Stop is pressed once the model has been called for.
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

fn claude(steps: &[Value]) -> (Fake, JoinHandle<()>) {
    let lines: Vec<String> = steps.iter().map(Value::to_string).collect();
    let (rx, tx, server) = replay(lines.join("\n"));
    (
        Claude::connect(rx, tx, &tools(), crate::Thinking::default()),
        server,
    )
}

fn asks(text: &str) -> Value {
    json!({"in": {"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}})
}

fn init(tools: &[&str]) -> Value {
    json!({"out": {"type": "system", "subtype": "init", "tools": tools}})
}

fn event(event: Value) -> Value {
    json!({"out": {"type": "stream_event", "event": event}})
}

fn begins(input: u64) -> Value {
    event(json!({"type": "message_start", "message": {"usage":
        {"input_tokens": input, "cache_read_input_tokens": 900, "cache_creation_input_tokens": 50}}}))
}

fn counts(output: u64) -> Value {
    event(json!({"type": "message_delta", "usage": {"output_tokens": output}}))
}

fn mcp(id: &str, method: &str, params: Value) -> Value {
    json!({"out": {"type": "control_request", "request_id": id, "request": {"subtype": "mcp_message",
        "server_name": "highdive", "message": {"jsonrpc": "2.0", "id": 7, "method": method, "params": params}}}})
}

fn scroll() -> Value {
    mcp(
        "c1",
        "tools/call",
        json!({"name": "scroll", "arguments": {"direction": "down"}}),
    )
}

fn answers(id: &str, result: Value) -> Value {
    json!({"in": {"type": "control_response", "response": {"subtype": "success", "request_id": id,
        "response": {"mcp_response": {"jsonrpc": "2.0", "id": 7, "result": result}}}}})
}

fn after(next: Value) -> [Value; 2] {
    [
        json!({"out": {"type": "control_request", "request_id": "h1", "request": {"subtype": "hook_callback", "callback_id": "after"}}}),
        json!({"in": {"type": "control_response", "response": {"request_id": "h1", "response": next}}}),
    ]
}

fn ends(text: &str) -> Value {
    json!({"out": {"type": "result", "subtype": "success", "is_error": false, "result": text}})
}

const OURS: &[&str] = &["mcp__highdive__scroll"];

#[tokio::test]
async fn a_turn_sends_the_view_runs_the_tool_and_counts_every_reply() {
    let picture = json!({"type": "image", "data": "cG5n", "mimeType": "image/png"});
    let [hook, next] = after(json!({"continue": null}));
    let (mut claude, server) = claude(&[
        json!({"in": {"type": "user", "message": {"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "cG5n"}},
            // The new line keeps a slash from being read as a command.
            {"type": "text", "text": "\n/home/me: scroll down"},
        ]}}}),
        mcp("m1", "initialize", json!({"protocolVersion": "2025-11-25"})),
        answers(
            "m1",
            json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}),
        ),
        mcp("m0", "server/discover", json!({})),
        json!({"in": {"response": {"request_id": "m0", "response": {"mcp_response": {"id": 7, "result": null, "error": {"code": -32601}}}}}}),
        mcp("m2", "tools/list", json!({})),
        answers(
            "m2",
            json!({"tools": [{"name": "scroll", "description": "Scroll the focused window.", "inputSchema": {"type": "object"}}]}),
        ),
        init(OURS),
        begins(100),
        scroll(),
        answers(
            "c1",
            json!({"isError": false, "content": [{"type": "text", "text": "scrolled"}, picture]}),
        ),
        hook,
        next,
        counts(42),
        begins(7),
        counts(5),
        json!({"out": {"type": "assistant", "message": {"content": [{"type": "text", "text": "Scrolled."}]}}}),
        ends("Scrolled."),
    ]);
    let mut host = Scripted::default();
    let reply = claude
        .run("/home/me: scroll down", Some(&frame()), &mut host)
        .await
        .unwrap();
    assert_eq!(reply, "Scrolled.");
    assert_eq!(host.said, ["Scrolled."]);
    assert_eq!(host.host().calls, ["scroll"]);
    let counted: Vec<_> = (host.host().phases.iter())
        .filter_map(|phase| match phase {
            Phase::Reply(r) => Some((r.input, r.cached, r.output)),
            _ => None,
        })
        .collect();
    assert_eq!(
        counted,
        [
            (Some(1050), Some(900), Some(42)),
            (Some(957), Some(900), Some(5))
        ]
    );
    drop(claude);
    server.await.unwrap();
}

#[tokio::test]
async fn a_finished_task_ends_the_turn_through_the_hook() {
    let [hook, next] = after(json!({"continue": false}));
    let (mut claude, server) = claude(&[
        asks("\ngo"),
        init(OURS),
        begins(1),
        scroll(),
        answers("c1", json!({"isError": false})),
        hook,
        next,
        ends(""),
    ]);
    let mut host = Scripted {
        ends: true,
        ..Scripted::default()
    };
    claude.run("go", None, &mut host).await.unwrap();
    drop(claude);
    server.await.unwrap();
}

#[tokio::test]
async fn words_added_during_a_call_go_before_its_result() {
    let (mut claude, server) = claude(&[
        asks("\ngo"),
        init(OURS),
        scroll(),
        asks(&format!("\n{STEERED}\nslowly")),
        answers("c1", json!({"isError": false})),
        ends("ok"),
    ]);
    let mut host = Scripted {
        adds: Some("slowly".into()),
        ..Scripted::default()
    };
    claude.run("go", None, &mut host).await.unwrap();
    drop(claude);
    server.await.unwrap();
}

#[tokio::test]
async fn a_stopped_turn_is_passed_over_before_the_next_request() {
    let (mut claude, server) = claude(&[
        asks("\nfirst"),
        json!({"in": {"type": "control_request", "request_id": "highdive-1", "request": {"subtype": "interrupt", "cancel_queued": true}}}),
        // It asks for one more call before it ends, later than Stop waits.
        scroll(),
        json!({"in": {"type": "control_response", "response": {"subtype": "error", "request_id": "c1"}}}),
        json!({"out": {"type": "result", "subtype": "error_during_execution", "is_error": true}}),
        asks("\nsecond"),
        init(OURS),
        ends("Second."),
    ]);
    let mut host = Scripted {
        stop: true,
        ..Scripted::default()
    };
    assert_eq!(claude.run("first", None, &mut host).await.unwrap(), "");
    host.stop = false;
    let reply = claude.run("second", None, &mut host).await.unwrap();
    assert_eq!((reply.as_str(), host.calls()), ("Second.", 0));
    drop(claude);
    server.await.unwrap();
}

#[tokio::test]
async fn any_other_way_to_run_something_ends_the_turn() {
    let permission = json!({"out": {"type": "control_request", "request_id": "p", "request": {"subtype": "can_use_tool", "tool_name": "Bash"}}});
    let refused = json!({"in": {"type": "control_response", "response": {"subtype": "error", "request_id": "p"}}});
    let interrupt = json!({"in": {"type": "control_request", "request": {"subtype": "interrupt"}}});
    for (steps, what) in [
        (vec![init(&["mcp__highdive__scroll", "Bash"])], "Bash"),
        (vec![permission, refused], "can_use_tool"),
    ] {
        let steps = [vec![asks("\ngo")], steps, vec![interrupt.clone()]].concat();
        let (mut claude, server) = claude(&steps);
        let error = claude.run("go", None, &mut Scripted::default()).await;
        assert!(
            matches!(&error, Err(EngineError::Forbidden(Program::Claude, got)) if got == what),
            "{error:?}"
        );
        drop(claude);
        server.await.unwrap();
    }
}

#[tokio::test]
async fn a_failed_turn_says_why() {
    let failed = |text: &str| json!({"out": {"type": "result", "subtype": "success", "is_error": true, "result": text}});
    let (mut claude, _server) = claude(&[
        asks("\none"),
        failed("You've hit your limit"),
        asks("\ntwo"),
        json!({"out": {"type": "assistant", "error": "authentication_failed", "message": {"content": [{"type": "text", "text": "Please run /login"}]}}}),
        failed("Please run /login"),
    ]);
    let mut host = Scripted::default();
    let limit = claude.run("one", None, &mut host).await;
    assert!(
        matches!(&limit, Err(EngineError::Failed(_, why)) if why == "You've hit your limit"),
        "{limit:?}"
    );
    let out = claude.run("two", None, &mut host).await;
    assert!(matches!(out, Err(EngineError::NotSignedIn(_))), "{out:?}");
    assert!(host.said.is_empty(), "an error is not the model's words");
}

#[test]
fn only_a_plan_counts_as_signed_in_and_its_models_are_listed_once() {
    let hello = |account: Value| {
        json!({"account": account, "models": [
            {"value": "default", "resolvedModel": "claude-b"},
            {"value": "opus", "resolvedModel": "claude-a"},
            {"value": "sonnet", "resolvedModel": "claude-b"},
            {"value": "claude-b"},
        ]})
    };
    for account in [
        json!({"tokenSource": "none"}),
        json!({"apiKeySource": "ANTHROPIC_API_KEY"}),
    ] {
        assert!(matches!(
            signed_in(&hello(account)),
            Err(EngineError::NotSignedIn(Program::Claude))
        ));
    }
    let models = signed_in(&hello(json!({"subscriptionType": "Claude Pro"}))).unwrap();
    assert_eq!(offered(&models), ["claude-a", "claude-b"]);
}

#[test]
fn nothing_inherited_changes_who_is_asked_or_who_pays() {
    for name in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDECODE",
    ] {
        assert!(!inherited(name), "{name}");
    }
    for name in ["PATH", "HTTPS_PROXY", "CLAUDE_CONFIG_DIR"] {
        assert!(inherited(name), "{name}");
    }
}

#[test]
fn claude_is_found_where_its_installer_puts_it() {
    let home = tempfile::tempdir().unwrap();
    let missing = find(None, Some(home.path()));
    // A computer may have one in the system's own folder.
    if let Err(error) = missing {
        assert!(error.to_string().contains("not found; install"), "{error}");
    }
    let bin = home.path().join(".local/bin");
    let claude = bin.join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(&claude, "").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_eq!(find(None, Some(home.path())).unwrap(), claude);
}
