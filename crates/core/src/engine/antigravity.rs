//! The Google-plan engine: the user's own signed-in Antigravity CLI, unmodified, run as `agy acp` (the
//! Agent Client Protocol, JSON lines over stdio). Highdive never opens its credentials; the program
//! uses its own login. It runs in a folder of Highdive's with an agent of Highdive's, so its own tools
//! and the user's settings, MCP servers and rules stay out, and no chat of theirs is mixed with ours.
//! It calls our tools over MCP on this computer. It keeps a picture in a tool result from the model
//! (google-antigravity/antigravity-cli#1828), so the view goes in a message of its own, just before
//! the result.
use super::{EngineError, Image, Program, STEERED, ToolHost, ToolOutput, ToolSpec, process};
use crate::task::{Phase, Reply};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env,
    ffi::OsStr,
    fmt::Display,
    fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::mpsc,
    time::{sleep, timeout},
};

mod door;
use door::{Call, Door};

/// Proof that the user chose their Google plan, which is their agreement to route requests through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The model the user picked; Antigravity's own default when empty.
    pub model: Option<String>,
}

const SERVER: &str = "highdive";
/// How the model sees our tools.
const PREFIX: &str = "mcp_highdive_";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A model that sends nothing at all for this long is not coming back; the first try gets less.
const NO_ANSWER: Duration = Duration::from_secs(90);
const NO_START: Duration = Duration::from_secs(60);

/// How long a stopped turn gets to end before the next request has to wait for it.
const INTERRUPT_WAIT: Duration = Duration::from_millis(100);

/// The program confirms a message sent during a turn at once. The tool's result waits for that, or the
/// model could go on before it has the view.
const TAKEN: Duration = Duration::from_secs(2);

/// Goes with the view that follows a call, so that it is not taken for words of the user.
const VIEW: &str = "[The view after your last call.]";

fn protocol(e: impl Display) -> EngineError {
    EngineError::Protocol(Program::Antigravity, e.to_string())
}

fn launch(e: impl Display) -> EngineError {
    EngineError::Launch(Program::Antigravity, e.to_string())
}

fn failed(e: &str) -> EngineError {
    EngineError::Failed(Program::Antigravity, e.trim().to_owned())
}

fn find(path: Option<&OsStr>, home: Option<&Path>) -> Result<PathBuf, EngineError> {
    let mut dirs = process::folders(path, home);
    if cfg!(windows)
        && let Some(home) = home
    {
        dirs.push(home.join("AppData/Local/agy/bin"));
    }
    process::first(&dirs, "agy").ok_or_else(|| launch("agy not found; install Antigravity CLI"))
}

fn program() -> Result<PathBuf, EngineError> {
    find(env::var_os("PATH").as_deref(), process::home().as_deref())
}

/// Keys and another Antigravity's settings must not change who is asked and who pays.
fn inherited(name: &str) -> bool {
    !["GEMINI_", "GOOGLE_", "ANTIGRAVITY_", "AGY_"]
        .iter()
        .any(|own| name.starts_with(own))
}

fn base(agy: &Path) -> Command {
    let mut cmd = process::base(agy);
    for (name, _) in env::vars_os() {
        // Windows names have no fixed case.
        if !inherited(&name.to_string_lossy().to_ascii_uppercase()) {
            cmd.env_remove(name);
        }
    }
    cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "1");
    cmd
}

/// Let the user sign in to their Antigravity, in the browser. Highdive sees neither password nor token.
pub(crate) fn sign_in() -> io::Result<()> {
    let mut login = base(&program().map_err(io::Error::other)?);
    login.arg("login");
    process::sign_in(login)
}

const FOLDERS: &str = "antigravity";

/// Remove what conversations left in the daemon's folder: one that is ended does not clean up.
pub(crate) fn clean(runtime: &Path) {
    let _ = fs::remove_dir_all(runtime.join(FOLDERS));
}

/// The program's folder for one conversation, in memory on Linux. It writes there what it is sent,
/// pictures too, so it goes with the conversation.
fn folder(instructions: &str) -> io::Result<tempfile::TempDir> {
    let all = crate::daemon::runtime_dir()?.join(FOLDERS);
    fs::create_dir_all(&all)?;
    let dir = tempfile::tempdir_in(&all)?;
    fs::create_dir_all(dir.path().join("config/agents"))?;
    fs::create_dir(dir.path().join("work"))?;
    // None of its own tools, prompt, rules, skills or commands.
    let agent = format!(
        "---\nname: {SERVER}\ndescription: Operates this computer with Highdive's tools.\n\
         mainAgent: true\nsubagent: false\nexcludeDefaultComponents: true\n\
         inheritCustomizations: false\ninheritMcp: true\ncommandExecutionPolicy: \"off\"\n\
         tools: []\n---\n\n{instructions}\n"
    );
    fs::write(dir.path().join("config/agents/highdive.md"), agent)?;
    Ok(dir)
}

fn command(agy: &Path, folder: &Path) -> Command {
    let mut cmd = base(agy);
    let mut home = std::ffi::OsString::from("--gemini-dir=");
    home.push(folder);
    cmd.args(["acp", "--agent", SERVER])
        .arg(home)
        .args([
            "--include-default-customizations=false",
            "--disable-telemetry",
        ])
        .current_dir(folder.join("work"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}

/// Times and counts the replies inside one turn. A reply's count arrives before its calls run, so it
/// is reported when the next one comes or the turn ends.
struct Meter {
    /// When the request that the next reply answers went out.
    sent: Instant,
    first_ms: Option<u64>,
    /// The program adds up the replies to one message: what it had counted before this one.
    before: [u64; 4],
    reply: Option<Reply>,
}

impl Meter {
    fn new() -> Self {
        Self {
            sent: Instant::now(),
            first_ms: None,
            before: [0; 4],
            reply: None,
        }
    }

    fn ms(&self) -> u64 {
        self.sent.elapsed().as_millis() as u64
    }

    fn count(&mut self, usage: &Value, host: &mut impl ToolHost) {
        let count = |key: &str| usage[key].as_u64().unwrap_or_default();
        let cached = count("cachedReadTokens");
        let now = [
            count("inputTokens") + cached + count("cachedWriteTokens"),
            cached,
            count("outputTokens"),
            count("thoughtTokens"),
        ];
        if now == [0; 4] || now == self.before {
            return;
        }
        self.report(host);
        let [input, cached, output, thinking] =
            std::array::from_fn(|i| Some(now[i].saturating_sub(self.before[i])));
        self.before = now;
        let end = self.ms();
        self.reply = Some(Reply {
            first_ms: Some(self.first_ms.take().unwrap_or(end)),
            end_ms: Some(end),
            input,
            cached,
            output,
            thinking,
            ..Reply::default()
        });
    }

    fn report(&mut self, host: &mut impl ToolHost) {
        if let Some(reply) = self.reply.take() {
            host.progress(Phase::Reply(reply));
        }
    }
}

struct Turn {
    meter: Meter,
    /// The next message is the first since something was sent.
    first_inbound: bool,
    accepted: bool,
    /// What the model is writing, and which of its messages that is.
    text: String,
    message: Value,
    /// A result that waits until the program has taken the view: for which message's end.
    held: Option<(Call, Value, u64)>,
}

impl Turn {
    /// A message of the model's is complete.
    fn written(&mut self, host: &mut impl ToolHost) -> Result<(), EngineError> {
        let text = self.text.trim();
        // This is how the program reports a refused request, such as a used-up quota.
        if let Some(why) = text.strip_prefix('⚠') {
            return Err(failed(why));
        }
        if !text.is_empty() {
            host.said(text);
        }
        Ok(())
    }

    fn release(&mut self) {
        if let Some((call, result, _)) = self.held.take() {
            call.answer(result);
            self.meter.sent = Instant::now();
        }
    }
}

/// A turn is over: what the model said last, and whether it ended by itself.
struct Over {
    text: String,
    by_itself: bool,
}

pub struct Antigravity<R, W> {
    rx: Lines<BufReader<R>>,
    tx: W,
    next_id: u64,
    session: String,
    queue: VecDeque<Value>,
    tools: Vec<ToolSpec>,
    calls: mpsc::Receiver<Call>,
    models: Vec<String>,
    thinking: crate::Thinking,
    /// The message whose end has not come yet.
    open: Option<u64>,
    _door: Option<Door>,
    _child: Option<Child>,
    /// Ends with the session what the child itself started.
    _tree: process::Tree,
    /// Last, when nothing writes there any more.
    _folder: Option<tempfile::TempDir>,
}

impl Antigravity<ChildStdout, ChildStdin> {
    /// Start Antigravity and check the sign-in. Nothing goes to the model before the first request.
    pub async fn spawn(
        consent: &Consent,
        tools: &[ToolSpec],
        instructions: &str,
        thinking: crate::Thinking,
    ) -> Result<Self, EngineError> {
        let agy = program()?;
        let folder = folder(instructions).map_err(launch)?;
        let (door, calls) = Door::open(tools).await.map_err(launch)?;
        let (mut child, tree) =
            process::spawn(&mut command(&agy, folder.path())).map_err(launch)?;
        let (Some(tx), Some(rx)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(launch("no stdio"));
        };
        let mut agy = Self::connect(rx, tx, tools, calls, thinking);
        agy._child = Some(child);
        agy._tree = tree;
        let work = folder.path().join("work");
        agy._folder = Some(folder);
        agy.hello(&work, door.server(), consent).await?;
        agy._door = Some(door);
        Ok(agy)
    }

    /// The models the plan offers. Runs none.
    pub async fn models(consent: &Consent) -> Result<Vec<String>, EngineError> {
        Ok(Self::spawn(consent, &[], "", crate::Thinking::default())
            .await?
            .models)
    }
}

fn words(text: &str) -> Value {
    // Text that starts with a slash would be taken for a command of the program's; a new line before it
    // makes it a request.
    json!({"type": "text", "text": format!("\n{text}")})
}

fn picture(image: &Image) -> Value {
    json!({"type": "image", "mimeType": image.mime, "data": image.base64()})
}

/// The name of the tool that a message of the program is about.
fn tool(of: &Value) -> &str {
    of["name"]
        .as_str()
        .or_else(|| of["title"].as_str())
        .unwrap_or("unnamed")
}

fn refused(error: &Value) -> EngineError {
    let message = error["message"].as_str().unwrap_or("unknown error");
    // ACP's "authentication required".
    if error["code"] == -32000 || message.to_lowercase().contains("authentication required") {
        return EngineError::NotSignedIn(Program::Antigravity);
    }
    let detail = error["data"]["message"]
        .as_str()
        .or_else(|| error["data"].as_str());
    failed(&match detail {
        Some(detail) if !message.contains(detail) => format!("{message}: {detail}"),
        _ => message.to_owned(),
    })
}

async fn read<R: AsyncRead + Unpin>(rx: &mut Lines<BufReader<R>>) -> Result<Value, EngineError> {
    let line = (rx.next_line().await)
        .map_err(protocol)?
        .ok_or_else(|| protocol("closed"))?;
    serde_json::from_str(&line).map_err(protocol)
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Antigravity<R, W> {
    fn connect(
        rx: R,
        tx: W,
        tools: &[ToolSpec],
        calls: mpsc::Receiver<Call>,
        thinking: crate::Thinking,
    ) -> Self {
        Self {
            rx: BufReader::new(rx).lines(),
            tx,
            next_id: 0,
            session: String::new(),
            queue: VecDeque::new(),
            tools: tools.to_vec(),
            calls,
            models: Vec::new(),
            thinking,
            open: None,
            _door: None,
            _child: None,
            _tree: Default::default(),
            _folder: None,
        }
    }

    /// Fixed for the conversation, like Codex's.
    pub fn thinking(&self) -> crate::Thinking {
        self.thinking
    }

    async fn send(&mut self, mut msg: Value) -> Result<(), EngineError> {
        msg["jsonrpc"] = "2.0".into();
        let mut line = msg.to_string();
        line.push('\n');
        self.tx.write_all(line.as_bytes()).await.map_err(protocol)?;
        self.tx.flush().await.map_err(protocol)
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<u64, EngineError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"id": id, "method": method, "params": params}))
            .await?;
        Ok(id)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, EngineError> {
        let id = self.ask(method, params).await?;
        loop {
            let mut msg = read(&mut self.rx).await?;
            if msg["method"].is_null() && msg["id"] == id {
                return match &msg["error"] {
                    Value::Null => Ok(msg["result"].take()),
                    error => Err(refused(error)),
                };
            }
            self.queue.push_back(msg);
        }
    }

    async fn hello(
        &mut self,
        work: &Path,
        server: Value,
        consent: &Consent,
    ) -> Result<(), EngineError> {
        timeout(REQUEST_TIMEOUT, self.start(work, server, consent))
            .await
            .map_err(|_| protocol("timed out while starting"))?
    }

    async fn start(
        &mut self,
        work: &Path,
        server: Value,
        consent: &Consent,
    ) -> Result<(), EngineError> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": {"name": "highdive", "title": "Highdive", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
        .await?;
        let session = self
            .request(
                "session/new",
                json!({
                    "cwd": work,
                    "mcpServers": [server],
                    // Offered directly, not behind a search.
                    "_meta": {"antigravity": {"eagerMcpServers": [SERVER]}},
                }),
            )
            .await?;
        self.session = session["sessionId"]
            .as_str()
            .ok_or_else(|| protocol("no session"))?
            .to_owned();
        let options = session["configOptions"].as_array();
        self.models = (options.into_iter().flatten())
            .filter(|option| option["id"] == "model")
            .flat_map(|option| option["options"].as_array().into_iter().flatten())
            .filter_map(|model| model["value"].as_str().map(str::to_owned))
            .collect();
        if let Some(model) = &consent.model {
            self.set("model", model).await?;
        }
        self.set("thought_level", self.thinking.name()).await
    }

    async fn set(&mut self, option: &str, value: &str) -> Result<(), EngineError> {
        let params = json!({"sessionId": self.session, "configId": option, "value": value});
        self.request("session/set_config_option", params)
            .await
            .map(drop)
    }

    /// Send a message: a request, or during a turn something more for it, which the program ends the
    /// message before it with.
    async fn prompt(&mut self, content: Vec<Value>) -> Result<Option<u64>, EngineError> {
        let params = json!({"sessionId": self.session, "prompt": content});
        let id = self.ask("session/prompt", params).await?;
        Ok(self.open.replace(id))
    }

    /// Give the running turn up.
    async fn cancel(&mut self) {
        let _ = timeout(INTERRUPT_WAIT, async {
            let params = json!({"sessionId": self.session});
            self.send(json!({"method": "session/cancel", "params": params}))
                .await?;
            self.settle().await
        })
        .await;
    }

    /// Pass over the rest of a turn that was given up, or that only had its last words to say.
    async fn settle(&mut self) -> Result<(), EngineError> {
        while let Some(open) = self.open {
            let msg = match self.queue.pop_front() {
                Some(msg) => msg,
                None => tokio::select! {
                    msg = read(&mut self.rx) => msg?,
                    Some(call) = self.calls.recv() => {
                        call.answer(result("The task has ended.", false));
                        continue;
                    }
                },
            };
            if msg["method"].is_null() {
                if msg["id"] == open {
                    self.open = None;
                }
            } else if !msg["id"].is_null() {
                let outcome = json!({"outcome": {"outcome": "cancelled"}});
                self.send(json!({"id": msg["id"], "result": outcome}))
                    .await?;
            }
        }
        Ok(())
    }

    /// The turn ends here because of a tool that is not ours.
    async fn forbid(&mut self, what: &str) -> EngineError {
        self.cancel().await;
        EngineError::Forbidden(Program::Antigravity, what.to_owned())
    }

    /// Run one call. True when the task ended with it.
    async fn call_tool(
        &mut self,
        call: Call,
        turn: &mut Turn,
        host: &mut impl ToolHost,
    ) -> Result<bool, EngineError> {
        if !host.sharing_allowed() {
            self.cancel().await;
            return Err(EngineError::SharingChanged);
        }
        host.progress(Phase::CallbackReceived);
        let out = if !self.tools.iter().any(|t| t.name == call.name) {
            host.progress(Phase::UnknownTool);
            let why = format!("Unknown tool {:?}. Use only the provided tools.", call.name);
            refuse(why)
        } else if !call.args.is_object() {
            host.progress(Phase::InvalidToolArguments);
            refuse("Tool arguments must be a JSON object.".into())
        } else {
            host.call(&call.name, call.args.clone()).await
        };
        if let Err(error) = host.desktop_ready().await {
            self.cancel().await;
            return Err(error);
        }
        if !host.sharing_allowed() {
            self.cancel().await;
            return Err(EngineError::SharingChanged);
        }
        let answer = result(&out.text, out.ok);
        if host.finished() {
            call.answer(answer);
            return Ok(true);
        }
        let mut content = Vec::new();
        if let Some(image) = &out.image {
            content.extend([picture(image), words(VIEW)]);
        }
        // Gemini takes recordings, but a plan's program is not offered for them yet.
        if let Some((text, _)) = host.added() {
            content.push(words(&format!("{STEERED}\n{text}")));
        }
        turn.held = Some((call, answer, 0));
        if content.is_empty() {
            turn.release();
        } else {
            let before = self.prompt(content).await?.unwrap_or_default();
            if let Some(held) = &mut turn.held {
                held.2 = before;
            }
        }
        turn.meter.sent = Instant::now();
        turn.first_inbound = true;
        host.progress(Phase::ResponseFlushed);
        Ok(false)
    }

    async fn handle(
        &mut self,
        msg: Value,
        turn: &mut Turn,
        host: &mut impl ToolHost,
    ) -> Result<Option<Over>, EngineError> {
        let update = &msg["params"]["update"];
        match msg["method"].as_str() {
            // The end of a message.
            None => {
                let id = msg["id"].as_u64();
                if id.is_some() && id == turn.held.as_ref().map(|held| held.2) {
                    turn.release();
                }
                if id.is_none() || id != self.open {
                    // What follows is counted for the next one, from nothing.
                    turn.meter.before = [0; 4];
                    return Ok(None);
                }
                self.open = None;
                turn.meter.report(host);
                if !msg["error"].is_null() {
                    return Err(refused(&msg["error"]));
                }
                turn.written(host)?;
                match msg["result"]["stopReason"].as_str() {
                    Some("end_turn") => {}
                    other => return Err(failed(other.unwrap_or("no reason given"))),
                }
                return Ok(Some(Over {
                    text: turn.text.trim().to_owned(),
                    by_itself: true,
                }));
            }
            Some("session/request_permission") => {
                let asked = &msg["params"]["toolCall"];
                // Highdive's own policy decides about every call of ours.
                let allow = (msg["params"]["options"].as_array().into_iter().flatten())
                    .find(|option| option["kind"] == "allow_once");
                let (true, Some(allow)) = (tool(asked).starts_with(PREFIX), allow) else {
                    let outcome = json!({"outcome": {"outcome": "cancelled"}});
                    self.send(json!({"id": msg["id"], "result": outcome}))
                        .await?;
                    return Err(self.forbid(tool(asked)).await);
                };
                let outcome = json!({"outcome": "selected", "optionId": allow["optionId"]});
                self.send(json!({"id": msg["id"], "result": {"outcome": outcome}}))
                    .await?;
            }
            // We offer it nothing else: no files, no terminal.
            Some(_) if !msg["id"].is_null() => {
                let error = json!({"code": -32601, "message": "Method not found"});
                self.send(json!({"id": msg["id"], "error": error})).await?;
            }
            Some("session/update") => match update["sessionUpdate"].as_str() {
                Some("usage_update") => {
                    let usage = &update["_meta"]["antigravity"]["turnUsage"];
                    // Also sent when nothing was asked. A call is only told of after its count.
                    if usage["totalTokens"].as_u64().is_some_and(|all| all > 0) {
                        turn.heard(host);
                        turn.meter.count(usage, host);
                    }
                }
                Some("agent_message_chunk") => {
                    turn.heard(host);
                    if turn.message != update["messageId"] {
                        turn.written(host)?;
                        turn.text.clear();
                        turn.message = update["messageId"].clone();
                    }
                    turn.text += update["content"]["text"].as_str().unwrap_or_default();
                }
                Some("agent_thought_chunk") => turn.heard(host),
                Some("tool_call") => {
                    turn.heard(host);
                    turn.written(host)?;
                    turn.text.clear();
                    if !tool(update).starts_with(PREFIX) {
                        return Err(self.forbid(tool(update)).await);
                    }
                }
                _ => {}
            },
            Some(_) => {}
        }
        Ok(None)
    }

    pub async fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> Result<String, EngineError> {
        timeout(REQUEST_TIMEOUT, self.settle())
            .await
            .map_err(|_| protocol("the last task did not end"))??;
        let mut content: Vec<Value> = frame.map(picture).into_iter().collect();
        content.push(words(request));
        let mut retried = false;
        'turn: loop {
            host.desktop_ready().await?;
            if !host.sharing_allowed() {
                return Err(EngineError::SharingChanged);
            }
            self.prompt(content).await?;
            let mut turn = Turn {
                meter: Meter::new(),
                first_inbound: true,
                accepted: false,
                text: String::new(),
                message: Value::Null,
                held: None,
            };
            let patience = crate::budget::scaled(if retried { NO_ANSWER } else { NO_START });
            loop {
                let wait = if turn.held.is_some() { TAKEN } else { patience };
                let msg = match self.queue.pop_front() {
                    Some(msg) => msg,
                    None => tokio::select! {
                        msg = read(&mut self.rx) => msg?,
                        Some(call) = self.calls.recv() => {
                            if self.call_tool(call, &mut turn, host).await? {
                                // The model still says a last word. Cancelled instead, it would read
                                // that the user had refused.
                                turn.meter.report(host);
                                return Ok(String::new());
                            }
                            continue;
                        }
                        () = host.stopped() => {
                            self.cancel().await;
                            return Ok(String::new());
                        }
                        () = sleep(wait), if turn.held.is_some() => {
                            turn.release();
                            continue;
                        }
                        // Every message restarts the wait; a running tool is not waited on here.
                        () = sleep(wait) => {
                            self.cancel().await;
                            if retried {
                                return Err(failed("the model did not answer, twice. Try again."));
                            }
                            retried = true;
                            host.progress(Phase::NoAnswer);
                            timeout(REQUEST_TIMEOUT, self.settle())
                                .await
                                .map_err(|_| protocol("no answer"))??;
                            // The conversation keeps the request and what ran.
                            content = vec![words("[No answer arrived. Continue from the current state; do not repeat actions that ran.]")];
                            continue 'turn;
                        }
                    },
                };
                if let Some(over) = self.handle(msg, &mut turn, host).await? {
                    if over.by_itself
                        && let Some(note) = host.carry_on(&over.text)
                    {
                        content = vec![words(&note)];
                        continue 'turn;
                    }
                    return Ok(over.text);
                }
            }
        }
    }
}

impl Turn {
    /// The model has begun to answer.
    fn heard(&mut self, host: &mut impl ToolHost) {
        if !std::mem::replace(&mut self.accepted, true) {
            host.turn_started();
        }
        if std::mem::take(&mut self.first_inbound) {
            self.meter.first_ms = Some(self.meter.ms());
            host.progress(Phase::FirstInbound);
        }
    }
}

fn refuse(why: String) -> ToolOutput {
    ToolOutput {
        ok: false,
        text: why,
        image: None,
    }
}

/// What a call gives back. The view goes in a message of its own.
fn result(text: &str, ok: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": !ok})
}

#[cfg(test)]
mod tests;
