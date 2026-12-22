use super::*;
use crate::spend::{Billing, Meter, Spend, Tokens};
use crate::{
    engine::{Input, RawCall},
    fake::*,
    tools::{ToolSpec, parse},
};
use highdive_core::action::{InputEvent, Target, instant_scroll};
use highdive_core::commands::Scroll;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

fn call(id: usize, name: &str, args: &str) -> RawCall {
    RawCall {
        id: format!("c{id}"),
        name: name.into(),
        args: args.into(),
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
    let seen: Arc<Mutex<Vec<u32>>> = Arc::default();
    let heard = seen.clone();
    let (tools, _) = tools(true);
    let tools = tools.with_progress(move |phase| {
        if let highdive_core::task::Phase::Reply(reply) = phase {
            assert_eq!(reply.input, None, "a scripted engine has no tokens");
            heard.lock().unwrap().push(reply.actions);
        }
    });
    let steps = format!(
        r#"{{"steps":[{{"tool":"move","at":{at}}},{{"tool":"move","at":{at}}},{{"tool":"move","at":{at}}}]}}"#,
        at = r#"{"x":100,"y":60}"#
    );
    let mut two = moves(1);
    two.push(call(9, "act", &steps));
    let engine = Rounds::new(vec![two, done()]);
    Agent::new(engine, tools).run("move").await.unwrap();
    assert_eq!(*seen.lock().unwrap(), [4, 1]);
}

struct Rounds {
    script: VecDeque<Vec<RawCall>>,
    /// Played when the script runs out.
    endless: Option<Vec<RawCall>>,
    seen: Arc<Mutex<Vec<String>>>,
    paid: Option<(Billing, Tokens)>,
    /// Runs at the start of every round, like a user pressing pause while the model writes.
    hook: Option<Box<dyn FnMut(usize) + Send>>,
}

impl Rounds {
    fn new(script: Vec<Vec<RawCall>>) -> Self {
        Self {
            script: script.into(),
            endless: None,
            seen: Arc::default(),
            paid: None,
            hook: None,
        }
    }
}

impl Engine for Rounds {
    fn billing(&self) -> Billing {
        self.paid.clone().map_or(Billing::Plan, |(b, _)| b)
    }

    fn take_usage(&mut self) -> Tokens {
        self.paid.as_ref().map_or_else(Tokens::default, |(_, t)| *t)
    }

    async fn turn(&mut self, _: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        let mut seen = self.seen.lock().unwrap();
        seen.push(match input {
            Input::Request(r) => format!("request {r}"),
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
    // 10 results came back, 8 ok, and the last carries the frame the next round starts from.
    assert_eq!(
        *seen.lock().unwrap(),
        ["request go", "results 10 ok 8 image true"]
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

#[tokio::test(flavor = "current_thread")]
async fn work_that_changes_the_screen_runs_on_to_the_ceiling_and_continue_carries_on() {
    let mut engine = Rounds::new(vec![]);
    engine.endless = Some(moves(1));
    let seen = engine.seen.clone();
    let (tools, _) = setup().await;
    let mut agent = Agent::new(engine, tools);
    assert_eq!(
        agent.run("go").await.unwrap(),
        Outcome::Paused("Paused after 200 steps. Say continue.".into())
    );
    assert_eq!(seen.lock().unwrap().len(), 201);
    // Say continue: a request with a fresh budget; the engine keeps the conversation.
    agent.engine.endless = None;
    agent.engine.script.push_back(done());
    assert!(matches!(
        agent.run("continue").await.unwrap(),
        Outcome::Done { .. }
    ));
    // The pause ended without done, so the model is told its actions may have run.
    assert!(
        seen.lock().unwrap()[201]
            .starts_with("request continue\n[Previous request ended before done.")
    );
}

/// The user acts while the model is still writing round 1.
fn during_round_one(engine: &mut Rounds, act: impl Fn() + Send + 'static) {
    engine.hook = Some(Box::new(move |round| {
        if round == 1 {
            act();
        }
    }));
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
async fn paid_requests_stop_at_the_cap_and_reflexes_still_run() {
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
    // The reflex path (an instant scroll through the executor) has no dependency on the meter.
    assert!(instant_scroll(Target::Focused, Scroll::Down, |a| a).is_ok());
}

/// An engine whose round is sent, billed and then fails.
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
            "request go",
            "results 1 ok 1 image false",
            "results 2 ok 2 image true"
        ]
    );
}

#[tokio::test]
async fn planning_and_pictures_keep_a_failed_action_in_the_unverified_note() {
    let bad = vec![call(0, "click", r#"{"at":{"x":99999,"y":500}}"#)];
    let plan = vec![call(0, "plan", r#"{"steps":["Try","Check"],"current":2}"#)];
    let engine = Rounds::new(vec![bad, plan, vec![call(0, "screenshot", "{}")], done()]);
    let (tools, shared) = setup().await;
    let end = Agent::new(engine, tools).run("go").await.unwrap();
    // The failed click stands as a note; it does not turn the model's done into a failure.
    let Outcome::Done { summary, success } = end else {
        panic!("{end:?}");
    };
    assert!(
        success && summary.contains("(unverified: 1 action(s) failed"),
        "{summary}"
    );
    assert!(events(&shared).is_empty());
}

#[tokio::test]
async fn metadata_does_not_trigger_a_screenshot() {
    for (name, args) in [
        ("list_windows", "{}"),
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
    use highdive_desktop::windows::Window;

    for user_switched in [false, true] {
        let (tools, shared) = setup().await;
        *shared.windows.lock().unwrap() = vec![
            Window {
                id: 1,
                app: "Source".into(),
                title: "Original".into(),
            },
            Window {
                id: 2,
                app: "Viewer".into(),
                title: "Intended".into(),
            },
            Window {
                id: 3,
                app: "Other".into(),
                title: "Unrelated".into(),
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
            assert_eq!(calls[2], "results 1 ok 0 image false");
            assert!(
                matches!(&outcome, Outcome::Done { summary, success: true } if summary.contains("unverified")),
                "{outcome:?}"
            );
        } else {
            assert_eq!(*shared.click_windows.lock().unwrap(), vec![Some(2)]);
            assert!(matches!(outcome, Outcome::Done { success: true, .. }));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_window_activation_cannot_supply_a_view_of_the_old_app() {
    use highdive_desktop::windows::Window;
    let (tools, shared) = setup().await;
    *shared.windows.lock().unwrap() = vec![
        Window {
            id: 1,
            app: "Source".into(),
            title: "Original".into(),
        },
        Window {
            id: 2,
            app: "Viewer".into(),
            title: "Intended".into(),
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
        &["results 1 ok 0 image false", "results 1 ok 0 image false"]
    );
    assert!(shared.click_windows.lock().unwrap().is_empty());
    assert!(
        matches!(&result, Outcome::Done { summary, success: true } if summary.contains("unverified")),
        "{result:?}"
    );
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
async fn recovery_after_a_late_launch_uses_only_the_intended_window() {
    use highdive_core::action::Context;
    use highdive_desktop::windows::Window;
    for (app, count, expected) in [
        ("org.gnome.Calculator", 1, true),
        ("Other", 1, false),
        ("org.gnome.Calculator", 2, false),
    ] {
        let (tools, shared) = setup().await;
        let fixture = shared.clone();
        let mut engine = Rounds::new(vec![
            vec![
                call(0, "open_app", r#"{"name":"calculator"}"#),
                call(1, "click", AT),
            ],
            vec![call(0, "screenshot", "{}")],
            vec![call(0, "click", AT)],
            done(),
        ]);
        engine.hook = Some(Box::new(move |round| {
            if round == 2 {
                *fixture.windows.lock().unwrap() = (2..2 + count)
                    .map(|id| Window {
                        id,
                        app: app.into(),
                        title: "private".into(),
                    })
                    .collect();
                *fixture.context.lock().unwrap() = Context::focused(2);
            }
        }));
        let seen = engine.seen.clone();
        let outcome = Agent::new(engine, tools)
            .run("open calculator and click once")
            .await
            .unwrap();
        assert_eq!(shared.opened.lock().unwrap().len(), 1);
        assert!(shared.controls.lock().unwrap().is_empty());
        assert_eq!(seen.lock().unwrap()[2].ends_with("image true"), expected);
        // A refused click is a note on a done that stands, never a refused done.
        assert!(
            matches!(&outcome, Outcome::Done { summary, success: true }
                if summary.contains("unverified") != expected),
            "{outcome:?}"
        );
        assert_eq!(
            shared.click_windows.lock().unwrap().as_slice(),
            if expected { &[Some(2)][..] } else { &[] }
        );
    }
}

#[tokio::test(start_paused = true)]
async fn recovery_wait_carries_the_new_picture_past_a_skipped_enter() {
    let (tools, shared) = setup().await;
    let fixture = shared.clone();
    let mut engine = Rounds::new(vec![
        vec![call(0, "open_app", r#"{"name":"Settings"}"#)],
        vec![
            call(0, "wait_for_change", r#"{"timeout_ms":500}"#),
            call(1, "press_keys", r#"{"keys":["enter"]}"#),
        ],
        done(),
    ]);
    engine.hook = Some(Box::new(move |round| {
        if round == 2 {
            *fixture.windows.lock().unwrap() = vec![highdive_desktop::windows::Window {
                id: 1,
                app: "org.gnome.Settings".into(),
                title: "private".into(),
            }];
            *fixture.context.lock().unwrap() = highdive_core::action::Context::focused(1);
        }
    }));
    let seen = engine.seen.clone();
    Agent::new(engine, tools)
        .run("open Settings")
        .await
        .unwrap();
    assert!(events(&shared).is_empty());
    assert_eq!(seen.lock().unwrap()[2], "results 2 ok 1 image true");
}

#[tokio::test(start_paused = true)]
async fn scenario_an_unverified_drag_ends_as_success_with_a_note() {
    let (tools, shared) = setup().await;
    *shared.inert.lock().unwrap() = true;
    let drag = r#"{"from":{"x":100,"y":60},"to":{"x":200,"y":60}}"#;
    let engine = Rounds::new(vec![vec![call(0, "drag", drag)], done()]);
    let seen = engine.seen.clone();
    let outcome = Agent::new(engine, tools)
        .run("move the calendar item to Friday")
        .await
        .unwrap();
    assert!(
        matches!(&outcome, Outcome::Done { summary, success: true } if summary.contains("(unverified: ")),
        "{outcome:?}"
    );
    assert!(!events(&shared).is_empty(), "the drag was sent once");
    let seen = seen.lock().unwrap();
    // The drag failed, the done is accepted at once: no correction round.
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[1].starts_with("results 1 ok 0"), "{seen:?}");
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
