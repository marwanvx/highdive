use super::*;
use crate::{engine::RawCall, fake::*, tools::ToolSpec};
use highdive_core::action::InputEvent;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc::Sender;

fn start(index: usize, name: &str) -> Chunk {
    Chunk::Start {
        index,
        id: format!("c{index}"),
        name: name.into(),
    }
}

fn args(index: usize, fragment: &str) -> Chunk {
    Chunk::Args {
        index,
        fragment: fragment.into(),
    }
}

const MOVE: &str = r#"{"steps":[{"op":"hover","at":{"x":100,"y":60}}]}"#;
const CLICK: &str = r#"{"steps":[{"op":"click","at":{"x":100,"y":60}}]}"#;

/// Sends a script, pausing at `hold_until_dispatched` until the desktop has acted.
struct Scripted {
    script: Vec<Chunk>,
    /// Wait for the first dispatch before sending the chunk at this position.
    hold_until_dispatched: Option<(usize, Arc<tokio::sync::Notify>)>,
    log: Arc<Mutex<Vec<String>>>,
    fail_after: Option<usize>,
}

impl Scripted {
    fn new(script: Vec<Chunk>) -> Self {
        Self {
            script,
            hold_until_dispatched: None,
            log: Arc::default(),
            fail_after: None,
        }
    }
}

impl Engine for Scripted {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        unreachable!("streamed")
    }

    async fn stream(
        &mut self,
        _: &'static [ToolSpec],
        _: Input,
        out: Sender<Chunk>,
    ) -> io::Result<()> {
        for (n, chunk) in std::mem::take(&mut self.script).into_iter().enumerate() {
            if self.fail_after == Some(n) {
                return Err(io::Error::other("connection lost"));
            }
            if let Some((at, dispatched)) = &self.hold_until_dispatched
                && *at == n
            {
                tokio::time::timeout(Duration::from_secs(2), dispatched.notified())
                    .await
                    .map_err(|_| {
                        io::Error::other("no action started while the model was still writing")
                    })?;
            }
            if let Chunk::Start { index, .. } = &chunk {
                self.log
                    .lock()
                    .unwrap()
                    .push(format!("engine sends call {index}"));
            }
            out.send(chunk).await.unwrap();
        }
        Ok(())
    }
}

async fn shot(tools: &mut Tools<Fake>) {
    assert!(
        tools
            .run("s", crate::tools::parse("screenshot", "{}").unwrap())
            .await
            .ok
    );
}

fn drive(engine: &mut Scripted, tools: &mut Tools<Fake>) -> io::Result<Vec<ToolResult>> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            shot(tools).await;
            run_turn(engine, tools, Input::Request("go".into())).await
        })
}

fn events(s: &Shared) -> Vec<InputEvent> {
    std::mem::take(&mut *s.events.lock().unwrap())
}

#[test]
fn scanner_finds_the_end_of_an_object_split_anywhere() {
    let text = r#"{"text":"a } \" { b","n":{"k":[1,2]}}"#;
    for step in 1..=text.len() {
        let mut scan = Scanner::default();
        let pieces: Vec<_> = text
            .as_bytes()
            .chunks(step)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect();
        let closed: Vec<_> = pieces.iter().map(|p| scan.push(p)).collect();
        assert!(
            closed[..closed.len() - 1].iter().all(|c| !c),
            "step {step} closed early"
        );
        assert!(closed[closed.len() - 1], "step {step}");
    }
    let mut scan = Scanner::default();
    assert!(scan.push("  {} \n"));
    assert_eq!(scan.depth, 0);
    assert!(scan.push("x"), "closed stays closed");
}

#[test]
fn action_one_starts_before_action_three_arrives() {
    let (mut tools, shared) = tools(true);
    let (a, b) = MOVE.split_at(9);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, a),
        args(0, b),
        start(1, "do"),
        // Position 5 is call 2: it must not be sent until call 0 has reached the desktop.
        args(1, MOVE),
        start(2, "do"),
        args(2, MOVE),
    ]);
    engine.hold_until_dispatched = Some((5, shared.dispatched.clone()));
    let log = engine.log.clone();
    let results = drive(&mut engine, &mut tools).unwrap();
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|r| r.ok), "{results:?}");
    assert_eq!(events(&shared).len(), 3);
    assert_eq!(
        *log.lock().unwrap(),
        [
            "engine sends call 0",
            "engine sends call 1",
            "engine sends call 2"
        ]
    );
}

#[test]
fn a_call_without_arguments_runs_in_order_at_clean_turn_end() {
    let (mut tools, shared) = tools(true);
    let mut engine = Scripted::new(vec![
        start(0, "screenshot"),
        start(1, "do"),
        args(1, MOVE),
        start(2, "screenshot"),
    ]);
    let results = drive(&mut engine, &mut tools).unwrap();
    assert_eq!(
        results
            .iter()
            .map(|r| (r.id.as_str(), r.ok))
            .collect::<Vec<_>>(),
        [("c0", true), ("c1", true), ("c2", true)]
    );
    assert_eq!(events(&shared).len(), 1);
}

#[test]
fn a_failed_call_cancels_the_rest_of_the_turn() {
    let (mut tools, shared) = tools(true);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, MOVE),
        start(1, "bash"),
        args(1, r#"{"command":"rm -rf ~"}"#),
        start(2, "do"),
        args(2, MOVE),
    ]);
    let results = drive(&mut engine, &mut tools).unwrap();
    assert_eq!(
        results.iter().map(|r| r.ok).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert!(results[1].text.contains("unknown tool"));
    assert!(results[2].text.contains("skipped"));
    assert_eq!(
        events(&shared).len(),
        1,
        "the call after the rejected one never ran"
    );

    let (mut tools, shared) = self::tools(false);
    *shared.context.lock().unwrap() = highdive_core::action::Context {
        element: Some(highdive_core::action::Element {
            role: "push button".into(),
            name: "Send".into(),
            ..Default::default()
        }),
        ..highdive_core::action::Context::focused(1)
    };
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, CLICK),
        start(1, "do"),
        args(1, CLICK),
    ]);
    let results = drive(&mut engine, &mut tools).unwrap();
    assert_eq!(
        results.iter().map(|r| r.ok).collect::<Vec<_>>(),
        [false, false]
    );
    assert_eq!(
        events(&shared).len(),
        1,
        "only the move ran: the unapproved click stops the batch"
    );
}

#[test]
fn a_dropped_connection_never_runs_a_half_written_call() {
    let (mut tools, shared) = tools(true);
    let (a, _) = MOVE.split_at(12);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, MOVE),
        start(1, "do"),
        args(1, a),
        args(1, MOVE),
    ]);
    engine.fail_after = Some(4);
    assert!(drive(&mut engine, &mut tools).is_err());
    assert_eq!(events(&shared).len(), 1, "only the complete call ran");
}

#[test]
fn text_after_the_closing_brace_changes_nothing() {
    let (mut tools, shared) = tools(true);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, MOVE),
        args(0, " and also rm -rf"),
    ]);
    let results = drive(&mut engine, &mut tools).unwrap();
    // The object closed first, so it ran; the tail cannot alter or repeat it.
    assert_eq!(events(&shared).len(), 1);
    assert_eq!(results.len(), 1);
}

#[test]
fn engines_that_cannot_stream_still_work() {
    struct Whole;
    impl Engine for Whole {
        async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
            let call = |id: &str, name: &str, args: &str| RawCall {
                id: id.into(),
                name: name.into(),
                args: args.into(),
            };
            Ok(vec![call("a", "do", MOVE), call("b", "screenshot", "")])
        }
    }
    let (mut tools, shared) = tools(true);
    let results = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            shot(&mut tools).await;
            run_turn(&mut Whole, &mut tools, Input::Request("go".into())).await
        });
    assert!(results.unwrap().iter().all(|r| r.ok));
    assert_eq!(events(&shared).len(), 1);
}

#[test]
fn interleaved_calls_wait_for_their_own_arguments() {
    let (mut tools, shared) = tools(true);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, &MOVE[..9]),
        start(1, "do"),
        args(1, MOVE),
        args(0, &MOVE[9..]),
    ]);
    let results = drive(&mut engine, &mut tools).unwrap();
    assert!(results.iter().all(|r| r.ok), "{results:?}");
    assert_eq!(events(&shared).len(), 2);
}

#[test]
fn a_duplicate_receipt_cannot_repeat_an_effect_or_run_its_tail() {
    let (mut tools, shared) = tools(true);
    let mut engine = Scripted::new(vec![
        start(0, "do"),
        args(0, MOVE),
        Chunk::Start {
            index: 1,
            id: "c0".into(),
            name: "do".into(),
        },
        args(1, MOVE),
        start(2, "do"),
        args(2, MOVE),
    ]);
    assert!(drive(&mut engine, &mut tools).is_err());
    assert_eq!(events(&shared).len(), 1);
}

#[test]
fn after_a_window_switch_only_keyboard_steps_of_the_same_reply_follow() {
    let switch = r#"{"steps":[{"op":"focus","app":"Editor"}]}"#;
    for (next, follows) in [
        (r#"{"steps":[{"op":"type","text":"new"}]}"#, true),
        (CLICK, false),
        (
            r#"{"steps":[{"op":"type","at":{"x":1,"y":1},"text":"stale"}]}"#,
            false,
        ),
    ] {
        let (mut t, s) = tools(true);
        *s.windows.lock().unwrap() = vec![highdive_desktop::open_windows::Window {
            id: 2,
            app: "Editor".into(),
            title: "Test".into(),
            package: String::new(),
        }];
        let mut engine = Scripted::new(vec![
            start(0, "do"),
            args(0, switch),
            start(1, "do"),
            args(1, next),
        ]);
        let results = drive(&mut engine, &mut t).unwrap();
        assert!(results[0].ok, "{}", results[0].text);
        assert_eq!(results[1].ok, follows, "{next}: {}", results[1].text);
        assert_eq!(!events(&s).is_empty(), follows, "{next}");
        if !follows {
            assert!(results[1].text.contains("do changed the window first"));
        }
    }
}

#[tokio::test]
async fn recovery_never_retargets_queued_input_to_an_unseen_window() {
    let (mut tools, shared) = tools(true);
    shot(&mut tools).await;
    *shared.context.lock().unwrap() = highdive_core::action::Context::focused(77);
    let mut batch = Batch::default();
    let shot = batch.dispatch(&mut tools, "1", "screenshot", "{}").await;
    assert!(shot.image.is_some());
    let keys = batch
        .dispatch(
            &mut tools,
            "2",
            "do",
            r#"{"steps":[{"op":"key","keys":"enter"}]}"#,
        )
        .await;
    assert!(!keys.ok && events(&shared).is_empty());
}

#[tokio::test]
async fn recovery_does_not_repeat_an_explicit_failed_capture() {
    use highdive_core::task::Phase;
    let (tools, shared) = tools(true);
    *shared.capture_error.lock().unwrap() = true;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut tools = tools.with_progress(move |phase| tx.send(phase).unwrap());
    let mut batch = Batch::default();
    let mut result = batch.dispatch(&mut tools, "1", "screenshot", "{}").await;
    batch.feedback(&mut tools, &mut result).await;
    assert!(!result.ok && result.image.is_none());
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [
            Phase::CallValidated,
            Phase::Capture,
            Phase::CaptureFailed,
            Phase::DispatchFinished
        ]
    );
}

#[tokio::test]
async fn a_failed_look_never_passes_on_a_picture_from_before_an_action() {
    for acts in [true, false] {
        let (mut tools, shared) = tools(true);
        shot(&mut tools).await;
        let mut batch = Batch::default();
        let mut results = vec![batch.dispatch(&mut tools, "1", "screenshot", "{}").await];
        if acts {
            results.push(batch.dispatch(&mut tools, "2", "do", CLICK).await);
            *shared.capture_error.lock().unwrap() = true;
            results.push(batch.dispatch(&mut tools, "3", "screenshot", "{}").await);
            assert!(results[1].ok && !results[2].ok);
        } else {
            let plan = r#"{"steps":["one"],"current":1}"#;
            results.push(batch.dispatch(&mut tools, "2", "plan", plan).await);
        }
        batch.keep_final_observation(&mut results);
        assert_eq!(results.last().unwrap().image.is_some(), !acts);
    }
}

#[test]
fn the_engine_is_offered_the_catalogue_and_nothing_outside_it_runs() {
    struct One(Option<(&'static str, &'static str)>);
    impl Engine for One {
        async fn turn(
            &mut self,
            offered: &'static [ToolSpec],
            _: Input,
        ) -> io::Result<Vec<RawCall>> {
            let names: Vec<_> = offered.iter().map(|t| t.name).collect();
            assert_eq!(
                names,
                crate::tools::catalogue()
                    .iter()
                    .map(|t| t.name)
                    .collect::<Vec<_>>()
            );
            for banned in [
                "bash",
                "shell",
                "exec",
                "run_command",
                "apply_patch",
                "web_search",
            ] {
                assert!(!names.contains(&banned));
            }
            assert!(!names.iter().any(|n| n.starts_with("mcp")));
            Ok(self
                .0
                .take()
                .map(|(name, args)| RawCall {
                    id: "1".into(),
                    name: name.into(),
                    args: args.into(),
                })
                .into_iter()
                .collect())
        }
    }
    // One per turn: a failed call would cancel the ones after it for that reason alone.
    for call in [
        ("shell", r#"{"command":"rm -rf ~"}"#),
        ("bash", r#"{"cmd":"ls"}"#),
        ("mcp__fs__read_file", r#"{"path":"/etc/passwd"}"#),
        ("apply_patch", "{}"),
        ("web_search", r#"{"q":"x"}"#),
        ("click_all_the_things", "{}"),
        (
            "do",
            r#"{"steps":[{"op":"open","target":"term","command":"rm -rf ~"}]}"#,
        ),
        (
            "do",
            r#"{"steps":[{"op":"type","text":"ls","shell":true}]}"#,
        ),
    ] {
        let (mut tools, shared) = tools(true);
        let results = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                shot(&mut tools).await;
                run_turn(
                    &mut One(Some(call)),
                    &mut tools,
                    Input::Request("go".into()),
                )
                .await
            })
            .unwrap();
        assert!(results.len() == 1 && !results[0].ok, "{} ran", call.0);
        assert!(events(&shared).is_empty(), "{}", call.0);
    }
}

const DONE: &str = r#"{"summary":"all set","success":true}"#;
const SWITCH: &str = r#"{"steps":[{"op":"focus","app":"Editor"}]}"#;

fn with_editor() -> (Tools<Fake>, Shared) {
    let (t, s) = tools(true);
    *s.windows.lock().unwrap() = vec![highdive_desktop::open_windows::Window {
        id: 2,
        app: "Editor".into(),
        title: "Test".into(),
        package: String::new(),
    }];
    (t, s)
}

#[tokio::test(start_paused = true)]
async fn done_after_the_agents_own_window_change_counts_and_takes_no_view() {
    let (mut tools, shared) = with_editor();
    shot(&mut tools).await;
    let mut batch = Batch::default();
    assert!(batch.dispatch(&mut tools, "1", "do", SWITCH).await.ok);
    // A look before `done` would now fail and void it.
    *shared.capture_error.lock().unwrap() = true;
    let done = batch.dispatch(&mut tools, "2", "done", DONE).await;
    assert!(done.ok && tools.has_ended(), "{}", done.text);
}

#[tokio::test(start_paused = true)]
async fn done_does_not_count_after_anything_that_did_not_happen() {
    let fails = r#"{"steps":[{"op":"focus","app":"Missing"}]}"#;
    let opens = r#"{"steps":[{"op":"open","target":"calculator"}]}"#;
    for (why, first) in [
        ("failed step", vec![("do", fails)]),
        ("launch without focus", vec![("do", opens)]),
        ("skipped call", vec![("do", SWITCH), ("do", CLICK)]),
        ("correction", vec![("do", MOVE)]),
        ("stop", vec![("do", MOVE)]),
    ] {
        let (mut tools, _) = with_editor();
        shot(&mut tools).await;
        let supervisor = tools.supervisor();
        supervisor.open();
        let mut batch = Batch::default();
        for (name, args) in first {
            batch.dispatch(&mut tools, "1", name, args).await;
        }
        match why {
            "correction" => assert!(supervisor.steer("not that one")),
            "stop" => supervisor.stop(),
            _ => {}
        }
        let done = batch.dispatch(&mut tools, "2", "done", DONE).await;
        assert!(!done.ok && !tools.has_ended(), "{why}: {}", done.text);
    }
}
