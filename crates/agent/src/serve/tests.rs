//! A request through the daemon's control socket, with a scripted engine on a fake desktop.
use super::*;
use crate::{
    engine::{Input, RawCall},
    fake::{Shared, desktop},
    tools::ToolSpec,
};
use highdive_core::{
    VoiceEvent,
    action::InputEvent,
    ask_at, run_in,
    task::{EndKind, TaskEvent},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Script(VecDeque<Vec<RawCall>>);

impl Engine for Script {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        Ok(self.0.pop_front().unwrap_or_default())
    }
}

fn call(name: &str, args: &str) -> RawCall {
    RawCall {
        id: name.into(),
        name: name.into(),
        args: args.into(),
    }
}

fn done() -> RawCall {
    call("done", r#"{"summary":"all set","success":true}"#)
}

/// A daemon in a private directory whose worker runs the script. The thread ends with the process.
fn daemon(rounds: Vec<Vec<RawCall>>, broken: bool) -> (tempfile::TempDir, PathBuf, Shared) {
    let dir = tempfile::tempdir().unwrap();
    let (fake, shared) = desktop();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let mut fake = Some(fake);
    let worker = worker(move |link: Link| {
        let (fake, rounds) = (fake.take(), rounds.clone());
        async move {
            let fake = fake.ok_or("one session per daemon")?;
            if broken {
                return Err("set codex_consent = true to let highdive use your Codex".to_string());
            }
            Ok(Agent::new(Script(rounds.into()), link.tools(fake)))
        }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    for _ in 0..200 {
        if path.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    (dir, path, shared)
}

async fn ask(path: &Path, request: &str, yes: bool) -> (Vec<TaskEvent>, Ended, Vec<String>) {
    let (mut events, mut prompts) = (vec![], vec![]);
    let end = ask_at(
        path,
        request,
        |e| events.push(e.clone()),
        |p| {
            prompts.push(p.to_owned());
            yes
        },
    )
    .await
    .unwrap();
    (events, end, prompts)
}

fn texts(events: &[TaskEvent]) -> Vec<String> {
    events
        .iter()
        .map(|e| match e {
            TaskEvent::Call { text } => format!("call {text}"),
            TaskEvent::Result { ok, .. } => format!("result {ok}"),
            TaskEvent::Approve { .. } => "approve".into(),
            TaskEvent::End(e) => format!("end {:?}", e.kind),
        })
        .collect()
}

#[tokio::test]
async fn a_request_runs_through_the_socket_and_every_call_is_reported_and_shown_on_the_bar() {
    let rounds = vec![
        vec![
            call("screenshot", "{}"),
            call("click", r#"{"at":{"x":100,"y":60}}"#),
        ],
        vec![done()],
    ];
    let (_dir, path, shared) = daemon(rounds, false);
    // The bar subscribes first and sees the same task as a status line.
    let mut bar = BufReader::new(tokio::net::UnixStream::connect(&path).await.unwrap());
    bar.get_mut()
        .write_all(b"{\"command\":\"subscribe\"}\n")
        .await
        .unwrap();
    bar.read_line(&mut String::new()).await.unwrap();

    let (events, end, prompts) = ask(&path, "click the button", true).await;
    assert_eq!(
        texts(&events),
        [
            "call screenshot",
            "result true",
            "call click {\"at\":{\"x\":100.0,\"y\":60.0}}",
            "result true",
            "call done {\"success\":true,\"summary\":\"all set\"}",
            "result true",
            "end Done",
        ]
    );
    assert_eq!((end.text.as_str(), end.success), ("all set", true));
    assert!(prompts.is_empty(), "a plain click asks nothing");
    assert_eq!(
        shared.events.lock().unwrap().last(),
        Some(&InputEvent::Click(highdive_core::action::Button::Left))
    );
    let mut states = vec![];
    while states.last().is_none_or(|s: &String| s != "done") {
        let mut line = String::new();
        bar.read_line(&mut line).await.unwrap();
        if let VoiceEvent::Status { state, .. } = serde_json::from_str(&line).unwrap() {
            states.push(state);
        }
    }
    assert_eq!(states, ["working", "working", "working", "done"]);
}

#[tokio::test]
async fn an_approval_goes_to_the_client_and_a_no_keeps_the_key_from_the_desktop() {
    let enter = || vec![call("press_keys", r#"{"keys":["enter"]}"#)];
    let rounds = vec![enter(), vec![done()], enter(), vec![done()]];
    let (_dir, path, shared) = daemon(rounds, false);
    let (events, end, prompts) = ask(&path, "submit", false).await;
    assert!(texts(&events).contains(&"approve".to_string()));
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("Chord"), "{prompts:?}");
    assert_eq!(end.kind, EndKind::Done);
    assert!(
        shared.events.lock().unwrap().is_empty(),
        "refused: nothing was pressed"
    );
    // The same request, approved, presses it. The worker kept its session in between.
    let (_, end, prompts) = ask(&path, "submit again", true).await;
    assert_eq!((end.kind, prompts.len()), (EndKind::Done, 1));
    assert_eq!(shared.events.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_client_that_hangs_up_on_a_prompt_does_not_leave_the_worker_waiting() {
    let enter = || vec![call("press_keys", r#"{"keys":["enter"]}"#)];
    let (_dir, path, shared) = daemon(vec![enter(), vec![done()], vec![done()]], false);
    let mut stream = BufReader::new(tokio::net::UnixStream::connect(&path).await.unwrap());
    let ask = br#"{"command":"ask","request":"submit"}"#;
    stream
        .get_mut()
        .write_all(&[ask.as_slice(), b"\n"].concat())
        .await
        .unwrap();
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        if line.contains("\"approve\"") {
            break;
        }
    }
    drop(stream);
    // The next request is served at once, not after the 60 s approval wait.
    let next = tokio::time::timeout(
        Duration::from_secs(10),
        ask_at(&path, "again", |_| {}, |_| false),
    );
    assert_eq!(next.await.unwrap().unwrap().kind, EndKind::Done);
    assert!(
        shared.events.lock().unwrap().is_empty(),
        "nothing was pressed"
    );
}

#[tokio::test]
async fn a_daemon_that_cannot_start_the_engine_says_why_instead_of_hanging() {
    let (_dir, path, _) = daemon(vec![], true);
    let (events, end, _) = ask(&path, "anything", true).await;
    assert_eq!(texts(&events), ["end Failed"]);
    assert!(end.text.contains("codex_consent"), "{}", end.text);
    assert!(!end.success);
}

#[test]
fn typed_secrets_never_reach_the_task_lines() {
    let call = crate::tools::parse("type_text", r#"{"text":"hunter2","sensitive":true}"#).unwrap();
    let line = crate::tools::describe(&call);
    assert!(!line.contains("hunter2") && line.contains("***"), "{line}");
}
