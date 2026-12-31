use super::*;
use crate::spend::{Billing, Meter, Spend, Tokens};
use crate::{
    engine::{Input, RawCall},
    fake::*,
    tools::{ToolSpec, parse},
};
use highdive_core::action::InputEvent;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

fn call(id: usize, name: &str, args: &str) -> RawCall {
    let (name, args) = crate::tools::as_step(name, args);
    RawCall {
        id: format!("c{id}"),
        name,
        args,
    }
}

const AT: &str = r#"{"at":{"x":100,"y":60}}"#;

fn moves(n: usize) -> Vec<RawCall> {
    (0..n).map(|i| call(i, "move", AT)).collect()
}

fn done() -> Vec<RawCall> {
    vec![call(0, "done", r#"{"summary":"all set","success":true}"#)]
}

#[tokio::test]
async fn each_reply_is_reported_with_the_actions_it_asked_for() {
    let seen: Arc<Mutex<Vec<(u32, u32)>>> = Arc::default();
    let heard = seen.clone();
    let (tools, _) = tools(true);
    let tools = tools.with_progress(move |phase| {
        if let highdive_core::task::Phase::Reply(reply) = phase {
            assert_eq!(reply.input, None, "a scripted engine has no tokens");
            heard.lock().unwrap().push((reply.actions, reply.looks));
        }
    });
    let steps = format!(
        r#"{{"steps":[{{"op":"hover","at":{at}}},{{"op":"hover","at":{at}}},{{"op":"hover","at":{at}}}]}}"#,
        at = r#"{"x":100,"y":60}"#
    );
    let mut two = moves(1);
    two.push(call(9, "do", &steps));
    let looks = vec![
        call(0, "screenshot", "{}"),
        call(1, "wait_for_change", r#"{"timeout_ms":1}"#),
    ];
    let engine = Rounds::new(vec![two, looks, done()]);
    Agent::new(engine, tools).run("move").await.unwrap();
    // Actions asked for, and how many of them only looked or waited.
    assert_eq!(*seen.lock().unwrap(), [(4, 0), (2, 2), (1, 0)]);
}

/// A model that lists what is left could mostly still do it. Once it did nothing more, it means it.
#[tokio::test]
async fn a_failed_done_ends_the_task_only_when_nothing_was_done_since() {
    let gives_up = |remaining: &str| {
        let args = format!(r#"{{"summary":"half of it","success":false{remaining}}}"#);
        vec![call(0, "done", &args)]
    };
    for (left, end) in [
        (
            "",
            Outcome::Done {
                summary: "half of it".into(),
                success: false,
            },
        ),
        (
            r#","remaining":"the rest""#,
            Outcome::Partial("half of it the rest".into()),
        ),
    ] {
        let engine = Rounds::new(vec![
            moves(1),
            gives_up(left),
            moves(1),
            gives_up(left),
            gives_up(left),
        ]);
        let seen = engine.seen.clone();
        let outcome = Agent::new(engine, tools(true).0).run("go").await.unwrap();
        assert_eq!(outcome, end);
        assert_eq!(seen.lock().unwrap().len(), 5, "asked to go on twice");
    }
}

struct Rounds {
    script: VecDeque<Vec<RawCall>>,
    endless: Option<Vec<RawCall>>,
    seen: Arc<Mutex<Vec<String>>>,
    paid: Option<(Billing, Tokens)>,
    says: String,
    /// Runs at the start of every round, like a user pressing pause while the model writes.
    hook: Option<Box<dyn FnMut(usize) + Send>>,
    silent_at: Option<usize>,
}

impl Rounds {
    fn new(script: Vec<Vec<RawCall>>) -> Self {
        Self {
            script: script.into(),
            endless: None,
            seen: Arc::default(),
            paid: None,
            says: String::new(),
            hook: None,
            silent_at: None,
        }
    }
}

impl Engine for Rounds {
    fn billing(&self) -> Billing {
        self.paid.clone().map_or(Billing::Plan, |(b, _)| b)
    }

    fn take_text(&mut self) -> String {
        self.says.clone()
    }

    fn take_usage(&mut self) -> Tokens {
        self.paid.as_ref().map_or_else(Tokens::default, |(_, t)| *t)
    }

    async fn turn(&mut self, _: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        let mut seen = self.seen.lock().unwrap();
        seen.push(match input {
            // The clock is real here, so only say that it was told.
            Input::Request(r) => match r.split_once("\nNow: ") {
                Some((r, _)) => {
                    let words = r.trim_end_matches("\n\n[Added by Highdive, not the user's words]");
                    format!("request {words} +now")
                }
                None => format!("request {r}"),
            },
            Input::Results(v) => format!(
                "results {} ok {} image {}",
                v.len(),
                v.iter().filter(|r| r.ok).count(),
                v.last().is_some_and(|r| r.image.is_some())
            ),
        });
        let round = seen.len();
        drop(seen);
        if let Some(hook) = &mut self.hook {
            hook(round);
        }
        if self.silent_at == Some(round) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(self
            .script
            .pop_front()
            .or_else(|| self.endless.clone())
            .unwrap_or_default())
    }
}

async fn setup() -> (Tools<Fake>, Shared) {
    let (mut tools, shared) = tools(true);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    (tools, shared)
}

fn events(s: &Shared) -> Vec<InputEvent> {
    std::mem::take(&mut *s.events.lock().unwrap())
}

#[tokio::test(flavor = "current_thread")]
async fn a_batch_is_cut_at_eight_and_ends_with_a_fresh_frame() {
    let engine = Rounds::new(vec![moves(10), done()]);
    let seen = engine.seen.clone();
    let (tools, shared) = setup().await;
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(
        outcome,
        Outcome::Done {
            summary: "all set".into(),
            success: true
        }
    );
    assert_eq!(events(&shared).len(), 8, "calls 9 and 10 never ran");
    assert_eq!(
        *seen.lock().unwrap(),
        ["request go +now", "results 10 ok 8 image true"]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn done_and_ask_user_end_the_task_and_cancel_the_rest_of_the_batch() {
    let ask = vec![
        call(0, "move", AT),
        call(1, "ask_user", r#"{"question":"which one?"}"#),
        call(2, "move", AT),
    ];
    let (tools, shared) = setup().await;
    let mut agent = Agent::new(Rounds::new(vec![ask]), tools);
    assert_eq!(
        agent.run("go").await.unwrap(),
        Outcome::Asked("which one?".into())
    );
    assert_eq!(events(&shared).len(), 1, "nothing runs after the question");
    // The model may also stop talking without calling done: that is not a success.
    let (tools, _) = setup().await;
    let mut agent = Agent::new(Rounds::new(vec![vec![]]), tools);
    assert_eq!(agent.run("go").await.unwrap(), Outcome::Said(String::new()));
}

#[tokio::test(start_paused = true)]
async fn work_that_changes_the_screen_runs_on_to_the_ceiling_and_continue_carries_on() {
    let mut engine = Rounds::new(vec![]);
    engine.endless = Some(moves(1));
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    let mut agent = Agent::new(engine, tools);
    assert_eq!(
        agent.run("go").await.unwrap(),
        Outcome::Paused("Paused after 1000 steps. Say continue.".into())
    );
    assert_eq!(seen.lock().unwrap().len(), 1001);
    // Say continue: a request with a fresh budget; the engine keeps the conversation.
    agent.engine.endless = None;
    agent.engine.script.push_back(done());
    assert!(matches!(
        agent.run("continue").await.unwrap(),
        Outcome::Done { .. }
    ));
    // The pause ended without done, so the model is told its actions may have run.
    assert!(
        seen.lock().unwrap()[1001]
            .starts_with("request continue\n[Previous request ended before done.")
    );
}

fn during_round_one(engine: &mut Rounds, act: impl Fn() + Send + 'static) {
    engine.hook = Some(Box::new(move |round| {
        if round == 1 {
            act();
        }
    }));
}

#[tokio::test(flavor = "current_thread")]
async fn a_picture_followed_by_a_reading_in_one_reply_still_reaches_the_model() {
    let looks = vec![
        call(0, "screenshot", "{}"),
        call(1, "plan", r#"{"steps":["one","two"],"current":1}"#),
    ];
    let engine = Rounds::new(vec![moves(1), looks, done()]);
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "request go +now",
            "results 1 ok 1 image true",
            "results 2 ok 2 image true"
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_provider_that_stays_silent_pauses_the_task_and_keeps_the_conversation() {
    let mut engine = Rounds::new(vec![moves(1), done()]);
    engine.silent_at = Some(2);
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    let mut agent = Agent::new(engine, tools);
    let end = agent.run("go").await.unwrap();
    assert_eq!(end, Outcome::Paused(NO_ANSWER.into()));
    assert!(matches!(
        agent.run("continue").await.unwrap(),
        Outcome::Done { .. }
    ));
    // The next request says that the first one may have acted.
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.starts_with("request continue\n[Previous request ended before done."));
}

#[tokio::test(flavor = "current_thread")]
async fn pause_reaches_streamed_calls_through_the_executor() {
    let mut engine = Rounds::new(vec![moves(3), done()]);
    let (tools, shared) = setup().await;
    let sup = tools.supervisor();
    during_round_one(&mut engine, move || sup.pause());
    let mut agent = Agent::new(engine, tools);
    assert_eq!(
        agent.run("go").await.unwrap(),
        Outcome::Paused("Paused. Say continue.".into())
    );
    assert!(events(&shared).is_empty(), "paused before the first call");
    assert_eq!(
        *shared.approvals.lock().unwrap(),
        0,
        "a paused task does not even ask the user"
    );
}

#[tokio::test]
async fn a_text_only_round_that_was_paused_or_stopped_keeps_its_bill_not_its_reply() {
    for pause in [true, false] {
        let mut engine = Rounds::new(vec![vec![], done()]);
        engine.paid = luna();
        let (tools, shared) = setup().await;
        let supervisor = tools.supervisor();
        during_round_one(&mut engine, move || {
            if pause {
                supervisor.pause();
            } else {
                supervisor.stop();
            }
        });
        let spend = Spend::new(Meter::open(None, 10_000, 0).unwrap());
        let mut agent = Agent::new(engine, tools).with_spend(spend.clone());
        let expected = if pause {
            Outcome::Paused("Paused. Say continue.".into())
        } else {
            Outcome::Stopped
        };
        assert_eq!(agent.run("go").await.unwrap(), expected);
        assert!(events(&shared).is_empty());
        assert_eq!(spend.today().paid_requests, 1);
        assert!(spend.today().nano_usd > 0);
        if pause {
            assert_eq!(
                agent.run("continue").await.unwrap(),
                Outcome::Done {
                    summary: "all set".into(),
                    success: true,
                }
            );
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn stop_ends_the_task_and_no_call_after_it_runs() {
    let mut engine = Rounds::new(vec![moves(3), done()]);
    let (tools, shared) = setup().await;
    let sup = tools.supervisor();
    during_round_one(&mut engine, move || sup.stop());
    let mut agent = Agent::new(engine, tools);
    assert_eq!(agent.run("go").await.unwrap(), Outcome::Stopped);
    assert!(events(&shared).is_empty());
}

fn luna() -> Option<(Billing, Tokens)> {
    let billing = Billing::Paid {
        provider: "openai".into(),
        model: "gpt-6-luna".into(),
    };
    // 10 cents a round.
    let tokens = Tokens {
        input: 1_000_000,
        ..Tokens::default()
    };
    Some((billing, tokens))
}

#[tokio::test(flavor = "current_thread")]
async fn paid_requests_stop_at_the_cap() {
    let mut engine = Rounds::new(vec![]);
    engine.endless = Some(moves(1));
    engine.paid = luna();
    let seen = engine.seen.clone();
    let (tools, shared) = setup().await;
    // 25 cents: rounds one to three cost 30, the fourth is refused before anything is sent.
    let spend = Spend::new(Meter::open(None, 25, 0).unwrap());
    let mut agent = Agent::new(engine, tools).with_spend(spend.clone());
    let Outcome::Refused(why) = agent.run("go").await.unwrap() else {
        panic!("the cap must refuse")
    };
    assert!(
        why.contains("Daily spend cap reached") && why.contains("Nothing was sent"),
        "{why}"
    );
    assert_eq!(seen.lock().unwrap().len(), 3, "no fourth request was made");
    assert_eq!(events(&shared).len(), 3);
    assert_eq!(spend.today().paid_requests, 3);
}

struct Broken(Rounds);

impl Engine for Broken {
    fn billing(&self) -> Billing {
        self.0.billing()
    }

    fn take_usage(&mut self) -> Tokens {
        self.0.take_usage()
    }

    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        Err(io::Error::other("connection lost"))
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_round_that_fails_is_still_billed_and_one_that_never_finished_is_billed_once() {
    let mut rounds = Rounds::new(vec![]);
    rounds.paid = luna();
    let (tools, _) = setup().await;
    let spend = Spend::new(Meter::open(None, 10_000, 0).unwrap());
    let mut agent = Agent::new(Broken(rounds), tools).with_spend(spend.clone());
    assert!(agent.run("go").await.is_err());
    assert_eq!(spend.today().paid_requests, 1);
    assert!(spend.today().nano_usd > 0);
    // A round dropped by a stop is billed when the session is interrupted, and only if it used tokens.
    agent.bill(true).unwrap();
    assert_eq!(spend.today().paid_requests, 2);
    let mut idle = Rounds::new(vec![]);
    idle.paid = Some((luna().unwrap().0, Tokens::default()));
    let (tools, _) = setup().await;
    let mut agent = Agent::new(idle, tools).with_spend(spend.clone());
    agent.bill(true).unwrap();
    assert_eq!(
        spend.today().paid_requests,
        2,
        "nothing was used, nothing counted"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn plan_turns_are_counted_never_priced() {
    let engine = Rounds::new(vec![moves(1), done()]);
    let (tools, _) = setup().await;
    let spend = Spend::new(Meter::open(None, 0, 0).unwrap());
    let mut agent = Agent::new(engine, tools).with_spend(spend.clone());
    assert!(matches!(
        agent.run("go").await.unwrap(),
        Outcome::Done { .. }
    ));
    let day = spend.today();
    assert_eq!((day.plan_turns, day.nano_usd, day.paid_requests), (2, 0, 0));
}

#[tokio::test]
async fn a_stop_during_session_startup_is_not_reset_by_the_engine() {
    let (tools, _) = setup().await;
    tools.supervisor().stop();
    let mut agent = Agent::new(Rounds::new(vec![done()]), tools);
    assert_eq!(
        crate::serve::Session::ask(&mut agent, "go").await.unwrap(),
        Outcome::Stopped
    );
    assert!(agent.engine.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn progress_alone_never_shares_a_picture_but_an_action_still_does() {
    let plan = || call(0, "plan", r#"{"steps":["Find","Open"],"current":1}"#);
    let engine = Rounds::new(vec![
        vec![plan()],
        vec![plan(), call(1, "move", AT)],
        done(),
    ]);
    let seen = engine.seen.clone();
    let (tools, shared) = setup().await;
    Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(events(&shared).len(), 1);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "request go +now",
            "results 1 ok 1 image false",
            "results 2 ok 2 image true"
        ]
    );
}

#[tokio::test]
async fn metadata_does_not_trigger_a_screenshot() {
    for (name, args) in [
        ("elements", "{}"),
        ("read_text", r#"{"region":{"x":0,"y":0,"w":10,"h":10}}"#),
    ] {
        let engine = Rounds::new(vec![vec![call(0, name, args)], done()]);
        let seen = engine.seen.clone();
        let (tools, _) = setup().await;
        Agent::new(engine, tools).run("go").await.unwrap();
        assert!(seen.lock().unwrap()[1].ends_with("image false"), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_window_handoff_publishes_one_view_and_never_dispatches_an_old_target() {
    use highdive_core::action::Context;
    use highdive_desktop::open_windows::Window;

    for user_switched in [false, true] {
        let (tools, shared) = setup().await;
        *shared.windows.lock().unwrap() = vec![
            Window {
                id: 1,
                app: "Source".into(),
                title: "Original".into(),
                package: String::new(),
            },
            Window {
                id: 2,
                app: "Viewer".into(),
                title: "Intended".into(),
                package: String::new(),
            },
            Window {
                id: 3,
                app: "Other".into(),
                title: "Unrelated".into(),
                package: String::new(),
            },
        ];
        let next_focus = shared.context.clone();
        let mut engine = Rounds::new(vec![
            vec![
                call(0, "switch_window", r#"{"app":"Viewer"}"#),
                call(1, "click", AT),
            ],
            vec![call(2, "click", AT)],
            done(),
        ]);
        engine.hook = Some(Box::new(move |round| {
            if user_switched && round == 2 {
                *next_focus.lock().unwrap() = Context::focused(3);
            }
        }));
        let seen = engine.seen.clone();
        let outcome = Agent::new(engine, tools)
            .run("switch, then click once")
            .await
            .unwrap();
        let calls = seen.lock().unwrap();
        // The view is on the batch's final carrier, not on the old same-batch target.
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[1], "results 2 ok 1 image true");
        if user_switched {
            assert!(shared.click_windows.lock().unwrap().is_empty());
            // Refused, with the window that took focus in the same reply.
            assert_eq!(calls[2], "results 1 ok 0 image true");
            assert!(matches!(outcome, Outcome::Done { success: true, .. }));
        } else {
            assert_eq!(*shared.click_windows.lock().unwrap(), vec![Some(2)]);
            assert!(matches!(outcome, Outcome::Done { success: true, .. }));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_window_activation_shows_the_focused_window_as_it_is() {
    use highdive_desktop::open_windows::Window;
    let (tools, shared) = setup().await;
    *shared.windows.lock().unwrap() = vec![
        Window {
            id: 1,
            app: "Source".into(),
            title: "Original".into(),
            package: String::new(),
        },
        Window {
            id: 2,
            app: "Viewer".into(),
            title: "Intended".into(),
            package: String::new(),
        },
    ];
    *shared.activation_does_not_focus.lock().unwrap() = true;
    let engine = Rounds::new(vec![
        vec![call(0, "switch_window", r#"{"app":"Viewer"}"#)],
        vec![call(1, "click", AT)],
        done(),
    ]);
    let seen = engine.seen.clone();
    let result = Agent::new(engine, tools)
        .run("switch, then click once")
        .await
        .unwrap();
    let calls = seen.lock().unwrap();
    assert_eq!(
        &calls[1..],
        // The model sees what is focused, and its next click is aimed at that.
        &["results 1 ok 0 image true", "results 1 ok 1 image true"]
    );
    assert_eq!(*shared.click_windows.lock().unwrap(), [Some(1)]);
    assert!(matches!(result, Outcome::Done { success: true, .. }));
}

mod cold_editor;
mod grouped;

#[tokio::test]
async fn batched_and_sequential_limits_allow_a_terminal_reply() {
    for script in [vec![moves(2), done()], vec![moves(1), moves(1), done()]] {
        let (tools, shared) = setup().await;
        let mut agent = Agent::new(Rounds::new(script), tools).rounds(2);
        assert!(matches!(
            agent.run("go").await.unwrap(),
            Outcome::Done { success: true, .. }
        ));
        assert_eq!(events(&shared).len(), 2);
    }
    let (tools, shared) = setup().await;
    let mut agent = Agent::new(Rounds::new(vec![moves(3)]), tools).rounds(2);
    assert!(matches!(agent.run("go").await.unwrap(), Outcome::Paused(_)));
    assert_eq!(events(&shared).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_text_reply_after_actions_is_a_finished_answer() {
    let (tools, shared) = setup().await;
    *shared.inert.lock().unwrap() = true;
    let drag = r#"{"from":{"x":100,"y":60},"to":{"x":200,"y":60}}"#;
    let mut engine = Rounds::new(vec![vec![call(0, "drag", drag)], vec![]]);
    engine.says = "Moved it to Friday.".into();
    let seen = engine.seen.clone();
    let mut agent = Agent::new(engine, tools);
    let outcome = agent.run("move the item to Friday").await.unwrap();
    assert_eq!(outcome, Outcome::Said("Moved it to Friday.".into()));
    // The drag that changed nothing on screen is an ok result, and was sent once.
    assert!(seen.lock().unwrap()[1].starts_with("results 1 ok 1"));
    assert!(!events(&shared).is_empty());
    assert!(agent.tools.begin_request(1).is_none(), "nothing left open");
}

#[tokio::test(start_paused = true)]
async fn scenario_partial_work_reports_what_remains() {
    let (tools, _) = setup().await;
    let partial = r#"{"summary":"Compared two timetables","success":false,"remaining":"The third source was unreachable"}"#;
    let engine = Rounds::new(vec![vec![call(0, "done", partial)]]);
    let outcome = Agent::new(engine, tools)
        .run("compare three timetables")
        .await
        .unwrap();
    assert!(
        matches!(&outcome, Outcome::Partial(text) if text.contains("third source was unreachable")),
        "{outcome:?}"
    );
}

const SEND: &str = r#"{"steps":[{"op":"click","at":{"x":100,"y":60}}]}"#;

#[tokio::test(start_paused = true)]
async fn done_with_its_steps_ends_the_task_only_when_they_succeeded() {
    let done = r#"{"summary":"all set","success":true}"#;
    for in_one in [false, true] {
        done_with_steps(in_one, &|steps: &str| match in_one {
            true => vec![call(
                0,
                "do",
                &steps.replace("]}", r#"],"done":"all set"}"#),
            )],
            false => vec![call(0, "do", steps), call(1, "done", done)],
        })
        .await;
    }
}

#[tokio::test(start_paused = true)]
async fn done_waits_for_a_look_when_typed_text_went_nowhere() {
    let steps = r#"{"steps":[{"op":"type","text":"milk"}],"done":"Added milk."}"#;
    let engine = Rounds::new(vec![vec![call(0, "do", steps)]]);
    let seen = engine.seen.clone();
    let (tools, shared) = setup().await;
    *shared.heard.lock().unwrap() = Some(format!(
        "{}: the keyboard is on a page",
        highdive_desktop::elements::NOT_RECEIVED
    ));
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(outcome, Outcome::Said(String::new()));
    assert_eq!(seen.lock().unwrap()[1], "results 1 ok 1 image true");
}

async fn done_with_steps(in_one: bool, together: &dyn Fn(&str) -> Vec<RawCall>) {
    let calls = if in_one { 1 } else { 2 };
    let engine = Rounds::new(vec![together(SEND)]);
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert!(matches!(outcome, Outcome::Done { success: true, .. }));
    assert_eq!(seen.lock().unwrap().len(), 1);

    let fails = r#"{"steps":[{"op":"focus","app":"Missing"}]}"#;
    let engine = Rounds::new(vec![together(fails)]);
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(outcome, Outcome::Said(String::new()));
    assert_eq!(
        seen.lock().unwrap()[1],
        format!("results {calls} ok 0 image true")
    );

    // A refused approval ends the task as not approved, whatever the model claimed.
    let (mut tools, shared) = self::tools(false);
    assert!(tools.run("s", parse("screenshot", "{}").unwrap()).await.ok);
    *shared.context.lock().unwrap() = highdive_core::action::Context {
        element: Some(highdive_core::action::Element {
            role: "push button".into(),
            name: "Send".into(),
            ..Default::default()
        }),
        ..highdive_core::action::Context::focused(1)
    };
    let outcome = Agent::new(Rounds::new(vec![together(SEND)]), tools)
        .run("go")
        .await
        .unwrap();
    assert!(
        matches!(&outcome, Outcome::Done { success: false, summary } if summary.contains("not approved")),
        "{outcome:?}"
    );

    // A correction typed while the model wrote: nothing runs, and it follows the results.
    let mut engine = Rounds::new(vec![together(SEND)]);
    let seen = engine.seen.clone();
    let (tools, shared) = setup().await;
    let supervisor = tools.supervisor();
    supervisor.open();
    during_round_one(&mut engine, move || {
        supervisor.steer("not that one");
    });
    let outcome = Agent::new(engine, tools).run("go").await.unwrap();
    assert_eq!(outcome, Outcome::Said(String::new()));
    assert_eq!(
        seen.lock().unwrap()[1],
        format!("results {calls} ok 0 image false")
    );
    assert!(events(&shared).is_empty());
}

#[tokio::test]
async fn the_first_request_names_the_controls_in_its_picture() {
    struct Viewing(Rounds);
    impl Engine for Viewing {
        fn wants_view(&self) -> bool {
            true
        }
        async fn turn(
            &mut self,
            tools: &'static [ToolSpec],
            input: Input,
        ) -> io::Result<Vec<RawCall>> {
            self.0.turn(tools, input).await
        }
    }
    for seeing in [true, false] {
        let (tools, shared) = tools(true);
        *shared.elements.lock().unwrap() = Some(vec![highdive_desktop::elements::Element {
            role: "button",
            name: "Export".into(),
            rect: highdive_desktop::capture::filter::Rect {
                x: 10,
                y: 60,
                width: 40,
                height: 20,
            },
            handle: None,
            borrowed: false,
        }]);
        *shared.capture_error.lock().unwrap() = !seeing;
        *shared.in_focus.lock().unwrap() = Some(highdive_core::action::Element {
            role: "textbox".into(),
            name: "To".into(),
            ..Default::default()
        });
        *shared.selected.lock().unwrap() = Some(("Tuesday".into(), false));
        let engine = Rounds::new(vec![]);
        let seen = engine.seen.clone();
        Agent::new(Viewing(engine), tools)
            .run("export it")
            .await
            .unwrap();
        let first = seen.lock().unwrap()[0].clone();
        // The user's own words are never on a line with Highdive's.
        let apart = first.starts_with("request export it\n\n[Added by Highdive");
        assert_eq!(apart, seeing, "{first}");
        assert_eq!(
            first.contains(r#"Controls (the app's own names): button "Export"."#),
            seeing,
            "{first}"
        );
        assert_eq!(
            first.contains("\nFocused: textbox \"To\"."),
            seeing,
            "{first}"
        );
        assert_eq!(
            first.contains("\nSelected text on the screen: \"Tuesday\"."),
            seeing,
            "{first}"
        );
    }
}
