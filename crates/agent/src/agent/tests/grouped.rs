//! Grouped actions and the progress limit, through the whole agent loop.
use super::*;
use crate::{agent::STUCK, engine::ToolResult};
use highdive_core::action::{Context, Element};

fn act(steps: serde_json::Value) -> Vec<RawCall> {
    vec![call(
        0,
        "do",
        &serde_json::json!({ "steps": steps }).to_string(),
    )]
}

fn key(k: &str) -> serde_json::Value {
    serde_json::json!({"op": "key", "keys": [k]})
}

fn text(t: &str) -> serde_json::Value {
    serde_json::json!({"op": "type", "text": t})
}

fn click(x: u32) -> serde_json::Value {
    serde_json::json!({"op": "click", "at": {"x": x, "y": 60}})
}

async fn group(
    steps: serde_json::Value,
    approve: bool,
    fixture: impl FnOnce(&Shared),
) -> (Vec<ToolResult>, Shared, Outcome) {
    let (mut tools, shared) = crate::fake::tools(approve);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    fixture(&shared);
    let mut engine = Recording::new(vec![act(steps), done()]);
    let seen = engine.results.clone();
    engine.inner.paid = None;
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    let results = std::mem::take(&mut *seen.lock().unwrap());
    (results, shared, outcome)
}

struct Recording {
    inner: Rounds,
    results: Arc<Mutex<Vec<ToolResult>>>,
}

impl Recording {
    fn new(script: Vec<Vec<RawCall>>) -> Self {
        Self {
            inner: Rounds::new(script),
            results: Arc::default(),
        }
    }
}

impl Engine for Recording {
    async fn turn(&mut self, tools: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        if let Input::Results(v) = &input {
            self.results.lock().unwrap().extend(v.iter().cloned());
        }
        self.inner.turn(tools, input).await
    }
    fn finish_turn(&mut self, results: Vec<ToolResult>) {
        self.results.lock().unwrap().extend(results);
    }
}

fn typed(shared: &Shared) -> Vec<String> {
    events(shared)
        .into_iter()
        .filter_map(|e| match e {
            InputEvent::Text(t) => Some(t.text),
            InputEvent::Chord(_) => Some("<key>".into()),
            InputEvent::Click(_) => Some("<click>".into()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn steps_run_in_order_and_one_view_comes_back() {
    let steps = serde_json::json!([text("a"), key("a"), text("b")]);
    let (results, shared, _) = group(steps, true, |_| {}).await;
    assert_eq!(typed(&shared), ["a", "<key>", "b"]);
    assert!(
        results[0].ok && results[0].image.is_some(),
        "{}",
        results[0].text
    );
    assert!(
        results[0].text.starts_with("Ran 3 of 3 actions."),
        "{}",
        results[0].text
    );
}

#[tokio::test]
async fn a_failed_step_ends_the_group_and_the_report_says_what_ran() {
    let steps = serde_json::json!([text("a"), key("nosuchkey"), text("b")]);
    let (results, shared, _) = group(steps, true, |_| {}).await;
    assert_eq!(typed(&shared), ["a"]);
    let r = &results[0];
    assert!(!r.ok && r.image.is_some(), "{}", r.text);
    for part in [
        "Ran 2 of 3",
        "2 key failed: ",
        ". Stopped at step 2 key",
        "Not run: 3 type",
    ] {
        assert!(r.text.contains(part), "{part}: {}", r.text);
    }
    assert!(*shared.pointer_released.lock().unwrap() > 0);
}

#[tokio::test]
async fn positions_are_skipped_once_the_view_changed_and_keys_still_run() {
    let steps = serde_json::json!([click(100), key("a"), click(200), text("never")]);
    let (results, shared, _) = group(steps, true, |_| {}).await;
    assert_eq!(typed(&shared), ["<click>", "<key>"]);
    assert!(
        results[0].text.contains("Step 3 click skipped"),
        "{}",
        results[0].text
    );
    assert!(
        results[0].text.contains("Not run: 3 click, 4 type"),
        "{}",
        results[0].text
    );
    // On a view that stays put, the same positions still mean the same things.
    let steps = serde_json::json!([click(100), click(200)]);
    let (results, shared, _) = group(steps, true, |s| *s.inert.lock().unwrap() = true).await;
    assert_eq!(typed(&shared), ["<click>", "<click>"]);
    // Only the last step is verified, so an inert screen shows up there.
    assert!(
        results[0].text.starts_with("Ran 2 of 2"),
        "{}",
        results[0].text
    );
}

#[tokio::test(start_paused = true)]
async fn done_counts_only_when_the_checked_result_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join("there.txt");
    std::fs::write(&there, "").unwrap();
    let file = |path: std::path::PathBuf| serde_json::json!({"op": "check", "target": path});
    let control = |name: &str| serde_json::json!({"op": "check", "element": name});
    for (check, ends) in [
        (file(there), true),
        (file(dir.path().join("missing.txt")), false),
        (control("Saved"), true),
        (control("Sent"), false),
    ] {
        let (mut tools, shared) = crate::fake::tools(true);
        assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
        *shared.elements.lock().unwrap() = Some(vec![highdive_desktop::elements::Element {
            role: "listitem",
            name: "Saved".into(),
            rect: highdive_desktop::capture::filter::Rect {
                x: 10,
                y: 10,
                width: 40,
                height: 20,
            },
            handle: None,
            borrowed: false,
        }]);
        let mut batch = crate::stream::Batch::default();
        let args = serde_json::json!({"steps": [key("down"), check], "done": "Saved."}).to_string();
        let result = batch.dispatch(&mut tools, "1", "do", &args).await;
        let text = &result.text;
        assert_eq!((result.ok, tools.has_ended()), (ends, ends), "{text}");
    }
}

#[tokio::test]
async fn a_refused_part_of_a_step_stops_the_rest_and_reports_what_ran() {
    let steps = serde_json::json!([
        {"op": "type", "at": {"x": 100, "y": 60}, "text": "hi", "enter": true},
        {"op": "key", "keys": "a"},
    ]);
    // Enter is a press of its own, so it is asked about as a submission of its own.
    let message = |s: &Shared| {
        let mut context = Context::focused(1);
        context.element = Some(Element {
            role: "entry".into(),
            name: "Message".into(),
            ..Default::default()
        });
        *s.context.lock().unwrap() = context;
    };
    let (results, shared, _) = group(steps, false, message).await;
    assert_eq!(typed(&shared), ["<click>", "hi"]);
    assert_eq!(*shared.approvals.lock().unwrap(), 1);
    let text = &results[0].text;
    for part in [
        "Ran 3 of 4 actions",
        "1 type/type_text: text input sent",
        "Stopped at step 1 type/press_keys",
        "Not run: 2 key",
    ] {
        assert!(!results[0].ok && text.contains(part), "{part}: {text}");
    }
}

#[tokio::test]
async fn a_yes_covers_one_step_of_a_group_and_a_no_ends_it() {
    let send = |s: &Shared| {
        *s.inert.lock().unwrap() = true;
        let mut context = Context::focused(1);
        context.element = Some(Element {
            role: "push button".into(),
            name: "Send".into(),
            ..Default::default()
        });
        *s.context.lock().unwrap() = context;
    };
    let steps = serde_json::json!([click(100), click(200)]);
    let (results, shared, _) = group(steps.clone(), true, send).await;
    assert_eq!(typed(&shared), ["<click>", "<click>"]);
    assert_eq!(*shared.approvals.lock().unwrap(), 2, "each send is asked");
    assert!(
        results[0].text.starts_with("Ran 2 of 2"),
        "{}",
        results[0].text
    );
    let (results, shared, outcome) = group(steps, false, send).await;
    assert!(typed(&shared).is_empty());
    assert!(
        results[0].text.contains("did not approve"),
        "{}",
        results[0].text
    );
    assert!(
        results[0].text.contains("Not run: 2 click"),
        "{}",
        results[0].text
    );
    assert!(matches!(outcome, Outcome::Done { success: false, .. }));
}

#[tokio::test]
async fn a_declined_hidden_field_gets_nothing_from_inside_a_group() {
    let steps = serde_json::json!([key("a"), text("secret"), key("a")]);
    let (mut tools, shared) = crate::fake::tools(false);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    let mut context = Context::focused(1);
    context.element = Some(Element {
        role: "password text".into(),
        name: "Password".into(),
        ..Default::default()
    });
    *shared.context.lock().unwrap() = context;
    let outcome = Agent::new(Rounds::new(vec![act(steps)]), tools)
        .run("go")
        .await
        .unwrap();
    assert_eq!(typed(&shared), Vec::<String>::new());
    assert!(
        matches!(outcome, Outcome::Done { success: false, .. }),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_stop_between_steps_runs_nothing_more_and_releases_the_pointer() {
    let steps = serde_json::json!([text("a"), text("b"), text("c")]);
    let (mut tools, shared) = crate::fake::tools(true);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    // The user takes over while the first step is being sent.
    *shared.pointer_session.lock().unwrap() = true;
    *shared.owner_moves_during.lock().unwrap() = Some(false);
    let outcome = Agent::new(Rounds::new(vec![act(steps)]), tools)
        .run("go")
        .await
        .unwrap();
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(typed(&shared), ["a"]);
    assert!(*shared.pointer_released.lock().unwrap() > 0);
}

#[tokio::test]
async fn a_task_that_changes_nothing_pauses_and_continue_resumes_it() {
    let (tools, shared) = setup().await;
    *shared.inert.lock().unwrap() = true;
    let mut engine = Rounds::new(vec![]);
    engine.endless = Some(vec![call(0, "click", AT)]);
    let seen = engine.seen.clone();
    let mut agent = Agent::new(engine, tools);
    assert_eq!(
        agent.run("go").await.unwrap(),
        Outcome::Paused(STUCK.into())
    );
    assert_eq!(seen.lock().unwrap().len(), 4, "the same click, four times");
    agent.engine.endless = None;
    agent.engine.script.push_back(done());
    assert!(matches!(
        agent.run("continue").await.unwrap(),
        Outcome::Done { .. }
    ));
    // The model is told what the user was told, or it would repeat the dead end.
    assert!(seen.lock().unwrap()[4].contains("try a different way"));
    // Looking again while something loads is not repeating an action.
    let (tools, _) = setup().await;
    let mut script = vec![vec![call(0, "screenshot", "{}")]; 6];
    script.push(done());
    let outcome = Agent::new(Rounds::new(script), tools)
        .run("go")
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Done { .. }), "{outcome:?}");
    // Nor is the same wait on a screen that stays as it is, such as a long installation.
    let (tools, shared) = setup().await;
    *shared.inert.lock().unwrap() = true;
    let wait = act(serde_json::json!([{"op": "wait", "ms": 20}]));
    let mut script = vec![wait; 6];
    script.push(done());
    let outcome = Agent::new(Rounds::new(script), tools)
        .run("go")
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Done { .. }), "{outcome:?}");
    // Different calls that find nothing new get longer, and then pause too.
    let (tools, _) = setup().await;
    let script = (0..20)
        .map(|i| {
            let args = format!(r#"{{"region":{{"x":{i},"y":0,"w":10,"h":10}}}}"#);
            vec![call(0, "zoom", &args)]
        })
        .collect();
    let engine = Rounds::new(script);
    let seen = engine.seen.clone();
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(outcome, Outcome::Paused(STUCK.into()));
    assert!((8..=10).contains(&seen.lock().unwrap().len()));
}
