use super::*;
use std::collections::HashSet;

fn session(task: &AppTask) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let env = Env {
        home: dir.path().to_owned(),
    };
    prepare(task, &env).unwrap();
    (dir, env)
}

/// A task that needs gsettings can only be checked where it and the schema are installed.
fn runnable(task: &AppTask) -> bool {
    task.want.iter().all(|w| match w {
        Want::Setting { schema, key, .. } => {
            let (_dir, env) = session(task);
            env.gsettings(&["get", schema, key]).is_ok()
        }
        _ => true,
    })
}

#[test]
fn twenty_distinct_tasks_across_the_apps_of_a_desktop() {
    assert!(APP_TASKS.len() >= 20);
    let ids: HashSet<_> = APP_TASKS.iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), APP_TASKS.len(), "ids are unique");
    for category in ["editor", "files", "calculator", "web", "settings", "office"] {
        assert!(
            APP_TASKS.iter().any(|t| t.category == category),
            "{category}"
        );
    }
    for t in APP_TASKS {
        assert!(
            !t.request.trim().is_empty() && !t.want.is_empty(),
            "{}",
            t.id
        );
        for w in t.want {
            if let Want::Same { from, .. } = w {
                t.fixture(from);
            }
        }
    }
}

#[test]
fn the_reference_solution_passes_and_doing_nothing_or_a_wrong_answer_fails() {
    for task in APP_TASKS.iter().filter(|t| runnable(t)) {
        let (_dir, env) = session(task);
        assert!(
            judge(task, &env, "I am done").is_err(),
            "{} passes with nothing done",
            task.id
        );
        let answer = solve(task, &env).unwrap();
        assert_eq!(judge(task, &env, &answer), Ok(()), "{}", task.id);
        if task.want.iter().any(|w| matches!(w, Want::Said(_))) {
            assert!(judge(task, &env, "no idea").is_err(), "{}", task.id);
        }
    }
}

#[test]
fn a_file_with_the_wrong_text_or_a_copy_that_replaced_the_original_fails() {
    let by = |id| APP_TASKS.iter().find(|t| t.id == id).unwrap();
    let task = by("editor-replace-word");
    let (_dir, env) = session(task);
    solve(task, &env).unwrap();
    write(
        &env.at("Documents/letter.txt"),
        "Thursday, Tuesday, regards, ana",
    )
    .unwrap();
    assert!(judge(task, &env, "").unwrap_err().contains("still has"));

    let task = by("files-copy");
    let (_dir, env) = session(task);
    solve(task, &env).unwrap();
    std::fs::remove_file(env.at("Documents/budget.csv")).unwrap();
    assert!(judge(task, &env, "").is_err(), "a move is not a copy");
}

#[test]
fn each_reference_script_passes_its_own_check_without_asking() {
    for (id, _) in SCRIPTS {
        let task = APP_TASKS.iter().find(|t| t.id == *id).unwrap();
        // Not `.tmp...`: a hidden folder would make every file in it ask.
        let dir = tempfile::Builder::new()
            .prefix("hd-script-")
            .tempdir()
            .unwrap();
        let env = Env {
            home: dir.path().to_owned(),
        };
        prepare(task, &env).unwrap();
        let (mut tools, desk) = crate::fake::tools(false);
        let code = script(task, &env).unwrap();
        let ran = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(tools.script("1", &code));
        assert!(ran.0.ok, "{id}: {}", ran.0.text);
        assert_eq!(judge(task, &env, ""), Ok(()), "{id}");
        assert_eq!(*desk.approvals.lock().unwrap(), 0, "{id}");
    }
}

#[test]
fn an_answer_is_a_whole_number_or_word_and_not_part_of_another() {
    assert!(mentions("The result is 4,359,691,907.", "4359691907"));
    assert!(mentions("7 / 8 = 0.875", "0.875"));
    assert!(mentions("It has 9 lines", "9"));
    assert!(!mentions("It has 19 lines", "9"));
    assert!(!mentions("It is 118.5", "118"));
    assert!(mentions("It is 118. Done", "118"));
    assert!(mentions(
        "The title is Pelican Harbour  Tide Table",
        "pelican harbour tide table"
    ));
}

#[test]
fn a_task_is_skipped_for_the_program_it_needs_not_for_its_alternatives() {
    let task = AppTask {
        id: "x",
        category: "x",
        needs: &["no-such-program-a|sh", "no-such-program-b"],
        files: &[],
        request: "x",
        want: &[],
    };
    assert_eq!(task.missing(), ["no-such-program-b"]);
}
