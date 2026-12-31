//! One step that sets a result, and what happens when it cannot or cannot be seen.
use super::*;
use highdive_core::action::ElementOp;
use highdive_desktop::elements::Outcome;

fn offering(approve: bool, how: Operability, items: Vec<Element>) -> (Tools<Fake>, Shared) {
    let (mut t, s) = tools(approve);
    *s.operable.lock().unwrap() = how;
    offer(&s, items);
    run(&mut t, "elements", "");
    (t, s)
}

fn answer(s: &Shared, outcome: Outcome) {
    s.outcomes.lock().unwrap().push_back(outcome);
}

fn sets(s: &Shared) -> Vec<ElementOp> {
    std::mem::take(&mut *s.sets.lock().unwrap())
}

fn act(t: &mut Tools<Fake>, steps: &str) -> ToolResult {
    let Call::Do { steps, .. } = parse("do", steps).unwrap() else {
        unreachable!()
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(t.group("1", &steps))
}

fn sent(s: &Shared) -> Vec<InputEvent> {
    events(s)
        .into_iter()
        .filter(|e| !matches!(e, InputEvent::Move { .. }))
        .collect()
}

fn text(t: &str) -> Text {
    Text {
        text: t.into(),
        sensitive: false,
    }
}

const REPLACE: &str = r#"{"element":"1","text":"new","replace":true}"#;

fn replaceable() -> Operability {
    Operability {
        edit: true,
        replace: true,
        select_text: true,
        ..Default::default()
    }
}

fn selectable() -> Operability {
    Operability {
        select: true,
        ..Default::default()
    }
}

#[test]
fn replace_takes_the_keyboard_to_the_field_and_sets_the_whole_content() {
    let field = vec![reachable("textbox", "Name", 100)];
    let (mut t, s) = offering(false, replaceable(), field);
    *s.field.lock().unwrap() = Some("old".into());
    answer(&s, Outcome::Confirmed(Some("new".into())));
    let r = run(&mut t, "type_text", REPLACE);
    assert!(r.ok && r.text.contains(r#"it reads "new""#), "{}", r.text);
    assert_eq!(sets(&s), [ElementOp::Replace(text("new"))]);
    // The Enter that follows must reach this field, not the control that had the keyboard.
    assert_eq!(operated(&s), [InputEvent::Click(Button::Left)]);
    assert!(sent(&s).is_empty());

    // The app does not take the keyboard there when asked to: a real click does it.
    let (mut t, s) = offering(
        false,
        replaceable(),
        vec![reachable("textbox", "Name", 100)],
    );
    assert!(run(&mut t, "type_text", REPLACE).ok);
    assert_eq!(sets(&s), [ElementOp::Replace(text("new"))]);
    assert_eq!(sent(&s), [InputEvent::Click(Button::Left)]);
}

#[test]
fn a_result_that_reads_back_differently_is_reported_and_never_tried_again() {
    for (name, args, how) in [
        ("type_text", REPLACE, replaceable()),
        ("click", r#"{"element":"1"}"#, selectable()),
        (
            "set_value",
            r#"{"element":"1","number":5}"#,
            Operability {
                number: true,
                ..Default::default()
            },
        ),
    ] {
        let (mut t, s) = offering(false, how, vec![reachable("tab", "General", 100)]);
        answer(&s, Outcome::Unknown(Some("seven".into())));
        let r = run(&mut t, name, args);
        // A text that reads differently is said on an ok result; a wrong selection or number fails.
        assert!(
            r.ok == (name == "type_text") && r.text.contains(r#"reads "seven""#),
            "{name}: {}",
            r.text
        );
        assert_eq!(sets(&s).len(), 1, "{name}");
        let typed = |e: &InputEvent| matches!(e, InputEvent::Text(_));
        assert!(!sent(&s).iter().any(typed), "{name}");
        assert!(!operated(&s).iter().any(typed), "{name}");
    }
}

#[test]
fn a_value_that_cannot_be_read_after_setting_is_not_a_failure() {
    let how = Operability {
        number: true,
        ..Default::default()
    };
    let (mut t, s) = offering(false, how, vec![reachable("slider", "Volume", 100)]);
    answer(&s, Outcome::Unknown(None));
    let r = run(&mut t, "set_value", r#"{"element":"1","number":5}"#);
    assert!(r.ok && r.text.contains("cannot be read"), "{}", r.text);
}

#[test]
fn replace_that_cannot_be_set_selects_all_and_types() {
    // Refused when tried, not offered at all, and private text (never read back).
    for (refuses, how, args) in [
        (true, replaceable(), REPLACE),
        (
            false,
            Operability {
                select_text: true,
                ..Default::default()
            },
            REPLACE,
        ),
        (
            false,
            replaceable(),
            r#"{"element":"1","text":"new","replace":true,"sensitive":true}"#,
        ),
    ] {
        let (mut t, s) = offering(false, how, vec![reachable("textbox", "Name", 100)]);
        *s.field.lock().unwrap() = Some("old".into());
        if refuses {
            answer(&s, Outcome::NotSent(io::ErrorKind::Unsupported.into()));
        }
        let r = run(&mut t, "type_text", args);
        assert!(r.ok, "{}", r.text);
        assert_eq!(sets(&s).last(), Some(&ElementOp::SelectText));
        assert_eq!(*s.field.lock().unwrap(), Some("new".into()), "{args}");
    }
}

#[test]
fn nothing_is_typed_over_a_selection_that_was_not_confirmed() {
    for outcome in [
        Outcome::Unknown(None),
        Outcome::NotSent(io::ErrorKind::Unsupported.into()),
    ] {
        let how = Operability {
            select_text: true,
            ..Default::default()
        };
        let (mut t, s) = offering(false, how, vec![reachable("textbox", "Name", 100)]);
        answer(&s, outcome);
        let r = run(&mut t, "type_text", REPLACE);
        assert!(!r.ok && r.text.contains("nothing typed"), "{}", r.text);
        assert!(!sent(&s).iter().any(|e| matches!(e, InputEvent::Text(_))));
    }
    // An element with no way to select its content is not even clicked.
    let (mut t, s) = offering(
        false,
        Operability::default(),
        vec![reachable("textbox", "Name", 100)],
    );
    let r = run(&mut t, "type_text", REPLACE);
    assert!(!r.ok && r.text.contains("nothing typed"), "{}", r.text);
    assert!(sent(&s).is_empty() && sets(&s).is_empty());
}

#[test]
fn replacing_with_no_element_named_means_the_field_that_has_the_keyboard() {
    let step = serde_json::from_str(r#"{"op":"type","text":"new","replace":true}"#).unwrap();
    let (_, calls) = crate::tools::step(&step).unwrap();
    let names: Vec<_> = calls.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["type_text"]);

    let (mut t, s) = tools(false);
    *s.context.lock().unwrap() = context("entry", "Name");
    let r = act(&mut t, REPLACE_HERE);
    assert!(r.ok, "{}", r.text);
    assert!(
        matches!(&sent(&s)[..], [InputEvent::Chord(all), InputEvent::Text(typed), InputEvent::Chord(_)]
            if all[..] == [29, 30] && typed.text == "ls "),
    );
}

const REPLACE_HERE: &str = r#"{"steps":[{"op":"type","text":"ls ","replace":true,"enter":true}]}"#;

/// A terminal by its role, or by its window alone when no control is reported.
fn terminals() -> [highdive_core::action::Context; 2] {
    let mut app_only = highdive_core::action::Context::focused(1);
    app_only.window.as_mut().unwrap().app = "org.gnome.Ptyxis".into();
    [context("terminal", "Shell"), app_only]
}

#[test]
fn replace_is_refused_in_a_terminal_before_anything_is_sent() {
    for terminal in terminals() {
        let (mut t, s) = tools(true);
        *s.context.lock().unwrap() = terminal;
        let r = act(&mut t, REPLACE_HERE);
        assert!(!r.ok && r.text.contains("without replace"), "{}", r.text);
        // Neither ctrl+a, the text nor the Enter after it.
        assert!(sent(&s).is_empty());
        assert_eq!(*s.approvals.lock().unwrap(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn replace_at_a_point_judges_the_focus_the_click_left() {
    let (mut t, s) = tools(true);
    *s.context.lock().unwrap() = context("entry", "Name");
    t.run("1", parse("screenshot", "{}").unwrap()).await;
    let Call::Do { steps, .. } = parse(
        "do",
        r#"{"steps":[{"op":"type","at":{"x":1,"y":1},"text":"ls ","replace":true,"enter":true}]}"#,
    )
    .unwrap() else {
        unreachable!()
    };
    let lands = async {
        while !s
            .events
            .lock()
            .unwrap()
            .contains(&InputEvent::Click(Button::Left))
        {
            s.dispatched.notified().await;
        }
        *s.context.lock().unwrap() = context("terminal", "Shell");
    };
    let (r, ()) = tokio::join!(t.group("2", &steps), lands);
    assert!(!r.ok && r.text.contains("without replace"), "{}", r.text);
    assert_eq!(sent(&s), [InputEvent::Click(Button::Left)]);
}

#[test]
fn a_character_no_single_key_makes_is_typed() {
    let (mut t, s) = tools(false);
    assert!(run(&mut t, "press_keys", r#"{"keys":["^"]}"#).ok);
    let typed = |e: &InputEvent| matches!(e, InputEvent::Text(t) if t.text == "^");
    assert!(sent(&s).iter().any(typed));
    // With a modifier it is a shortcut, which typing cannot stand in for.
    assert!(!run(&mut t, "press_keys", r#"{"keys":["ctrl","^"]}"#).ok);
}

#[test]
fn replacing_a_hidden_field_asks_before_anything_is_set() {
    let items = vec![reachable("textbox", "Secret", 100)];
    let (mut t, s) = offering(false, replaceable(), items);
    *s.context.lock().unwrap() = context("password text", "Secret");
    let r = run(&mut t, "type_text", REPLACE);
    assert!(!r.ok && r.text.contains("did not approve"), "{}", r.text);
    let typed = |e: &InputEvent| matches!(e, InputEvent::Text(_));
    assert!(sets(&s).is_empty() && !sent(&s).iter().any(typed));
}

#[test]
fn a_tab_is_selected_unless_it_has_a_click_action_and_a_list_item_is_clicked() {
    let (mut t, s) = offering(false, selectable(), vec![reachable("listitem", "Row", 100)]);
    assert!(run(&mut t, "click", r#"{"element":"1"}"#).ok);
    assert!(sets(&s).is_empty());
    assert!(sent(&s).contains(&InputEvent::Click(Button::Left)));

    let row = || vec![reachable("tab", "General", 100)];
    let (mut t, s) = offering(false, selectable(), row());
    let r = run(&mut t, "click", r#"{"element":"1"}"#);
    assert!(r.ok && r.text == "selected (confirmed)", "{}", r.text);
    assert_eq!(sets(&s), [ElementOp::Select]);
    assert!(sent(&s).is_empty());

    // Refused before anything was sent: the ordinary click does it.
    answer(&s, Outcome::NotSent(io::ErrorKind::Unsupported.into()));
    assert!(run(&mut t, "click", r#"{"element":"1"}"#).ok);
    assert!(sent(&s).contains(&InputEvent::Click(Button::Left)));
    sets(&s);

    // A click action may do more than select, and other buttons are not selecting.
    let how = Operability {
        activate: true,
        ..selectable()
    };
    let (mut t, s) = offering(false, how, row());
    assert!(run(&mut t, "click", r#"{"element":"1"}"#).ok);
    assert!(run(&mut t, "click", r#"{"element":"1","button":"double"}"#).ok);
    assert!(sets(&s).is_empty());
}

#[test]
fn set_value_sets_a_number_or_picks_an_item_where_offered() {
    let how = Operability {
        number: true,
        choose: true,
        ..Default::default()
    };
    let (mut t, s) = offering(false, how, vec![reachable("combobox", "Size", 100)]);
    assert!(run(&mut t, "set_value", r#"{"element":"1","number":5}"#).ok);
    answer(&s, Outcome::Confirmed(Some("Large".into())));
    let r = run(&mut t, "set_value", r#"{"element":"1","item":"Large"}"#);
    assert_eq!(r.text, r#"set; it reads "Large""#);
    assert_eq!(
        sets(&s),
        [ElementOp::Number(5.), ElementOp::Choose(text("Large"))]
    );
    for bad in [
        r#"{"element":"1"}"#,
        r#"{"element":"1","number":1,"item":"a"}"#,
    ] {
        assert!(parse("set_value", bad).is_err());
    }

    let (mut t, s) = offering(
        false,
        Operability::default(),
        vec![reachable("combobox", "Size", 100)],
    );
    let r = run(&mut t, "set_value", r#"{"element":"1","item":"Large"}"#);
    assert!(!r.ok && r.text.contains("click the item"), "{}", r.text);
    assert!(sets(&s).is_empty());
}

#[test]
fn an_item_named_like_a_risky_action_asks_first() {
    let how = Operability {
        choose: true,
        ..Default::default()
    };
    for (approve, outcome) in [(false, 0), (true, 1)] {
        let (mut t, s) = offering(approve, how, vec![reachable("combobox", "Action", 100)]);
        let r = run(&mut t, "set_value", r#"{"element":"1","item":"Delete"}"#);
        assert_eq!(*s.approvals.lock().unwrap(), 1);
        assert_eq!((r.ok, sets(&s).len()), (approve, outcome), "{}", r.text);
    }
}

#[test]
fn a_stale_element_is_not_operated_alone_or_in_a_group() {
    let how = Operability {
        number: true,
        ..Default::default()
    };
    let (mut t, s) = offering(false, how, vec![reachable("slider", "Volume", 100)]);
    offer(&s, vec![reachable("slider", "Other", 100)]);
    let r = run(&mut t, "set_value", r#"{"element":"1","number":5}"#);
    assert!(!r.ok && r.text.contains("changed"), "{}", r.text);
    assert!(sets(&s).is_empty());

    run(&mut t, "elements", "");
    let steps = r#"{"steps":[{"op":"set","element":"1","number":1},{"op":"set","element":"1","number":2}]}"#;
    let r = act(&mut t, steps);
    assert!(r.ok, "{}", r.text);
    assert_eq!(sets(&s).len(), 2);
    // A scroll moves the view on, so the later element number no longer applies.
    let steps =
        r#"{"steps":[{"op":"scroll","direction":"down"},{"op":"set","element":"1","number":3}]}"#;
    let r = act(&mut t, steps);
    assert!(!r.ok && r.text.contains("set skipped"), "{}", r.text);
    assert!(sets(&s).is_empty());
}

#[tokio::test(start_paused = true)]
async fn only_a_step_that_may_use_the_keyboard_or_pointer_waits_for_a_late_dialog() {
    let screen = |v| Image {
        width: 1280,
        height: 720,
        bgr: vec![v; 1280 * 720 * 3],
    };
    let set = r#"{"op":"set","element":"1","number":3}"#;
    let replace = r#"{"op":"type","element":"1","text":"new","replace":true}"#;
    for (second, sent_directly) in [(set, true), (replace, false)] {
        let (mut t, s) = tools(false);
        *s.operable.lock().unwrap() = Operability {
            number: true,
            ..replaceable()
        };
        offer(&s, vec![reachable("textbox", "Name", 100)]);
        assert!(run_async(&mut t, "elements", "{}").await.ok);
        *s.fixture.lock().unwrap() = Some(screen(30));
        t.frame().await.unwrap();
        // The replace is refused by the element, so it would have to type instead.
        if !sent_directly {
            s.outcomes.lock().unwrap().extend([
                Outcome::Confirmed(None),
                Outcome::NotSent(io::ErrorKind::Unsupported.into()),
            ]);
        }
        let app = s.clone();
        tokio::spawn(async move {
            while app.sets.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(350)).await;
            *app.fixture.lock().unwrap() = Some(screen(200));
        });
        let steps: Vec<serde_json::Map<String, serde_json::Value>> =
            serde_json::from_str(&format!("[{set},{second}]")).unwrap();
        let r = t.group("1", &steps).await;
        assert_eq!(r.ok, sent_directly, "{}", r.text);
        assert!(sent(&s).is_empty(), "{}", r.text);
    }
}

#[tokio::test(start_paused = true)]
async fn a_large_change_elsewhere_does_not_stop_a_click_on_a_control_that_is_still_there() {
    let image = |changed: &dyn Fn(usize, usize) -> bool| Image {
        width: 1280,
        height: 720,
        bgr: (0..720 * 1280)
            .flat_map(|i| [if changed(i % 1280, i / 1280) { 200 } else { 30 }; 3])
            .collect(),
    };
    // The canvas below is filled, and the tool is no longer drawn as the chosen one.
    let filled = image(&|x, y| y >= 300 || (16..64).contains(&x) && (16..26).contains(&y));
    let page = image(&|_, _| true);
    let (point, number) = (r#""at":{"x":40,"y":40}"#, r#""element":"1""#);
    for (aim, after, listed, clicks) in [
        (point, &filled, true, true),
        (point, &filled, false, false),
        // Something else is drawn over it.
        (point, &page, true, false),
        // A number is the control, wherever that is.
        (number, &page, true, true),
        (number, &page, false, false),
    ] {
        let (mut t, s) = tools(false);
        s.operable.lock().unwrap().number = true;
        let tool = reachable("button", "Rectangle", 100);
        let size = Element {
            handle: Some(highdive_desktop::elements::Handle::new(":1.1", "/size")),
            ..named("slider", "Size", 300)
        };
        offer(&s, vec![tool, size.clone()]);
        assert!(run_async(&mut t, "elements", "{}").await.ok);
        *s.fixture.lock().unwrap() = Some(image(&|_, _| false));
        t.frame().await.unwrap();
        let (app, after) = (s.clone(), after.clone());
        tokio::spawn(async move {
            while app.sets.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            *app.fixture.lock().unwrap() = Some(after);
            if !listed {
                offer(&app, vec![size]);
            }
        });
        let steps = format!(
            r#"[{{"op":"set","element":"2","number":3}},{{"op":"wait","ms":300}},{{"op":"click",{aim}}}]"#
        );
        let steps: Vec<serde_json::Map<String, serde_json::Value>> =
            serde_json::from_str(&steps).unwrap();
        let r = t.group("1", &steps).await;
        assert_eq!(r.ok, clicks, "{aim} {listed}: {}", r.text);
        assert_eq!(sent(&s).contains(&InputEvent::Click(Button::Left)), clicks);
    }
}

#[test]
fn of_too_many_steps_the_first_run_and_the_rest_is_named() {
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "");
    let step = r#"{"op":"set","element":"1","number":1}"#;
    offer(&s, vec![reachable("slider", "Volume", 100)]);
    s.operable.lock().unwrap().number = true;
    run(&mut t, "elements", "");
    let r = act(
        &mut t,
        &format!(r#"{{"steps":[{}]}}"#, [step; 23].join(",")),
    );
    assert_eq!(sets(&s).len(), 20, "{}", r.text);
    assert!(!r.ok, "the rest is still to do");
    for said in [
        "Ran 20 of 23",
        "Look at the result",
        "Not run: 21 set, 22 set, 23 set",
    ] {
        assert!(r.text.contains(said), "{}", r.text);
    }
}

#[test]
fn a_note_is_a_step_beside_a_real_action() {
    let (mut t, s) = tools(true);
    run(&mut t, "screenshot", "");
    let r = act(
        &mut t,
        r#"{"steps":[{"op":"note","name":"price","value":"Kestrel-4471","source":"page 1"},{"op":"key","keys":["tab"]}]}"#,
    );
    assert!(r.ok, "{}", r.text);
    assert!(
        r.text.starts_with("Ran 2 of 2 actions. 1 note: noted"),
        "{}",
        r.text
    );
    assert!(!r.text.contains("Kestrel") && !sent(&s).is_empty());
}
