//! The `script` tool: a short Rhai program the model writes for the task in front of it, run once
//! and thrown away. The interpreter has its own thread, so the worker's runtime keeps watching for
//! Stop, and it reaches nothing but the functions registered here: no process, network or
//! environment. Each file function is put to the same executor and prompt as every other effect;
//! `tool` is an ordinary step through [`Tools::run`].
use super::{group::*, *};
use crate::{
    open::{code_name, runs_code},
    system::files,
    tools::{GROUP, OPS, parse_offered, step},
};
use highdive_core::debuglog::utc;
use rhai::{Array, Dynamic, Engine, EvalAltResult, ImmutableString, Map, Position};
use std::{
    cell::RefCell,
    fs::{self, File},
    io::Write,
    path::Path,
    rc::Rc,
    sync::{Mutex, atomic::AtomicBool, mpsc},
    time::UNIX_EPOCH,
};
use tempfile::NamedTempFile;
use tokio::sync::mpsc::UnboundedSender;

/// Time a script may run, not counting the user's time at an approval prompt.
const WALL: Duration = Duration::from_secs(60);
const OPERATIONS: u64 = 10_000_000;
const MAX_STRING: usize = 4 << 20;
const MAX_ARRAY: usize = 100_000;
const MAX_MAP: usize = 10_000;
const MAX_OUTPUT: usize = 8_000;
/// Changes named in a failure report; the rest are counted.
const MAX_LOGGED: usize = 20;

/// Where scripts may never write, and the other things tests replace.
pub(super) struct Places {
    pub(super) protected: Vec<PathBuf>,
    /// The home whose trash deleted files go to; None for the user's own.
    pub(super) trash_home: Option<PathBuf>,
    pub(super) wall: Duration,
}

impl Default for Places {
    fn default() -> Self {
        use highdive_core::folders::{config_home, state_home};
        Self {
            protected: [config_home(), state_home()]
                .into_iter()
                .filter_map(Result::ok)
                .map(|p| p.join("highdive"))
                .collect(),
            // A test that forgets to name a trash gets an error, never the real one.
            trash_home: cfg!(test).then(files::no_trash),
            wall: WALL,
        }
    }
}

#[derive(Default)]
pub(crate) struct Ran {
    pub(crate) looked: bool,
    pub(crate) acted: bool,
}

type Answer<T> = mpsc::SyncSender<Result<T, String>>;

enum Ask {
    Gate(Files, Answer<()>),
    /// A network path about to be looked at.
    Reach(String, Answer<()>),
    Tool(String, serde_json::Value, Answer<String>),
    Done {
        output: String,
        error: Option<(String, Option<usize>)>,
    },
}

/// Shared with the worker, so a report survives a script that is still busy when Stop arrives.
#[derive(Default)]
struct Shared {
    changes: Mutex<Vec<String>>,
    abandoned: AtomicBool,
}

impl Shared {
    fn did(&self, change: String) {
        self.changes.lock().unwrap().push(change);
    }
}

/// Ends the thread at its next step, however the call ended.
struct Abandon(Arc<Shared>);

impl Drop for Abandon {
    fn drop(&mut self) {
        self.0.abandoned.store(true, Ordering::SeqCst);
    }
}

impl<D: Desktop> Tools<D> {
    pub(crate) async fn script(&mut self, id: &str, code: &str) -> (ToolResult, Ran) {
        if let Some(observer) = &mut self.observer {
            observer("script", None);
        }
        // Not a call of run's: the saved chat gets it from here, after what its own calls save.
        let outer = std::mem::take(&mut self.seen);
        let told = self.chat.clone().map(|chat| {
            let call = Call::Script { code: code.into() };
            super::chat::Told::new(chat, &call, &mut self.seen)
        });
        let mut ran = Ran::default();
        let result = self.script_run(id, code, &mut ran).await;
        if !result.ok {
            self.release_pointer().await;
        }
        if let Some(observer) = &mut self.observer {
            observer("script", Some(&result));
        }
        if let Some(told) = told {
            told.done(&result, self.seen);
        }
        self.seen.add(outer);
        (result, ran)
    }

    async fn script_run(&mut self, id: &str, code: &str, ran: &mut Ran) -> ToolResult {
        if let Err(error) = self.desktop_available() {
            return ToolResult::failed(id, error.to_string());
        }
        if self.supervisor.state() != State::Running {
            return ToolResult::failed(id, STOPPED.into());
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let shared = Arc::new(Shared::default());
        let _abandon = Abandon(shared.clone());
        let host = Host {
            tx: tx.clone(),
            shared: shared.clone(),
            supervisor: self.supervisor.clone(),
            protected: self
                .files
                .protected
                .iter()
                // A config.toml linked into a dotfiles folder is protected there too.
                .flat_map(|p| [p.clone(), p.join("config.toml")])
                .map(|p| resolve(&p).unwrap_or(p))
                .collect(),
            trash_home: self.files.trash_home.clone(),
            started: Instant::now(),
            wall: self.files.wall,
            waited: self.waited.clone(),
            waited_before: self.waited.load(Ordering::SeqCst),
            reached: Default::default(),
        };
        drop(tx);
        let code = code.to_owned();
        let spawned = std::thread::Builder::new()
            .name("script".into())
            // Only the pages used are backed. Rhai measures and drops nested values by recursion, as
            // deep as the array and map limits allow.
            .stack_size(256 << 20)
            .spawn(move || interpret(&code, host));
        if let Err(error) = spawned {
            return ToolResult::failed(id, format!("the script could not start: {error}"));
        }
        let supervisor = self.supervisor.clone();
        let mut footing = Footing::default();
        let mut first = true;
        let (output, error) = loop {
            let ask = tokio::select! {
                biased;
                _ = supervisor.stopped() => break (String::new(), Some((STOPPED.into(), None))),
                ask = rx.recv() => ask,
            };
            match ask {
                Some(Ask::Gate(files, answer)) => {
                    self.asked = false;
                    let writes = files.writes;
                    let allowed = self
                        .gate(Target::Focused, Effect::Files(files), Context::default())
                        .await
                        .map(drop);
                    // A prompt may have covered or moved what a later step aims at.
                    footing.stale |= self.asked;
                    self.acted |= writes && allowed.is_ok();
                    ran.acted |= writes && allowed.is_ok();
                    let _ = answer.send(allowed);
                }
                Some(Ask::Reach(to, answer)) => {
                    self.asked = false;
                    let allowed = self
                        .gate(Target::Focused, Effect::Network(to), Context::default())
                        .await
                        .map(drop);
                    footing.stale |= self.asked;
                    let _ = answer.send(allowed);
                }
                Some(Ask::Tool(name, args, answer)) => {
                    let said = self
                        .script_tool(id, &name, args, &mut footing, &mut first, ran, &shared)
                        .await;
                    let _ = answer.send(said);
                }
                Some(Ask::Done { output, error }) => break (output, error),
                None => break (String::new(), Some(("the script crashed".into(), None))),
            }
        };
        report(id, output, error, &shared.changes.lock().unwrap())
    }

    /// One `tool` call: the same checks as a step of a group.
    #[allow(clippy::too_many_arguments)]
    async fn script_tool(
        &mut self,
        id: &str,
        name: &str,
        args: serde_json::Value,
        footing: &mut Footing,
        first: &mut bool,
        ran: &mut Ran,
        shared: &Shared,
    ) -> Result<String, String> {
        // A script's calls are not in the conversation, so a note taken there would be lost.
        if matches!(
            name,
            "script" | "do" | "done" | "ask_user" | "note" | "memory"
        ) {
            return Err(format!("a script cannot call {name}"));
        }
        let offered = self.offered();
        let calls = if OPS.contains(&name) && offered.iter().any(|t| t.name == GROUP) {
            let mut op = args.as_object().cloned().unwrap_or_default();
            op.insert("op".into(), name.into());
            step(&op).map_err(|reject| reject.to_string())?.1
        } else {
            let call = parse_offered(offered, name, &args.to_string())
                .map_err(|reject| reject.to_string())?;
            vec![(name, call)]
        };
        let mut said = Vec::with_capacity(calls.len());
        for (_, call) in calls {
            if *first {
                footing.seen = self.clean_sample().await;
                footing.controls = self.elements.items().to_vec();
            }
            self.ready(&call, footing, *first)
                .await
                .map_err(str::to_owned)?;
            *first = false;
            let policy = call.policy();
            let handoff = policy == Policy::Handoff;
            let scrolls = matches!(call, Call::Scroll { .. });
            let drawn = super::group::crossed(&call);
            let pace = std::mem::replace(&mut self.pace, Pace::Step);
            let result = self.run(id, call).await;
            self.pace = pace;
            ran.acted |= policy.effect() || policy == Policy::Move;
            ran.looked |= policy.needs_frame();
            if !result.ok || self.has_ended() || self.limited {
                return Err(format!("{name}: {}", result.text));
            }
            if policy.effect() {
                shared.did(format!("ran {name}"));
            }
            footing.drawn.extend(drawn);
            let changed = self
                .between_steps(handoff, Some(footing), true)
                .await
                .map_err(|why| format!("{name} ran, then {why}"))?;
            footing.stale |= changed || scrolls;
            said.push(result.text);
        }
        Ok(said.join("; "))
    }
}

fn report(
    id: &str,
    mut text: String,
    error: Option<(String, Option<usize>)>,
    changes: &[String],
) -> ToolResult {
    let ok = error.is_none();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    match error {
        None if text.is_empty() => {
            text = format!(
                "The script finished with no output; {} changes.",
                changes.len()
            );
        }
        None => {}
        Some((why, line)) => {
            let at = line.map(|l| format!(" at line {l}")).unwrap_or_default();
            text.push_str(&format!("Script failed{at}: {why}."));
            if changes.is_empty() {
                text.push_str(" It had changed nothing.");
            } else {
                let named = changes.iter().take(MAX_LOGGED).cloned().collect::<Vec<_>>();
                text.push_str(&format!(" Done before that: {}", named.join("; ")));
                if changes.len() > MAX_LOGGED {
                    text.push_str(&format!("; and {} more", changes.len() - MAX_LOGGED));
                }
                text.push_str(". None of it was undone; do not repeat it blindly.");
            }
        }
    }
    ToolResult {
        id: id.into(),
        ok,
        text,
        image: None,
    }
}

type Fail = Box<EvalAltResult>;

/// An error the script may catch.
fn fail(why: impl std::fmt::Display) -> Fail {
    why.to_string().into()
}

/// An error that ends the script: `try` cannot swallow a Stop or a refusal and carry on.
fn end(why: impl Into<String>) -> Fail {
    Box::new(EvalAltResult::ErrorTerminated(
        why.into().into(),
        Position::NONE,
    ))
}

/// Models slip into JavaScript, and the parser's own words do not say what to write instead.
const SYNTAX: &str = "This is Rhai, not JavaScript: text goes in \"...\" or backticks ('a' is a single character), a loop is for x in list { }, a function is |x| x + 1 and a map is #{a: 1}";

/// The code around an error: a line can be thousands of characters long.
fn near(code: &str, at: Position) -> String {
    let (Some(line), Some(column)) = (at.line(), at.position()) else {
        return String::new();
    };
    let line = code.lines().nth(line - 1).unwrap_or_default();
    let part: String = line
        .chars()
        .skip(column.saturating_sub(21))
        .take(40)
        .collect();
    format!(", near `{}`", part.trim())
}

fn interpret(code: &str, host: Host) {
    let tx = host.tx.clone();
    let host = Rc::new(host);
    let output = Rc::new(RefCell::new((String::new(), false)));
    let mut engine = Engine::new();
    engine.set_max_operations(OPERATIONS);
    engine.set_max_call_levels(32);
    engine.set_max_expr_depths(64, 32);
    engine.set_max_string_size(MAX_STRING);
    engine.set_max_array_size(MAX_ARRAY);
    engine.set_max_map_size(MAX_MAP);
    let watch = host.clone();
    engine.on_progress(move |count| watch.halted(count % 256 == 0).map(Dynamic::from));
    let print = |out: Rc<RefCell<(String, bool)>>| {
        move |line: &str| {
            let (text, cut) = &mut *out.borrow_mut();
            if *cut {
                return;
            }
            let room = MAX_OUTPUT - text.len();
            if line.len() < room {
                text.push_str(line);
                text.push('\n');
            } else {
                text.push_str(&line[..line.floor_char_boundary(room)]);
                text.push_str("\n[output cut here; print less]\n");
                *cut = true;
            }
        }
    };
    engine.on_print(print(output.clone()));
    let debug = print(output.clone());
    engine.on_debug(move |line, _, _| debug(line));
    // Rhai's own would hold the thread where Stop cannot reach it.
    engine.register_fn("sleep", |_: i64| -> Result<(), Fail> {
        Err(fail("sleep is not available"))
    });
    engine.register_fn("sleep", |_: f64| -> Result<(), Fail> {
        Err(fail("sleep is not available"))
    });
    returning_text(&mut engine);
    register(&mut engine, &host);
    let error = engine.run(code).err().map(|mut error| {
        let at = error.take_position();
        let why = match *error {
            EvalAltResult::ErrorTerminated(why, _) => why.to_string(),
            EvalAltResult::ErrorParsing(..) => format!("{error}{}. {SYNTAX}", near(code, at)),
            other => other.to_string(),
        };
        (why, at.line())
    });
    let output = output.borrow().0.clone();
    let _ = tx.send(Ask::Done { output, error });
}

/// Rhai's own `replace` and `trim` change the text and return nothing. Models know them from other
/// languages, where they give the new text and leave the old one: `let to = n.replace(a, b);
/// move(n, to)` needs both. The tool's description says so.
fn returning_text(engine: &mut Engine) {
    type Text = ImmutableString;
    fn replace(text: &Text, from: &str, to: &str) -> Text {
        // An empty `from` would match between all letters; Rhai's leaves the text alone too.
        if from.is_empty() {
            return text.clone();
        }
        text.replace(from, to).into()
    }
    engine.register_fn("replace", |text: &mut Text, from: &str, to: &str| {
        replace(text, from, to)
    });
    engine.register_fn("replace", |text: &mut Text, from: char, to: &str| {
        replace(text, from.encode_utf8(&mut [0; 4]), to)
    });
    engine.register_fn("replace", |text: &mut Text, from: &str, to: char| {
        replace(text, from, to.encode_utf8(&mut [0; 4]))
    });
    engine.register_fn("replace", |text: &mut Text, from: char, to: char| {
        let (from, to) = (String::from(from), String::from(to));
        replace(text, &from, &to)
    });
    engine.register_fn("trim", |text: &mut Text| -> Text { text.trim().into() });
    engine.register_fn("trim_start", |text: &mut Text| -> Text {
        text.trim_start().into()
    });
    engine.register_fn("trim_end", |text: &mut Text| -> Text {
        text.trim_end().into()
    });
}

fn register(engine: &mut Engine, host: &Rc<Host>) {
    macro_rules! function {
        ($name:literal, |$h:ident $(, $arg:ident: $kind:ty)*| -> $out:ty $body:block) => {{
            let $h = host.clone();
            engine.register_fn($name, move |$($arg: $kind),*| -> Result<$out, Fail> {
                if let Some(why) = $h.halted(true) {
                    return Err(end(why));
                }
                $body
            });
        }};
    }
    function!("list", |h, path: &str| -> Array { h.list(path) });
    function!("read", |h, path: &str| -> String { h.read(path) });
    function!("info", |h, path: &str| -> Dynamic { h.info(path) });
    function!("write", |h, path: &str, text: &str| -> () {
        h.write(path, text, false)
    });
    function!("append", |h, path: &str, text: &str| -> () {
        h.write(path, text, true)
    });
    function!("mkdir", |h, path: &str| -> () { h.mkdir(path) });
    function!("copy", |h, from: Dynamic, to: Dynamic| -> () {
        h.transfer(from, to, false)
    });
    function!("move", |h, from: Dynamic, to: Dynamic| -> () {
        h.transfer(from, to, true)
    });
    function!("delete", |h, paths: Dynamic| -> () { h.delete(paths) });
    function!("tool", |h, name: &str| -> String {
        h.tool(name, Map::new())
    });
    function!("tool", |h, name: &str, args: Map| -> String {
        h.tool(name, args)
    });
}

struct Host {
    tx: UnboundedSender<Ask>,
    shared: Arc<Shared>,
    supervisor: Supervisor,
    protected: Vec<PathBuf>,
    trash_home: Option<PathBuf>,
    started: Instant,
    wall: Duration,
    waited: Arc<AtomicU64>,
    waited_before: u64,
    /// Network shares the user let this script reach.
    reached: RefCell<HashSet<String>>,
}

#[derive(Default)]
struct Item {
    path: PathBuf,
    /// Where a copy or a move comes from, so the prompt names both ends.
    from: Option<PathBuf>,
    destroys: bool,
    hidden: bool,
    program: bool,
    protected: bool,
}

fn strings(value: Dynamic) -> Result<(Vec<String>, bool), Fail> {
    let text = |v: Dynamic| v.into_string().map_err(|_| fail("a path must be text"));
    if value.is_array() {
        let list = value.cast::<Array>().into_iter().map(text);
        Ok((list.collect::<Result<_, _>>()?, true))
    } else {
        Ok((vec![text(value)?], false))
    }
}

fn resolve(path: &Path) -> Result<PathBuf, Fail> {
    files::resolve(path).map_err(fail)
}

fn code_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && runs_code(path, &m))
}

fn not_moved(source: &Path, target: &Path, error: &std::io::Error) -> String {
    let (source, target) = (source.display(), target.display());
    if error.kind() == std::io::ErrorKind::CrossesDevices {
        format!(
            "{source} was left in place: move cannot take it to another drive or file system, where \
             {target} is. Copy it there with copy, then remove it with delete; copy a folder's files \
             one by one"
        )
    } else {
        format!("move {source} to {target}: {error}")
    }
}

fn io_error(path: &Path) -> impl Fn(std::io::Error) -> Fail {
    move |e| fail(format!("{}: {e}", path.display()))
}

impl Host {
    fn halted(&self, clock: bool) -> Option<String> {
        if self.shared.abandoned.load(Ordering::SeqCst) || self.supervisor.state() != State::Running
        {
            return Some(STOPPED.into());
        }
        if !clock {
            return None;
        }
        let waited = self.waited.load(Ordering::SeqCst) - self.waited_before;
        (self.started.elapsed() > self.wall + Duration::from_millis(waited))
            .then(|| format!("it ran longer than {} s", self.wall.as_secs()))
    }

    fn ask<T>(&self, ask: impl FnOnce(Answer<T>) -> Ask) -> Result<T, Fail> {
        let (tx, rx) = mpsc::sync_channel(1);
        let gone = || end(STOPPED);
        self.tx.send(ask(tx)).map_err(|_| gone())?;
        let answer = rx.recv().map_err(|_| gone())?.map_err(end)?;
        // Stop may have arrived with the answer.
        match self.halted(false) {
            Some(why) => Err(end(why)),
            None => Ok(answer),
        }
    }

    /// The path as written, `~` expanded. Every path of a call comes through here before anything
    /// looks at it, so a network path is asked about first.
    fn expand(&self, path: &str) -> Result<PathBuf, Fail> {
        if let Some(to) = crate::open::network(path).map_err(fail)? {
            let share = crate::open::share(&to);
            if !self.reached.borrow().contains(&share) {
                self.ask(|answer| Ask::Reach(to, answer))?;
                self.reached.borrow_mut().insert(share);
            }
        }
        crate::open::expand(path).map_err(fail)
    }

    /// The file or folder a path leads to.
    fn follow(&self, path: &str) -> Result<PathBuf, Fail> {
        resolve(&self.expand(path)?)
    }

    /// The name itself, a link included: what a move or a delete acts on.
    fn entry(&self, path: &str) -> Result<PathBuf, Fail> {
        let path = self.expand(path)?;
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => Ok(resolve(parent)?.join(name)),
            _ => Err(fail(format!("{} does not name a file", path.display()))),
        }
    }

    /// Write beside the target, then rename over it. Without `replace` a file that appeared
    /// meanwhile is left alone. An existing file keeps its permissions; a new one gets those of
    /// `like`, the file it copies.
    fn put(
        &self,
        target: &Path,
        replace: bool,
        like: Option<&fs::Metadata>,
        fill: impl FnOnce(&mut NamedTempFile) -> std::io::Result<()>,
    ) -> Result<(), Fail> {
        let error = io_error(target);
        let folder = target.parent().ok_or_else(|| fail("no folder"))?;
        let mut temp = files::temp_in(folder).map_err(&error)?;
        // Before the text goes in, so a private file is never readable on the way.
        files::permit(&temp, target, replace, like).map_err(&error)?;
        fill(&mut temp).map_err(&error)?;
        // A long copy may have outlived a Stop.
        if let Some(why) = self.halted(false) {
            return Err(end(why));
        }
        files::commit(temp, target, replace).map_err(&error)
    }

    fn item(&self, path: PathBuf) -> Item {
        Item {
            hidden: files::hidden(&path),
            protected: self.protected.iter().any(|d| files::within(&path, d)),
            path,
            ..Default::default()
        }
    }

    /// Taking a folder away takes Highdive's own along when they are inside.
    fn holds_protected(&self, path: &Path) -> bool {
        self.protected
            .iter()
            .any(|d| files::within(d, path) || files::within(path, d))
    }

    /// One question, if any, for the whole call.
    fn gate(&self, verb: &'static str, writes: bool, mut items: Vec<Item>) -> Result<(), Fail> {
        items.sort_by_key(|i| (!i.destroys, !i.hidden, !i.program));
        let files = Files {
            verb,
            writes,
            destroys: items.iter().filter(|i| i.destroys).count(),
            hidden: items.iter().any(|i| i.hidden),
            program: items.iter().any(|i| i.program),
            protected: items.iter().any(|i| i.protected),
            paths: items
                .iter()
                .map(|i| match &i.from {
                    // NUL, which no path holds, so the question can tell the two ends apart.
                    Some(from) => format!("{}\0{}", from.display(), i.path.display()),
                    None => i.path.display().to_string(),
                })
                .collect(),
        };
        self.ask(|answer| Ask::Gate(files, answer))
    }

    fn list(&self, path: &str) -> Result<Array, Fail> {
        let folder = self.follow(path)?;
        self.gate("list", false, vec![self.item(folder.clone())])?;
        let mut names = Vec::new();
        for found in fs::read_dir(&folder).map_err(io_error(&folder))? {
            let found = found.map_err(io_error(&folder))?;
            let mut name = found.file_name().to_string_lossy().into_owned();
            // Following a link to another computer would sign in to it.
            let away = found.file_type().is_ok_and(|t| t.is_symlink())
                && files::network(&found.path()).is_some();
            if !away && found.path().is_dir() {
                name.push('/');
            }
            names.push(name);
            if names.len() > MAX_ARRAY {
                return Err(fail("too many entries to list"));
            }
        }
        names.sort();
        Ok(names.into_iter().map(Dynamic::from).collect())
    }

    fn read(&self, path: &str) -> Result<String, Fail> {
        let file = self.follow(path)?;
        self.gate("read", false, vec![self.item(file.clone())])?;
        let meta = fs::metadata(&file).map_err(io_error(&file))?;
        // A pipe or a socket would never end.
        if !meta.is_file() || meta.len() > MAX_STRING as u64 {
            return Err(fail(format!(
                "{} is not a file of at most {MAX_STRING} bytes",
                file.display()
            )));
        }
        fs::read_to_string(&file).map_err(io_error(&file))
    }

    fn info(&self, path: &str) -> Result<Dynamic, Fail> {
        let file = self.follow(path)?;
        self.gate("look at", false, vec![self.item(file.clone())])?;
        let meta = match fs::metadata(&file) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Dynamic::UNIT),
            Err(e) => return Err(io_error(&file)(e)),
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        Ok(Dynamic::from_map(Map::from([
            ("size".into(), Dynamic::from(meta.len() as i64)),
            ("modified".into(), utc(modified).into()),
            ("dir".into(), meta.is_dir().into()),
        ])))
    }

    fn write(&self, path: &str, text: &str, append: bool) -> Result<(), Fail> {
        let file = self.follow(path)?;
        let old = fs::metadata(&file).ok();
        if old.as_ref().is_some_and(|m| !m.is_file()) {
            return Err(fail(format!("{} is not a file", file.display())));
        }
        let exists = old.is_some();
        let mut item = self.item(file.clone());
        item.destroys = exists && !append;
        item.program = code_name(&file) || code_file(&file) || (!exists && text.starts_with("#!"));
        let (verb, done) = match (exists, append) {
            (false, _) => ("create", "created"),
            (true, false) => ("overwrite", "overwrote"),
            (true, true) => ("add to", "added to"),
        };
        self.gate(verb, true, vec![item])?;
        self.put(&file, exists, None, |out| {
            if append && exists {
                std::io::copy(&mut File::open(&file)?, out.as_file_mut())?;
            }
            out.as_file_mut().write_all(text.as_bytes())
        })?;
        self.shared.did(format!("{done} {}", file.display()));
        Ok(())
    }

    fn mkdir(&self, path: &str) -> Result<(), Fail> {
        let folder = self.follow(path)?;
        if folder.is_dir() {
            return Ok(());
        }
        self.gate("create", true, vec![self.item(folder.clone())])?;
        fs::create_dir_all(&folder).map_err(io_error(&folder))?;
        self.shared.did(format!("made folder {}", folder.display()));
        Ok(())
    }

    /// Copy or move: one name to another, a list to a list, or either into a folder.
    fn transfer(&self, from: Dynamic, to: Dynamic, moving: bool) -> Result<(), Fail> {
        let ((from, _), (to, each)) = (strings(from)?, strings(to)?);
        if each && from.len() != to.len() {
            return Err(fail("the two lists differ in length"));
        }
        let mut pairs = Vec::with_capacity(from.len());
        let mut items = Vec::with_capacity(from.len());
        let (mut sources, mut targets) = (HashSet::new(), HashSet::new());
        // Files that only change the spelling of their own name.
        let mut renamed = HashSet::new();
        for (i, from) in from.iter().enumerate() {
            let source = if moving {
                self.entry(from)?
            } else {
                self.follow(from)?
            };
            let meta = source.symlink_metadata().map_err(io_error(&source))?;
            if !moving && !meta.is_file() {
                return Err(fail(format!(
                    "{} is not a file; copy files one by one",
                    source.display()
                )));
            }
            let to = &to[if each { i } else { 0 }];
            let mut target = self.entry(to)?;
            // Else it would become a file of that name, and the next one would replace it.
            if to.ends_with(std::path::is_separator) && !target.is_dir() {
                return Err(fail(format!("{to:?} is not a folder; mkdir it first")));
            }
            if target.is_dir() {
                let name = source.file_name().ok_or_else(|| fail("no file name"))?;
                target = resolve(&target)?.join(name);
            }
            let old = target.symlink_metadata().ok();
            // Another spelling of the source: a move renames it, a copy has nothing to do.
            let itself = files::same(&source, &target);
            if old.as_ref().is_some_and(|m| m.is_dir()) || source == target || itself && !moving {
                return Err(fail(format!(
                    "{} is a folder or the source itself",
                    target.display()
                )));
            }
            let mut item = self.item(target.clone());
            item.from = Some(source.clone());
            let replaces = old.is_some() && !itself;
            item.destroys = replaces;
            item.hidden |= files::hidden(&source);
            item.program = code_name(&target) || code_file(&source);
            item.protected |= moving && self.holds_protected(&source);
            items.push(item);
            if itself {
                renamed.insert(files::key(&target));
            }
            sources.insert(files::key(&source));
            if !targets.insert(files::key(&target)) {
                return Err(fail(format!("two files would become {}", target.display())));
            }
            pairs.push((source, target, replaces, meta));
        }
        // A chain (a to b, b to c) would lose a file half way.
        if let Some(both) = targets
            .intersection(&sources)
            .find(|t| !renamed.contains(*t))
        {
            return Err(fail(format!(
                "{} is both a source and a destination; do it in separate calls",
                both.display()
            )));
        }
        self.gate(if moving { "move" } else { "copy" }, true, items)?;
        for (source, target, replace, meta) in pairs {
            if let Some(why) = self.halted(false) {
                return Err(end(why));
            }
            if moving {
                files::rename(&source, &target, replace)
                    .map_err(|e| fail(not_moved(&source, &target, &e)))?;
            } else {
                self.put(&target, replace, Some(&meta), |out| {
                    files::copy_into(&source, out)
                })?;
            }
            let done = if moving { "moved" } else { "copied" };
            self.shared.did(format!(
                "{done} {} to {}",
                source.display(),
                target.display()
            ));
        }
        Ok(())
    }

    fn delete(&self, paths: Dynamic) -> Result<(), Fail> {
        let mut found = Vec::new();
        let mut items = Vec::new();
        for path in strings(paths)?.0 {
            let path = self.entry(&path)?;
            path.symlink_metadata().map_err(io_error(&path))?;
            let mut item = self.item(path.clone());
            item.destroys = true;
            item.protected |= self.holds_protected(&path);
            items.push(item);
            found.push(path);
        }
        if found.is_empty() {
            return Ok(());
        }
        self.gate("delete", true, items)?;
        for path in found {
            if let Some(why) = self.halted(false) {
                return Err(end(why));
            }
            self.trash(&path)?;
            self.shared.did(format!("trashed {}", path.display()));
        }
        Ok(())
    }

    fn trash(&self, path: &Path) -> Result<(), Fail> {
        files::trash(path, self.trash_home.as_deref()).map_err(|why| {
            fail(format!(
                "{} could not be moved to the trash and was left in place: {why}",
                path.display()
            ))
        })
    }

    fn tool(&self, name: &str, args: Map) -> Result<String, Fail> {
        let args: serde_json::Value = rhai::serde::from_dynamic(&Dynamic::from_map(args))?;
        self.ask(|answer| Ask::Tool(name.to_owned(), args, answer))
    }
}

#[cfg(test)]
mod tests;
