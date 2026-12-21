//! `highdive bench --apps`: the multi-app suite. Every task gets its own session: a throwaway HOME and XDG
//! folders, its own Xvfb display and its own D-Bus session, so nothing touches the user's desktop, files or
//! settings, and one task's apps cannot disturb the next. This process only sets sessions up and collects
//! their rows; the task itself runs in a child of the same program (`--one`). See docs/APP-SUITE.md.
use highdive_agent::suite::{
    CodexDrive, Options,
    apps::{AppTask, Reference, run_session, selected},
    report,
};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

const USAGE: &str = "Usage: highdive bench --apps [--engine fake|codex] [--only <text>] [--json <file>] [--strict] [--list]";

struct Args {
    engine: String,
    only: Option<String>,
    json: PathBuf,
    strict: bool,
    list: bool,
    /// Internal: run this one task in the session around this process, and write its row to the file.
    one: Option<(String, PathBuf)>,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let mut out = Args {
        engine: "fake".into(),
        only: None,
        json: "target/bench-apps.json".into(),
        strict: false,
        list: false,
        one: None,
    };
    let (mut id, mut result) = (None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let flag = flag.to_str().ok_or("option name must be UTF-8")?;
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag {
            "--engine" => out.engine = value()?.to_string_lossy().into_owned(),
            "--only" => out.only = Some(value()?.to_string_lossy().into_owned()),
            "--json" => out.json = value()?.into(),
            "--one" => id = Some(value()?.to_string_lossy().into_owned()),
            "--result" => result = Some(PathBuf::from(value()?)),
            "--strict" => out.strict = true,
            "--list" => out.list = true,
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    out.one = id.zip(result);
    if !matches!(out.engine.as_str(), "fake" | "codex") {
        return Err(format!("--engine {:?} is not fake or codex", out.engine));
    }
    Ok(out)
}

fn limit(engine: &str) -> Duration {
    Duration::from_secs(if engine == "fake" { 60 } else { 300 })
}

/// The task, inside its session. Refuses to run anywhere but the private X server of `run`.
fn one(engine: &str, id: &str, result: &Path) -> ExitCode {
    let Some(task) = selected(Some(id)).find(|t| t.id == id) else {
        eprintln!("highdive: no task {id}");
        return ExitCode::from(2);
    };
    if env::var("HIGHDIVE_BENCH_XVFB").as_deref() != Ok("1")
        || env::var_os("HIGHDIVE_BENCH_HOME").is_none()
        || env::var_os("WAYLAND_DISPLAY").is_some()
    {
        eprintln!("highdive: --one only runs inside a session made by bench --apps");
        return ExitCode::from(2);
    }
    let options = Options {
        only: None,
        limit: limit(engine),
        spend: None,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let row = runtime.block_on(async {
        if engine == "fake" {
            run_session(task, Reference::new(task), &options).await
        } else {
            run_session(task, CodexDrive, &options).await
        }
    });
    match fs::write(result, report(engine, &[row]).to_string()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("highdive: cannot write {}: {e}", result.display());
            ExitCode::FAILURE
        }
    }
}

fn on_path(program: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

/// Codex keeps its login in its own home; the session shares that folder and nothing else of the user's.
fn codex_home() -> Result<PathBuf, String> {
    let home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")))
        .filter(|p| p.is_dir());
    home.ok_or_else(|| "no Codex home: sign in with `codex login` first".into())
}

/// `bwrap` options that put an empty folder over the user's home, except Codex's login folder (writable)
/// and the tree its program is installed in and this program (read-only).
fn hide_home(exe: &Path) -> Result<Vec<OsString>, String> {
    let real = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
    let mut keep = vec![("--bind", codex_home()?), ("--ro-bind", exe.to_path_buf())];
    if let Some(top) = on_path("codex")
        .and_then(|c| c.strip_prefix(&real).ok().map(Path::to_path_buf))
        .and_then(|rel| rel.components().next().map(|c| real.join(c)))
    {
        keep.push(("--ro-bind", top));
    }
    let mut args: Vec<OsString> = ["--bind", "/", "/", "--dev-bind", "/dev", "/dev", "--tmpfs"]
        .map(Into::into)
        .into();
    args.push(real.into());
    for (how, path) in keep {
        args.extend([how.into(), path.clone().into(), path.into()]);
    }
    Ok(args)
}

fn failed(task: &AppTask, why: impl Into<String>) -> Value {
    json!({"task": task.id, "category": task.category, "lang": "en", "result": "fail",
        "detail": why.into(), "ended": "", "seconds": 0.0})
}

fn skipped(task: &AppTask, why: impl Into<String>) -> Value {
    json!({"task": task.id, "category": task.category, "lang": "en", "result": "skipped",
        "detail": why.into(), "ended": "", "seconds": 0.0})
}

/// Kill whatever a session left behind: every process that carries its marker in its environment.
fn reap(marker: &str) {
    let wanted = format!("HIGHDIVE_BENCH_HOME={marker}");
    let pids: Vec<String> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid = e.file_name().into_string().ok()?;
            let environ = fs::read(e.path().join("environ")).ok()?;
            environ
                .split(|b| *b == 0)
                .any(|v| v == wanted.as_bytes())
                .then_some(pid)
        })
        .collect();
    if !pids.is_empty() {
        let _ = Command::new("kill").arg("-KILL").args(&pids).status();
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// One task in a fresh session on its own Xvfb display; its row.
fn session(exe: &Path, task: &AppTask, engine: &str) -> Value {
    let base = match tempfile::Builder::new().prefix("hd-apps-").tempdir() {
        Ok(b) => b,
        Err(e) => return failed(task, format!("no session folder: {e}")),
    };
    let (home, run, result) = (
        base.path().join("home"),
        base.path().join("run"),
        base.path().join("row.json"),
    );
    let prepared = fs::create_dir_all(home.join(".config/highdive"))
        .and_then(|()| fs::create_dir_all(&run))
        .and_then(|()| {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&run, fs::Permissions::from_mode(0o700))
        });
    if let Err(e) = prepared {
        return failed(task, format!("cannot prepare the session: {e}"));
    }
    // A real engine could reach the owner's own files by an absolute path, so their home is hidden from the
    // session; only what Codex itself needs from it stays.
    // Chrome's own sandbox cannot start inside bubblewrap, so browser tasks go without that cover and rely on
    // the home folder the request names.
    let hide = (engine != "fake" && task.category != "web").then(|| hide_home(exe));
    let mut command = Command::new(if hide.is_some() { "bwrap" } else { "xvfb-run" });
    match hide {
        Some(Ok(args)) => drop(command.args(args).arg("xvfb-run")),
        Some(Err(e)) => return failed(task, e),
        None => {}
    }
    command
        .args(["-a", "-s", "-noreset -screen 0 1280x720x24", "env"])
        // What would reach the user's desktop, session, keyring or agents.
        .args([
            "-u",
            "WAYLAND_DISPLAY",
            "-u",
            "SESSION_MANAGER",
            "-u",
            "GNOME_KEYRING_CONTROL",
        ])
        .args([
            "-u",
            "SSH_AUTH_SOCK",
            "-u",
            "XDG_DATA_DIRS",
            "-u",
            "XDG_CONFIG_DIRS",
        ]);
    let var = |name: &str, value: &Path| format!("{name}={}", value.display());
    command
        .args([
            var("HOME", &home),
            var("XDG_CONFIG_HOME", &home.join(".config")),
            var("XDG_DATA_HOME", &home.join(".local/share")),
            var("XDG_CACHE_HOME", &home.join(".cache")),
            var("XDG_STATE_HOME", &home.join(".local/state")),
            var("XDG_RUNTIME_DIR", &run),
            var("HIGHDIVE_BENCH_HOME", base.path()),
        ])
        // A GNOME app opens its own dialogs, as on a desktop with no portal; settings live in a key file.
        .args([
            "XDG_SESSION_TYPE=x11",
            "GDK_BACKEND=x11",
            "QT_QPA_PLATFORM=xcb",
        ])
        .args([
            "GTK_USE_PORTAL=0",
            "GDK_DEBUG=no-portals",
            "GSETTINGS_BACKEND=keyfile",
        ])
        .arg("HIGHDIVE_BENCH_XVFB=1");
    if engine == "codex" {
        let codex = codex_home().and_then(|home| {
            let path =
                on_path("codex").map(|p| format!("codex_path = {:?}\n", p.display().to_string()));
            let config = format!(
                "engine = \"codex\"\ncodex_consent = true\n{}",
                path.unwrap_or_default()
            );
            fs::write(
                base.path().join("home/.config/highdive/config.toml"),
                config,
            )
            .map(|()| home)
            .map_err(|e| e.to_string())
        });
        match codex {
            Ok(codex) => command.arg(var("CODEX_HOME", &codex)),
            Err(e) => return failed(task, e),
        };
    }
    // The bus starts after the environment is set: services it activates (apps are often D-Bus activated)
    // inherit it, not the user's own HOME, Wayland display or runtime folder.
    command
        .args(["dbus-run-session", "--"])
        .arg(exe)
        .args([
            "bench", "--apps", "--one", task.id, "--engine", engine, "--result",
        ])
        .arg(&result)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // HIGHDIVE_BENCH_TRACE=1 shows every call; the apps' own messages stay quiet otherwise.
    if env::var_os("HIGHDIVE_BENCH_TRACE").is_none() {
        command.stderr(Stdio::null());
    }
    let row = (|| {
        use std::os::unix::process::CommandExt;
        let mut child = command.process_group(0).spawn().map_err(|e| {
            format!(
                "cannot start the session ({e}); install xvfb, xauth, x11-xkb-utils and bubblewrap"
            )
        })?;
        let until = Instant::now() + limit(engine) + Duration::from_secs(180);
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status.to_string();
            }
            if Instant::now() > until {
                let _ = Command::new("kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .status();
                let _ = child.wait();
                break "timed out".into();
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let text = fs::read_to_string(&result)
            .map_err(|_| format!("the session ended without a result ({status})"))?;
        serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["rows"].get(0).cloned())
            .ok_or_else(|| "the session left no readable result".to_owned())
    })()
    .unwrap_or_else(|why| failed(task, why));
    reap(&base.path().display().to_string());
    row
}

fn line(row: &Value) {
    let text = |k: &str| row[k].as_str().unwrap_or_default().to_owned();
    let word = match row["result"].as_str() {
        Some("pass") => "PASS",
        Some("skipped") => "SKIP",
        _ => "FAIL",
    };
    let why = match text("detail") {
        d if d.is_empty() => String::new(),
        d => format!("  {d}"),
    };
    let ended = match (word, text("ended")) {
        ("FAIL", e) if !e.is_empty() => format!("; {e}"),
        _ => String::new(),
    };
    println!(
        "{word} {:<24} {:<10} {:>6.1}s{why}{ended}",
        text("task"),
        text("category"),
        row["seconds"].as_f64().unwrap_or_default()
    );
}

pub fn run_apps(args: &[OsString]) -> ExitCode {
    let parsed = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("highdive: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if let Some((id, result)) = &parsed.one {
        return one(&parsed.engine, id, result);
    }
    if parsed.list {
        for t in selected(parsed.only.as_deref()) {
            println!("{:<24} {:<10} {}", t.id, t.category, t.request);
        }
        return ExitCode::SUCCESS;
    }
    let exe = env::current_exe().expect("the path of this program");
    let (began, fake) = (Instant::now(), parsed.engine == "fake");
    println!("RESULT TASK                     CATEGORY   TIME");
    let mut rows = vec![];
    for task in selected(parsed.only.as_deref()) {
        // The fake engine never opens an app, so it needs none; a real one cannot run a task without its app.
        let missing = task.missing();
        let row = if !fake && !missing.is_empty() {
            skipped(task, format!("not installed: {}", missing.join(", ")))
        } else {
            session(&exe, task, &parsed.engine)
        };
        line(&row);
        rows.push(row);
    }
    let count = |what: &str| rows.iter().filter(|r| r["result"] == what).count();
    let (passed, failed, skipped) = (count("pass"), count("fail"), count("skipped"));
    let ran = passed + failed;
    let rate = (ran > 0).then(|| passed as f64 / ran as f64);
    let wall = began.elapsed().as_secs_f64();
    println!(
        "{passed} of {ran} passed ({}), {skipped} skipped, {wall:.0} s in all",
        rate.map_or("no task ran".into(), |r| format!("{:.0}%", r * 100.))
    );
    let summary = json!({"engine": parsed.engine, "passed": passed, "failed": failed, "skipped": skipped,
        "ran": ran, "pass_rate": rate, "wall_seconds": wall, "rows": rows});
    if let Some(dir) = parsed.json.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(e) = fs::write(&parsed.json, summary.to_string()) {
        eprintln!("highdive: cannot write {}: {e}", parsed.json.display());
        return ExitCode::FAILURE;
    }
    println!("{}", parsed.json.display());
    // Only the fake engine has a right answer for every task; a real engine's misses are the data.
    if rows.is_empty() || fake && (failed > 0 || (parsed.strict && skipped > 0)) {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_are_fake_or_codex_and_one_needs_both_halves() {
        let args = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(parse(&args(&[])).unwrap().engine, "fake");
        assert!(parse(&args(&["--engine", "openai"])).is_err());
        assert!(parse(&args(&["--one", "x"])).unwrap().one.is_none());
        assert!(
            parse(&args(&["--one", "x", "--result", "r"]))
                .unwrap()
                .one
                .is_some()
        );
    }
}
