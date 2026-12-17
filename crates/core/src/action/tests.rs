use super::*;

const SOURCES: [Source; 6] = [
    Source::Instant,
    Source::NamedClick,
    Source::Planner,
    Source::Alias,
    Source::Workflow,
    Source::DirectApi,
];

fn draft() -> Effect {
    Effect::Commit {
        operation: Operation::Send,
        destination: "alice".into(),
        content: b"hello".to_vec(),
        attachments: vec![b"file".to_vec()],
    }
}

fn blocked(executor: &mut Executor, action: Action) -> Blocked {
    let context = if matches!(action.effect, Effect::Input(_)) {
        button("Submit")
    } else {
        Context::default()
    };
    executor
        .execute_in(action, context, |_| panic!("unexpected dispatch"))
        .unwrap_err()
}

fn preview(executor: &mut Executor, action: &Action) -> Preview {
    let Blocked::Confirm(preview) = blocked(executor, action.clone()) else {
        panic!("expected preview")
    };
    assert!(preview.action() == action);
    preview
}

#[test]
fn opening_needs_the_exact_target_and_one_confirmation() {
    let open = |url: &str| Effect::Open(Open::Url(url.into()));
    let (yt, evil) = ("steam://run/440", "steam://run/999");
    let action = |effect| Action {
        source: Source::Planner,
        target: Target::Focused,
        effect,
    };
    let mut executor = Executor::new(Target::Focused, open(yt));
    let ask = preview(&mut executor, &action(open(yt)));
    executor.approve(ask);
    assert!(executor.execute(action(open(yt)), |_| ()).is_ok());
    // Another address, or any other effect, is outside the scope the user's request set.
    let mut executor = Executor::new(Target::Focused, open(yt));
    assert!(matches!(
        blocked(&mut executor, action(open(evil))),
        Blocked::Deny
    ));
    assert!(matches!(
        blocked(&mut executor, action(Effect::Scroll(Scroll::Down))),
        Blocked::Deny
    ));
}

#[test]
fn opening_asks_for_code_installers_and_every_scheme_but_web_and_mail() {
    let risk = |open| {
        Action {
            source: Source::Planner,
            target: Target::Focused,
            effect: Effect::Open(open),
        }
        .risk()
    };
    let s = |t: &str| t.to_string();
    for reversible in [
        Open::App {
            name: s("Calculator"),
            entry: s("/a/calc.desktop"),
        },
        Open::Url(s("https://youtube.com")),
        Open::Url(s("HTTP://example.com/a")),
        Open::Url(s("mailto:a@example.com")),
        Open::Folder(s("/home/a")),
        Open::File(s("/home/a/notes.txt")),
    ] {
        assert_eq!(risk(reversible.clone()), Risk::Reversible, "{reversible:?}");
    }
    for asked in [
        Open::Url(s("steam://run/440")),
        Open::Url(s("apt:vim")),
        Open::Url(s("myapp:open?x=1")),
        Open::Url(s("tel:+1234")),
        Open::Url(s("ssh://host")),
        Open::Url(s("JavaScript:alert(1)")),
        Open::Url(s("file:///home/a/x.sh")),
        Open::Program(s("/home/a/run.sh")),
    ] {
        assert_eq!(risk(asked.clone()), Risk::Irreversible, "{asked:?}");
    }
}

#[test]
fn controls_run_without_a_prompt_but_only_the_scoped_one() {
    let action = |c: Control| Action {
        source: Source::Planner,
        target: Target::Focused,
        effect: Effect::Control(c),
    };
    let mut executor = Executor::new(Target::Focused, Effect::Control(Control::VolumeDown));
    assert!(
        executor
            .execute(action(Control::VolumeDown), |_| ())
            .is_ok()
    );
    for other in [
        Control::VolumeUp,
        Control::VolumeSet(100),
        Control::ToggleMute,
        Control::Next,
    ] {
        assert!(matches!(
            blocked(&mut executor, action(other)),
            Blocked::Deny
        ));
    }
    let mut executor = Executor::new(
        Target::Focused,
        Effect::Control(Control::Focus {
            app: "a".into(),
            id: 1,
        }),
    );
    assert!(matches!(
        blocked(
            &mut executor,
            action(Control::Focus {
                app: "a".into(),
                id: 2
            })
        ),
        Blocked::Deny
    ));
}

#[test]
fn same_policy_for_every_source() {
    for source in SOURCES {
        let action = Action {
            source,
            target: Target::Focused,
            effect: Effect::Scroll(Scroll::Down),
        };
        let mut executor = Executor::new(Target::Focused, Effect::Scroll(Scroll::Down));
        let Ok(sent) = executor.execute(action.clone(), Authorized::into_action) else {
            panic!("{source:?}")
        };
        assert!(sent == action);
        for effect in [
            Effect::Unknown,
            Effect::Shell,
            Effect::Scroll(Scroll::Up),
            draft(),
        ] {
            assert!(matches!(
                blocked(
                    &mut executor,
                    Action {
                        effect,
                        ..action.clone()
                    }
                ),
                Blocked::Deny
            ));
        }
        assert!(matches!(
            blocked(
                &mut executor,
                Action {
                    target: Target::Pointer,
                    ..action.clone()
                }
            ),
            Blocked::Deny
        ));
        for effect in [Effect::Credentials, Effect::Payment] {
            let mut task = Executor::new(Target::Focused, action.effect.clone());
            assert!(matches!(
                blocked(
                    &mut task,
                    Action {
                        effect,
                        ..action.clone()
                    }
                ),
                Blocked::HandBack
            ));
            assert!(matches!(blocked(&mut task, action.clone()), Blocked::Deny));
        }
        let target = Target::Window {
            app: "mail".into(),
            id: 1,
        };
        let mut task = Executor::new(target.clone(), draft());
        let send = Action {
            source,
            target,
            effect: draft(),
        };
        let prompt = preview(&mut task, &send);
        task.approve(prompt);
        assert!(task.execute(send.clone(), |_| ()).is_ok());
        preview(&mut task, &send);
    }
}

#[test]
fn approval_cannot_follow_changes_or_cross_tasks() {
    let target = Target::Window {
        app: "mail".into(),
        id: 1,
    };
    let send = Action {
        source: Source::Planner,
        target: target.clone(),
        effect: draft(),
    };
    let mut task = Executor::new(target.clone(), draft());
    let mut other = Executor::new(target, draft());
    let foreign = preview(&mut other, &send);
    preview(&mut task, &send);
    task.approve(foreign);
    preview(&mut task, &send);
    let mut body = send.clone();
    let mut attachment = send.clone();
    let mut recipient = send.clone();
    let mut operation = send.clone();
    if let Effect::Commit { content, .. } = &mut body.effect {
        content.push(1);
    }
    if let Effect::Commit { attachments, .. } = &mut attachment.effect {
        attachments[0].push(1);
    }
    if let Effect::Commit { destination, .. } = &mut recipient.effect {
        destination.push('x');
    }
    if let Effect::Commit { operation, .. } = &mut operation.effect {
        *operation = Operation::Publish;
    }
    let different_source = Action {
        source: Source::Alias,
        ..send.clone()
    };
    for edited in [body, attachment, different_source] {
        let prompt = preview(&mut task, &send);
        task.approve(prompt);
        preview(&mut task, &edited);
        preview(&mut task, &send);
    }

    let dialog = Action {
        target: Target::Window {
            app: "mail".into(),
            id: 2,
        },
        ..send.clone()
    };
    let browser = Action {
        target: Target::Window {
            app: "browser".into(),
            id: 1,
        },
        ..send.clone()
    };
    for edited in [recipient, operation, dialog, browser] {
        let prompt = preview(&mut task, &send);
        task.approve(prompt);
        assert!(matches!(blocked(&mut task, edited), Blocked::Deny));
        preview(&mut task, &send);
    }
}

#[test]
fn ambiguous_commit_scope_never_reaches_a_prompt() {
    for target in [
        Target::Focused,
        Target::Pointer,
        Target::Window {
            app: " ".into(),
            id: 1,
        },
    ] {
        let mut executor = Executor::new(target.clone(), draft());
        let action = Action {
            source: Source::NamedClick,
            target,
            effect: draft(),
        };
        assert!(matches!(blocked(&mut executor, action), Blocked::Deny));
    }
    let mut effect = draft();
    if let Effect::Commit { destination, .. } = &mut effect {
        destination.clear();
    }
    let target = Target::Window {
        app: "mail".into(),
        id: 1,
    };
    let mut executor = Executor::new(target.clone(), effect.clone());
    let action = Action {
        source: Source::Alias,
        target,
        effect,
    };
    assert!(matches!(blocked(&mut executor, action), Blocked::Deny));
}

#[test]
fn stale_prompts_failed_dispatch_and_pause_cannot_authorize_another_attempt() {
    let target = Target::Window {
        app: "mail".into(),
        id: 1,
    };
    let mut executor = Executor::new(target.clone(), draft());
    let action = Action {
        source: Source::Workflow,
        target,
        effect: draft(),
    };
    let stale = preview(&mut executor, &action);
    preview(&mut executor, &action);
    executor.approve(stale);
    let current = preview(&mut executor, &action);
    executor.approve(current);
    assert!(matches!(
        executor.execute(action.clone(), |_| Err::<(), _>("offline")),
        Ok(Err("offline"))
    ));
    let current = preview(&mut executor, &action);
    executor.pause();
    executor.approve(current);
    assert!(matches!(blocked(&mut executor, action), Blocked::Deny));
}

#[test]
fn forbidden_effects_cannot_be_granted_even_by_matching_scope() {
    for effect in [Effect::Shell, Effect::Unknown] {
        let mut executor = Executor::new(Target::Focused, effect.clone());
        let action = Action {
            source: Source::Instant,
            target: Target::Focused,
            effect,
        };
        assert!(matches!(blocked(&mut executor, action), Blocked::Deny));
    }
}

#[test]
fn physical_input_requires_exact_scope_and_one_confirmation() {
    let action = Action {
        source: Source::DirectApi,
        target: Target::Focused,
        effect: Effect::Input(InputEvent::Chord(vec![28])),
    };
    let mut executor = Executor::new(Target::Focused, action.effect.clone());
    let prompt = preview(&mut executor, &action);
    executor.approve(prompt);
    let changed = Action {
        effect: Effect::Input(InputEvent::Chord(vec![111])),
        ..action.clone()
    };
    assert!(matches!(blocked(&mut executor, changed), Blocked::Deny));
    let prompt = preview(&mut executor, &action);
    executor.approve(prompt);
    assert!(
        executor
            .execute_in(action.clone(), button("Submit"), |_| ())
            .is_ok()
    );
    preview(&mut executor, &action);
    let mut pointer = Executor::new(Target::Pointer, action.effect.clone());
    assert!(matches!(
        blocked(
            &mut pointer,
            Action {
                target: Target::Pointer,
                ..action
            }
        ),
        Blocked::Deny
    ));
}

#[test]
fn typed_text_needs_focus_scope_and_never_prints() {
    let text = || {
        InputEvent::Text(Text {
            text: "hunter2".into(),
            sensitive: true,
        })
    };
    assert!(!format!("{:?}", text()).contains("hunter2"));
    let action = Action {
        source: Source::DirectApi,
        target: Target::Pointer,
        effect: Effect::Input(text()),
    };
    let mut executor = Executor::new(Target::Pointer, action.effect.clone());
    assert!(matches!(blocked(&mut executor, action), Blocked::Deny));
    let action = Action {
        source: Source::DirectApi,
        target: Target::Focused,
        effect: Effect::Input(text()),
    };
    // Typing is reversible where it lands on an ordinary field, and handed back on a password field.
    let mut executor = Executor::new(Target::Focused, action.effect.clone());
    assert!(
        executor
            .execute_in(action.clone(), Context::focused(1), |_| ())
            .is_ok()
    );
    let password = Context {
        element: Some(Element {
            role: "password text".into(),
            name: "Password".into(),
        }),
        ..Context::focused(1)
    };
    assert!(matches!(
        executor.execute_in(action.clone(), password, |_| panic!("typed a password")),
        Err(Blocked::HandBack)
    ));
    assert!(
        matches!(blocked(&mut executor, action), Blocked::Deny),
        "handing back pauses the task"
    );
}

fn button(name: &str) -> Context {
    Context {
        element: Some(Element {
            role: "push button".into(),
            name: name.into(),
        }),
        ..Context::focused(1)
    }
}

#[test]
fn clicks_confirm_only_when_they_commit_and_the_approval_is_bound_to_the_target() {
    let click = Action {
        source: Source::Planner,
        target: Target::Pointer,
        effect: Effect::Input(InputEvent::Click(Button::Left)),
    };
    let mut task = Executor::new(Target::Pointer, click.effect.clone());
    for name in ["Next", "التالي"] {
        assert!(
            task.execute_in(click.clone(), button(name), |_| ()).is_ok(),
            "{name}"
        );
    }
    for name in ["Send", "إرسال"] {
        let Err(Blocked::Confirm(prompt)) =
            task.execute_in(click.clone(), button(name), |_| panic!("sent unconfirmed"))
        else {
            panic!("{name} must be confirmed")
        };
        assert_eq!(prompt.context(), &button(name));
        task.approve(prompt);
        assert!(matches!(
            task.execute_in(click.clone(), Context::focused(1), |_| panic!(
                "lost target"
            )),
            Err(Blocked::Deny)
        ));
        let Err(Blocked::Confirm(prompt)) = task.execute_in(click.clone(), button(name), |_| ())
        else {
            panic!("fresh approval required")
        };
        // Approving the Send click does not approve the same click on another button.
        task.approve(prompt);
        let other = if name == "Send" { "Delete" } else { "حذف" };
        assert!(matches!(
            task.execute_in(click.clone(), button(other), |_| panic!(
                "approval followed the target"
            )),
            Err(Blocked::Confirm(_))
        ));
        let Err(Blocked::Confirm(prompt)) = task.execute_in(click.clone(), button(name), |_| ())
        else {
            panic!("a failed attempt consumes the approval")
        };
        task.approve(prompt);
        assert!(task.execute_in(click.clone(), button(name), |_| ()).is_ok());
    }
}

#[test]
fn the_caller_cannot_hide_a_commit_by_leaving_the_target_unknown() {
    let enter = Action {
        source: Source::Planner,
        target: Target::Focused,
        effect: Effect::Input(InputEvent::Chord(vec![28])),
    };
    let mut task = Executor::new(Target::Focused, enter.effect.clone());
    assert!(matches!(
        task.execute(enter.clone(), |_| panic!("sent")),
        Err(Blocked::UnknownFocus)
    ));
    assert!(matches!(
        task.execute_in(enter.clone(), Context::default(), |_| panic!("sent")),
        Err(Blocked::UnknownFocus)
    ));
}

#[test]
fn observing_is_reversible_but_still_scoped_and_stoppable() {
    let look = Action {
        source: Source::Planner,
        target: Target::Focused,
        effect: Effect::Observe,
    };
    let mut task = Executor::new(Target::Focused, Effect::Observe);
    assert!(task.execute(look.clone(), |_| ()).is_ok());
    let mut scroll_task = Executor::new(Target::Focused, Effect::Scroll(Scroll::Down));
    assert!(matches!(
        blocked(&mut scroll_task, look.clone()),
        Blocked::Deny
    ));
    let mut other = Executor::new(Target::Pointer, Effect::Observe);
    assert!(matches!(blocked(&mut other, look.clone()), Blocked::Deny));
    task.pause();
    assert!(matches!(blocked(&mut task, look), Blocked::Deny));
}

#[test]
fn volume_and_media_reflexes_pass_the_executor_and_only_for_their_own_control() {
    for control in [
        Control::VolumeUp,
        Control::VolumeDown,
        Control::ToggleMute,
        Control::PlayPause,
    ] {
        let got = instant_control(control.clone(), |a| a.into_action().effect);
        assert!(matches!(got, Ok(Effect::Control(c)) if c == control));
    }
    // Failure proof: the scope is the one command. Another control, or the same command aimed at a
    // pointer target, is denied and nothing is dispatched.
    let mut executor = Executor::new(Target::Focused, Effect::Control(Control::VolumeUp));
    for (target, control) in [
        (Target::Focused, Control::VolumeDown),
        (Target::Pointer, Control::VolumeUp),
    ] {
        let action = Action {
            source: Source::Instant,
            target,
            effect: Effect::Control(control),
        };
        assert!(matches!(
            executor.execute(action, |_| panic!("dispatched")),
            Err(Blocked::Deny)
        ));
    }
}

#[test]
fn drawing_is_a_reversible_non_input_effect_and_teach_me_refuses_every_act() {
    use crate::overlay::Shape;
    let draw = Effect::Display(Display::Annotate {
        shapes: vec![Shape::Circle {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        }],
        seconds: 8,
    });
    let action = |effect: Effect| Action {
        source: Source::Planner,
        target: Target::Focused,
        effect,
    };
    assert_eq!(action(draw.clone()).risk(), Risk::Reversible);
    assert!(
        Executor::new(Target::Focused, draw.clone())
            .execute(action(draw.clone()), |_| ())
            .is_ok()
    );
    // Another drawing than the one in scope is outside it.
    let other = Effect::Display(Display::Annotate {
        shapes: vec![],
        seconds: 1,
    });
    assert!(matches!(
        blocked(
            &mut Executor::new(Target::Focused, draw.clone()),
            action(other)
        ),
        Blocked::Deny
    ));

    // Teach me: looking and drawing run, everything else is refused even inside its own scope
    // and even where approval or hand-back would otherwise apply.
    let acts = [
        Effect::Input(InputEvent::Click(Button::Left)),
        Effect::Input(InputEvent::Text(Text {
            text: "hi".into(),
            sensitive: false,
        })),
        Effect::Scroll(Scroll::Down),
        Effect::Open(Open::Url("https://example.com".into())),
        Effect::Open(Open::Url("steam://run/440".into())),
        Effect::Control(Control::VolumeUp),
        draft(),
        Effect::Credentials,
        Effect::Payment,
    ];
    for effect in acts {
        for source in SOURCES {
            let target = if matches!(effect, Effect::Input(InputEvent::Click(_))) {
                Target::Pointer
            } else {
                Target::Focused
            };
            let mut executor = Executor::new(target.clone(), effect.clone()).teach_me(true);
            let denied = executor.execute(
                Action {
                    source,
                    target,
                    effect: effect.clone(),
                },
                |_| panic!("dispatched"),
            );
            assert!(matches!(denied, Err(Blocked::Deny)));
        }
    }
    let teach = |effect: Effect| {
        Executor::new(Target::Focused, effect.clone())
            .teach_me(true)
            .execute(action(effect), |_| ())
    };
    assert!(teach(Effect::Observe).is_ok());
    assert!(teach(draw).is_ok());
    // And off, the same click runs.
    let click = Effect::Input(InputEvent::Click(Button::Left));
    assert!(
        Executor::new(Target::Pointer, click.clone())
            .execute_in(
                Action {
                    source: Source::Planner,
                    target: Target::Pointer,
                    effect: click
                },
                Context::focused(1),
                |_| ()
            )
            .is_ok()
    );
}
