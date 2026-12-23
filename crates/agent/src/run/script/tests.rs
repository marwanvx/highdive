use super::*;
use crate::fake::{Fake, Shared as Desk, desktop};
use highdive_core::Approvals;
use std::os::unix::fs::symlink;
use tempfile::TempDir;

struct Bench {
    tools: Tools<Fake>,
    desk: Desk,
    /// Every prompt the user was shown, in words.
    asked: Arc<Mutex<Vec<String>>>,
    dir: TempDir,
}

fn bench(yes: bool) -> Bench {
    // Not `.tmp...`: a hidden folder would make every file in it ask.
    let dir = tempfile::Builder::new()
        .prefix("hd-script-")
        .tempdir()
        .unwrap();
    fs::create_dir(dir.path().join("data")).unwrap();
    let (fake, desk) = desktop();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let prompts = asked.clone();
    let mut tools = Tools::new(fake, move |preview| {
        prompts.lock().unwrap().push(crate::serve::prompt(preview));
        std::future::ready(yes)
    });
    tools.files.protected = vec![dir.path().join("config/highdive")];
    tools.files.trash_home = Some(dir.path().join("data"));
    *desk.supervisor.lock().unwrap() = Some(tools.supervisor());
    Bench {
        tools,
        desk,
        asked,
        dir,
    }
}

impl Bench {
    /// Run `code` with `$D` standing for the temporary folder.
    fn script(&mut self, code: &str) -> ToolResult {
        let code = code.replace("$D", &self.dir.path().display().to_string());
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(self.tools.script("1", &code))
            .0
    }

    fn ok(&mut self, code: &str) -> String {
        let r = self.script(code);
        assert!(r.ok, "{}", r.text);
        r.text
    }

    fn fails(&mut self, code: &str) -> String {
        let r = self.script(code);
        assert!(!r.ok, "{}", r.text);
        r.text
    }

    fn put(&self, name: &str, text: &str) {
        let path = self.dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(name)).ok()
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[test]
fn every_function_on_new_files_runs_without_asking() {
    let mut b = bench(false);
    let out = b.ok(r#"
        mkdir("$D/in/sub");
        write("$D/in/a.txt", "one");
        append("$D/in/a.txt", " two");
        append("$D/in/b.txt", "new");
        copy("$D/in/a.txt", "$D/in/c.txt");
        move("$D/in/b.txt", "$D/in/d.txt");
        move(["$D/in/c.txt", "$D/in/d.txt"], "$D/in/sub");
        print(list("$D/in"));
        print(read("$D/in/a.txt"));
        let i = info("$D/in/a.txt");
        print(`${i.size} ${i.dir} ${i.modified.len()}`);
        print(info("$D/in/none") == ());
    "#);
    assert_eq!(out, "[\"a.txt\", \"sub/\"]\none two\n7 false 20\ntrue\n");
    assert_eq!(b.text("in/sub/c.txt").as_deref(), Some("one two"));
    assert_eq!(b.text("in/sub/d.txt").as_deref(), Some("new"));
    assert_eq!(b.text("in/c.txt"), None);
    assert!(b.asked().is_empty());
}

#[test]
fn overwriting_keeps_permissions_and_copies_are_never_executable() {
    let mut b = bench(true);
    b.put("a", "old");
    b.put("run", "x");
    let (a, run) = (b.dir.path().join("a"), b.dir.path().join("run"));
    fs::set_permissions(&a, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&run, fs::Permissions::from_mode(0o700)).unwrap();
    b.ok(r#"write("$D/a", "new"); append("$D/a", "!"); copy("$D/a", "$D/b"); copy("$D/run", "$D/copy");"#);
    assert_eq!(b.text("a").as_deref(), Some("new!"));
    assert_eq!(mode(&a), 0o600);
    assert_eq!(mode(&b.dir.path().join("b")), 0o600);
    assert_eq!(mode(&b.dir.path().join("copy")), 0o600);
}

#[test]
fn overwrite_and_delete_ask_once_per_call_with_the_count() {
    let mut b = bench(true);
    for n in 1..=5 {
        b.put(&format!("f{n}"), "keep");
        b.put(&format!("g{n}"), "old");
    }
    b.ok(r#"
        let from = []; let to = [];
        for n in 1..6 { from.push("$D/f" + n); to.push("$D/g" + n); }
        copy(from, to);
        delete(from);
        delete("$D/g1");
    "#);
    let asked = b.asked();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(
        asked[0].starts_with("copy 5 items, overwriting 5: "),
        "{}",
        asked[0]
    );
    assert!(asked[1].starts_with("delete 5 items: "), "{}", asked[1]);
    assert!(asked[1].ends_with(" and 2 more"), "{}", asked[1]);
    assert!(asked[2].starts_with("delete 1 item: "), "{}", asked[2]);
    assert_eq!(b.text("g2").as_deref(), Some("keep"));
    assert_eq!(b.text("f1"), None);
    // Deleted files are in the (temporary) trash.
    assert_eq!(b.text("data/Trash/files/f1").as_deref(), Some("keep"));
}

#[test]
fn a_refusal_ends_the_script_and_leaves_the_files_alone() {
    for code in [
        r#"write("$D/a", "new");"#,
        r#"delete("$D/a");"#,
        r#"move("$D/b", "$D/a");"#,
    ] {
        let mut b = bench(false);
        b.put("a", "old");
        b.put("b", "other");
        let text = b.fails(&format!(
            "write(\"$D/first\", \"x\");\ntry {{ {code} }} catch {{ }}\nwrite(\"$D/after\", \"x\");"
        ));
        assert!(text.contains("at line 2"), "{text}");
        assert!(text.contains("did not approve"), "{text}");
        assert!(text.contains("Done before that: created "), "{text}");
        assert!(text.contains("None of it was undone"), "{text}");
        assert_eq!(b.text("a").as_deref(), Some("old"), "{code}");
        assert_eq!(b.text("b").as_deref(), Some("other"), "{code}");
        assert_eq!(b.text("after"), None);
        assert_eq!(b.asked().len(), 1);
    }
}

#[test]
fn approvals_never_announces_and_runs() {
    let mut b = bench(false);
    b.put("a", "old");
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    b.tools.set_approvals(Approvals::Never);
    b.tools.announce = Box::new(move |p| heard.lock().unwrap().push(crate::serve::prompt(p)));
    b.ok(r#"write("$D/a", "new");"#);
    assert_eq!(b.text("a").as_deref(), Some("new"));
    assert!(told.lock().unwrap()[0].starts_with("overwrite 1 item: "));
    assert!(b.asked().is_empty());
}

#[test]
fn hidden_paths_ask_however_they_are_reached() {
    let mut b = bench(false);
    b.put(".secret/key", "k");
    b.put("plain/x", "x");
    symlink(
        b.dir.path().join(".secret/key"),
        b.dir.path().join("plain/link"),
    )
    .unwrap();
    symlink(b.dir.path().join(".secret"), b.dir.path().join("plain/dir")).unwrap();
    for code in [
        r#"read("$D/.secret/key")"#,
        r#"read("$D/plain/link")"#,
        r#"read("$D/plain/dir/key")"#,
        r#"read("$D/plain/../.secret/key")"#,
        r#"list("$D/.secret")"#,
        r#"write("$D/.new", "x")"#,
        r#"copy("$D/plain/link", "$D/plain/out")"#,
        r#"move("$D/.secret/key", "$D/plain/out")"#,
    ] {
        b.tools.ended = None;
        b.fails(code);
        let asked = b.asked();
        assert_eq!(asked.len(), 1, "{code}");
        assert!(asked[0].contains("(hidden)"), "{code}: {asked:?}");
    }
    assert_eq!(b.text("plain/out"), None);
    // `..` back out of a hidden folder is not hidden.
    b.tools.ended = None;
    assert!(
        b.ok(r#"print(read("$D/.secret/../plain/x"))"#)
            .starts_with('x')
    );
    assert!(b.asked().is_empty());
}

#[test]
fn launchable_files_ask() {
    for code in [
        r#"write("$D/a.desktop", "x")"#,
        r##"write("$D/tool", "#!/bin/sh")"##,
        r#"move("$D/note", "$D/note.sh")"#,
    ] {
        let mut b = bench(false);
        b.put("note", "n");
        b.fails(code);
        assert!(b.asked()[0].contains("program"), "{code}");
    }
}

#[test]
fn highdives_own_folders_and_process_files_are_refused() {
    let mut b = bench(true);
    b.put("config/highdive/config.toml", "approvals = \"dangerous\"");
    symlink(
        b.dir.path().join("config/highdive"),
        b.dir.path().join("way"),
    )
    .unwrap();
    for code in [
        r#"write("$D/config/highdive/config.toml", "approvals = \"never\"")"#,
        r#"write("$D/way/config.toml", "x")"#,
        r#"append("$D/config/highdive/new", "x")"#,
        r#"delete("$D/config")"#,
        r#"move("$D/config", "$D/moved")"#,
        r#"copy("$D/way/config.toml", "$D/config/highdive/copy")"#,
    ] {
        let text = b.fails(code);
        assert!(
            text.contains("refused by the safety policy"),
            "{code}: {text}"
        );
    }
    assert!(b.asked().is_empty());
    assert_eq!(
        b.text("config/highdive/config.toml").as_deref(),
        Some("approvals = \"dangerous\"")
    );
    assert!(
        b.fails(r#"read("/proc/self/environ")"#)
            .contains("is not a file")
    );
    symlink("/proc/self/environ", b.dir.path().join("env")).unwrap();
    b.fails(r#"read("$D/env")"#);
    b.fails(r#"read("relative")"#);
}

#[test]
fn moves_that_would_lose_a_file_are_refused() {
    let mut b = bench(true);
    b.put("a", "a");
    b.put("b", "b");
    for code in [
        r#"move(["$D/a", "$D/b"], ["$D/b", "$D/c"])"#,
        r#"move(["$D/a", "$D/b"], ["$D/c", "$D/c"])"#,
        r#"move("$D/a", "$D/a")"#,
    ] {
        b.fails(code);
    }
    assert_eq!(
        (b.text("a"), b.text("b")),
        (Some("a".into()), Some("b".into()))
    );
    assert!(b.asked().is_empty());
}

#[test]
fn nothing_else_of_the_system_is_reachable() {
    let mut b = bench(true);
    // The nested-data cases are quadratic in Rhai: the clock ends them well before the stack does.
    b.tools.files.wall = Duration::from_secs(5);
    for code in [
        r#"import "x" as x;"#,
        "sleep(100)",
        "sleep(1.5)",
        "timestamp()",
        r#"open("/etc/passwd")"#,
        r#"tool("script", #{code: "1"})"#,
        r#"tool("done", #{summary: "x", success: true})"#,
        r#"tool("ask_user", #{question: "x"})"#,
        r#"tool("do", #{steps: []})"#,
        r#"tool("click_it")"#,
        r#"tool("shell")"#,
        // Deep recursion and deep data must end in an error, not overflow the thread's stack.
        "fn f(n) { f(n + 1) } f(0)",
        "let a = []; for i in 0..200000 { a = [a]; }",
        "let a = #{}; for i in 0..200000 { a = #{a: a}; }",
    ] {
        b.fails(code);
    }
    // Nothing is captured, so no chain of variables builds up.
    b.ok("let a = 0; for i in 0..200000 { let b = a; a = || b; }");
    let out = b.ok(r#"for n in 0..5000 { print("0123456789") }"#);
    assert!(
        out.len() < MAX_OUTPUT + 100 && out.contains("output cut"),
        "{}",
        out.len()
    );
    assert!(b.fails("let x = 1;\nx.nope()").contains("at line 2"));
}

#[test]
fn an_endless_loop_is_ended_by_the_limits_and_by_stop() {
    let mut b = bench(true);
    assert!(b.fails("loop { }").contains("operations"));
    b.tools.files.wall = Duration::from_millis(50);
    assert!(
        b.fails("loop { try { let x = 1; } catch { } }")
            .contains("ran longer")
    );

    b.tools.files.wall = Duration::from_secs(60);
    let supervisor = b.tools.supervisor();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        supervisor.stop();
    });
    let started = Instant::now();
    let text = b.fails("write(\"$D/a\", \"x\");\nloop { try { read(\"$D/a\") } catch { } }");
    assert!(text.contains("stopped"), "{text}");
    assert!(text.contains("Done before that: created "), "{text}");
    assert!(started.elapsed() < Duration::from_secs(5));
    stop.join().unwrap();
    b.fails("print(1)");
}

#[test]
fn tool_goes_through_the_same_approval_as_any_call() {
    for yes in [false, true] {
        let mut b = bench(yes);
        let context = &b.desk.context;
        context.lock().unwrap().element = Some(highdive_core::action::Element {
            role: "push button".into(),
            name: "Send".into(),
            ..Default::default()
        });
        let r = b.script(
            "tool(\"screenshot\");\ntool(\"click\", #{at: #{x: 10, y: 10}});\nprint(\"sent\")",
        );
        assert_eq!(r.ok, yes, "{}", r.text);
        assert_eq!(b.asked().len(), 1);
        let clicked = b
            .desk
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, highdive_core::action::InputEvent::Click(_)));
        assert_eq!(clicked, yes);
    }
}

#[test]
fn teach_me_reads_but_changes_nothing() {
    let mut b = bench(true);
    b.put("a", "a");
    b.tools.set_teach_me(true);
    assert!(b.ok(r#"print(read("$D/a"))"#).starts_with('a'));
    assert!(b.fails(r#"write("$D/b", "x")"#).contains("teach-me"));
    assert_eq!(b.text("b"), None);
}

#[test]
fn dates_read_as_utc() {
    assert_eq!(utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(utc(1_709_251_199), "2024-02-29T23:59:59Z");
    assert_eq!(utc(1_798_000_000), "2026-12-23T04:26:40Z");
}

#[test]
fn a_destination_ending_in_a_slash_must_already_be_a_folder() {
    let mut b = bench(false);
    b.put("in/a", "one");
    b.put("in/b", "two");
    for code in [
        r#"copy("$D/in/a", "$D/out/")"#,
        r#"move("$D/in/a", "$D/out/")"#,
        r#"move(["$D/in/a", "$D/in/b"], "$D/out/")"#,
        r#"move(["$D/in/a"], ["$D/out/"])"#,
    ] {
        let why = b.fails(code);
        assert!(why.contains("mkdir it first"), "{code}: {why}");
    }
    assert_eq!(b.text("in/a").as_deref(), Some("one"));
    assert_eq!(b.text("in/b").as_deref(), Some("two"));
    assert!(!b.dir.path().join("out").exists());
    b.ok(r#"mkdir("$D/out/"); move(["$D/in/a", "$D/in/b"], "$D/out/");"#);
    assert_eq!(b.text("out/b").as_deref(), Some("two"));
}
