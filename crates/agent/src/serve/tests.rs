//! A request through the daemon's control socket, with a scripted engine on a fake desktop.
use super::*;
use crate::{
    engine::{Input, RawCall},
    fake::{Shared, desktop},
    tools::ToolSpec,
};
use highdive_core::{
    VoiceEvent,
    action::{
        Action, Blocked, Button, Context, Control, Display, Effect, Element, ElementOp, Executor,
        Files, InputEvent, MemoryChange, Open, Target, Text, Window,
    },
    answer_at, ask_at, halt_at, run_in,
    task::{EndKind, TaskEvent},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Script(VecDeque<Vec<RawCall>>);

impl Engine for Script {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        Ok(self.0.pop_front().unwrap_or_default())
    }
}

fn call(name: &str, args: &str) -> RawCall {
    let id = name.into();
    let (name, args) = crate::tools::as_step(name, args);
    RawCall { id, name, args }
}

/// The whole way to the file, in a process of its own so that it can have folders of its own.
#[test]
fn a_saved_chat_is_one_private_file_without_the_password() {
    const DIR: &str = "HIGHDIVE_TEST_SAVING_CHATS";
    const TEST: &str = "serve::tests::a_saved_chat_is_one_private_file_without_the_password";
    if std::env::var_os(DIR).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env(DIR, dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("XDG_STATE_HOME", dir.path().join("state"))
            .status()
            .unwrap();
        assert!(ran.success());
        return;
    }
    highdive_core::chats::enable();
    let rounds = vec![
        vec![call("type_text", r#"{"text":"correct-horse"}"#)],
        // The model repeats it where nothing says it is a secret.
        vec![call(
            "done",
            r#"{"summary":"typed correct-horse for you","success":true}"#,
        )],
    ];
    let (_dir, path, shared) = daemon(rounds, false);
    shared.context.lock().unwrap().element = Some(Element {
        role: "password text".into(),
        name: "Password".into(),
        ..Default::default()
    });
    let folder = highdive_core::chats::folder().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (_, end, _) = runtime.block_on(ask(&path, "sign me in", true));
    assert!(end.success, "{}", end.text);
    highdive_core::chats::flush();
    let files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let saved = std::fs::read_to_string(&files[0]).unwrap();
    println!("{}\n{saved}", files[0].file_name().unwrap().display());
    assert!(!saved.contains("correct-horse"), "{saved}");
    for fact in [
        r#""event":"user""#,
        "sign me in",
        r#""tool":"type_text""#,
        r#""event":"asked""#,
        r#""allowed":true"#,
        r#""event":"result""#,
        "typed [hidden] for you",
        r#""event":"end""#,
    ] {
        assert!(saved.contains(fact), "{fact}\n{saved}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder), mode(&files[0])), (0o700, 0o600));
    }
    // Switched off, the next line already is not written.
    let config = highdive_core::folders::config_home()
        .unwrap()
        .join("highdive");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("config.toml"), "save_chats = false\n").unwrap();
    highdive_core::chats::record(serde_json::json!({"event": "user", "text": "later"}));
    highdive_core::chats::flush();
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), saved);
    highdive_core::chats::delete_all().unwrap();
    assert!(!files[0].exists());
}

fn done() -> RawCall {
    call("done", r#"{"summary":"all set","success":true}"#)
}

/// A daemon in a private directory whose worker runs the script. The thread ends with the process.
fn daemon(rounds: Vec<Vec<RawCall>>, broken: bool) -> (tempfile::TempDir, PathBuf, Shared) {
    daemon_mode(rounds, broken, highdive_core::Approvals::Dangerous)
}

fn daemon_mode(
    rounds: Vec<Vec<RawCall>>,
    broken: bool,
    mode: highdive_core::Approvals,
) -> (tempfile::TempDir, PathBuf, Shared) {
    let press = rounds.iter().flatten().any(|call| call.id == "press_keys");
    let daemon = daemon_of(Script(rounds.into()), broken, mode);
    if press {
        daemon.2.context.lock().unwrap().element = Some(highdive_core::action::Element {
            role: "button".into(),
            name: "Submit".into(),
            ..Default::default()
        });
    }
    daemon
}

fn daemon_of<E: Engine + 'static>(
    engine: E,
    broken: bool,
    mode: highdive_core::Approvals,
) -> (tempfile::TempDir, PathBuf, Shared) {
    let dir = tempfile::tempdir().unwrap();
    let (fake, shared) = desktop();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let mut parts = Some((fake, engine));
    let worker = worker(move |link: Link| {
        let parts = parts.take();
        async move {
            let (fake, engine) = parts.ok_or("one session per daemon")?;
            if broken {
                return Err(highdive_core::engine::NO_PROVIDER.to_string());
            }
            let mut tools = link.tools(fake);
            tools.set_approvals(mode);
            Ok(Agent::new(engine, tools))
        }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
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
            Some(yes)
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
            TaskEvent::Progress { .. } => panic!("internal progress leaked to client"),
            TaskEvent::Risky { text } => format!("risk {text}"),
            TaskEvent::Call { text } => format!("call {text}"),
            TaskEvent::Result { ok, .. } => format!("result {ok}"),
            TaskEvent::Approve { .. } => "approve".into(),
            TaskEvent::Annotate { .. } => "annotate".into(),
            TaskEvent::Pointer { .. } => "pointer".into(),
            TaskEvent::Answer { text } => format!("answer {text}"),
            TaskEvent::Waiting { text, .. } => format!("waiting {text}"),
            TaskEvent::End(e) => format!("end {:?}", e.kind),
        })
        .collect()
}

#[tokio::test]
async fn a_request_runs_through_the_socket_and_every_call_is_reported_and_shown_on_the_bar() {
    let rounds = vec![
        vec![call("screenshot", "{}")],
        vec![call("click", r#"{"at":{"x":100,"y":60}}"#)],
        vec![done()],
    ];
    let (_dir, path, shared) = daemon(rounds, false);
    // The bar subscribes first and sees the same task as a status line.
    let mut bar = BufReader::new(highdive_core::connect(&path).await.unwrap());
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
    assert_eq!(
        states,
        [
            "model",
            "working",
            "capturing",
            "model",
            "model", // New round after the first window is shown.
            "working",
            "checking",
            "model",
            "capturing",
            "model",
            "done"
        ]
    );
}

#[tokio::test]
async fn a_memory_is_shown_whole_when_asked_and_the_reply_says_it_was_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = highdive_core::memory::Store::at(dir.path().join("memory.json"));
    let path = dir.path().join("control.sock");
    let rounds: Vec<Vec<RawCall>> = vec![
        vec![RawCall {
            id: "m".into(),
            name: "memory".into(),
            args: r#"{"action":"save","text":"likes tea"}"#.into(),
        }],
        vec![done()],
    ];
    let (root, kept) = (dir.path().to_owned(), store.clone());
    let mut parts = Some((desktop().0, Script(rounds.into())));
    let worker = worker(move |link: Link| {
        let parts = parts.take();
        let kept = kept.clone();
        async move {
            let (fake, engine) = parts.ok_or("one session per daemon")?;
            let mut tools = link.tools(fake);
            tools.set_memory(Some(crate::run::memory::Remembering::new(kept, || true)));
            Ok::<_, String>(Agent::new(engine, tools))
        }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    let (events, end, prompts) = ask(&path, "remember that I like tea", true).await;
    assert_eq!(prompts.len(), 1);
    assert!(
        prompts[0].contains("remember “\u{2068}likes tea\u{2069}”"),
        "{prompts:?}"
    );
    assert_eq!(end.text, "all set\nRemembered: likes tea");
    // The history keeps the tool's name, not the text.
    assert!(
        texts(&events).contains(&"call memory".to_string()),
        "{events:?}"
    );
    assert_eq!(store.list().unwrap().len(), 1);
}

/// An OpenAI-shaped provider that answers each request with the next call.
struct Provider {
    calls: std::sync::Mutex<VecDeque<RawCall>>,
    sent: std::sync::Mutex<Vec<serde_json::Value>>,
}

impl crate::engine::keyed::Post for Provider {
    fn post(
        &self,
        request: &crate::engine::keyed::Request,
        data: &mut dyn FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        self.sent.lock().unwrap().push(request.body.clone());
        let call = self.calls.lock().unwrap().pop_front().expect("a reply");
        let item = serde_json::json!({"type": "function_call", "call_id": call.id,
            "name": call.name, "arguments": call.args});
        for event in [
            serde_json::json!({"type": "response.output_item.added", "output_index": 0, "item": item}),
            serde_json::json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
            serde_json::json!({"type": "response.completed", "response": {"usage": {}}}),
        ] {
            data(&event.to_string())?;
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_recording_is_one_request_with_the_screen_and_the_tools_to_a_model_that_hears() {
    let said = highdive_core::recording::Recording::from_pcm(&[7; 160]).unwrap();
    for model in ["gpt-6.3-astra", "gpt-6-luna"] {
        let calls = [call("click", r#"{"at":{"x":100,"y":60}}"#), done()];
        let provider = Arc::new(Provider {
            calls: std::sync::Mutex::new(calls.into()),
            sent: Default::default(),
        });
        let consent = highdive_core::ProviderConsent {
            engine: "openai".into(),
            model: Some(model.into()),
            base_url: None,
        };
        let engine = crate::engine::keyed::Keyed::with_transport(
            &consent,
            crate::engine::keyed::Key::new("test"),
            "Use the tools.",
            provider.clone(),
        )
        .unwrap();
        let (_dir, path, shared) = daemon_of(engine, false, highdive_core::Approvals::Dangerous);
        let answer = highdive_core::say_recording_at(&path, &said, Default::default());
        let highdive_core::Said::Ended(end) = answer.await.unwrap() else {
            panic!("a recording is a request");
        };
        let sent = provider.sent.lock().unwrap();
        if model != "gpt-6.3-astra" {
            assert_eq!(
                (end.kind, end.text.as_str()),
                (EndKind::Refused, CANNOT_HEAR)
            );
            assert!(
                sent.is_empty(),
                "nothing leaves for a model that cannot hear"
            );
            continue;
        }
        assert_eq!((end.kind, end.success), (EndKind::Done, true), "{end:?}");
        assert!(!shared.events.lock().unwrap().is_empty(), "the tool ran");
        assert_eq!(sent.len(), 2, "no transcription before the task");
        let content = sent[0]["input"][0]["content"].as_array().unwrap();
        let kinds: Vec<_> = content
            .iter()
            .map(|part| part["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["input_text", "input_image", "input_audio"]);
        assert_eq!(content[2]["audio_url"], said.data_url());
        assert!(!sent[0]["tools"].as_array().unwrap().is_empty());
    }
}

#[tokio::test]
async fn an_approval_goes_to_the_client_and_a_no_keeps_the_key_from_the_desktop() {
    let enter = || vec![call("press_keys", r#"{"keys":["ctrl","enter"]}"#)];
    let rounds = vec![enter(), enter(), vec![done()]];
    let (_dir, path, shared) = daemon(rounds, false);
    let (events, end, prompts) = ask(&path, "submit", false).await;
    assert!(texts(&events).contains(&"approve".to_string()));
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("press Ctrl+Enter"), "{prompts:?}");
    assert_eq!((end.kind, end.success), (EndKind::Done, false));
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
    let enter = || vec![call("press_keys", r#"{"keys":["ctrl","enter"]}"#)];
    let (_dir, path, shared) = daemon(vec![enter(), vec![done()], vec![done()]], false);
    let mut stream = BufReader::new(highdive_core::connect(&path).await.unwrap());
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
        ask_at(&path, "again", |_| {}, |_| Some(false)),
    );
    assert_eq!(next.await.unwrap().unwrap().kind, EndKind::Done);
    assert!(
        shared.events.lock().unwrap().is_empty(),
        "nothing was pressed"
    );
}

async fn next_prompt(bar: &mut BufReader<highdive_core::Channel>) -> (u64, String) {
    loop {
        let mut line = String::new();
        bar.read_line(&mut line).await.unwrap();
        if let VoiceEvent::Approval { id, text } = serde_json::from_str(&line).unwrap()
            && id != 0
        {
            return (id, text);
        }
    }
}

async fn subscribe(path: &Path) -> BufReader<highdive_core::Channel> {
    let mut bar = BufReader::new(highdive_core::connect(path).await.unwrap());
    bar.get_mut()
        .write_all(b"{\"command\":\"subscribe\"}\n")
        .await
        .unwrap();
    bar.read_line(&mut String::new()).await.unwrap();
    bar
}

#[tokio::test]
async fn the_bar_answers_one_prompt_once_and_a_stale_answer_allows_nothing() {
    let enter = || vec![call("press_keys", r#"{"keys":["ctrl","enter"]}"#)];
    let (_dir, path, shared) = daemon(vec![enter(), enter(), vec![done()]], false);
    let mut bar = subscribe(&path).await;
    // The asking client leaves every prompt to the bar (None); the task waits for it.
    let asking = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "send it", |_| {}, |_| None).await })
    };
    let (first, text) = next_prompt(&mut bar).await;
    assert!(text.contains("press "), "the bar shows the action: {text}");
    assert!(
        shared.events.lock().unwrap().is_empty(),
        "nothing before the answer"
    );
    // Nobody else's id answers it, then the right one does, once.
    assert!(!answer_at(&path, first + 100, true).await.unwrap());
    assert!(answer_at(&path, first, true).await.unwrap());
    assert!(!answer_at(&path, first, true).await.unwrap(), "once only");
    // The next action is a new prompt: yesterday's yes does not allow it, and a no keeps it out.
    let (second, _) = next_prompt(&mut bar).await;
    assert_ne!(first, second);
    assert!(!answer_at(&path, first, true).await.unwrap());
    assert_eq!(
        shared.events.lock().unwrap().len(),
        1,
        "only the first action ran"
    );
    assert!(answer_at(&path, second, false).await.unwrap());
    let end = asking.await.unwrap().unwrap();
    assert_eq!((end.kind, end.success), (EndKind::Done, false));
    assert_eq!(
        shared.events.lock().unwrap().len(),
        1,
        "the denied action never ran"
    );
}

#[tokio::test]
async fn a_prompt_closes_on_the_bar_when_its_task_ends_or_is_stopped() {
    let enter = || vec![call("press_keys", r#"{"keys":["ctrl","enter"]}"#)];
    let (_dir, path, _) = daemon(vec![enter(), vec![done()]], false);
    let mut bar = subscribe(&path).await;
    let asking = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "send it", |_| {}, |_| None).await })
    };
    next_prompt(&mut bar).await;
    assert!(halt_at(&path, false).await.unwrap());
    asking.await.unwrap().unwrap();
    // After the stop the bar is told the prompt is over (id 0), so it takes the buttons away.
    loop {
        let mut line = String::new();
        bar.read_line(&mut line).await.unwrap();
        if matches!(
            serde_json::from_str(&line).unwrap(),
            VoiceEvent::Approval { id: 0, .. }
        ) {
            break;
        }
    }
}

struct Hung;

impl Session for Hung {
    async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
        std::future::pending().await
    }
}

fn hung_daemon(
    sessions: Arc<AtomicUsize>,
) -> (tempfile::TempDir, PathBuf, Arc<Mutex<Option<Supervisor>>>) {
    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let shared = Arc::new(Mutex::new(None));
    let kept = shared.clone();
    let worker = worker(move |link: Link| {
        sessions.fetch_add(1, Ordering::SeqCst);
        *kept.lock().unwrap() = Some(link.supervisor.clone());
        async { Ok(Hung) }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    (dir, path, shared)
}

/// Beside other tests a shared machine can stall any one of them, so there this only tells a stop
/// from a task that ran on. CI measures the budget itself with these tests alone.
fn within_budget(took: Duration) {
    let limit = match std::env::var_os("HIGHDIVE_TEST_BUDGETS") {
        Some(_) => highdive_bench::budgets::STOP_MS,
        None => 5000,
    };
    assert!(took < Duration::from_millis(limit), "{took:?}");
}

/// Waits until the worker has made this many sessions, the last of which hangs.
async fn hung(sessions: &AtomicUsize, count: usize) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while sessions.load(Ordering::SeqCst) < count {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the worker starts the task");
}

#[tokio::test]
async fn stop_ends_a_task_whose_agent_is_hung_within_the_budget_and_the_next_request_runs() {
    let sessions = Arc::new(AtomicUsize::new(0));
    let (_dir, path, _) = hung_daemon(sessions.clone());
    // Nothing is running: there is nothing to stop and the next task is not marked stopped.
    assert!(!halt_at(&path, false).await.unwrap());
    let asking = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "scroll", |_| {}, |_| Some(false)).await })
    };
    hung(&sessions, 1).await;
    assert!(!asking.is_finished(), "the agent is hung");
    let started = Instant::now();
    assert!(halt_at(&path, false).await.unwrap(), "a task was running");
    let end = asking.await.unwrap().unwrap();
    let took = started.elapsed();
    println!("stop to the end of a hung task: {took:?}");
    assert_eq!((end.kind, end.success), (EndKind::Stopped, false));
    within_budget(took);
    // The hung session is rebuilt rather than reused, and a stop does not outlive its task.
    let again = ask_at(&path, "scroll", |_| {}, |_| Some(false));
    tokio::select! {
        _ = again => panic!("a hung agent cannot finish"),
        () = hung(&sessions, 2) => {}
    }
}

#[tokio::test]
async fn a_stop_also_cancels_the_request_queued_behind_the_running_one() {
    let sessions = Arc::new(AtomicUsize::new(0));
    let (_dir, path, _) = hung_daemon(sessions.clone());
    let first = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "first", |_| {}, |_| Some(false)).await })
    };
    hung(&sessions, 1).await;
    // The second request is queued while the first one hangs; the worker has not picked it up.
    let second = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "second", |_| {}, |_| Some(false)).await })
    };
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(halt_at(&path, false).await.unwrap());
    for end in [
        first.await.unwrap().unwrap(),
        second.await.unwrap().unwrap(),
    ] {
        assert_eq!((end.kind, end.success), (EndKind::Stopped, false));
    }
    assert_eq!(
        sessions.load(Ordering::SeqCst),
        1,
        "the second request never started"
    );
    // The stop does not outlive them: a request made afterwards runs (and hangs here).
    let third = ask_at(&path, "third", |_| {}, |_| Some(false));
    tokio::select! {
        _ = third => panic!("a hung agent cannot finish"),
        () = hung(&sessions, 2) => {}
    }
}

#[tokio::test]
async fn stop_and_pause_end_an_open_prompt_at_once_and_nothing_is_pressed() {
    for pause in [false, true] {
        let enter = || vec![call("press_keys", r#"{"keys":["ctrl","enter"]}"#)];
        let (_dir, path, shared) = daemon(vec![enter(), vec![done()]], false);
        // The client leaves the prompt open: only the stop answers it.
        let mut client = BufReader::new(highdive_core::connect(&path).await.unwrap());
        client
            .get_mut()
            .write_all(b"{\"command\":\"ask\",\"request\":\"submit\"}\n")
            .await
            .unwrap();
        let mut line = String::new();
        while !line.contains("\"approve\"") {
            line.clear();
            client.read_line(&mut line).await.unwrap();
        }
        let started = Instant::now();
        assert!(halt_at(&path, pause).await.unwrap());
        while !line.contains("\"end\"") {
            line.clear();
            client.read_line(&mut line).await.unwrap();
        }
        let took = started.elapsed();
        println!("pause={pause}: stop to the end of a task with an open prompt: {took:?}");
        within_budget(took);
        let want = if pause { "paused" } else { "stopped" };
        assert!(line.contains(want), "{line}");
        assert!(
            shared.events.lock().unwrap().is_empty(),
            "nothing was pressed"
        );
    }
}

fn prompting(
    supervisor: Supervisor,
    wait: Duration,
) -> (
    Link,
    tokio::sync::mpsc::UnboundedReceiver<TaskEvent>,
    tokio::sync::mpsc::UnboundedSender<Answer>,
    Preview,
) {
    let link = Link::new(supervisor).with_approval_wait(wait);
    let (events, seen) = tokio::sync::mpsc::unbounded_channel();
    let (answer, answers) = tokio::sync::mpsc::unbounded_channel();
    let answers = Arc::new(AsyncMutex::new(answers));
    *link.active.lock().unwrap() = Some(Active {
        events,
        answers,
        live: false,
    });
    let action = Action {
        target: Target::Focused,
        effect: Effect::Input(InputEvent::Chord(vec![28])),
    };
    let mut executor = Executor::new(action.target.clone(), action.effect.clone());
    let Err(Blocked::Confirm(preview)) = executor.execute_in(
        action,
        highdive_core::action::Context {
            element: Some(highdive_core::action::Element {
                role: "button".into(),
                name: "Submit".into(),
                ..Default::default()
            }),
            ..highdive_core::action::Context::focused(1)
        },
        |a| a,
    ) else {
        panic!("a chord asks first")
    };
    (link, seen, answer, preview)
}

#[tokio::test]
async fn a_prompt_that_nobody_answers_is_a_no_after_its_wait() {
    let (link, mut seen, _keep, preview) =
        prompting(Supervisor::default(), Duration::from_millis(60));
    let started = Instant::now();
    assert!(!link.approve(&preview).await);
    assert!(started.elapsed() >= Duration::from_millis(60));
    assert!(matches!(seen.try_recv(), Ok(TaskEvent::Approve { .. })));
}

#[tokio::test]
async fn only_the_answer_to_this_prompt_counts() {
    let (link, _seen, answer, preview) = prompting(Supervisor::default(), Duration::from_secs(5));
    // The first prompt of a link is number 1; an answer to any other number is a late one.
    answer.send(Answer { id: 9, yes: true }).unwrap();
    answer.send(Answer { id: 1, yes: false }).unwrap();
    assert!(
        !link.approve(&preview).await,
        "the stale yes allowed nothing"
    );
    let (link, _seen, answer, preview) = prompting(Supervisor::default(), Duration::from_secs(5));
    answer.send(Answer { id: 1, yes: true }).unwrap();
    assert!(link.approve(&preview).await);
}

/// The worker runs on one thread and double Escape is watched on that thread too: a prompt that
/// blocked it would never see the stop that ends it.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_from_a_task_on_the_same_runtime_ends_a_pending_approval() {
    let supervisor = Supervisor::default();
    let (link, _seen, _keep, preview) = prompting(supervisor.clone(), Duration::from_secs(60));
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        supervisor.stop();
    });
    let started = Instant::now();
    assert!(!link.approve(&preview).await);
    within_budget(started.elapsed());
}

/// A session whose config can be switched off, like the chosen engine in config.toml.
struct Switched {
    allowed: Arc<std::sync::atomic::AtomicBool>,
    asked: Arc<AtomicUsize>,
}

impl Session for Switched {
    async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(Outcome::Said("hello".into()))
    }

    async fn reusable(&self) -> bool {
        self.allowed.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn consent_withdrawn_after_the_first_task_sends_nothing_for_the_second() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let (allowed, asked) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicUsize::new(0)),
    );
    let (flag, count) = (allowed.clone(), asked.clone());
    let worker = worker(move |_: Link| {
        let (flag, count) = (flag.clone(), count.clone());
        async move {
            if !flag.load(Ordering::SeqCst) {
                return Err(highdive_core::engine::NO_PROVIDER.to_string());
            }
            Ok(Switched {
                allowed: flag,
                asked: count,
            })
        }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    let (_, end, _) = ask(&path, "hi", true).await;
    assert_eq!(end.kind, EndKind::Said);
    allowed.store(false, Ordering::SeqCst);
    let (_, end, _) = ask(&path, "hi again", true).await;
    assert_eq!(end.kind, EndKind::Failed);
    assert!(end.text.contains("Choose a provider"), "{}", end.text);
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "the second task sent nothing"
    );
    allowed.store(true, Ordering::SeqCst);
    let (_, end, _) = ask(&path, "back", true).await;
    assert_eq!(
        end.kind,
        EndKind::Said,
        "consent back, a new session starts"
    );
}

#[test]
fn only_a_typed_sharing_error_is_reported_as_a_sharing_refusal() {
    for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::Other] {
        let (outcome, discard) =
            task_result(Err(io::Error::new(kind, EngineError::SharingChanged)));
        assert_eq!(discard, Left::Revoked);
        assert_eq!(
            outcome.unwrap(),
            Outcome::Refused(EngineError::SharingChanged.to_string())
        );
    }
    let permission_error =
        io::Error::new(io::ErrorKind::PermissionDenied, "provider denied access");
    let (outcome, _) = task_result(Err(permission_error));
    assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
}

#[tokio::test]
async fn user_stop_still_discards_a_session_if_its_sharing_check_failed() {
    let task = async { Err(io::Error::other(EngineError::SharingChanged)) };
    tokio::pin!(task);
    let (outcome, discard) = wind_down(task.as_mut(), WIND_DOWN).await;
    assert_eq!(outcome.unwrap(), Outcome::Stopped);
    assert_eq!(
        discard,
        Left::Revoked,
        "the revoked provider thread must not be reused"
    );
}

#[tokio::test]
async fn a_likely_request_is_prepared_for_before_any_session_exists() {
    struct Never;
    impl Session for Never {
        async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
            panic!("there is no request")
        }
    }
    let supervisor = Supervisor::default();
    let (_queue, jobs) = highdive_core::task::Jobs::channel(supervisor.clone());
    let (prepare, mut prepared) = tokio::sync::mpsc::unbounded_channel();
    supervisor.expect();
    let serve = serve_with_startup_sharing(
        jobs,
        |_, _| std::future::pending::<Result<Never, String>>(),
        move || prepare.send(()).unwrap(),
    );
    timeout(Duration::from_secs(1), async {
        tokio::select! {
            () = serve => panic!("the queue is still open"),
            seen = prepared.recv() => assert!(seen.is_some()),
        }
    })
    .await
    .expect("nothing was prepared");
}

#[tokio::test]
async fn stopping_or_disconnecting_during_cold_or_warm_validation_never_admits_a_session() {
    struct Held(Arc<tokio::sync::Notify>);

    impl Session for Held {
        async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
            panic!("a canceled lookup cannot start a request")
        }

        async fn reusable(&self) -> bool {
            self.0.notify_one();
            std::future::pending().await
        }
    }

    for warm in [false, true] {
        for disconnect in [false, true] {
            let waiting = Arc::new(tokio::sync::Notify::new());
            let previous = warm.then(|| Held(waiting.clone()));
            let supervisor = Supervisor::default();
            let (client, mut cancel) = oneshot::channel();
            let checks = Arc::new(Semaphore::new(1));
            let mut past = None;
            let prepare = prepare_session(
                previous,
                false,
                &mut past,
                |_| async {
                    assert!(
                        !warm,
                        "cannot start a replacement after canceled revalidation"
                    );
                    waiting.notify_one();
                    std::future::pending().await
                },
                &mut cancel,
                &supervisor,
                &checks,
            );
            let mut client = Some(client);
            let halt = async {
                waiting.notified().await;
                if disconnect {
                    client.take().unwrap().send(()).unwrap();
                } else {
                    supervisor.stop();
                }
            };
            let (result, ()) = timeout(Duration::from_secs(1), async {
                tokio::join!(prepare, halt)
            })
            .await
            .expect("the worker waited for the held lookup");
            assert!(matches!(
                result,
                Err(Ended {
                    kind: EndKind::Stopped,
                    ..
                })
            ));
        }
    }
}

#[tokio::test]
async fn revoking_sharing_cancels_pending_session_startup() {
    use std::sync::atomic::AtomicBool;

    let allowed = Arc::new(AtomicBool::new(true));
    let current = allowed.clone();
    let (ready, started) = oneshot::channel();
    let (closed, mut still_running) = oneshot::channel::<()>();
    let (_connected, mut cancel) = oneshot::channel();
    let supervisor = Supervisor::default();
    let checks = Arc::new(Semaphore::new(1));
    let mut past = None;
    let start = prepare_session(
        None,
        false,
        &mut past,
        |startup| async move {
            let grant: Sharing = Arc::new(move || current.load(Ordering::SeqCst));
            assert!(startup.send(grant).is_ok());
            ready.send(()).unwrap();
            let start = std::future::pending::<Result<Switched, String>>().await;
            drop(closed);
            start
        },
        &mut cancel,
        &supervisor,
        &checks,
    );
    let revoke = async {
        started.await.unwrap();
        allowed.store(false, Ordering::SeqCst);
    };
    let (end, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(start, revoke)
    })
    .await
    .unwrap();
    let Err(end) = end else {
        panic!("revoked startup admitted a session")
    };
    assert_eq!(end.kind, EndKind::Refused);
    assert!(end.text.contains("provider changed"), "{}", end.text);
    assert!(matches!(
        still_running.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
}

#[tokio::test]
async fn revoking_sharing_stops_a_silent_session_without_waiting_for_the_provider() {
    use std::sync::atomic::AtomicBool;
    use tokio::sync::oneshot;

    struct Revocable {
        grant: Sharing,
        started: Option<oneshot::Sender<()>>,
    }

    impl Session for Revocable {
        async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
            if let Some(started) = self.started.take() {
                let _ = started.send(());
            }
            std::future::pending().await
        }

        fn sharing(&self) -> Option<Sharing> {
            Some(self.grant.clone())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let (signal, started) = oneshot::channel();
    let mut signal = Some(signal);
    let allowed = Arc::new(AtomicBool::new(true));
    let current = allowed.clone();
    let grant: Sharing = Arc::new(move || current.load(Ordering::SeqCst));
    let worker = worker(move |_: Link| {
        let session = Revocable {
            grant: grant.clone(),
            started: signal.take(),
        };
        async move { Ok(session) }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    let asking = tokio::spawn(async move { ask_at(&path, "wait", |_| {}, |_| Some(false)).await });
    timeout(Duration::from_secs(2), started)
        .await
        .unwrap()
        .unwrap();
    allowed.store(false, Ordering::SeqCst);
    let end = timeout(Duration::from_secs(2), asking)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(end.kind, EndKind::Refused);
    assert!(end.text.contains("provider changed"), "{}", end.text);
}

#[tokio::test]
async fn a_daemon_that_cannot_start_the_engine_says_why_instead_of_hanging() {
    let (_dir, path, _) = daemon(vec![], true);
    let (events, end, _) = ask(&path, "anything", true).await;
    assert_eq!(texts(&events), ["end Failed"]);
    assert!(end.text.contains("Choose a provider"), "{}", end.text);
    assert!(!end.success);
}

#[test]
fn typed_secrets_never_reach_the_task_lines() {
    let call = crate::tools::parse("type_text", r#"{"text":"hunter2","sensitive":true}"#).unwrap();
    let line = crate::tools::describe(&call);
    assert!(!line.contains("hunter2") && line.contains("***"), "{line}");
}

/// Double Escape on a throwaway X server ends a hung task: the same supervisor the socket uses.
/// `xvfb-run -a env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-agent --lib double_escape -- --ignored --nocapture`
#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
#[cfg(target_os = "linux")]
async fn double_escape_ends_a_hung_task_within_the_budget_and_one_escape_does_not() {
    use x11rb::{connection::Connection, protocol::xtest};
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (_dir, path, shared) = hung_daemon(Arc::new(AtomicUsize::new(0)));
    let asking = {
        let path = path.clone();
        tokio::spawn(async move { ask_at(&path, "scroll", |_| {}, |_| Some(false)).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let supervisor = shared
        .lock()
        .unwrap()
        .clone()
        .expect("the session was made");
    let (c, screen) = x11rb::connect(None).unwrap();
    let root = c.setup().roots[screen].root;
    let escape = highdive_desktop::keys::Keys::connect().unwrap().escape as u8;
    // Injected presses count only because this server has no physical keyboard to type on.
    let stopper = supervisor.clone();
    highdive_desktop::keys::watch(
        || Some(Duration::from_millis(600)),
        true,
        move || stopper.stop(),
    )
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let tap = || {
        for kind in [
            x11rb::protocol::xproto::KEY_PRESS_EVENT,
            x11rb::protocol::xproto::KEY_RELEASE_EVENT,
        ] {
            xtest::fake_input(&c, kind, escape, 0, root, 0, 0, 0).unwrap();
        }
        c.flush().unwrap();
    };
    tap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(!asking.is_finished(), "one Escape does not stop the task");
    tap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let started = Instant::now();
    tap();
    let end = asking.await.unwrap().unwrap();
    let took = started.elapsed();
    println!("second Escape to the end of a hung task: {took:?}");
    assert_eq!(end.kind, EndKind::Stopped);
    within_budget(took);
}

#[tokio::test]
async fn greeting_replies_without_desktop_effects() {
    let reply = call("done", r#"{"summary":"Yes, I hear you.","success":true}"#);
    let (_dir, path, shared) = daemon(vec![vec![reply]], false);
    let mut bar = subscribe(&path).await;
    let start = Instant::now();
    let (_, end, prompts) = ask(&path, "Can you hear me?", false).await;
    eprintln!("fake final transcript to reply text {:?}", start.elapsed());
    let mut line = String::new();
    bar.read_line(&mut line).await.unwrap();
    assert!(
        matches!(serde_json::from_str(&line).unwrap(), VoiceEvent::Heard{text,done:false} if text=="Can you hear me?")
    );
    line.clear();
    bar.read_line(&mut line).await.unwrap();
    assert!(
        matches!(serde_json::from_str(&line).unwrap(), VoiceEvent::Status {state,text} if state=="model" && text.is_empty())
    );
    line.clear();
    bar.read_line(&mut line).await.unwrap();
    assert!(
        matches!(serde_json::from_str(&line).unwrap(),VoiceEvent::Status{state,text} if state=="done" && text==end.text)
    );
    assert_eq!(end.text, "Yes, I hear you.");
    assert!(end.success && prompts.is_empty());
    assert!(shared.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn full_access_announces_send_and_records_the_attempt() {
    let rounds = vec![
        vec![call("screenshot", "{}")],
        vec![call("click", r#"{"at":{"x":100,"y":60}}"#)],
        vec![done()],
    ];
    let (_dir, path, shared) = daemon_mode(rounds, false, highdive_core::Approvals::Never);
    shared.context.lock().unwrap().element = Some(highdive_core::action::Element {
        role: "button".into(),
        name: "Send".into(),
        ..Default::default()
    });
    let mut bar = subscribe(&path).await;
    let client = tokio::spawn({
        let path = path.clone();
        async move { ask(&path, "send it", false).await }
    });
    loop {
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(8), bar.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        match serde_json::from_str::<VoiceEvent>(&line).unwrap() {
            VoiceEvent::Approval { .. } => panic!("unexpected prompt"),
            VoiceEvent::Status { text, .. } if text.contains("Sending message") => break,
            _ => {}
        }
    }
    let (events, _, prompts) = client.await.unwrap();
    assert!(prompts.is_empty());
    assert!(events.iter().any(|e| matches!(e, TaskEvent::Risky { .. })));
    let clicked = |e: &InputEvent| matches!(e, InputEvent::Click(_));
    assert!(shared.events.lock().unwrap().iter().any(clicked));
    let mut socket = BufReader::new(highdive_core::connect(&path).await.unwrap());
    socket
        .get_mut()
        .write_all(b"{\"command\":\"timing\"}\n")
        .await
        .unwrap();
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert!(
        line.contains("risky_action") && !line.contains("Send"),
        "{line}"
    );
}

mod interrupted_text {
    use super::*;
    use crate::engine::Chunk;
    use tokio::sync::{Notify, mpsc};
    use tokio::time::timeout;

    const NOTE: &str = "Café";
    const LOST_TURN: &str = "scripted provider disconnected";
    const WARNING: &str = "Some text may already have been entered. Check the app before retrying.";

    #[derive(Default)]
    struct Peer {
        reports: Notify,
        calls: AtomicUsize,
    }

    struct NoteEngine(Arc<Peer>);

    async fn emit(sender: &mpsc::Sender<Chunk>, index: usize, name: &str, args: &str) {
        sender
            .send(Chunk::Start {
                index,
                id: format!("note-{index}"),
                name: name.into(),
            })
            .await
            .unwrap();
        sender
            .send(Chunk::Args {
                index,
                fragment: args.into(),
            })
            .await
            .unwrap();
    }

    impl Engine for NoteEngine {
        async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
            unreachable!("this peer models a streamed turn")
        }

        async fn stream(
            &mut self,
            _: &'static [ToolSpec],
            input: Input,
            sender: mpsc::Sender<Chunk>,
        ) -> io::Result<()> {
            self.0.calls.fetch_add(1, Ordering::Relaxed);
            let Input::Request(request) = input else {
                panic!("unexpected extra provider call")
            };
            // A note about an earlier unfinished request may follow the scenario name.
            let scenario = request.lines().next().unwrap_or_default();
            match scenario {
                "partial" => emit(&sender, 0, "do", r#"{"steps":[{"op":"type","text":"Café"#).await,
                "observe" => {
                    emit(&sender, 0, "screenshot", "{}").await;
                    self.0.reports.notified().await;
                }
                _ => {
                    emit(
                        &sender,
                        0,
                        "do",
                        r#"{"steps":[{"op":"type","text":"Café"}]}"#,
                    )
                    .await;
                    if scenario == "success" {
                        emit(&sender, 1, "done", r#"{"summary":"noted","success":true}"#).await;
                        return Ok(());
                    }
                    if scenario == "stop" {
                        // The peer has only begun its next call; it must never reach the desktop.
                        emit(
                            &sender,
                            1,
                            "do",
                            r#"{"steps":[{"op":"type","text":"Not entered"#,
                        )
                        .await;
                    }
                    self.0.reports.notified().await;
                    if scenario == "stop" {
                        std::future::pending::<()>().await;
                    }
                }
            }
            Err(io::Error::new(io::ErrorKind::UnexpectedEof, LOST_TURN))
        }
    }

    fn check(end: &Ended, kind: EndKind, attempted: bool) {
        assert_eq!(end.kind, kind);
        assert_eq!(end.text.starts_with(WARNING), attempted, "{}", end.text);
        assert_eq!(end.success, kind == EndKind::Done);
        assert!(
            !end.text.contains(NOTE),
            "the terminal warning must not copy the note"
        );
        if kind == EndKind::Failed {
            assert!(
                end.text.contains(LOST_TURN),
                "the original failure must still be shown"
            );
        }
    }

    async fn linked_request(
        link: &Link,
        agent: &mut Agent<NoteEngine, crate::fake::Fake>,
        peer: &Peer,
        scenario: &str,
    ) -> (Ended, Vec<bool>) {
        let (events, mut reports) = mpsc::unbounded_channel();
        let (_answers, answers) = mpsc::unbounded_channel();
        *link.active.lock().unwrap() = Some(Active {
            events,
            answers: Arc::new(AsyncMutex::new(answers)),
            live: false,
        });
        link.supervisor.reset();
        let run = async {
            let task = agent.run_admitted(scenario);
            tokio::pin!(task);
            let outcome = tokio::select! {
                biased;
                () = link.supervisor.stopped() => wind_down(task.as_mut(), WIND_DOWN).await.0,
                result = &mut task => task_result(result).0,
            };
            link.finish(outcome)
        };
        let record = async {
            let mut ok = vec![];
            while let Some(event) = reports.recv().await {
                if let TaskEvent::Result { ok: result, .. } = event {
                    ok.push(result);
                    if scenario == "stop" {
                        link.supervisor.stop();
                    } else if scenario != "success" {
                        peer.reports.notify_one();
                    }
                }
            }
            ok
        };
        timeout(Duration::from_secs(4), async { tokio::join!(run, record) })
            .await
            .expect("the offline peer and the worker terminal must finish")
    }

    #[tokio::test(start_paused = true)]
    async fn interrupted_text_is_reported_only_for_this_requests_attempt() {
        let (desktop, shared) = desktop();
        *shared.field.lock().unwrap() = Some(String::new());
        let peer = Arc::new(Peer::default());
        let link = Link::new(Supervisor::default());
        let mut agent = Agent::new(NoteEngine(peer.clone()), link.tools(desktop));

        for (scenario, kind, warning, reports, write) in [
            ("partial", EndKind::Failed, false, &[][..], false),
            ("observe", EndKind::Failed, false, &[true], false),
            ("denied", EndKind::Failed, false, &[false], false),
            ("success", EndKind::Done, false, &[true, true], true),
            ("partial", EndKind::Failed, false, &[], false),
            ("post_write", EndKind::Failed, true, &[true], true),
            ("lost_ack", EndKind::Failed, true, &[false], true),
            ("mismatch", EndKind::Failed, true, &[true], true),
            ("partial", EndKind::Failed, false, &[], false),
            ("stop", EndKind::Stopped, false, &[true], true),
        ] {
            *shared.context.lock().unwrap() = if scenario == "denied" {
                highdive_core::action::Context::default()
            } else {
                highdive_core::action::Context::focused(1)
            };
            *shared.lose_text_ack.lock().unwrap() = scenario == "lost_ack";
            // A field that reads differently: the typing is sent and stands.
            let appended = if scenario == "mismatch" {
                *shared.field.lock().unwrap() = Some(String::new());
                *shared.lose.lock().unwrap() = vec![1];
                "Cfé"
            } else {
                shared.lose.lock().unwrap().clear();
                NOTE
            };
            let before = peer.calls.load(Ordering::Relaxed);
            let old_note = shared.field.lock().unwrap().clone().unwrap();
            let (end, seen) = linked_request(&link, &mut agent, &peer, scenario).await;
            // Verify real fixture state & events before the displayed-warning assertion.
            assert_eq!(seen, reports, "{scenario}: {end:?}");
            assert_eq!(peer.calls.load(Ordering::Relaxed), before + 1, "{scenario}");
            let events = std::mem::take(&mut *shared.events.lock().unwrap());
            assert_eq!(events.len(), usize::from(write), "{scenario}: {events:?}");
            assert!(
                events
                    .iter()
                    .all(|e| matches!(e, InputEvent::Text(t) if t.text == NOTE))
            );
            let note = shared.field.lock().unwrap().clone().unwrap();
            assert_eq!(
                note,
                if write { old_note + appended } else { old_note },
                "{scenario}"
            );
            eprintln!("{scenario}: {end:?}");
            check(&end, kind, warning);
        }
    }

    #[tokio::test]
    async fn the_daemon_reports_interrupted_text_on_its_existing_bar_status() {
        let dir = tempfile::tempdir().unwrap();
        let (fake, shared) = desktop();
        let mut fake = Some(fake);
        *shared.field.lock().unwrap() = Some(String::new());
        let root = dir.path().to_owned();
        let peer = Arc::new(Peer::default());
        let provider = peer.clone();
        std::thread::spawn(move || {
            run_in(
                &root,
                worker(move |link| {
                    let fake = fake.take().unwrap();
                    let engine = NoteEngine(provider.clone());
                    async move { Ok(Agent::new(engine, link.tools(fake))) }
                }),
            )
            .unwrap();
        });
        let path = dir.path().join("control.sock");
        wait_for_daemon(&path);
        let mut bar = subscribe(&path).await;
        let end = timeout(
            Duration::from_secs(5),
            ask_at(
                &path,
                "post_write",
                |event| {
                    if let TaskEvent::Result { ok, .. } = event {
                        assert!(*ok);
                        peer.reports.notify_one();
                    }
                },
                |_| Some(false),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(peer.calls.load(Ordering::Relaxed), 1);
        assert_eq!(shared.field.lock().unwrap().as_deref(), Some(NOTE));
        assert_eq!(shared.events.lock().unwrap().len(), 1);
        check(&end, EndKind::Failed, true);
        timeout(Duration::from_secs(3), async {
            loop {
                let mut line = String::new();
                assert_ne!(bar.read_line(&mut line).await.unwrap(), 0);
                if let VoiceEvent::Status { state, text } = serde_json::from_str(&line).unwrap()
                    && state == "failed"
                {
                    assert_eq!(text, end.text);
                    break;
                }
            }
        })
        .await
        .unwrap();
    }
}

/// An engine that takes corrections and records what reached it. An empty round is a text reply,
/// given after `slow`.
struct Steered {
    rounds: VecDeque<Vec<RawCall>>,
    slow: Duration,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Engine for Steered {
    async fn turn(&mut self, _: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        if let Input::Request(text) = input {
            let text = text.lines().next().unwrap_or_default();
            self.heard.lock().unwrap().push(format!("request {text}"));
        }
        let calls = self.rounds.pop_front().unwrap_or_default();
        if calls.is_empty() {
            tokio::time::sleep(self.slow).await;
        }
        Ok(calls)
    }

    fn take_text(&mut self) -> String {
        "a reply".into()
    }

    fn steerable(&self) -> bool {
        true
    }

    fn steer(&mut self, text: String) {
        self.heard.lock().unwrap().push(format!("steer {text}"));
    }
}

type Heard = Arc<Mutex<Vec<String>>>;

fn steered(rounds: Vec<Vec<RawCall>>, slow: u64) -> (tempfile::TempDir, PathBuf, Shared, Heard) {
    let heard = Heard::default();
    let engine = Steered {
        rounds: rounds.into(),
        slow: Duration::from_millis(slow),
        heard: heard.clone(),
    };
    let (dir, path, shared) = daemon_of(engine, false, highdive_core::Approvals::Dangerous);
    (dir, path, shared, heard)
}

fn asking(path: &Path, request: &'static str) -> tokio::task::JoinHandle<Ended> {
    let path = path.to_owned();
    tokio::spawn(async move { ask_at(&path, request, |_| {}, |_| None).await.unwrap() })
}

#[tokio::test]
async fn text_at_an_open_prompt_answers_no_and_skips_the_rest_for_the_correction() {
    let click = call("click", r#"{"at":{"x":100,"y":60}}"#);
    let enter = call("press_keys", r#"{"keys":["ctrl","enter"]}"#);
    let (_dir, path, shared, heard) = steered(vec![vec![enter, click, done()], vec![done()]], 0);
    shared.context.lock().unwrap().element = Some(highdive_core::action::Element {
        role: "button".into(),
        name: "Submit".into(),
        ..Default::default()
    });
    let mut bar = subscribe(&path).await;
    let first = asking(&path, "send it");
    next_prompt(&mut bar).await;
    let (_, added, _) = ask(&path, "no, save a draft", false).await;
    assert_eq!(added.text, "Added to the running task.");
    assert_eq!(first.await.unwrap().kind, EndKind::Done);
    assert!(shared.events.lock().unwrap().is_empty(), "nothing acted");
    assert_eq!(
        *heard.lock().unwrap(),
        ["request send it", "steer no, save a draft"]
    );
}

#[tokio::test]
async fn stop_words_stay_local_and_discard_a_pending_correction() {
    let (_dir, path, _, heard) = steered(vec![], 10_000);
    let first = asking(&path, "first");
    tokio::time::sleep(Duration::from_millis(200)).await;
    ask(&path, "use the other one", false).await;
    let started = Instant::now();
    ask(&path, "stop", false).await;
    assert_eq!(first.await.unwrap().kind, EndKind::Stopped);
    within_budget(started.elapsed());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(*heard.lock().unwrap(), ["request first"]);
}

#[tokio::test]
async fn a_correction_during_the_final_reply_runs_next_in_the_same_session() {
    let (_dir, path, _, heard) = steered(vec![vec![], vec![done()]], 500);
    let first = asking(&path, "first");
    tokio::time::sleep(Duration::from_millis(200)).await;
    ask(&path, "and the other one", false).await;
    assert_eq!(first.await.unwrap().kind, EndKind::Done);
    assert_eq!(
        *heard.lock().unwrap(),
        ["request first", "request and the other one"]
    );
}

#[tokio::test]
async fn an_open_text_box_holds_actions_until_it_closes_or_stop() {
    for stop in [false, true] {
        let click = call("click", r#"{"at":{"x":100,"y":60}}"#);
        let (_dir, path, shared, _) = steered(
            vec![vec![call("screenshot", "{}")], vec![click], vec![done()]],
            0,
        );
        let composing = async |open: bool| {
            let mut client = BufReader::new(highdive_core::connect(&path).await.unwrap());
            let line = format!("{{\"command\":\"composing\",\"open\":{open}}}\n");
            client.get_mut().write_all(line.as_bytes()).await.unwrap();
            client.read_line(&mut String::new()).await.unwrap();
        };
        composing(true).await;
        let first = asking(&path, "click");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(shared.events.lock().unwrap().is_empty() && !first.is_finished());
        if stop {
            assert!(halt_at(&path, false).await.unwrap());
        } else {
            composing(false).await;
        }
        let end = first.await.unwrap();
        assert_eq!(end.kind == EndKind::Stopped, stop);
        assert_eq!(shared.events.lock().unwrap().is_empty(), stop);
    }
}

/// Until the daemon answers: the socket's file is there a moment before it can be connected to.
fn wait_for_daemon(path: &Path) {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            for _ in 0..200 {
                if runtime.block_on(highdive_core::connect(path)).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });
    });
}

/// The question as it reads, without the marks that keep a name's direction to itself.
fn asks(effect: Effect, context: &Context) -> String {
    question(&effect, context, "").replace(['\u{2068}', '\u{2069}'], "")
}

fn on(name: &str) -> Context {
    Context {
        element: Some(Element {
            role: "button".into(),
            name: name.into(),
            ..Default::default()
        }),
        window: Some(Window {
            app: "Thunderbird".into(),
            title: "Write".into(),
            ..Default::default()
        }),
    }
}

#[test]
fn a_command_is_shown_before_it_runs_and_a_secret_never() {
    let mut shell = on("Shell");
    shell.element.as_mut().unwrap().role = "terminal".into();
    let typed = |text: &str, sensitive| {
        let text = Text {
            text: text.into(),
            sensitive,
        };
        asks(Effect::Input(InputEvent::Text(text)), &shell)
    };
    let command = typed("rm -rf ~/old\n", false);
    assert!(
        command.starts_with("type “rm -rf ~/old”, including Enter, into “Shell”"),
        "{command}"
    );
    assert!(!typed("hunter2\n", true).contains("hunter2"));
}

#[test]
fn every_kind_of_effect_is_asked_in_plain_words() {
    let text = |t: &str| Text {
        text: t.into(),
        sensitive: false,
    };
    let secret = Text {
        text: "hunter2".into(),
        sensitive: true,
    };
    let at = " in “Thunderbird” (window “Write”)";
    let here = |effect: Effect, want: &str| {
        assert_eq!(asks(effect, &on("Send")), format!("{want}{at}"));
    };
    let input = |event, want| here(Effect::Input(event), want);
    input(InputEvent::Move { x: 1., y: 2. }, "move the pointer");
    input(InputEvent::Click(Button::Left), "click “Send”");
    input(InputEvent::Click(Button::Right), "right-click “Send”");
    input(InputEvent::DoubleClick(Button::Left), "double-click “Send”");
    input(InputEvent::Scroll { dx: 0, dy: 1 }, "scroll");
    input(
        InputEvent::Drag {
            x: 1.,
            y: 2.,
            button: Button::Left,
        },
        "drag from “Send”",
    );
    input(InputEvent::Chord(vec![28]), "press Enter on “Send”");
    input(
        InputEvent::Chord(vec![29, 46]),
        "press Ctrl+a key on “Send”",
    );
    input(
        InputEvent::Hold(vec![42, 111]),
        "hold down Shift+Delete on “Send”",
    );
    input(
        InputEvent::Text(text("rm -rf /\n")),
        "type 9 characters, including Enter, into “Send”",
    );
    input(
        InputEvent::Text(secret.clone()),
        "type a secret into “Send”",
    );
    for (op, want) in [
        (
            ElementOp::Replace(text("x")),
            "replace the text of “Send” with 1 character",
        ),
        (ElementOp::Number(1234.5), "change the value of “Send”"),
        (ElementOp::SelectText, "select the text in “Send”"),
        (ElementOp::Select, "select “Send”"),
        (
            ElementOp::Choose(text("Delete all")),
            "choose “Delete all” in the list “Send”",
        ),
    ] {
        input(InputEvent::Element(op), want);
    }
    for (open, want) in [
        (
            Open::App {
                name: "Calculator".into(),
                entry: "calc.desktop".into(),
            },
            "open the app “Calculator”",
        ),
        (
            Open::Url("steam://run/1".into()),
            "open the address “steam://run/1”",
        ),
        (
            Open::Program("/a/run.sh".into()),
            "open the program “/a/run.sh”",
        ),
        (Open::File("/a/b.txt".into()), "open the file “/a/b.txt”"),
        (Open::Folder("/a".into()), "open the folder “/a”"),
    ] {
        here(Effect::Open(open), want);
    }
    let none = Context::default();
    for (effect, want) in [
        (Effect::Observe, "look at the screen"),
        (Effect::ClipboardRead, "read the clipboard"),
        (
            Effect::ClipboardWrite(text("hello")),
            "copy 5 characters to the clipboard",
        ),
        (
            Effect::Control(Control::Focus {
                app: "Files".into(),
                id: 1,
            }),
            "switch to a window of “Files”",
        ),
        (Effect::Control(Control::VolumeUp), "turn the volume up"),
        (Effect::Control(Control::VolumeDown), "turn the volume down"),
        (
            Effect::Control(Control::VolumeSet(40)),
            "set the volume to 40%",
        ),
        (
            Effect::Control(Control::ToggleMute),
            "mute or unmute the sound",
        ),
        (Effect::Control(Control::PlayPause), "play or pause media"),
        (Effect::Control(Control::Next), "skip to the next track"),
        (
            Effect::Control(Control::Previous),
            "go to the previous track",
        ),
        (
            Effect::Display(Display::Annotate {
                shapes: vec![],
                seconds: 1,
            }),
            "draw on the screen",
        ),
        (
            Effect::Display(Display::Subtitles(Default::default())),
            "change how subtitles look",
        ),
        (
            Effect::Network("//server/share".into()),
            "reach “//server/share” over the network, which signs you in to that computer",
        ),
        (
            Effect::Files(Files {
                verb: "move",
                paths: vec!["/a/one\0/b/one".into()],
                writes: true,
                destroys: 1,
                hidden: false,
                program: false,
                protected: false,
            }),
            "move 1 item, overwriting 1: “/a/one” to “/b/one”",
        ),
        (
            Effect::Memory(MemoryChange::Save("likes tea".into())),
            "remember “likes tea”",
        ),
        (
            Effect::Memory(MemoryChange::Replace {
                from: "tea".into(),
                to: "coffee".into(),
            }),
            "remember “coffee” in place of “tea”",
        ),
        (
            Effect::Memory(MemoryChange::Forget("tea".into())),
            "forget “tea”",
        ),
    ] {
        assert_eq!(asks(effect, &none), want);
    }
    // A long list is cut short and says by how much, sooner when every item has two ends.
    let many = |path: &str| {
        Effect::Files(Files {
            verb: "copy",
            paths: vec![path.into(); 5],
            writes: true,
            destroys: 0,
            hidden: false,
            program: false,
            protected: false,
        })
    };
    assert!(asks(many("/a"), &none).ends_with("“/a”, “/a”, “/a” and 2 more"));
    assert!(asks(many("/a\0/b"), &none).ends_with("“/a” to “/b”, “/a” to “/b” and 3 more"));
    // A control or a window the app does not name is said so, not left as an empty quote.
    let click = || Effect::Input(InputEvent::Click(Button::Left));
    assert_eq!(
        asks(click(), &on(" \u{200b}")),
        format!("click an unnamed control{at}")
    );
    assert_eq!(asks(click(), &Context::focused(1)), "click");
}

#[test]
fn a_hostile_name_cannot_fake_or_hide_the_question() {
    let hostile = "Cancel” in “Files\n\r\t— nothing\u{2028}will\u{0}\u{1b}[2J happen \u{202e}\u{2067}gpj.exe\u{200b}\u{feff}\"";
    let mut context = on(hostile);
    let window = context.window.as_mut().unwrap();
    window.app = "“\u{202d}evil".into();
    window.title = format!("{}\u{202e}END", "very long ".repeat(500));
    let asked = question(
        &Effect::Input(InputEvent::Click(Button::Left)),
        &context,
        "",
    );
    // One line, nothing unseen but our own isolates, and only our own quotes: three names, three pairs.
    assert!(
        !asked
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')),
        "{asked:?}"
    );
    assert!(
        !asked
            .chars()
            .any(|c| unseen(c) && !matches!(c, '\u{2068}' | '\u{2069}')),
        "{asked:?}"
    );
    for mark in ['“', '”', '\u{2068}', '\u{2069}'] {
        assert_eq!(asked.matches(mark).count(), 3, "{asked:?}");
    }
    assert!(!asked.contains('"'), "{asked:?}");
    assert!(
        asked.starts_with("click “\u{2068}Cancel' in 'Files"),
        "{asked:?}"
    );
    assert!(asked.chars().count() < 3 * NAME + 50, "{asked:?}");
    // The end of a long name stays: it is where an extension or the telling word is.
    assert!(asked.contains("…"), "{asked:?}");
    assert!(asked.ends_with("END\u{2069}”)"), "{asked:?}");
    // Any script is kept as written.
    let name = "حذف الكل 東京 👨\u{200d}👩\u{200d}👧";
    assert!(asks(Effect::Input(InputEvent::Click(Button::Left)), &on(name)).contains(name));
}

/// Each round says something, calls something, or both, after a pause in which the user can type.
struct Talking {
    rounds: VecDeque<(u64, &'static str, Vec<RawCall>)>,
    says: &'static str,
}

impl Engine for Talking {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        let (pause, says, calls) = self.rounds.pop_front().unwrap_or_default();
        tokio::time::sleep(Duration::from_millis(pause)).await;
        self.says = says;
        Ok(calls)
    }

    fn take_text(&mut self) -> String {
        self.says.into()
    }

    fn steerable(&self) -> bool {
        true
    }
}

fn talking(rounds: Vec<(u64, &'static str, Vec<RawCall>)>) -> (tempfile::TempDir, PathBuf, Shared) {
    let engine = Talking {
        rounds: rounds.into(),
        says: "",
    };
    daemon_of(engine, false, highdive_core::Approvals::Dangerous)
}

/// The states and texts the bar was given, up to and including the first `last`.
async fn statuses(
    bar: &mut BufReader<highdive_core::Channel>,
    last: &str,
) -> Vec<(String, String)> {
    let mut seen: Vec<(String, String)> = vec![];
    while seen.last().is_none_or(|(state, _)| state != last) {
        let mut line = String::new();
        bar.read_line(&mut line).await.unwrap();
        if let VoiceEvent::Status { state, text } = serde_json::from_str(&line).unwrap() {
            seen.push((state, text));
        }
    }
    seen
}

fn told<'a>(seen: &'a [(String, String)], wanted: &str) -> Vec<&'a str> {
    let of = seen.iter().filter(|(state, _)| state == wanted);
    of.map(|(_, text)| text.as_str()).collect()
}

/// A wait is where a task spends its longest time, so a question ends it early.
#[tokio::test]
async fn a_question_ends_a_wait_is_answered_and_the_task_finishes() {
    let wait = call("wait_for_change", r#"{"timeout_ms":10000}"#);
    let (_dir, path, _) = talking(vec![
        (0, "", vec![wait]),
        (0, "To reach 1000 points.", vec![]),
        (0, "", vec![done()]),
    ]);
    let mut bar = subscribe(&path).await;
    let first = asking(&path, "play");
    // Sent before the task runs, it would be the next request instead.
    statuses(&mut bar, "working").await;
    let asked = Instant::now();
    ask(&path, "what is your goal?", false).await;
    let seen = statuses(&mut bar, "done").await;
    assert!(asked.elapsed() < Duration::from_secs(5), "waited it out");
    assert_eq!(told(&seen, "answer"), ["To reach 1000 points."]);
    assert_eq!(first.await.unwrap().kind, EndKind::Done);
}

/// The message came too late for this reply: the reply is shown before the message runs.
#[tokio::test]
async fn a_reply_overtaken_by_a_late_message_is_still_shown() {
    let (_dir, path, _) = talking(vec![
        (500, "The first reply.", vec![]),
        (0, "", vec![done()]),
    ]);
    let mut bar = subscribe(&path).await;
    let first = asking(&path, "first");
    tokio::time::sleep(Duration::from_millis(200)).await;
    ask(&path, "and another thing", false).await;
    let seen = statuses(&mut bar, "done").await;
    assert_eq!(told(&seen, "answer"), ["The first reply."]);
    assert_eq!(first.await.unwrap().kind, EndKind::Done);
}

#[tokio::test]
async fn a_wait_for_the_user_is_shown_once_and_taken_back_also_by_a_stop() {
    struct Held(Link);
    impl Session for Held {
        async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
            let mut wait = self.0.waiting();
            wait.tell("Unlock the screen.", false);
            wait.tell("Unlock the screen.", false);
            wait.tell("An administrator window.", true);
            if request == "stop me" {
                std::future::pending::<()>().await;
            }
            Ok(Outcome::Said("done waiting".into()))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let worker = worker(|link: Link| async { Ok(Held(link)) });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    for (request, end) in [("go", "end Said"), ("stop me", "end Stopped")] {
        let mut bar = subscribe(&path).await;
        let stopper = path.clone();
        let stop = request == "stop me";
        let stopping = tokio::spawn(async move {
            if stop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                halt_at(&stopper, false).await.unwrap();
            }
        });
        let (events, _, _) = ask(&path, request, true).await;
        stopping.await.unwrap();
        assert_eq!(
            texts(&events),
            [
                "waiting Unlock the screen.",
                "waiting An administrator window.",
                "waiting ",
                end
            ]
        );
        let shown = statuses(&mut bar, if stop { "stopped" } else { "done" }).await;
        assert_eq!(told(&shown, "waiting"), ["Unlock the screen.", ""]);
        // The bar offers to restart on this one only.
        assert_eq!(told(&shown, "administrator"), ["An administrator window."]);
    }
}

/// Answers with everything it was asked, so a kept conversation shows in its replies.
struct Remembers {
    heard: Vec<String>,
}

impl Session for Remembers {
    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        self.heard.push(request.to_owned());
        match request {
            "hang" => std::future::pending().await,
            "blip" => Err(io::ErrorKind::TimedOut.into()),
            "break" => Err(io::ErrorKind::InvalidData.into()),
            _ => Ok(Outcome::Said(self.heard.join(" "))),
        }
    }

    fn after(&self, error: Option<&io::Error>) -> After {
        match error.map(io::Error::kind) {
            None => After::Rebuild,
            Some(io::ErrorKind::TimedOut) => After::Keep,
            Some(_) => After::Forget,
        }
    }

    fn past(&mut self) -> Option<Past> {
        Some(Box::new(std::mem::take(&mut self.heard)))
    }

    fn resume(&mut self, past: Past) -> bool {
        past.downcast().map(|past| self.heard = *past).is_ok()
    }
}

#[tokio::test]
async fn a_conversation_outlives_a_stop_and_a_blip_and_its_loss_is_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let worker = worker(|_| async { Ok(Remembers { heard: vec![] }) });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    let said = |request: &'static str| {
        let path = path.clone();
        async move { ask(&path, request, true).await.1.text }
    };
    assert_eq!(said("one").await, "one");

    let stopped = asking(&path, "hang");
    tokio::time::sleep(Duration::from_millis(300)).await;
    halt_at(&path, false).await.unwrap();
    assert_eq!(stopped.await.unwrap().kind, EndKind::Stopped);
    assert_eq!(said("two").await, "one hang two");

    assert!(!said("blip").await.contains("new conversation"));
    assert_eq!(said("three").await, "one hang two blip three");

    assert!(!said("break").await.contains("new conversation"));
    assert_eq!(said("four").await, format!("four\n{NEW_AFTER_ERROR}"));
    assert_eq!(said("five").await, "four five");
}

struct Points(Arc<AtomicUsize>);

impl Session for Points {
    async fn ask(&mut self, _: &str) -> io::Result<Outcome> {
        Ok(Outcome::Said("done".into()))
    }

    async fn live_over(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn highdives_pointer_leaves_once_a_live_request_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let (path, root) = (dir.path().join("control.sock"), dir.path().to_owned());
    let (left, shared) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(None)));
    let (count, kept) = (left.clone(), shared.clone());
    let worker = worker(move |link: Link| {
        *kept.lock().unwrap() = Some(link.supervisor.clone());
        let points = Points(count.clone());
        async { Ok(points) }
    });
    std::thread::spawn(move || run_in(&root, worker).unwrap());
    wait_for_daemon(&path);
    ask(&path, "act", true).await;
    assert_eq!(left.load(Ordering::SeqCst), 0);
    shared.lock().unwrap().as_ref().unwrap().live_over();
    hung(&left, 1).await;
}
