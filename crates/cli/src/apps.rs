//! `highdive bench --apps`: the multi-app suite. Every task gets its own session: a throwaway HOME and XDG
//! folders, its own Xvfb display and its own D-Bus session, so nothing touches the user's desktop, files or
//! settings, and one task's apps cannot disturb the next. This process only sets sessions up and collects
//! their rows; the task itself runs in a child of the same program (`--one`). See docs/APP-SUITE.md.
use highdive_agent::{
    engine::keyed::{Key, Keyed},
    host::INSTRUCTIONS,
    suite::{
        Options, PlanDrive,
        apps::{AppTask, Reference, run_session, selected},
        report,
    },
};
use highdive_core::Thinking;
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

const USAGE: &str = "Usage: highdive bench --apps [--engine fake|codex|claude|compatible] [--model <id>] [--thinking low|medium|high] [--only <id>] [--repeat <n>] [--json <file>] [--strict] [--list]";

struct Args {
    engine: String,
    model: String,
    only: Option<String>,
    json: PathBuf,
    strict: bool,
    list: bool,
    thinking: Thinking,
    repeat: u32,
    /// Internal: run this one task in the session around this process, and write its row to the file.
    one: Option<(String, PathBuf)>,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let mut out = Args {
        engine: "fake".into(),
        model: String::new(),
        only: None,
        json: "target/bench-apps.json".into(),
        strict: false,
        list: false,
        thinking: Thinking::default(),
        repeat: 1,
        one: None,
    };
    let (mut id, mut result, mut thinking) = (None, None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let flag = flag.to_str().ok_or("option name must be UTF-8")?;
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag {
            "--engine" => out.engine = value()?.to_string_lossy().into_owned(),
            "--model" => out.model = value()?.to_string_lossy().into_owned(),
            "--only" => out.only = Some(value()?.to_string_lossy().into_owned()),
            "--json" => out.json = value()?.into(),
            "--one" => id = Some(value()?.to_string_lossy().into_owned()),
            "--result" => result = Some(PathBuf::from(value()?)),
            "--strict" => out.strict = true,
            "--list" => out.list = true,
            "--thinking" => {
                thinking = value()?.to_str().and_then(Thinking::named);
                if thinking.is_none() {
                    return Err("--thinking is low, medium or high".into());
                }
            }
            "--repeat" => {
                out.repeat = value()?
                    .to_str()
                    .and_then(|v| v.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("--repeat needs a count of 1 or more")?;
            }
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    out.one = id.zip(result);
    if !matches!(
        out.engine.as_str(),
        "fake" | "codex" | "claude" | "compatible"
    ) {
        return Err(format!(
            "--engine {:?} is not fake, codex, claude or compatible",
            out.engine
        ));
    }
    if out.one.is_none() && (out.engine == "compatible") == out.model.is_empty() {
        return Err("--engine compatible needs --model, and only it takes one".into());
    }
    if thinking.is_some() && out.engine == "fake" {
        return Err("--thinking is a real engine's thinking level: add --engine".into());
    }
    out.thinking = thinking.unwrap_or_default();
    Ok(out)
}

fn limit(engine: &str) -> Duration {
    Duration::from_secs(if engine == "fake" { 60 } else { 300 })
}

/// Refuses to run anywhere but the private X server of `session`.
fn one(engine: &str, thinking: Thinking, id: &str, result: &Path) -> ExitCode {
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
    // A desktop has its keyring open at login. Without this Chrome waits behind a "create a keyring" prompt
    // that no user would see. This HOME and bus are the session's own. An empty password would be asked for.
    if let Ok(mut keyring) = Command::new("gnome-keyring-daemon")
        .args(["--unlock", "--components=secrets"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = keyring.stdin.take() {
            let _ = stdin.write_all(b"x");
        }
        let _ = keyring.wait();
    }
    let options = Options {
        limit: limit(engine),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let row = runtime.block_on(async {
        match engine {
            "fake" => run_session(task, Reference::new(task), &options).await,
            "compatible" => match compatible(thinking) {
                Ok(drive) => run_session(task, drive, &options).await,
                Err(e) => {
                    eprintln!("highdive: {e}");
                    std::process::exit(2);
                }
            },
            _ => match highdive_core::plan_consent() {
                Ok(Some(plan)) => run_session(task, PlanDrive(plan, thinking), &options).await,
                _ => {
                    eprintln!("highdive: no plan in the session's config.toml");
                    std::process::exit(2);
                }
            },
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

/// The endpoint of the session's config.toml. Its key arrives on stdin, so neither the apps nor the
/// session folder ever hold it.
fn compatible(thinking: Thinking) -> std::io::Result<Keyed> {
    let consent = highdive_core::provider_consent()?
        .ok_or_else(|| std::io::Error::other("no compatible endpoint in the session"))?;
    let mut key = String::new();
    std::io::stdin().read_line(&mut key)?;
    let mut engine = Keyed::new(&consent, Key::new(key), INSTRUCTIONS)?;
    engine.set_thinking(thinking);
    Ok(engine)
}

/// The address of the user's own OpenAI-compatible server, also while another provider is chosen.
fn compatible_address() -> Result<String, String> {
    let settings: Value = highdive_core::settings_json()
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))?;
    let config = &settings["config"];
    let saved = config["saved_addresses"]["compatible"].as_str();
    saved
        .filter(|_| config["engine"] != "compatible")
        .or(config["base_url"].as_str())
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "set base_url in config.toml first".into())
}

fn compatible_config(model: &str) -> Result<String, String> {
    let url = compatible_address()?;
    Ok(format!(
        "engine = \"compatible\"\nbase_url = {url:?}\nmodel = {model:?}\n"
    ))
}

fn on_path(program: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

/// A plan's program keeps its login in a folder of its own, named by this variable; the session shares
/// that folder and nothing else of the user's.
fn login_folder(program: &str) -> Result<(&'static str, PathBuf), String> {
    let (var, usual) = match program {
        "codex" => ("CODEX_HOME", ".codex"),
        _ => ("CLAUDE_CONFIG_DIR", ".claude"),
    };
    env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(usual)))
        .filter(|p| p.is_dir())
        .map(|folder| (var, folder))
        .ok_or_else(|| format!("{program} has no login: sign in to it first"))
}

/// The engines of the suite that are a plan's program, by the name of that program.
fn plan(engine: &str) -> Option<&str> {
    Some(engine).filter(|e| matches!(*e, "codex" | "claude"))
}

/// `bwrap` options that put an empty folder over the user's home, except this program (read-only) and,
/// for a plan, its program's login folder (writable) and the tree its program is installed in (read-only).
fn hide_home(exe: &Path, program: Option<&str>) -> Result<Vec<OsString>, String> {
    let real = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
    let mut keep = vec![("--ro-bind", exe.to_path_buf())];
    if let Some(program) = program {
        keep.push(("--bind", login_folder(program)?.1));
    }
    if let Some(top) = program
        .and_then(on_path)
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

fn session(exe: &Path, task: &AppTask, args: &Args, key: Option<&Key>) -> Value {
    let (engine, thinking) = (args.engine.as_str(), args.thinking);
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
    // The user's default browser, which a new HOME forgets: another app may claim web links too.
    if let Ok(browser) = Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        && let Ok(id) = String::from_utf8(browser.stdout)
        && !id.trim().is_empty()
    {
        let id = id.trim();
        let _ = fs::write(
            home.join(".config/mimeapps.list"),
            format!(
                "[Default Applications]\nx-scheme-handler/http={id}\nx-scheme-handler/https={id}\ntext/html={id}\n"
            ),
        );
    }
    // A real engine could reach the user's own files by an absolute path, so their home is hidden from the
    // session; only what a plan's program needs from it stays.
    // Chrome's own sandbox cannot start inside bubblewrap, so browser tasks go without that cover and rely on
    // the home folder the request names.
    let hide = (engine != "fake" && !matches!(task.category, "web" | "real"))
        .then(|| hide_home(exe, plan(engine)));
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
    if let Some(program) = plan(engine) {
        let login = login_folder(program).and_then(|login| {
            let config = if program == "codex" {
                let path = on_path("codex")
                    .map(|p| format!("codex_path = {:?}\n", p.display().to_string()));
                format!("engine = \"codex\"\n{}", path.unwrap_or_default())
            } else {
                "engine = \"claude-code\"\n".into()
            };
            fs::write(home.join(".config/highdive/config.toml"), config)
                .map(|()| login)
                .map_err(|e| e.to_string())
        });
        match login {
            Ok((name, folder)) => command.arg(var(name, &folder)),
            Err(e) => return failed(task, e),
        };
    }
    if engine == "compatible" {
        let config = compatible_config(&args.model).and_then(|text| {
            fs::write(home.join(".config/highdive/config.toml"), text).map_err(|e| e.to_string())
        });
        if let Err(e) = config {
            return failed(task, e);
        }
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
        .args(
            (engine != "fake")
                .then_some(["--thinking", thinking.name()])
                .into_iter()
                .flatten(),
        )
        .stdin(key.map_or_else(Stdio::null, |_| Stdio::piped()))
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
        if let (Some(key), Some(mut stdin)) = (key, child.stdin.take()) {
            let _ = writeln!(stdin, "{}", key.reveal());
        }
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

/// A count as the reader wants it; unknown is "?", never zero.
fn short(n: f64) -> String {
    if n >= 10_000. {
        format!("{:.0}k", n / 1000.)
    } else {
        format!("{n:.0}")
    }
}

/// The columns of the report: heading, key in a row, and how a value reads.
type Column = (&'static str, &'static str, fn(f64) -> String);

const COLUMNS: [Column; 7] = [
    ("time", "seconds", |v| format!("{v:.1}s")),
    ("replies", "replies", |v| format!("{v:.0}")),
    ("actions/reply", "actions_per_reply", |v| format!("{v:.1}")),
    ("look-only", "look_only_replies", |v| format!("{v:.0}")),
    ("in", "input_tokens", short),
    ("cached", "cached_share", |v| format!("{:.0}%", v * 100.)),
    ("out", "output_tokens", short),
];

fn costs(row: &Value) -> String {
    let mut text = COLUMNS[1..]
        .iter()
        .map(|(heading, key, show)| {
            let value = row[key].as_f64().map_or("?".into(), show);
            format!("  {heading} {value}")
        })
        .collect::<String>();
    if let Some(n) = row["replies_without_usage"].as_u64().filter(|n| *n > 0)
        && row["input_tokens"].is_u64()
    {
        text.push_str(&format!("  ({n} replies without tokens)"));
    }
    text
}

/// The median and range of each column over one task's runs, over the runs that know the value.
fn summary(task: &str, runs: &[Value]) -> (String, Value) {
    let mut text = format!("{task:<24} {} runs", runs.len());
    let mut json = json!({"task": task, "runs": runs.len(),
        "passed": runs.iter().filter(|r| r["result"] == "pass").count()});
    for (heading, key, show) in COLUMNS {
        let mut values: Vec<f64> = runs.iter().filter_map(|r| r[key].as_f64()).collect();
        values.sort_by(f64::total_cmp);
        let (Some(&low), Some(&high)) = (values.first(), values.last()) else {
            text.push_str(&format!("  {heading} ?"));
            json[key] = Value::Null;
            continue;
        };
        let mid = values.len() / 2;
        let median = if values.len() % 2 == 1 {
            values[mid]
        } else {
            (values[mid - 1] + values[mid]) / 2.
        };
        text.push_str(&format!(
            "  {heading} {} ({}-{})",
            show(median),
            show(low),
            show(high)
        ));
        json[key] = json!({"median": median, "min": low, "max": high, "runs": values.len()});
    }
    (text, json)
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
        "{word} {:<24} {:<10} {:>6.1}s{}{why}{ended}",
        text("task"),
        text("category"),
        row["seconds"].as_f64().unwrap_or_default(),
        costs(row)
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
        return one(&parsed.engine, parsed.thinking, id, result);
    }
    if parsed.list {
        for t in selected(parsed.only.as_deref()) {
            println!("{:<24} {:<10} {}", t.id, t.category, t.request);
        }
        return ExitCode::SUCCESS;
    }
    let key = (parsed.engine == "compatible")
        .then(|| {
            let provider = highdive_core::providers::find("compatible")?;
            Key::read(provider, compatible_address().ok().as_deref())
        })
        .flatten();
    let exe = env::current_exe().expect("the path of this program");
    let (began, fake) = (Instant::now(), parsed.engine == "fake");
    println!("RESULT TASK                     CATEGORY   TIME");
    let (mut rows, mut tasks) = (vec![], vec![]);
    for task in selected(parsed.only.as_deref()) {
        // The fake engine never opens an app, so it needs none; a real one cannot run a task without its app.
        let missing = task.missing();
        let first = rows.len();
        for run in 1..=parsed.repeat {
            let mut row = if !fake && !missing.is_empty() {
                skipped(task, format!("not installed: {}", missing.join(", ")))
            } else {
                session(&exe, task, &parsed, key.as_ref())
            };
            row["run"] = json!(run);
            line(&row);
            let skip = row["result"] == "skipped";
            rows.push(row);
            if skip {
                break;
            }
        }
        if parsed.repeat > 1 {
            tasks.push(summary(task.id, &rows[first..]));
        }
    }
    if rows.is_empty() {
        eprintln!("highdive: no task has that id; see bench --apps --list");
    }
    if !tasks.is_empty() {
        println!("Median (range) per task:");
        tasks.iter().for_each(|(text, _)| println!("{text}"));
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
        "ran": ran, "pass_rate": rate, "wall_seconds": wall, "rows": rows,
        "model": parsed.model,
        "thinking": (!fake).then(|| parsed.thinking.name()),
        "tasks": tasks.into_iter().map(|(_, task)| task).collect::<Vec<_>>()});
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
    fn repeated_runs_show_the_median_and_range_and_unknown_stays_unknown() {
        let run = |seconds: f64, tokens: Value| json!({"result": "pass", "seconds": seconds, "input_tokens": tokens});
        let runs = [
            run(3., json!(100)),
            run(1., Value::Null),
            run(10., json!(300)),
        ];
        let (text, json) = summary("t", &runs);
        assert!(text.contains("time 3.0s (1.0s-10.0s)"), "{text}");
        assert!(
            text.contains("in 200 (100-300)") && text.contains("cached ?"),
            "{text}"
        );
        assert_eq!(json["input_tokens"]["runs"], 2);
        assert!(json["cached_share"].is_null());
    }

    #[test]
    fn thinking_needs_a_real_engine_and_repeat_is_at_least_one() {
        let args = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        let smart = parse(&args(&["--engine", "codex", "--thinking", "high"])).unwrap();
        assert_eq!(smart.thinking, Thinking::High);
        assert!(parse(&args(&["--thinking", "high"])).is_err());
        assert!(parse(&args(&["--repeat", "0"])).is_err());
    }

    #[test]
    fn engines_are_known_and_one_needs_both_halves() {
        let args = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(parse(&args(&[])).unwrap().engine, "fake");
        assert!(parse(&args(&["--engine", "openai"])).is_err());
        assert!(parse(&args(&["--engine", "compatible"])).is_err());
        assert!(parse(&args(&["--model", "m"])).is_err());
        assert!(parse(&args(&["--engine", "compatible", "--model", "m"])).is_ok());
        assert!(parse(&args(&["--one", "x"])).unwrap().one.is_none());
        assert!(
            parse(&args(&["--one", "x", "--result", "r"]))
                .unwrap()
                .one
                .is_some()
        );
    }
}
