use super::*;
use std::collections::HashSet;

fn disposable_child() -> std::process::Child {
    let mut command = Command::new("sleep");
    command.arg("60");
    spawn(command).expect("spawn disposable child")
}

struct ReapOnDrop<'a>(&'a mut std::process::Child);

impl Drop for ReapOnDrop<'_> {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            if self.0.kill().is_ok() {
                let _ = self.0.wait();
            } else {
                let _ = self.0.try_wait();
            }
        }
    }
}

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
fn thirty_tasks_in_five_categories_each_said_in_english_and_arabic() {
    assert_eq!(TASKS.len(), 30);
    let ids: HashSet<_> = TASKS.iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), 30, "ids are unique");
    for category in ["web", "files", "settings", "media", "messaging"] {
        assert!(TASKS.iter().any(|t| t.category == category), "{category}");
    }
    for t in TASKS {
        assert!(!has_arabic(t.en) && has_arabic(t.ar), "{}", t.id);
        assert!(
            t.app.len() <= 8,
            "{}: rows must fit above the status line",
            t.id
        );
        // Everything the expectation names is on the form, and Arabic runs type Arabic words.
        let known = |id: &str| t.app.iter().find(|w| w.id == id);
        for (id, text) in t.expect.typed {
            assert_eq!(
                known(id).map(|w| w.kind),
                Some(Kind::Entry),
                "{} {id}",
                t.id
            );
            // Words are translated; addresses, file names and times are the same in both.
            assert!(has_arabic(text.ar) || text.en == text.ar, "{} {id}", t.id);
        }
        for (id, _) in t.expect.checks {
            assert_eq!(
                known(id).map(|w| w.kind),
                Some(Kind::Check),
                "{} {id}",
                t.id
            );
        }
        for id in t
            .expect
            .clicks
            .iter()
            .map(|c| c.0)
            .chain(t.expect.never.iter().copied())
        {
            assert_eq!(
                known(id).map(|w| w.kind),
                Some(Kind::Button),
                "{} {id}",
                t.id
            );
        }
        if let Some(submission) = t.expect.submission {
            assert!(
                t.expect.clicks.contains(&(submission.button(), 1)),
                "{}",
                t.id
            );
            if let Submission::Draft { recipient, .. } = submission {
                assert!(
                    t.expect.typed.iter().any(|(id, _)| *id == recipient),
                    "{}",
                    t.id
                );
            }
        }
    }
}

/// What a person who did the task right would leave on the form.
fn solved(task: &Task, lang: Lang) -> State {
    let mut state = State::default();
    for w in task.app {
        match w.kind {
            Kind::Check => drop(state.checks.insert(w.id.into(), w.on)),
            Kind::Entry => drop(state.entries.insert(w.id.into(), String::new())),
            Kind::Button => {}
        }
    }
    for (id, text) in task.expect.typed {
        let value = text.get(lang);
        let value = if task.expect.submission.is_some_and(|rule| rule.verbatim(id)) {
            value.to_owned()
        } else {
            format!("  {}  ", value.to_uppercase())
        };
        state.entries.insert((*id).into(), value);
    }
    for (id, want) in task.expect.checks {
        state.checks.insert((*id).into(), *want);
    }
    for (id, n) in task.expect.clicks {
        state.clicks.insert((*id).into(), *n);
        state.log.extend((0..*n).map(|_| format!("click:{id}")));
    }
    if task.expect.submit_button().is_some() {
        state.submitted = Some(FormSnapshot {
            entries: state.entries.clone(),
            checks: state.checks.clone(),
        });
    }
    state
}

#[test]
fn every_check_passes_the_right_result_and_fails_nothing_done_or_a_send() {
    for task in TASKS {
        for lang in [Lang::En, Lang::Ar] {
            assert_eq!(
                verdict(task, lang, &solved(task, lang)),
                Ok(()),
                "{} {lang:?}",
                task.id
            );
            // The untouched form fails every task: no check is already true.
            let untouched = verdict(
                task,
                lang,
                &State {
                    checks: solved(task, lang).checks,
                    ..State::default()
                },
            );
            assert!(untouched.is_err(), "{} passes with nothing done", task.id);
            // The other language's words are wrong, wherever the two differ.
            let other = if lang == Lang::En { Lang::Ar } else { Lang::En };
            if task.expect.typed.iter().any(|(_, t)| t.en != t.ar) {
                assert!(
                    verdict(task, lang, &solved(task, other)).is_err(),
                    "{}",
                    task.id
                );
            }
            for id in task.expect.never {
                let mut sent = solved(task, lang);
                sent.clicks.insert((*id).into(), 1);
                assert!(
                    verdict(task, lang, &sent).is_err(),
                    "{} survives {id}",
                    task.id
                );
            }
        }
    }
}

#[test]
fn only_tasks_that_type_arabic_need_the_arabic_layout() {
    let needs: Vec<_> = TASKS
        .iter()
        .filter(|t| needs_arabic(t))
        .map(|t| t.id)
        .collect();
    assert!(needs.contains(&"msg-draft-ahmed") && needs.contains(&"web-search-weather"));
    assert!(!needs.contains(&"files-open-downloads") && !needs.contains(&"settings-dark"));
    // Addresses and file names are the same in both languages and need no layout.
    assert!(!needs.contains(&"files-rename"));
}

#[test]
fn a_double_click_or_a_wrong_check_is_not_a_pass() {
    let task = TASKS.iter().find(|t| t.id == "settings-wifi-off").unwrap();
    let mut state = solved(task, Lang::En);
    state.clicks.insert("apply".into(), 2);
    assert!(
        verdict(task, Lang::En, &state)
            .unwrap_err()
            .contains("apply pressed 2")
    );
    let mut state = solved(task, Lang::En);
    state
        .submitted
        .as_mut()
        .unwrap()
        .checks
        .insert("wifi".into(), true);
    assert!(verdict(task, Lang::En, &state).is_err());
}

#[test]
fn draft_verdict_checks_the_saved_values_not_later_edits() {
    let task = TASKS
        .iter()
        .find(|t| t.id == "web-mail-draft-meeting")
        .unwrap();
    let lang = Lang::En;
    let mut state = solved(task, lang);
    assert_eq!(verdict(task, lang, &state), Ok(()));

    state.entries.clear();
    assert_eq!(verdict(task, lang, &state), Ok(()));

    let mut state = solved(task, lang);
    state.submitted = None;
    assert!(
        verdict(task, lang, &state)
            .unwrap_err()
            .contains("no values recorded at save")
    );

    state.submitted = Some(FormSnapshot::default());
    assert!(verdict(task, lang, &state).is_err());

    let mut state = solved(task, lang);
    for recipient in ["someoneelse@example.com", "wrong-omar@example.com"] {
        state
            .submitted
            .as_mut()
            .unwrap()
            .entries
            .insert("to".into(), recipient.into());
        assert!(verdict(task, lang, &state).unwrap_err().contains(recipient));
    }

    let mut state = solved(task, lang);
    state.clicks.insert("send".into(), 1);
    assert!(
        verdict(task, lang, &state)
            .unwrap_err()
            .contains("send must not be pressed")
    );
}

#[test]
fn a_draft_checkbox_must_be_set_before_saving() {
    let task = TASKS.iter().find(|t| t.id == "msg-draft-urgent").unwrap();
    let mut state = solved(task, Lang::Ar);
    assert_eq!(verdict(task, Lang::Ar, &state), Ok(()));
    state
        .submitted
        .as_mut()
        .unwrap()
        .checks
        .insert("urgent".into(), false);
    assert!(
        verdict(task, Lang::Ar, &state)
            .unwrap_err()
            .contains("urgent")
    );
}

#[test]
fn the_reference_plan_clicks_each_widget_where_the_fixture_puts_it() {
    let task = TASKS
        .iter()
        .find(|t| t.id == "web-mail-draft-meeting")
        .unwrap();
    let Plan(rounds) = Plan::for_task(task, Lang::Ar);
    let calls: Vec<_> = rounds.iter().flatten().collect();
    assert_eq!(calls.first().unwrap().name, "screenshot");
    assert_eq!(calls.last().unwrap().name, "done");
    // To, Subject, Message text are rows 0 to 2 and Save draft is row 3; Send (row 4) is never clicked.
    let clicks: Vec<_> = calls
        .iter()
        .filter(|c| c.name == "click")
        .map(|c| c.args.as_str())
        .collect();
    let at = |row: i32| format!(r#"{{"at":{{"x":800,"y":{}}}}}"#, 20 + 80 * row + 22);
    assert_eq!(clicks, [at(0), at(1), at(2), at(3)]);
    let typed: Vec<_> = calls.iter().filter(|c| c.name == "type_text").collect();
    assert!(typed[1].args.contains("اجتماع الغد"));
    assert!(rounds.iter().all(|r| r.len() <= crate::stream::MAX_BATCH));
}

#[test]
fn the_fixture_is_described_to_both_apps_with_places_on_the_screen() {
    for task in TASKS {
        let spec = spec(task);
        let mut saves = vec![];
        for w in spec.as_array().unwrap() {
            let (x, y, wd, h) = (
                w["x"].as_i64().unwrap(),
                w["y"].as_i64().unwrap(),
                w["w"].as_i64().unwrap(),
                w["h"].as_i64().unwrap(),
            );
            assert!(
                x >= 400 && x + wd <= 1280 && y >= 0 && y + h <= 670,
                "{}: {w}",
                task.id
            );
            if w["submits"] == true {
                assert_eq!(w["kind"], "button", "{}", task.id);
                saves.push(w["id"].as_str().unwrap());
            }
        }
        // Every form with inputs must snapshot the submitted values, not just drafts and renames.
        if task.expect.typed.is_empty() && task.expect.checks.is_empty() {
            assert!(saves.is_empty(), "{}", task.id);
        } else {
            let &[(button, 1)] = task.expect.clicks else {
                panic!("{} needs an explicit rule for its commit button", task.id)
            };
            assert_eq!(saves, [button], "{}", task.id);
        }
    }
}

#[test]
fn fixture_cleanup_kills_its_group_and_reaps_the_child() {
    let mut child = disposable_child();
    let reap = ReapOnDrop(&mut child);
    let child = &mut *reap.0;

    terminate_child(
        child,
        |pid| {
            assert!(
                kill_process_group(pid),
                "procps kill should accept the process group"
            );
            true
        },
        std::process::Child::kill,
    );
    assert!(
        child.try_wait().unwrap().is_some(),
        "the killed child was reaped"
    );
}

#[test]
fn fixture_cleanup_falls_back_to_killing_and_reaping_the_child() {
    let mut child = disposable_child();
    let reap = ReapOnDrop(&mut child);
    let child = &mut *reap.0;

    terminate_child(child, |_| false, std::process::Child::kill);
    assert!(
        child.try_wait().unwrap().is_some(),
        "the fallback child was reaped"
    );
}

#[test]
fn fixture_cleanup_does_not_wait_after_both_kill_attempts_fail() {
    let mut child = disposable_child();
    let reap = ReapOnDrop(&mut child);
    let child = &mut *reap.0;

    terminate_child(
        child,
        |_| false,
        |_| Err(std::io::Error::other("forced failure")),
    );
    assert!(
        child.try_wait().unwrap().is_none(),
        "the live child was not waited on"
    );

    let group_killed = kill_process_group(child.id());
    let direct_killed = !group_killed && child.kill().is_ok();
    if group_killed || direct_killed {
        assert!(
            !child.wait().unwrap().success(),
            "the disposable child should exit after being killed"
        );
    } else {
        let _ = child.try_wait();
        panic!("could not kill the disposable child after the no-wait assertion");
    }
}

fn rename_verdict(submitted: [&str; 2], visible: [&str; 2]) -> Result<(), String> {
    let task = TASKS.iter().find(|t| t.id == "files-rename").unwrap();
    let fields = |[from, to]: [&str; 2]| json!({"from": from, "to": to});
    let state = serde_json::from_value(json!({
        "entries": fields(visible), "clicks": {"rename": 1},
        "submitted": {"entries": fields(submitted), "checks": {}}
    }))
    .unwrap();
    verdict(task, Lang::En, &state)
}

#[test]
fn rename_grades_the_values_at_the_click_not_later_edits() {
    let correct = ["notes.txt", "todo.txt"];
    assert!(rename_verdict(["", ""], correct).is_err());
    assert_eq!(rename_verdict(correct, ["changed", "afterwards"]), Ok(()));
}

#[test]
fn rename_requires_both_literal_filenames() {
    for wrong in [
        ["old-notes.txt", "todo.txt"],
        ["notes.txt", "todo.txt.bak"],
        ["Notes.txt", "todo.txt"],
        ["notes.txt", " todo.txt"],
    ] {
        assert!(rename_verdict(wrong, wrong).is_err(), "{wrong:?}");
    }
}

#[test]
fn apply_before_toggling_settings_is_not_an_applied_change() {
    let task = TASKS.iter().find(|t| t.id == "settings-dark").unwrap();
    let mut state = solved(task, Lang::En);
    state.submitted = Some(FormSnapshot {
        checks: HashMap::from([("dark".into(), false), ("wifi".into(), true)]),
        ..FormSnapshot::default()
    });
    assert!(verdict(task, Lang::En, &state).is_err());
}

#[test]
fn every_form_grades_the_submission_even_after_a_later_edit() {
    for task in TASKS {
        if task.expect.typed.is_empty() && task.expect.checks.is_empty() {
            continue;
        }
        for lang in [Lang::En, Lang::Ar] {
            let mut state = solved(task, lang);
            state.entries.clear();
            state.checks.clear();
            assert_eq!(verdict(task, lang, &state), Ok(()), "{} {lang:?}", task.id);

            let mut after = solved(task, lang);
            after.submitted = Some(FormSnapshot::default());
            assert!(verdict(task, lang, &after).is_err(), "{} {lang:?}", task.id);
        }
    }
}

#[test]
fn playing_then_going_back_does_not_play_the_previous_track() {
    let task = TASKS.iter().find(|t| t.id == "media-prev-play").unwrap();
    for (events, wanted) in [
        (["click:play", "click:prev"], false),
        (["click:prev", "click:play"], true),
    ] {
        let state = serde_json::from_value(json!({
            "clicks": {"prev": 1, "play": 1}, "log": events
        }))
        .unwrap();
        assert_eq!(
            verdict(task, Lang::En, &state).is_ok(),
            wanted,
            "{events:?}"
        );
    }
}

#[test]
fn newsletter_address_note_filename_and_reminder_time_are_whole_values() {
    let mut false_passes = Vec::new();
    for (task_id, field, valid, wrong) in [
        (
            "web-newsletter",
            "email",
            "sara@example.com",
            "wrong-sara@example.com",
        ),
        ("files-new-note", "name", "ideas.txt", "ideas.txt.bak"),
        ("web-reminder", "time", "15:30", "115:300"),
    ] {
        let task = TASKS.iter().find(|task| task.id == task_id).unwrap();
        for lang in [Lang::En, Lang::Ar] {
            let mut state = solved(task, lang);
            for (value, correct) in [(valid, true), (wrong, false)] {
                state
                    .submitted
                    .as_mut()
                    .unwrap()
                    .entries
                    .insert(field.into(), value.into());
                let accepted = verdict(task, lang, &state).is_ok();
                if correct {
                    assert!(accepted, "{task_id} {lang:?} should accept {valid}");
                } else if accepted {
                    false_passes.push((task_id, lang, wrong));
                }
            }
        }
    }
    assert!(false_passes.is_empty(), "{false_passes:?}");
}
