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
    let first = |w: &'static Want| match w {
        Want::Any(wants) => &wants[0],
        w => w,
    };
    task.want.iter().map(first).all(|w| match w {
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
    assert!(judge(task, &env, "").is_err());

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

/// Wrong results that once passed, from an outside review of 0.2.3.
#[test]
fn a_result_close_to_the_right_one_fails() {
    for (id, file, good, bad) in [
        (
            "web-follow-link",
            "",
            "It leaves at 7:45 AM.",
            "It leaves at 7:45 PM.",
        ),
        (
            "web-follow-link",
            "",
            "It leaves at 07:45.",
            "It leaves at 7:45 p.m.",
        ),
        ("calc-divide", "", "0.015625", "-0.015625"),
        ("calc-power", "", "7^9 = 40353607", "40353607.5"),
        (
            "editor-append-line",
            "shopping.txt",
            "milk\neggs\nbread\n",
            "bread\nmilk\neggs\n",
        ),
        (
            "editor-replace-word",
            "letter.txt",
            "Dear Sam,\nThe meeting is on Thursday. Please confirm that Thursday works.\nRegards, Ana\n",
            "Thursday\nRegards, Ana\n",
        ),
        (
            "browser-collect-facts",
            "prices.txt",
            "Alder: €118\nBirch: €94\nCedar: €137",
            "Alder 94\nBirch 137\nCedar 118",
        ),
        ("bulk-total", "total.txt", "1108\n", "11080\n"),
        (
            "office-sheet-csv",
            "sheet.csv",
            "42,\"total\"\n",
            "total,42\n",
        ),
        (
            "real-hockey-table",
            "bruins.csv",
            "year,wins,losses\n1990,44,24\n1991,36,32\n1992, 51, 26\n1993,42,29\n1994,27,18",
            "1990,24,44\n1991,32,36\n1992,26,51\n1993,29,42\n1994,18,27",
        ),
    ] {
        let task = APP_TASKS.iter().find(|t| t.id == id).unwrap();
        let (_dir, env) = session(task);
        let judged = |result: &str| {
            if file.is_empty() {
                return judge(task, &env, result);
            }
            write(&env.at(&format!("Documents/{file}")), result).unwrap();
            judge(task, &env, "The total is 200.")
        };
        assert_eq!(judged(good), Ok(()), "{id}");
        assert!(judged(bad).is_err(), "{id} accepts {bad:?}");
    }
}

#[test]
fn public_site_tasks_run_only_when_asked_for() {
    assert!(selected(None).all(|t| t.category != "real"));
    let real: Vec<_> = selected(Some("real")).collect();
    assert_eq!(real.len(), 10);
    assert!(real.iter().all(|t| t.category == "real"));
    assert_eq!(selected(Some("real-book-find")).count(), 1);
    assert!(
        real.iter()
            .any(|t| !t.request.is_ascii() && t.id.contains("arabic"))
    );
}

#[test]
fn equivalent_spellings_of_a_right_answer_are_accepted() {
    assert!(mentions("It leaves at 7:45.", "07:45"));
    assert!(mentions("Born ١٣٠٤", "1304"));
    assert!(mentions("ابن خلدون: 1332م", "1332"));
    assert!(!mentions("13321", "1332") && !mentions("1332x", "1332"));
    assert!(mentions("It’s ابنُ بَطُّوطَة", "بطوطة"));
    assert!(mentions("Diameter,12,756,6792", "12756"));
    assert!(mentions("Diameter,12756,6792", "6792"));
    assert!(mentions("1994,27,18", "27"));
    assert!(mentions("01 January 2027", "1 january"));
    assert!(!mentions("0.875", "875"));
    assert!(!mentions("It is 17:45", "7:45"));
}

#[test]
fn rows_need_their_words_on_the_same_line() {
    let by = |id| APP_TASKS.iter().find(|t| t.id == id).unwrap();
    let task = by("real-book-compare");
    let (_dir, env) = session(task);
    let file = env.at("Documents/compare.txt");
    write(
        &file,
        "Sharp Objects - £47.82 - In stock (20 available)\nThe Requiem Red: £22.65, 19 copies\n",
    )
    .unwrap();
    assert_eq!(judge(task, &env, "The Requiem Red is cheaper."), Ok(()));
    write(&file, "Sharp Objects 22.65 20\nThe Requiem Red 47.82 19\n").unwrap();
    assert!(
        judge(task, &env, "The Requiem Red").is_err(),
        "swapped prices"
    );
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
