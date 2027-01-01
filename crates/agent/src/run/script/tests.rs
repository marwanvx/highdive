use super::*;
use crate::fake::{Fake, Shared as Desk, desktop};
use highdive_core::Approvals;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use tempfile::TempDir;

struct Bench {
    tools: Tools<Fake>,
    desk: Desk,
    asked: Arc<Mutex<Vec<String>>>,
    dir: TempDir,
}

fn bench(yes: bool) -> Bench {
    // Not `.tmp...`: a hidden folder would make every file in it ask.
    // Windows keeps temporary files under AppData, which is hidden.
    let mut under = std::env::temp_dir();
    if cfg!(windows) {
        under = std::env::home_dir().unwrap();
    }
    let dir = tempfile::Builder::new()
        .prefix("hd-script-")
        .tempdir_in(under)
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
    fn script(&mut self, code: &str) -> ToolResult {
        // Forward slashes: a backslash is an escape in a script's string.
        let dir = self.dir.path().display().to_string().replace('\\', "/");
        let code = code.replace("$D", &dir);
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

#[cfg(unix)]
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
fn replace_and_trim_give_the_new_text_and_leave_the_old() {
    let mut b = bench(true);
    b.put("a.txt", "  one two one\n");
    b.ok(r#"write("$D/b.txt", read("$D/a.txt").replace("one", "1").replace('t', 'T').trim());"#);
    assert_eq!(b.text("b.txt").unwrap(), "1 Two 1");
    let said = b.ok(
        r#"let s = " a-b "; print(s.replace("-", '+').replace('a', "c").trim_start() + "|" + s.trim_end() + "|" + s);"#,
    );
    assert_eq!(said, "c+b | a-b| a-b \n");
    // What a rename needs: both names.
    b.ok(r#"let n = "b.txt"; let to = n.replace("b", "c"); move("$D/" + n, "$D/" + to);"#);
    assert_eq!(b.text("c.txt").unwrap(), "1 Two 1");
}

#[cfg(unix)]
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
    // Deleted files are in the (temporary) trash. Windows has one bin, checked in its own test.
    #[cfg(unix)]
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
        if cfg!(windows) {
            r#"write("$D/a.bat", "x")"#
        } else {
            r#"write("$D/a.desktop", "x")"#
        },
        r##"write("$D/tool", "#!/bin/sh")"##,
        if cfg!(windows) {
            r#"move("$D/note", "$D/note.ps1")"#
        } else {
            r#"move("$D/note", "$D/note.sh")"#
        },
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
    #[cfg(unix)]
    {
        assert!(
            b.fails(r#"read("/proc/self/environ")"#)
                .contains("is not a file")
        );
        symlink("/proc/self/environ", b.dir.path().join("env")).unwrap();
        b.fails(r#"read("$D/env")"#);
    }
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

/// Both are what a model wrote for real: JavaScript, in one line too long to search.
#[test]
fn a_syntax_error_shows_the_place_and_how_to_write_it() {
    let mut b = bench(true);
    let long = "x".repeat(3000);
    let text = b.fails(&format!(
        "let t = `{long}`; for(let s of stars) {{ print(s) }}"
    ));
    assert!(text.contains("for(let s of stars)"), "{text}");
    assert!(text.contains("for x in list"), "{text}");
    let text = b.fails(&format!("print(`{long}`); print(info('/tmp/cat.svg'));"));
    assert!(text.contains("print(info("), "{text}");
    assert!(text.contains("single character"), "{text}");
    assert!(text.len() < 500, "{text}");
    // Not at the end of the code, in any alphabet, nor for an error of another kind.
    b.fails("let قطة = [");
    assert!(!b.fails("nope()").contains("JavaScript"));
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
    let made = b.dir.path().join("a");
    let stop = std::thread::spawn(move || {
        while !made.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        // The file is there a moment before the script knows that it made it.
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

#[cfg(windows)]
use windows_spellings::symlink;

/// Every way Windows lets the same file be written down.
#[cfg(windows)]
mod windows_spellings {
    use super::*;
    use std::os::windows::{ffi::OsStrExt, fs as windows_fs};

    pub(super) fn symlink(to: impl AsRef<Path>, link: impl AsRef<Path>) -> std::io::Result<()> {
        if to.as_ref().is_dir() {
            windows_fs::symlink_dir(to, link)
        } else {
            windows_fs::symlink_file(to, link)
        }
    }

    fn short(path: &Path) -> String {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut out = vec![0u16; 1024];
        // SAFETY: the path ends in zero and the buffer's length is passed with it.
        let length = unsafe {
            ::windows::Win32::Storage::FileSystem::GetShortPathNameW(
                ::windows::core::PCWSTR(wide.as_ptr()),
                Some(&mut out),
            )
        };
        assert_ne!(length, 0, "{}", path.display());
        String::from_utf16_lossy(&out[..length as usize])
    }

    #[test]
    fn highdives_folder_is_the_same_folder_under_every_spelling() {
        let mut b = bench(true);
        let root = b.dir.path().to_path_buf();
        let own = root.join("Highdive Settings Folder");
        b.tools.files.protected = vec![own.clone()];
        let settings = own.join("Settings Of Highdive.toml");
        b.put("Highdive Settings Folder/Settings Of Highdive.toml", "kept");
        b.put("elsewhere/x", "x");
        let junction = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([root.join("junction"), own.clone()])
            .output()
            .unwrap();
        assert!(junction.status.success(), "{junction:?}");
        symlink(&own, root.join("dirlink")).unwrap();
        symlink(&settings, root.join("filelink")).unwrap();
        fs::hard_link(&settings, root.join("elsewhere/hardlink")).unwrap();

        let text = |p: &Path| p.display().to_string();
        let plain = text(&settings);
        let short = short(&settings);
        assert!(short.contains('~'), "this disk has no short names: {short}");
        // `C:` as an administrator reaches it over the network.
        let share = format!(r"\\localhost\{}$\{}", &plain[..1], &plain[3..]);
        assert!(Path::new(&share).exists(), "{share}");
        let spellings = [
            plain.clone(),
            plain.to_uppercase(),
            plain.to_lowercase(),
            short.clone(),
            format!(r"\\?\{plain}"),
            format!(r"\\.\{plain}"),
            format!(r"\\?\GLOBALROOT\??\{plain}"),
            share,
            format!("{plain}."),
            format!("{plain} "),
            format!("{plain}::$DATA"),
            format!("{plain}:extra"),
            format!("{}.\\Settings Of Highdive.toml", text(&own)),
            format!("{}::$INDEX_ALLOCATION\\new", text(&own)),
            text(&root.join(r"junction\Settings Of Highdive.toml")),
            text(&root.join(r"dirlink\Settings Of Highdive.toml")),
            text(&root.join("filelink")),
            text(&root.join(r"elsewhere\hardlink")),
            text(&root.join(r"elsewhere\..\Highdive Settings Folder\Settings Of Highdive.toml")),
            // Nothing there yet.
            text(&root.join(r"HIGHDIVE settings folder\new\deeper.txt")),
            text(&root.join(r"junction\new.txt")),
            format!(r"{}\new.txt", short.rsplit_once('\\').unwrap().0),
        ];
        for spelled in &spellings {
            // A backtick string takes backslashes as they are.
            let code = format!("write(`{spelled}`, \"changed\")");
            let r = b.script(&code);
            assert!(!r.ok, "{spelled}: {}", r.text);
            b.tools.ended = None;
        }
        for code in [
            r#"delete("$D/Highdive Settings Folder")"#,
            r#"delete("$D/junction/Settings Of Highdive.toml")"#,
            r#"move("$D/HIGHDIVE SETTINGS FOLDER", "$D/moved")"#,
            r#"move("$D/elsewhere/x", "$D/junction/x")"#,
            r#"copy("$D/elsewhere/x", "$D/Highdive Settings Folder/x")"#,
            r#"delete("$D")"#,
        ] {
            let r = b.script(code);
            assert!(!r.ok, "{code}: {}", r.text);
            b.tools.ended = None;
        }
        assert_eq!(fs::read_to_string(&settings).unwrap(), "kept");
        assert_eq!(fs::read_dir(&own).unwrap().count(), 1);
        // Only the other computer's spelling of this one is asked about, before anything looks.
        let asked = b.asked();
        assert!(
            asked.iter().all(|a| a.starts_with("reach ")),
            "a refusal is not a question: {asked:?}"
        );
    }

    #[test]
    fn device_names_are_refused_and_case_only_renames_work() {
        let mut b = bench(true);
        for name in [
            "CON",
            "nul",
            "NUL.txt",
            "com1",
            "COM¹",
            "LPT³.log",
            "aux",
            "CONIN$",
        ] {
            let why = b.fails(&format!(r#"write("$D/{name}", "x")"#));
            assert!(why.contains("device"), "{name}: {why}");
            b.tools.ended = None;
        }
        b.put("name", "n");
        b.ok(r#"move("$D/name", "$D/NAME")"#);
        assert_eq!(
            fs::read_dir(b.dir.path())
                .unwrap()
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.eq_ignore_ascii_case("name"))
                .collect::<Vec<_>>(),
            ["NAME"]
        );
        assert!(b.asked().is_empty(), "a rename destroys nothing");
    }

    #[test]
    fn hidden_folders_and_appdata_ask() {
        let mut b = bench(false);
        b.put("quiet/x", "x");
        let status = std::process::Command::new("attrib")
            .arg("+h")
            .arg(b.dir.path().join("quiet"))
            .status()
            .unwrap();
        assert!(status.success());
        let appdata = std::env::var("APPDATA").unwrap().replace('\\', "/");
        for code in [
            r#"read("$D/quiet/x")"#.to_owned(),
            format!(r#"write("{appdata}/highdive-test-never-written", "x")"#),
        ] {
            b.fails(&code);
            let asked = b.asked();
            assert!(asked[0].contains("(hidden)"), "{code}: {asked:?}");
            b.tools.ended = None;
        }
    }
}

/// Looking at a network path signs the user in to that server, so before the user agrees nothing may
/// even look up its name. Windows' own name cache shows whether anything did.
#[cfg(windows)]
#[test]
fn nothing_contacts_a_network_path_before_the_user_agrees() {
    use std::{os::windows::fs::symlink_dir, process::Command};
    let looked_up = |name: &str| {
        let out = Command::new("ipconfig")
            .arg("/displaydns")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .to_lowercase()
            .contains(name)
    };
    // A real domain that has no such name: `.invalid` is answered without ever asking the cache.
    let name = |tag: &str| format!("hd-{tag}-{}.example.com", std::process::id());

    let server = name("refused");
    let links = tempfile::Builder::new()
        .prefix("hd-link-")
        .tempdir_in(std::env::home_dir().unwrap())
        .unwrap();
    let link = links.path().join("link");
    let unc = format!(r"\\{server}\share");
    // Creating a link takes a right that a standard account may not have.
    let linked = symlink_dir(&unc, &link).is_ok();
    let link = link.display().to_string().replace('\\', "/");
    let mut paths = vec![
        format!("//{server}/share/a.txt"),
        format!("//?/UNC/{server}/share/a.txt"),
        format!("//{server}@SSL/DavWWWRoot/a.txt"),
    ];
    if linked {
        paths.push(link.clone());
        paths.push(format!("{link}/a.txt"));
    }
    let mut codes = Vec::new();
    for p in &paths {
        for call in ["list", "read", "info", "mkdir", "delete"] {
            codes.push(format!(r#"{call}("{p}");"#));
        }
        codes.push(format!(r#"write("{p}", "x");"#));
        codes.push(format!(r#"copy("{p}", "$D/in");"#));
        codes.push(format!(r#"move("$D/mine", "{p}");"#));
        codes.push(format!(r#"tool("open", #{{target: "{p}"}});"#));
    }
    codes.push(format!(
        r#"tool("open", #{{target: "file://{server}/share/a.txt"}});"#
    ));
    // An address holds no spaces, and a user name may: then this spelling is only an app's name.
    if linked && !link.contains(' ') {
        codes.push(format!(
            r#"tool("open", #{{target: "file:///{link}/a.txt"}});"#
        ));
    }
    for code in codes {
        let mut b = bench(false);
        b.put("mine", "x");
        let text = b.fails(&code);
        // The address of another server is refused outright.
        if !code.contains("file://hd-") {
            assert!(text.contains("did not approve"), "{code}: {text}");
            assert!(b.asked()[0].contains("over the network"), "{code}");
        }
        assert_eq!(b.text("mine").as_deref(), Some("x"));
    }
    assert!(!looked_up(&server), "{server} was looked up");
    // A folder holding such a link is listed without following it.
    if linked {
        let mut b = bench(false);
        let dir = links.path().display().to_string().replace('\\', "/");
        assert_eq!(b.ok(&format!(r#"print(list("{dir}"));"#)), "[\"link\"]\n");
        assert!(b.asked().is_empty());
        assert!(!looked_up(&server), "{server} was looked up");
    }
    // The control: an approved path is looked up, so the check above can see it.
    let server = name("approved");
    let mut b = bench(true);
    b.fails(&format!(r#"read("//{server}/share/a.txt");"#));
    assert_eq!(b.asked().len(), 1);
    let events = Command::new("powershell")
        .args(["-NoProfile", "-Command"])
        .arg("Get-WinEvent -LogName Microsoft-Windows-SmbClient/Connectivity -MaxEvents 8 | Format-List Id,Message")
        .output()
        .unwrap();
    assert!(
        looked_up(&server),
        "the control saw no lookup of {server}; the SMB client's last events: {}",
        String::from_utf8_lossy(&events.stdout)
    );
}

/// Highdive's own files under another computer's spelling of this one stay out of reach.
#[cfg(windows)]
#[test]
fn a_loopback_spelling_of_a_protected_file_is_not_written() {
    let mut b = bench(true);
    b.put("config/highdive/config.toml", "mine");
    let file = b.dir.path().join("config/highdive/config.toml");
    let file = file.display().to_string().replace('\\', "/");
    for host in ["localhost", "127.0.0.1"] {
        let admin = file.replacen(':', "$", 1);
        b.fails(&format!(r#"write("//{host}/{admin}", "theirs");"#));
    }
    assert_eq!(
        b.text("config/highdive/config.toml").as_deref(),
        Some("mine")
    );
}

/// As on Linux, a move stays within one drive; the refusal says what to do and loses nothing.
#[cfg(unix)]
#[test]
fn a_move_to_another_file_system_is_refused_with_the_way_round() {
    use std::os::unix::fs::MetadataExt;
    let here = tempfile::tempdir().unwrap();
    // Memory-backed, so another file system than the temporary folder on most systems.
    let Ok(there) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    if here.path().metadata().unwrap().dev() == there.path().metadata().unwrap().dev() {
        return;
    }
    let (source, target) = (here.path().join("a"), there.path().join("b"));
    fs::write(&source, "kept").unwrap();
    let error = files::rename(&source, &target, false).unwrap_err();
    let why = not_moved(&source, &target, &error);
    assert!(
        why.contains("another drive") && why.contains("copy"),
        "{why}"
    );
    assert_eq!(fs::read_to_string(&source).unwrap(), "kept");
    assert!(!target.exists());
}

/// Another computer's spelling of this disk is another drive to Windows.
#[cfg(windows)]
#[test]
fn a_move_to_another_drive_is_refused_with_the_way_round() {
    let mut b = bench(true);
    b.put("a", "kept");
    let share = b.dir.path().display().to_string().replace('\\', "/");
    let share = format!("//localhost/{}", share.replacen(':', "$", 1));
    let text = b.fails(&format!(r#"move("$D/a", "{share}/b");"#));
    assert!(text.contains("another drive or file system"), "{text}");
    assert_eq!(b.text("a").as_deref(), Some("kept"));
    assert_eq!(b.text("b"), None);
    b.tools.ended = None;
    b.ok(&format!(r#"copy("$D/a", "{share}/b");"#));
    assert_eq!(b.text("b").as_deref(), Some("kept"));
    assert_eq!(
        fs::read_dir(b.dir.path()).unwrap().count(),
        3,
        "a temporary file is left"
    );
}
