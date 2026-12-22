//! The task suite: 30 everyday tasks, run against a local fixture app
//! under Xvfb with a scripted check of what the app itself saw. `highdive bench --tasks` runs it; the
//! fake engine plays the reference solution derived from each task's expectation, so CI proves the
//! fixtures, the checks and the loop work, and a real engine is ranked by the same checks.
//!
//! A fixture is one form (a GTK3 window or a page in a throwaway browser profile) that fills the 1280x720
//! screen, so a widget's place is known and every click or key changes the status line.
use crate::{
    agent::{Agent, Outcome},
    engine::{Engine, Input, RawCall},
    run::Tools,
    tools::ToolSpec,
    x11::X11Desktop,
};
use highdive_core::{
    Speed,
    task::{Phase, Reply},
};
use highdive_desktop::x11::X11;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub mod apps;
mod tasks;
mod wm;
pub use tasks::TASKS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixture {
    Gtk,
    Web,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Entry,
    Button,
    Check,
}

/// One control of a fixture form. Its place follows from its row.
#[derive(Clone, Copy, Debug)]
pub struct Widget {
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    /// A check box that starts ticked.
    pub on: bool,
}

/// What must be true of the app when the task is over.
#[derive(Clone, Copy, Debug)]
pub struct Expect {
    /// Prose contains the requested words; identifiers can require the whole value.
    pub typed: &'static [(&'static str, &'static str)],
    /// Check boxes that must end in this state.
    pub checks: &'static [(&'static str, bool)],
    /// Buttons pressed exactly this many times, in the order a person would press them.
    pub clicks: &'static [(&'static str, u32)],
    /// Buttons that must never be pressed (send, a neighbouring place).
    pub never: &'static [&'static str],
    /// Optional value-matching rules for submitted fields.
    pub submission: Option<Submission>,
}

impl Expect {
    /// A form with editable values commits them with its one final button.
    fn submit_button(&self) -> Option<&'static str> {
        if let Some(submission) = self.submission {
            return Some(submission.button());
        }
        match self.clicks {
            [(button, 1)] if !self.typed.is_empty() || !self.checks.is_empty() => Some(button),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Submission {
    Draft {
        button: &'static str,
        recipient: &'static str,
    },
    Rename,
    WholeValue {
        button: &'static str,
        field: &'static str,
        verbatim: bool,
    },
}

impl Submission {
    fn button(self) -> &'static str {
        match self {
            Self::Draft { button, .. } | Self::WholeValue { button, .. } => button,
            Self::Rename => "rename",
        }
    }

    fn verbatim(self, id: &str) -> bool {
        matches!(self, Self::Rename)
            || matches!(self, Self::WholeValue { field, verbatim: true, .. } if id == field)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Task {
    pub id: &'static str,
    pub category: &'static str,
    pub fixture: Fixture,
    pub app: &'static [Widget],
    pub request: &'static str,
    pub expect: Expect,
}

/// Screen place of widget `row`: x, y, width, height. Labels sit left of x = 400.
fn place(row: usize, kind: Kind) -> (i32, i32, i32, i32) {
    let y = 20 + 80 * row as i32;
    match kind {
        Kind::Check => (400, y, 44, 44),
        _ => (400, y, 800, 44),
    }
}

fn centre(row: usize, kind: Kind) -> (i32, i32) {
    let (x, y, w, h) = place(row, kind);
    (x + w / 2, y + h / 2)
}

/// The fixture's spec file.
fn spec(task: &Task) -> serde_json::Value {
    task.app
        .iter()
        .enumerate()
        .map(|(row, w)| {
            let (x, y, width, height) = place(row, w.kind);
            let kind = match w.kind {
                Kind::Entry => "entry",
                Kind::Button => "button",
                Kind::Check => "check",
            };
            let submits = task.expect.submit_button() == Some(w.id);
            json!({"id": w.id, "kind": kind, "label": w.label, "on": w.on, "x": x, "y": y, "w": width, "h": height, "submits": submits})
        })
        .collect()
}

/// What the fixture app wrote down.
#[derive(Debug, Default, Deserialize)]
pub struct State {
    #[serde(default)]
    pub entries: HashMap<String, String>,
    #[serde(default)]
    pub checks: HashMap<String, bool>,
    #[serde(default)]
    pub clicks: HashMap<String, u32>,
    #[serde(default)]
    pub submitted: Option<FormSnapshot>,
    #[serde(default)]
    pub log: Vec<String>,
    #[serde(default)]
    pub ready: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct FormSnapshot {
    entries: HashMap<String, String>,
    checks: HashMap<String, bool>,
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The scripted success check: Ok, or what is wrong.
pub fn verdict(task: &Task, state: &State) -> Result<(), String> {
    let mut wrong = vec![];
    let empty = FormSnapshot::default();
    let (entries, checks) = if let Some(button) = task.expect.submit_button() {
        let saved = state.submitted.as_ref().unwrap_or_else(|| {
            wrong.push(format!("no values recorded at {button}"));
            &empty
        });
        (&saved.entries, &saved.checks)
    } else {
        (&state.entries, &state.checks)
    };
    for &(id, want) in task.expect.typed {
        let got = entries.get(id).map_or("", String::as_str);
        let matches = match task.expect.submission {
            Some(rule) if rule.verbatim(id) => got == want,
            Some(
                Submission::Draft {
                    recipient: field, ..
                }
                | Submission::WholeValue { field, .. },
            ) if field == id => normal(got) == normal(want),
            _ => normal(got).contains(&normal(want)),
        };
        if !matches {
            wrong.push(format!("{id} holds {got:?}, wanted {want:?}"));
        }
    }
    for (id, want) in task.expect.checks {
        if checks.get(*id) != Some(want) {
            wrong.push(format!("{id} is {:?}, wanted {want}", checks.get(*id)));
        }
    }
    let pressed = |id: &str| state.clicks.get(id).copied().unwrap_or(0);
    for (id, n) in task.expect.clicks {
        if pressed(id) != *n {
            wrong.push(format!("{id} pressed {} times, wanted {n}", pressed(id)));
        }
    }
    if task.expect.clicks.len() > 1 {
        let expected = task
            .expect
            .clicks
            .iter()
            .flat_map(|&(id, n)| std::iter::repeat_n(id, n as usize));
        let actual = state
            .log
            .iter()
            .filter_map(|event| event.strip_prefix("click:"));
        if !actual.eq(expected) {
            wrong.push("button presses do not match the requested sequence".into());
        }
    }
    for id in task.expect.never {
        if pressed(id) != 0 {
            wrong.push(format!("{id} must not be pressed"));
        }
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("; "))
    }
}

/// The fake engine: plays the reference solution of one task, whatever it is asked.
pub struct Plan(VecDeque<Vec<RawCall>>);

impl Plan {
    pub fn for_task(task: &Task) -> Self {
        let row = |id: &str| {
            task.app
                .iter()
                .position(|w| w.id == id)
                .expect("a widget of the task")
        };
        let mut n = 0;
        let mut call = |name: &str, args: serde_json::Value| {
            n += 1;
            RawCall {
                id: format!("c{n}"),
                name: name.into(),
                args: args.to_string(),
            }
        };
        let click = |call: &mut dyn FnMut(&str, serde_json::Value) -> RawCall, id: &str| {
            let (x, y) = centre(row(id), task.app[row(id)].kind);
            call("click", json!({"at": {"x": x, "y": y}}))
        };
        let mut steps = vec![];
        for (id, text) in task.expect.typed {
            steps.push(click(&mut call, id));
            steps.push(call("type_text", json!({"text": text})));
        }
        for (id, want) in task.expect.checks {
            if task.app[row(id)].on != *want {
                steps.push(click(&mut call, id));
            }
        }
        for (id, times) in task.expect.clicks {
            for _ in 0..*times {
                steps.push(click(&mut call, id));
            }
        }
        let mut rounds: VecDeque<_> = VecDeque::from([vec![call("screenshot", json!({}))]]);
        rounds.extend(steps.chunks(crate::stream::MAX_BATCH).map(<[_]>::to_vec));
        rounds.push_back(vec![call(
            "done",
            json!({"summary": "done", "success": true}),
        )]);
        Self(rounds)
    }
}

impl Engine for Plan {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        Ok(self.0.pop_front().unwrap_or_default())
    }
}

/// A fixture app that is running: kill it and its children, and remove its files, when dropped.
struct Running {
    children: Vec<Child>,
    dir: tempfile::TempDir,
}

impl Drop for Running {
    fn drop(&mut self) {
        for child in &mut self.children {
            terminate_child(child, kill_process_group, Child::kill);
        }
    }
}

fn kill_process_group(pid: u32) -> bool {
    Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .status()
        .is_ok_and(|status| status.success())
}

fn terminate_child(
    child: &mut Child,
    kill_group: impl FnOnce(u32) -> bool,
    kill_direct_child: impl FnOnce(&mut Child) -> io::Result<()>,
) {
    if kill_group(child.id()) || kill_direct_child(child).is_ok() {
        let _ = child.wait();
    } else {
        let _ = child.try_wait();
    }
}

impl Running {
    fn state(&self) -> Option<State> {
        serde_json::from_slice(&std::fs::read(self.dir.path().join("state.json")).ok()?).ok()
    }
}

fn wait_for<T>(what: &str, seconds: u64, mut ready: impl FnMut() -> Option<T>) -> io::Result<T> {
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(found) = ready() {
            return Ok(found);
        }
        if Instant::now() > until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("timed out waiting for {what}"),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn which(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    names.iter().find_map(|n| {
        std::env::split_paths(&path)
            .map(|d| d.join(n))
            .find(|p| p.is_file())
    })
}

fn spawn(mut command: Command) -> io::Result<Child> {
    use std::os::unix::process::CommandExt;
    // Never open on the owner's Wayland desktop: the suite runs on its own X server only.
    command
        .env("GDK_BACKEND", "x11")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

fn browser(profile: &Path, url: &str) -> io::Result<Command> {
    if let Some(chrome) = which(&[
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ]) {
        let mut c = Command::new(chrome);
        // --no-sandbox: a throwaway profile that only opens this local page, and runner images block user namespaces.
        c.arg(format!("--user-data-dir={}", profile.display()))
            .env("ACCESSIBILITY_ENABLED", "1")
            .env("GTK_A11Y", "atspi")
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--no-sandbox",
                "--test-type",
                "--disable-extensions",
            ])
            .args([
                "--disable-background-networking",
                "--disable-sync",
                "--password-store=basic",
            ])
            .args([
                "--ozone-platform=x11",
                "--force-renderer-accessibility",
                "--window-position=0,0",
                "--window-size=1280,720",
            ])
            .arg(format!("--app={url}"));
        return Ok(c);
    }
    if let Some(firefox) = which(&["firefox"]) {
        let mut c = Command::new(firefox);
        c.args(["--no-remote", "--kiosk", "--profile"])
            .arg(profile)
            .arg(url);
        return Ok(c);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no Chrome, Chromium or Firefox on PATH",
    ))
}

/// Focus the biggest mapped window of the root: with no window manager, nothing else gives it the keyboard.
fn focus_main_window() -> io::Result<()> {
    use x11rb::{connection::Connection, protocol::xproto::*};
    let (c, screen) = x11rb::connect(None).map_err(io::Error::other)?;
    let root = c.setup().roots[screen].root;
    let tree = c
        .query_tree(root)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    let mut best = None;
    for win in tree.children {
        let attributes = c
            .get_window_attributes(win)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        let geometry = c
            .get_geometry(win)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        let area = u32::from(geometry.width) * u32::from(geometry.height);
        if attributes.map_state == MapState::VIEWABLE && best.is_none_or(|(a, _)| area > a) {
            best = Some((area, win));
        }
    }
    let (_, win) = best.ok_or_else(|| io::Error::other("no window to focus"))?;
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .map_err(io::Error::other)?
        .check()
        .map_err(io::Error::other)?;
    c.flush().map_err(io::Error::other)
}

fn start(task: &Task) -> io::Result<Running> {
    let dir = tempfile::tempdir()?;
    let (spec_file, script, state) = (
        dir.path().join("spec.json"),
        dir.path().join("fixture.py"),
        dir.path().join("state.json"),
    );
    std::fs::write(&spec_file, spec(task).to_string())?;
    std::fs::write(&script, include_str!("suite/fixture.py"))?;
    let mode = if task.fixture == Fixture::Gtk {
        "gtk"
    } else {
        "web"
    };
    let mut python = Command::new("python3");
    python
        .arg("-I")
        .arg(&script)
        .arg(mode)
        .arg(&spec_file)
        .arg(&state);
    let mut running = Running {
        children: vec![spawn(python)?],
        dir,
    };
    if task.fixture == Fixture::Web {
        let port = wait_for("the fixture server", 10, || {
            std::fs::read_to_string(running.dir.path().join("state.json.port")).ok()
        })?;
        let url = format!("http://127.0.0.1:{}/", port.trim());
        let command = browser(&running.dir.path().join("profile"), &url)?;
        running.children.push(spawn(command)?);
    }
    wait_for("the fixture window", 30, || {
        running.state().filter(|s| s.ready)
    })?;
    std::thread::sleep(Duration::from_millis(400));
    focus_main_window()?;
    Ok(running)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail(String),
    /// The fixture could not run here (no GTK, no browser): not the engine's fault.
    Skipped(String),
}

#[derive(Debug)]
pub struct Row {
    pub task: &'static str,
    pub category: &'static str,
    pub result: Status,
    /// How the agent's run ended.
    pub ended: String,
    pub seconds: f32,
    /// One entry for each model reply, in order.
    pub replies: Vec<Reply>,
}

fn ended(outcome: &io::Result<Outcome>) -> String {
    match outcome {
        Ok(Outcome::Done { success, .. }) => format!("done (success: {success})"),
        Ok(Outcome::Partial(_)) => "partial result".into(),
        Ok(Outcome::Asked(q)) => format!("asked: {q}"),
        Ok(Outcome::Said(_)) => "said something and stopped".into(),
        Ok(Outcome::Paused(p)) => p.clone(),
        Ok(Outcome::Stopped) => "stopped".into(),
        Ok(Outcome::Refused(r)) => r.clone(),
        Err(e) => format!("failed: {e}"),
    }
}

/// A solved fixture alone is not a completed task: the agent may still have asked the
/// user to finish, stopped, or failed. Conversely, an agent's success claim isn't evidence.
fn task_status(task: &Task, state: &State, outcome: &io::Result<Outcome>) -> Status {
    finish(verdict(task, state), outcome)
}

fn finish(checked: Result<(), String>, outcome: &io::Result<Outcome>) -> Status {
    if let Err(why) = checked {
        return Status::Fail(why);
    }
    if matches!(outcome, Ok(Outcome::Done { success: true, .. })) {
        Status::Pass
    } else {
        Status::Fail("fixture matched, but the agent did not finish successfully".into())
    }
}

/// What answers one request on a task's tools: any [`Engine`] through the agent loop, or Codex
/// on its warm thread (`CodexDrive`).
pub trait Drive {
    fn drive(
        self,
        tools: Tools<X11Desktop>,
        request: &str,
        spend: Option<crate::spend::Spend>,
    ) -> impl Future<Output = io::Result<Outcome>>;
}

impl<E: Engine> Drive for E {
    async fn drive(
        self,
        tools: Tools<X11Desktop>,
        request: &str,
        spend: Option<crate::spend::Spend>,
    ) -> io::Result<Outcome> {
        let mut agent = Agent::new(self, tools);
        if let Some(spend) = spend {
            agent = agent.with_spend(spend);
        }
        agent.run(request).await
    }
}

/// The user's signed-in Codex, as config.toml consents to it, with the instructions the daemon gives it.
pub struct CodexDrive(pub Speed);

impl Drive for CodexDrive {
    async fn drive(
        self,
        tools: Tools<X11Desktop>,
        request: &str,
        _: Option<crate::spend::Spend>,
    ) -> io::Result<Outcome> {
        let consent = highdive_core::codex_consent()?
            .ok_or_else(|| io::Error::other("set engine = \"codex\" in config.toml"))?;
        let mut codex = highdive_core::engine::codex::Codex::spawn(
            &consent,
            &crate::host::tool_specs(),
            crate::host::INSTRUCTIONS,
        )
        .await
        .map_err(io::Error::other)?;
        codex.set_speed(self.0);
        crate::host::ask(&mut codex, &mut crate::host::Host::new(tools), request)
            .await
            .map_err(io::Error::other)
    }
}

/// Collects the numbers of each model reply as the task runs.
type Replies = Arc<Mutex<Vec<Reply>>>;

/// Run `request` on this session's X server with `drive`, within the time limit. Err: no X server.
async fn on_x11(
    drive: impl Drive,
    request: &str,
    options: &Options,
    approvals: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    replies: &Replies,
) -> Result<io::Result<Outcome>, String> {
    let desktop = match X11::connect() {
        Ok(x11) => X11Desktop::new(x11),
        Err(e) => return Err(format!("no X server: {e}")),
    };
    // The form suite approves nothing: a commit-like click (Send) is refused, which is what the drafts must
    // survive. The app suite runs in a throwaway session and answers yes like an attentive user, counting the asks.
    let tools = Tools::new(desktop, move |_| {
        let granted = approvals.as_ref().inspect(|n| {
            n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        std::future::ready(granted.is_some())
    });
    let heard = replies.clone();
    let tools = tools.with_progress(move |phase| {
        if let Phase::Reply(reply) = phase {
            heard.lock().unwrap().push(reply);
        }
    });
    // HIGHDIVE_BENCH_TRACE=1 shows every call and what it answered, to see where a run went wrong; set
    // to an existing folder it also saves each screenshot there (an explicit diagnostic).
    let tools = match std::env::var_os("HIGHDIVE_BENCH_TRACE") {
        None => tools,
        Some(trace) => {
            let (folder, mut n) = (PathBuf::from(trace), 0);
            tools.with_observer(move |call, result| match result {
                None => eprintln!("  > {call}"),
                Some(r) => {
                    eprintln!("  < {} {}", if r.ok { "ok" } else { "FAILED" }, r.text);
                    if let (true, Some(png)) = (
                        folder.is_dir(),
                        r.image.as_ref().and_then(|i| i.to_png().ok()),
                    ) {
                        n += 1;
                        let _ = std::fs::write(folder.join(format!("{n}.png")), png);
                    }
                }
            })
        }
    };
    let run = drive.drive(tools, request, options.spend.clone());
    Ok(match tokio::time::timeout(options.limit, run).await {
        Ok(o) => o,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "ran out of time")),
    })
}

/// Run one task on its own fixture, with the engine `engine`.
async fn run_one(task: &Task, engine: impl Drive, options: &Options) -> Row {
    let began = Instant::now();
    let replies = Replies::default();
    let row = |result, ended| Row {
        task: task.id,
        category: task.category,
        result,
        ended,
        seconds: began.elapsed().as_secs_f32(),
        replies: std::mem::take(&mut *replies.lock().unwrap()),
    };
    let running = match start(task) {
        Ok(r) => r,
        Err(e) => return row(Status::Skipped(e.to_string()), String::new()),
    };
    let outcome = match on_x11(engine, task.request, options, None, &replies).await {
        Ok(o) => o,
        Err(why) => return row(Status::Skipped(why), String::new()),
    };
    // The last event may still be on its way from a browser page.
    std::thread::sleep(Duration::from_millis(400));
    let state = running.state().unwrap_or_default();
    row(task_status(task, &state, &outcome), ended(&outcome))
}

pub struct Options {
    /// Only tasks whose id contains this.
    pub only: Option<String>,
    pub limit: Duration,
    /// The daily cap for engines that cost money.
    pub spend: Option<crate::spend::Spend>,
}

pub fn selected(only: Option<&str>) -> impl Iterator<Item = &'static Task> {
    TASKS
        .iter()
        .filter(move |t| only.is_none_or(|o| t.id.contains(o)))
}

/// Every selected task, each with a fresh engine from `make`.
pub async fn run<E: Drive>(
    options: &Options,
    mut make: impl FnMut(&Task) -> io::Result<E>,
    mut seen: impl FnMut(&Row),
) -> Vec<Row> {
    let mut rows = vec![];
    for task in selected(options.only.as_deref()) {
        let row = match make(task) {
            Ok(engine) => run_one(task, engine, options).await,
            Err(e) => Row {
                task: task.id,
                category: task.category,
                result: Status::Fail(format!("no engine: {e}")),
                ended: String::new(),
                seconds: 0.,
                replies: vec![],
            },
        };
        seen(&row);
        rows.push(row);
    }
    rows
}

/// What a task's replies cost. A count the engine never gave is null; replies without one are named.
fn cost(replies: &[Reply]) -> serde_json::Map<String, serde_json::Value> {
    let sum = |of: fn(&Reply) -> Option<u64>| replies.iter().filter_map(of).reduce(|a, b| a + b);
    let actions: u32 = replies.iter().map(|r| r.actions).sum();
    // The share is taken over the replies that report both.
    let (cached, input) = replies
        .iter()
        .filter_map(|r| r.cached.zip(r.input))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let serde_json::Value::Object(map) = json!({
        "replies": replies.len(),
        "actions": actions,
        "actions_per_reply": (!replies.is_empty()).then(|| f64::from(actions) / replies.len() as f64),
        "input_tokens": sum(|r| r.input),
        "cached_tokens": sum(|r| r.cached),
        "output_tokens": sum(|r| r.output),
        "thinking_tokens": sum(|r| r.thinking),
        "cached_share": (input > 0).then(|| cached as f64 / input as f64),
        "replies_without_usage": replies.iter().filter(|r| r.input.is_none()).count(),
        "per_reply": replies,
    }) else {
        unreachable!("an object literal")
    };
    map
}

/// The results as JSON, for recording and ranking engines.
pub fn report(engine: &str, rows: &[Row]) -> serde_json::Value {
    let rows: Vec<_> = rows
        .iter()
        .map(|r| {
            let (result, detail) = match &r.result {
                Status::Pass => ("pass", ""),
                Status::Fail(why) => ("fail", why.as_str()),
                Status::Skipped(why) => ("skipped", why.as_str()),
            };
            let mut row = json!({"task": r.task, "category": r.category, "lang": "en", "result": result,
                "detail": detail, "ended": r.ended, "seconds": r.seconds});
            row.as_object_mut()
                .expect("an object")
                .extend(cost(&r.replies));
            row
        })
        .collect();
    let count = |what| rows.iter().filter(|r| r["result"] == what).count();
    json!({"engine": engine, "passed": count("pass"), "failed": count("fail"), "skipped": count("skipped"), "rows": rows})
}

#[cfg(test)]
mod tests;
