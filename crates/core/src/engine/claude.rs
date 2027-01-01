//! The Claude-plan engine: the user's own signed-in Claude Code, unmodified, run as `claude -p` with
//! JSON lines over stdio. Highdive never opens its credential files; the program uses its own login.
//! Its own tools, skills, MCP servers, hooks and the user's CLAUDE.md stay out, and our tools reach it
//! over the same connection, as the MCP server the Agent SDKs call "sdk". The control messages are
//! the ones those SDKs send.
use super::{EngineError, Image, Program, STEERED, ToolHost, ToolSpec, process};
use crate::task::{Phase, Reply};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env,
    ffi::OsStr,
    fmt::Display,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

/// Proof that the user chose their Claude plan, which is their agreement to route requests through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The model the user picked; Claude Code's own default when empty.
    pub model: Option<String>,
}

const SERVER: &str = "highdive";
/// How the model sees our tools.
const PREFIX: &str = "mcp__highdive__";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A model that sends nothing at all for this long is not coming back; the first try gets less.
const NO_ANSWER: Duration = Duration::from_secs(90);
const NO_START: Duration = Duration::from_secs(60);

/// How long a stopped turn gets to end before the next request has to wait for it.
const INTERRUPT_WAIT: Duration = Duration::from_millis(100);

fn protocol(e: impl Display) -> EngineError {
    EngineError::Protocol(Program::Claude, e.to_string())
}

fn launch(e: impl Display) -> EngineError {
    EngineError::Launch(Program::Claude, e.to_string())
}

fn find(path: Option<&OsStr>, home: Option<&Path>) -> Result<PathBuf, EngineError> {
    let mut dirs = process::folders(path, home);
    if let Some(home) = home {
        dirs.push(home.join(".claude/local"));
        if cfg!(windows) {
            dirs.push(home.join("AppData/Local/Microsoft/WinGet/Links"));
        }
    }
    // Not on Windows, where it would name a folder on the current drive that anyone may create.
    if cfg!(unix) {
        dirs.push("/usr/local/bin".into());
    }
    process::first(&dirs, "claude").ok_or_else(|| launch("claude not found; install Claude Code"))
}

/// Keys, other servers and another Claude Code session's settings must not change who is asked and
/// who pays; where the user's login is, they may say.
fn inherited(name: &str) -> bool {
    !(name.starts_with("ANTHROPIC_") || name.starts_with("CLAUDE"))
        || matches!(
            name,
            "CLAUDE_CONFIG_DIR" | "CLAUDE_CODE_OAUTH_TOKEN" | "CLAUDE_CODE_GIT_BASH_PATH"
        )
}

fn base(claude: &Path) -> Command {
    let mut cmd = process::base(claude);
    for (name, _) in env::vars_os() {
        // Windows names have no fixed case.
        if !inherited(&name.to_string_lossy().to_ascii_uppercase()) {
            cmd.env_remove(name);
        }
    }
    cmd
}

fn program() -> Result<PathBuf, EngineError> {
    find(env::var_os("PATH").as_deref(), process::home().as_deref())
}

fn command(claude: &Path, consent: &Consent, thinking: crate::Thinking) -> Command {
    let mut cmd = base(claude);
    cmd.args(["-p", "--verbose", "--include-partial-messages"])
        .args(["--input-format", "stream-json"])
        .args(["--output-format", "stream-json"])
        // None of its own tools, the user's MCP servers, settings, hooks, CLAUDE.md or skills.
        .args(["--tools", ""])
        .arg("--strict-mcp-config")
        .args(["--setting-sources", ""])
        .arg("--disable-slash-commands")
        // Highdive's own policy decides about every call.
        .args(["--allowedTools", "mcp__highdive"])
        .arg("--no-session-persistence")
        .args(["--effort", thinking.name()]);
    if let Some(model) = &consent.model {
        cmd.args(["--model", model]);
    }
    cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1")
        // "@notes.txt" in a request is text, not a file to read and send.
        .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
        // Offer the tools directly, not behind a search.
        .env("ENABLE_TOOL_SEARCH", "false")
        // It shortens the conversation by itself, but only near the model's limit, and every reply
        // reads it all again.
        .env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "100000")
        // On a bad line some connections never open, and it would wait minutes before it tries again.
        // It adds a second for every 32 KB it sends, so a slow upload is not cut off.
        .env("CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS", "15000")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}

/// Let the user sign in to their Claude Code, in the browser. Highdive sees neither password nor token.
pub(crate) fn sign_in() -> std::io::Result<()> {
    let mut login = base(&program().map_err(std::io::Error::other)?);
    login.args(["auth", "login", "--claudeai"]);
    process::sign_in(login)
}

/// Times and counts the replies inside one turn. A reply's calls may run before its count arrives,
/// so it is reported when the next one starts or the turn ends.
struct Meter {
    /// When the request that the next reply answers went out.
    sent: Instant,
    reply: Option<Reply>,
}

impl Meter {
    fn see(&mut self, event: &Value, host: &mut impl ToolHost) {
        let ms = self.sent.elapsed().as_millis() as u64;
        match event["type"].as_str() {
            Some("message_start") => {
                self.report(host);
                let usage = &event["message"]["usage"];
                let count = |key: &str| usage[key].as_u64().unwrap_or_default();
                let cached = count("cache_read_input_tokens");
                self.reply = Some(Reply {
                    input: usage["input_tokens"]
                        .as_u64()
                        .map(|new| new + cached + count("cache_creation_input_tokens")),
                    cached: usage["cache_read_input_tokens"].as_u64(),
                    ..Reply::default()
                });
            }
            Some("content_block_start") => {
                if let Some(reply) = &mut self.reply {
                    reply.first_ms.get_or_insert(ms);
                }
            }
            Some("message_delta") => {
                if let Some(reply) = &mut self.reply {
                    let usage = &event["usage"];
                    reply.output = usage["output_tokens"].as_u64();
                    reply.thinking = usage["output_tokens_details"]["thinking_tokens"].as_u64();
                }
            }
            Some("message_stop") => self.replied(),
            _ => {}
        }
    }

    /// A later call of the same reply is only asked for once the earlier one has run.
    fn replied(&mut self) {
        let ms = self.sent.elapsed().as_millis() as u64;
        if let Some(reply) = &mut self.reply {
            reply.end_ms.get_or_insert(ms);
        }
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
    called: bool,
    signed_out: bool,
}

/// A turn is over: what the model said last, and whether it ended by itself.
struct Over {
    text: String,
    by_itself: bool,
}

pub struct Claude<R, W> {
    rx: Lines<BufReader<R>>,
    tx: W,
    next_id: u64,
    queue: VecDeque<Value>,
    tools: Vec<ToolSpec>,
    models: Vec<Value>,
    thinking: crate::Thinking,
    /// A turn was given up and its last message has not come yet.
    behind: bool,
    _child: Option<Child>,
    /// Ends with the session what the child itself started.
    _tree: process::Tree,
}

impl Claude<ChildStdout, ChildStdin> {
    /// Start Claude Code and check the sign-in. Nothing goes to the model before the first request.
    pub async fn spawn(
        consent: &Consent,
        tools: &[ToolSpec],
        instructions: &str,
        thinking: crate::Thinking,
    ) -> Result<Self, EngineError> {
        let mut claude = Self::launch(command(&program()?, consent, thinking), tools, thinking)?;
        let hello = claude.hello(instructions).await?;
        claude.models = signed_in(&hello)?;
        Ok(claude)
    }

    fn launch(
        mut command: Command,
        tools: &[ToolSpec],
        thinking: crate::Thinking,
    ) -> Result<Self, EngineError> {
        let (mut child, tree) = process::spawn(&mut command).map_err(launch)?;
        let (Some(tx), Some(rx)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(launch("no stdio"));
        };
        let mut claude = Self::connect(rx, tx, tools, thinking);
        claude._child = Some(child);
        claude._tree = tree;
        Ok(claude)
    }

    /// The models the plan offers. Runs none.
    pub async fn models(consent: &Consent) -> Result<Vec<String>, EngineError> {
        let claude = Self::spawn(consent, &[], "", crate::Thinking::default()).await?;
        Ok(offered(&claude.models))
    }
}

/// The models offered to a user who is signed in with a plan. A key would bill money instead.
fn signed_in(hello: &Value) -> Result<Vec<Value>, EngineError> {
    match hello["account"]["subscriptionType"].as_str() {
        None | Some("") => Err(EngineError::NotSignedIn(Program::Claude)),
        Some(_) => Ok(hello["models"].as_array().cloned().unwrap_or_default()),
    }
}

/// The ids of the listed models: each once, without the entry that stands for the default.
fn offered(models: &[Value]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for m in models.iter().filter(|m| m["value"] != "default") {
        let id = m["resolvedModel"].as_str().or_else(|| m["value"].as_str());
        if let Some(id) = id
            && !ids.iter().any(|known| known == id)
        {
            ids.push(id.to_owned());
        }
    }
    ids
}

fn user(content: Value) -> Value {
    json!({
        "type": "user",
        "message": {"role": "user", "content": content},
        "parent_tool_use_id": null,
        "session_id": "",
    })
}

/// Text that starts with a slash would be taken for a command of Claude Code's; a new line before it
/// makes it a request.
fn words(text: &str) -> Value {
    json!({"type": "text", "text": format!("\n{text}")})
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Claude<R, W> {
    fn connect(rx: R, tx: W, tools: &[ToolSpec], thinking: crate::Thinking) -> Self {
        Self {
            rx: BufReader::new(rx).lines(),
            tx,
            next_id: 0,
            queue: VecDeque::new(),
            tools: tools.to_vec(),
            models: Vec::new(),
            thinking,
            behind: false,
            _child: None,
            _tree: Default::default(),
        }
    }

    /// Fixed for the conversation, like Codex's.
    pub fn thinking(&self) -> crate::Thinking {
        self.thinking
    }

    async fn send(&mut self, msg: Value) -> Result<(), EngineError> {
        let mut line = msg.to_string();
        line.push('\n');
        self.tx.write_all(line.as_bytes()).await.map_err(protocol)?;
        self.tx.flush().await.map_err(protocol)
    }

    async fn read(&mut self) -> Result<Value, EngineError> {
        let line = (self.rx.next_line().await)
            .map_err(protocol)?
            .ok_or_else(|| protocol("closed"))?;
        serde_json::from_str(&line).map_err(protocol)
    }

    async fn answer(&mut self, to: &Value, response: Value) -> Result<(), EngineError> {
        let response =
            json!({"subtype": "success", "request_id": to["request_id"], "response": response});
        self.send(json!({"type": "control_response", "response": response}))
            .await
    }

    async fn answer_mcp(
        &mut self,
        to: &Value,
        kind: &str,
        answer: Value,
    ) -> Result<(), EngineError> {
        // A notification has no id, but the message that carried it wants an answer too.
        let id = to["request"]["message"]
            .get("id")
            .cloned()
            .unwrap_or(json!(0));
        let reply = json!({"jsonrpc": "2.0", "id": id, kind: answer});
        self.answer(to, json!({"mcp_response": reply})).await
    }

    /// Answer what Claude Code asks of our side as an MCP server, except a call. False: something else.
    async fn serve(&mut self, msg: &Value) -> Result<bool, EngineError> {
        let rpc = &msg["request"]["message"];
        if msg["request"]["subtype"] != "mcp_message" || rpc["method"] == "tools/call" {
            return Ok(false);
        }
        let result = match rpc["method"].as_str() {
            Some("initialize") => json!({
                "protocolVersion": rpc["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")},
            }),
            Some("tools/list") => {
                let tools: Vec<_> = self
                    .tools
                    .iter()
                    .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema}))
                    .collect();
                json!({"tools": tools})
            }
            // A newer Claude Code may first ask what else we speak; this makes it fall back.
            Some(other) if !rpc["id"].is_null() && other != "ping" => {
                let error = json!({"code": -32601, "message": "Method not found"});
                self.answer_mcp(msg, "error", error).await?;
                return Ok(true);
            }
            _ => json!({}),
        };
        self.answer_mcp(msg, "result", result).await?;
        Ok(true)
    }

    async fn request(&mut self, request: Value) -> Result<Value, EngineError> {
        self.next_id += 1;
        let id = format!("highdive-{}", self.next_id);
        self.send(json!({"type": "control_request", "request_id": id, "request": request}))
            .await?;
        loop {
            let msg = self.read().await?;
            let response = &msg["response"];
            if msg["type"] == "control_response" && response["request_id"] == id.as_str() {
                return match response["subtype"].as_str() {
                    Some("success") => Ok(response["response"].clone()),
                    _ => Err(protocol(&response["error"])),
                };
            }
            if !self.serve(&msg).await? {
                self.queue.push_back(msg);
            }
        }
    }

    async fn hello(&mut self, instructions: &str) -> Result<Value, EngineError> {
        // Given here and not as an argument, which other users of this computer could read.
        let request = self.request(json!({
            "subtype": "initialize",
            "systemPrompt": instructions,
            "sdkMcpServers": [SERVER],
            "hooks": {"PostToolUse": [{"matcher": "mcp__highdive__.*", "hookCallbackIds": ["after"]}]},
        }));
        timeout(REQUEST_TIMEOUT, request)
            .await
            .map_err(|_| protocol("timed out while starting"))?
    }

    /// End the running turn, with what the user added and the model has not read.
    async fn cancel(&mut self) {
        self.behind = true;
        let _ = timeout(INTERRUPT_WAIT, async {
            self.request(json!({"subtype": "interrupt", "cancel_queued": true}))
                .await?;
            self.settle().await
        })
        .await;
    }

    /// Every turn ends with one `result`: pass over the rest of one that was given up.
    async fn settle(&mut self) -> Result<(), EngineError> {
        while self.behind {
            let msg = match self.queue.pop_front() {
                Some(msg) => msg,
                None => self.read().await?,
            };
            if msg["type"] == "result" {
                self.behind = false;
            } else if msg["type"] == "control_request" && !self.serve(&msg).await? {
                self.refuse(&msg, "the task has ended").await?;
            }
        }
        Ok(())
    }

    async fn refuse(&mut self, msg: &Value, why: &str) -> Result<(), EngineError> {
        let response = json!({"subtype": "error", "request_id": msg["request_id"], "error": why});
        self.send(json!({"type": "control_response", "response": response}))
            .await
    }

    async fn call_tool(
        &mut self,
        msg: &Value,
        turn: &mut Turn,
        host: &mut impl ToolHost,
    ) -> Result<(), EngineError> {
        if !host.sharing_allowed() {
            self.cancel().await;
            return Err(EngineError::SharingChanged);
        }
        turn.called = true;
        turn.meter.replied();
        host.progress(Phase::CallbackReceived);
        let params = &msg["request"]["message"]["params"];
        let name = params["name"].as_str().unwrap_or_default();
        let (ok, content) = if !self.tools.iter().any(|t| t.name == name) {
            host.progress(Phase::UnknownTool);
            let why = format!("Unknown tool {name:?}. Use only the provided tools.");
            (false, vec![json!({"type": "text", "text": why})])
        } else if !params["arguments"].is_object() {
            host.progress(Phase::InvalidToolArguments);
            let why = "Tool arguments must be a JSON object.";
            (false, vec![json!({"type": "text", "text": why})])
        } else {
            let out = host.call(name, params["arguments"].clone()).await;
            let mut content = vec![json!({"type": "text", "text": out.text})];
            if let Some(image) = &out.image {
                content
                    .push(json!({"type": "image", "data": image.base64(), "mimeType": image.mime}));
            }
            (out.ok, content)
        };
        if let Err(error) = host.desktop_ready().await {
            self.cancel().await;
            return Err(error);
        }
        if !host.sharing_allowed() {
            self.cancel().await;
            return Err(EngineError::SharingChanged);
        }
        // Sent before the result, it is read together with it. No Claude model takes recordings.
        if !host.finished()
            && let Some((text, _)) = host.added()
        {
            self.send(user(json!([words(&format!("{STEERED}\n{text}"))])))
                .await?;
        }
        // The hook that ends the turn runs only after a call that succeeded.
        let failed = !ok && !host.finished();
        self.answer_mcp(
            msg,
            "result",
            json!({"content": content, "isError": failed}),
        )
        .await?;
        turn.meter.sent = Instant::now();
        turn.first_inbound = true;
        host.progress(Phase::ResponseFlushed);
        Ok(())
    }

    async fn handle(
        &mut self,
        msg: Value,
        turn: &mut Turn,
        host: &mut impl ToolHost,
    ) -> Result<Option<Over>, EngineError> {
        let request = &msg["request"];
        match msg["type"].as_str() {
            Some("system") if msg["subtype"] == "init" => {
                let offered: Vec<_> = (msg["tools"].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .collect();
                if let Some(foreign) = offered.iter().find(|t| !t.starts_with(PREFIX)) {
                    let foreign = (*foreign).to_owned();
                    self.cancel().await;
                    return Err(EngineError::Forbidden(Program::Claude, foreign));
                }
                if offered.len() < self.tools.len() {
                    self.cancel().await;
                    return Err(protocol(
                        "it did not take Highdive's tools; update Claude Code",
                    ));
                }
            }
            Some("stream_event") => {
                let event = &msg["event"];
                if event["type"] == "message_start" {
                    if !std::mem::replace(&mut turn.accepted, true) {
                        host.turn_started();
                    }
                    // Only when the hook did not end the turn.
                    if host.finished() {
                        turn.meter.report(host);
                        self.cancel().await;
                        return Ok(Some(Over {
                            text: String::new(),
                            by_itself: false,
                        }));
                    }
                }
                turn.meter.see(event, host);
            }
            Some("assistant") if msg["error"].is_string() => {
                turn.signed_out |= msg["error"] == "authentication_failed";
            }
            Some("assistant") => {
                for block in msg["message"]["content"].as_array().into_iter().flatten() {
                    if let Some(text) = block["text"].as_str().map(str::trim)
                        && !text.is_empty()
                    {
                        host.said(text);
                    }
                }
            }
            Some("control_request") if self.serve(&msg).await? => {}
            Some("control_request") if request["subtype"] == "mcp_message" => {
                self.call_tool(&msg, turn, host).await?;
            }
            Some("control_request") if request["subtype"] == "hook_callback" => {
                // An interrupt instead would tell the model that the user had refused its last call.
                let next = if host.finished() {
                    json!({"continue": false, "stopReason": "The task has ended."})
                } else {
                    json!({})
                };
                self.answer(&msg, next).await?;
            }
            // Permissions and questions are how any other tool would ask to run.
            Some("control_request") => {
                let what = request["subtype"].as_str().unwrap_or_default().to_owned();
                self.refuse(&msg, "Unsupported request").await?;
                self.cancel().await;
                return Err(EngineError::Forbidden(Program::Claude, what));
            }
            Some("result") => {
                turn.meter.report(host);
                let text = msg["result"].as_str().map(str::trim).unwrap_or_default();
                if turn.signed_out {
                    return Err(EngineError::NotSignedIn(Program::Claude));
                }
                if msg["is_error"] == true {
                    let why = match text {
                        "" => msg["errors"][0].as_str().unwrap_or("interrupted"),
                        text => text,
                    };
                    return Err(EngineError::Failed(Program::Claude, why.into()));
                }
                return Ok(Some(Over {
                    text: text.into(),
                    by_itself: true,
                }));
            }
            _ => {}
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
        let mut content = Vec::new();
        if let Some(frame) = frame {
            let source =
                json!({"type": "base64", "media_type": frame.mime, "data": frame.base64()});
            content.push(json!({"type": "image", "source": source}));
        }
        content.push(words(request));
        let mut retried = false;
        'turn: loop {
            host.desktop_ready().await?;
            if !host.sharing_allowed() {
                return Err(EngineError::SharingChanged);
            }
            let sent = Instant::now();
            self.send(user(json!(content))).await?;
            let mut turn = Turn {
                meter: Meter { sent, reply: None },
                first_inbound: true,
                accepted: false,
                called: false,
                signed_out: false,
            };
            let patience = crate::budget::scaled(if retried { NO_ANSWER } else { NO_START });
            loop {
                let msg = match self.queue.pop_front() {
                    Some(msg) => msg,
                    None => tokio::select! {
                        msg = self.read() => msg?,
                        () = host.stopped() => {
                            self.cancel().await;
                            return Ok(String::new());
                        }
                        // Every message restarts the wait; a running tool is not waited on here.
                        () = tokio::time::sleep(patience) => {
                            self.cancel().await;
                            if retried {
                                return Err(EngineError::Failed(
                                    Program::Claude,
                                    "the model did not answer, twice. Try again.".into(),
                                ));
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
                if msg["type"] == "stream_event" && std::mem::take(&mut turn.first_inbound) {
                    host.progress(Phase::FirstInbound);
                }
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

#[cfg(test)]
mod tests;
