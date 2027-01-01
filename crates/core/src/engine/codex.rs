//! The ChatGPT-plan engine: the user's own signed-in Codex, driven through `codex app-server`
//! (JSON-RPC lines over stdio). Highdive never opens Codex's credential files; the CLI
//! uses its own login. The thread has Codex's shell, MCP, file-write and web tools off and
//! only the catalogue registered as dynamic tools, and anything else the model reaches
//! for is refused and cancels the turn. MCP servers from the user's config are switched off
//! on the app-server itself (a thread cannot), and the refusal below is the second layer.
use super::{EngineError, Image, STEERED, ToolHost, ToolSpec};
use crate::recording::Recording;
use crate::task::{Phase, Reply};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fmt::Display,
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout},
    time::timeout,
};

/// Proof that the user chose Codex, which is their agreement to route requests through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    codex_path: Option<PathBuf>,
    /// The model the user picked; Codex's own choice when it is empty or no longer offered.
    model: Option<String>,
}

/// Let the user sign in to their Codex, in the browser. Highdive sees neither password nor token.
/// shortcut: Codex opens that browser itself, so from a Highdive restarted as administrator it has
/// those rights too; start it through the shell if anyone signs in that way.
pub(crate) fn sign_in(codex_path: Option<&std::path::Path>) -> std::io::Result<()> {
    let mut login = launch::login(codex_path).map_err(std::io::Error::other)?;
    // Take its place, so that ending this process ends the sign-in.
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut login));
    #[cfg(not(unix))]
    match login.status()? {
        status if status.success() => Ok(()),
        status => Err(std::io::Error::other(format!(
            "the sign-in ended with {status}"
        ))),
    }
}

impl Consent {
    pub(crate) fn granted(codex_path: Option<PathBuf>, model: Option<String>) -> Self {
        Self { codex_path, model }
    }
}

/// The user's pick while Codex still offers it, else Codex's own default.
fn pick<'a>(models: &'a [Value], chosen: Option<&'a str>) -> Option<&'a str> {
    let offered = |id: &&str| models.iter().any(|m| m["id"] == *id && sees(m));
    chosen.filter(offered).or_else(|| {
        let mut usable = models.iter().filter(|m| sees(m));
        let first = usable.clone().next();
        usable
            .find(|m| m["isDefault"] == true)
            .or(first)
            .and_then(|m| m["id"].as_str())
    })
}

/// A model the agent can use: listed for the user and able to read a screenshot.
fn sees(m: &Value) -> bool {
    m["hidden"] != true
        && m["inputModalities"]
            .as_array()
            .is_none_or(|a| a.iter().any(|i| i == "image"))
}

/// The ids of the listed models that take audio.
fn audio(models: &[Value]) -> impl Iterator<Item = &str> {
    models
        .iter()
        .filter(|m| {
            m["inputModalities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|i| i == "audio"))
        })
        .filter_map(|m| m["id"].as_str())
}

/// Codex features that run commands, read files, reach MCP servers or browse.
const DISABLED_FEATURES: &[&str] = &[
    "shell_tool",
    "view_image",
    "unified_exec",
    "apps",
    "plugins",
    "hooks",
    "image_generation",
    "computer_use",
    "browser_use",
    "in_app_browser",
    "multi_agent",
    "memories",
];

/// Thread items that cannot change the computer. Everything else cancels the turn.
const HARMLESS_ITEMS: &[&str] = &[
    "userMessage",
    "hookPrompt",
    "agentMessage",
    "plan",
    "reasoning",
    "dynamicToolCall",
    "contextCompaction",
];

#[cfg(any(test, feature = "live-codex-test"))]
const PREFERRED_MODEL: &str = "gpt-6-luna";
/// Thread config key that offers our tools to the model directly, not only inside code mode.
const DIRECT_TOOLS: &str = "features.code_mode.direct_only_tool_namespaces";
/// Thread config keys that take away Codex's goal, sleep, question and sub-agent tools, skills and a note. Like
/// DIRECT_TOOLS and CATALOG, another CLI version may not take them, so none is required.
const TOOLS_OFF: [&str; 6] = [
    "features.goals",
    "features.sleep_tool",
    "tools.experimental_request_user_input.enabled",
    "agents.enabled",
    // The list of the user's skills: files the model cannot open here.
    "skills.include_instructions",
    // Every finished task ends with an interrupt, which Codex would report as the user stopping it halfway.
    // Highdive says itself when a request really ended early.
    "agents.interrupt_message",
];
/// Thread config key that replaces Codex's model list, here by one without its built-in tools.
const CATALOG: &str = "model_catalog_json";

fn offers_low_vision(models: &[Value], id: &str) -> bool {
    models.iter().any(|m| {
        m["id"] == id
            && m["hidden"] != true
            && m["inputModalities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|i| i == "image"))
            && m["supportedReasoningEfforts"]
                .as_array()
                .is_some_and(|a| a.iter().any(|e| e["reasoningEffort"] == "low"))
    })
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A model that sends nothing at all for this long, between tool calls, is not coming back.
const NO_ANSWER: Duration = Duration::from_secs(90);

/// The first try gets less: over a connection that silently died nothing ever comes. A long call is
/// silent too while the model writes it (41 s was seen), and asking again would throw it away.
const NO_START: Duration = Duration::from_secs(60);

/// How long a stopped turn gets to acknowledge its interrupt before it is left behind. Whatever
/// the turn still sends is ignored: it is no longer the current turn.
const INTERRUPT_WAIT: Duration = Duration::from_millis(100);

fn protocol(e: impl Display) -> EngineError {
    EngineError::Protocol(e.to_string())
}

/// Times and counts the replies inside one turn: the CLI reports tokens after each reply's calls.
struct Meter {
    /// When the request that the next reply answers went out.
    sent: Instant,
    reply: Reply,
    /// Something of a reply arrived that has not been reported.
    open: bool,
}

impl Meter {
    fn see(&mut self, msg: &Value, host: &mut impl ToolHost) {
        let method = msg["method"].as_str().unwrap_or_default();
        let p = &msg["params"];
        if method == "thread/tokenUsage/updated" {
            let last = &p["tokenUsage"]["last"];
            self.reply.input = last["inputTokens"].as_u64();
            self.reply.cached = last["cachedInputTokens"].as_u64();
            self.reply.output = last["outputTokens"].as_u64();
            self.reply.thinking = last["reasoningOutputTokens"].as_u64();
            self.open = true;
            self.report(host);
        } else if method.starts_with("item/") && p["item"]["type"] != "userMessage" {
            let ms = self.sent.elapsed().as_millis() as u64;
            self.open = true;
            self.reply.first_ms.get_or_insert(ms);
            // A later call of the same reply is only asked for once the earlier one has run.
            if method == "item/tool/call" || p["item"]["type"] == "agentMessage" {
                self.reply.end_ms.get_or_insert(ms);
            }
        }
    }

    /// shortcut: a CLI that sends no token counts gets one record per turn, not per reply.
    fn report(&mut self, host: &mut impl ToolHost) {
        if std::mem::take(&mut self.open) {
            host.progress(Phase::Reply(std::mem::take(&mut self.reply)));
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct UsageWindow {
    pub used_percent: u8,
    pub minutes: Option<u64>,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

/// How much of the plan is used. No money: the plan has no price per request.
#[derive(Debug, PartialEq, Eq)]
pub struct PlanUsage {
    pub plan: Option<String>,
    /// The short window first (primary), then the long one (secondary), when reported.
    pub windows: Vec<UsageWindow>,
}

pub struct Codex<R, W> {
    rx: Lines<BufReader<R>>,
    tx: W,
    next_id: u64,
    queue: VecDeque<Value>,
    thread: String,
    tools: Vec<String>,
    #[cfg(feature = "live-codex-test")]
    trace: Option<std::time::Instant>,
    thinking: crate::Thinking,
    /// Whether the thread's model takes audio, and the recordings of the next turn.
    hears: bool,
    heard: Vec<Recording>,
    /// The model list launch::catalog wrote, kept while its threads may read it.
    catalog: Option<tempfile::TempPath>,
    _child: Option<Child>,
    /// Ends with the session what the child itself started.
    _tree: launch::Tree,
    /// The folder Codex runs from; removed after the child.
    _home: Option<tempfile::TempDir>,
    /// Codex adds the user's AGENTS.md to the conversation.
    coding_notes: bool,
}

/// A signed-in app-server with no thread yet, so it holds nothing of the user's.
pub struct Ahead {
    codex: Codex<ChildStdout, ChildStdin>,
    models: Vec<Value>,
    consent: Consent,
}

impl Ahead {
    /// Whether it was started for what the user has chosen now.
    pub fn fits(&self, consent: &Consent) -> bool {
        self.consent == *consent
    }

    pub async fn open(
        self,
        tools: &[ToolSpec],
        instructions: &str,
        thinking: crate::Thinking,
    ) -> Result<Codex<ChildStdout, ChildStdin>, EngineError> {
        let mut codex = self.codex;
        codex.thinking = thinking;
        let chosen = self.consent.model.as_deref();
        codex
            .open_thread(&self.models, tools, instructions, chosen)
            .await?;
        Ok(codex)
    }
}

impl Codex<ChildStdout, ChildStdin> {
    /// Start Codex and check the sign-in before there is anything to send.
    pub async fn ahead(consent: Consent) -> Result<Ahead, EngineError> {
        let mut codex = Self::launch(&consent).await?;
        let models = codex.handshake().await?;
        Ok(Ahead {
            codex,
            models,
            consent,
        })
    }

    pub async fn spawn(
        consent: &Consent,
        tools: &[ToolSpec],
        instructions: &str,
        thinking: crate::Thinking,
    ) -> Result<Self, EngineError> {
        let ahead = Self::ahead(consent.clone()).await?;
        ahead.open(tools, instructions, thinking).await
    }

    pub async fn models(consent: &Consent) -> Result<Vec<String>, EngineError> {
        let mut codex = Self::launch(consent).await?;
        let models = codex.handshake().await?;
        Ok(models
            .iter()
            .filter(|m| sees(m))
            .filter_map(|m| m["id"].as_str().map(str::to_owned))
            .collect())
    }

    /// The plan's models that take audio. Runs no model.
    pub async fn audio_models(consent: &Consent) -> Result<Vec<String>, EngineError> {
        let mut codex = Self::launch(consent).await?;
        let models = codex.handshake().await?;
        Ok(audio(&models).map(str::to_owned).collect())
    }

    /// Only the agent's opt-in fixture test may use environment consent.
    #[cfg(feature = "live-codex-test")]
    pub async fn live_smoke(
        tools: &[ToolSpec],
        instructions: &str,
    ) -> Result<(Self, String), EngineError> {
        if std::env::var("HIGHDIVE_LIVE_CODEX").as_deref() != Ok("1") {
            return Err(EngineError::NoConsent);
        }
        let mut codex = Self::launch(&Consent::granted(None, None)).await?;
        let models = codex.handshake().await?;
        let requested =
            std::env::var("HIGHDIVE_SMOKE_MODEL").unwrap_or_else(|_| PREFERRED_MODEL.into());
        let model = requested.as_str();
        if !offers_low_vision(&models, model) {
            return Err(protocol(
                "requested image model with low effort unavailable",
            ));
        }
        let started = codex
            .start_thread(
                model,
                tools,
                instructions,
                json!({"model_reasoning_effort":"low"}),
            )
            .await?;
        if started["model"] != model {
            return Err(protocol("unexpected smoke model"));
        }
        codex.trace = Some(std::time::Instant::now());
        Ok((codex, model.into()))
    }

    async fn launch(consent: &Consent) -> Result<Self, EngineError> {
        let (mut command, catalog, home, notes) =
            launch::command(consent.codex_path.as_deref()).await?;
        let (mut child, tree) =
            launch::spawn(&mut command).map_err(|e| EngineError::Launch(e.to_string()))?;
        let (Some(tx), Some(rx)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(EngineError::Launch("no stdio".into()));
        };
        let mut codex = Self::connect(rx, tx, Some(child));
        codex.catalog = catalog;
        codex._tree = tree;
        codex._home = home;
        codex.coding_notes = notes;
        Ok(codex)
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Codex<R, W> {
    /// Talk to an app-server already on the other end of `rx` and `tx`: handshake, require a
    /// ChatGPT login and open the one warm thread. For tests and embedders; the consent gate
    /// belongs to whoever starts the process.
    pub async fn attach(
        rx: R,
        tx: W,
        tools: &[ToolSpec],
        instructions: &str,
    ) -> Result<Self, EngineError> {
        Self::connect(rx, tx, None)
            .start(tools, instructions, None)
            .await
    }

    async fn start(
        mut self,
        tools: &[ToolSpec],
        instructions: &str,
        chosen: Option<&str>,
    ) -> Result<Self, EngineError> {
        let models = self.handshake().await?;
        self.open_thread(&models, tools, instructions, chosen)
            .await?;
        Ok(self)
    }

    fn connect(rx: R, tx: W, child: Option<Child>) -> Self {
        Self {
            rx: BufReader::new(rx).lines(),
            tx,
            next_id: 0,
            queue: VecDeque::new(),
            thread: String::new(),
            tools: Vec::new(),
            #[cfg(feature = "live-codex-test")]
            trace: None,
            thinking: crate::Thinking::default(),
            hears: false,
            heard: Vec::new(),
            catalog: None,
            _child: child,
            _tree: Default::default(),
            _home: None,
            coding_notes: false,
        }
    }

    /// Fixed for the thread: after a change in the middle of one, models ended their turn with the
    /// task unfinished (openai/codex#60133).
    pub fn thinking(&self) -> crate::Thinking {
        self.thinking
    }

    /// Whether the thread's model takes the user's voice itself.
    pub fn hears(&self) -> bool {
        self.hears
    }

    /// What the user said, part of the next turn's input. Only for a model that hears.
    pub fn hear(&mut self, recordings: Vec<Recording>) {
        self.heard = recordings;
    }

    async fn send(&mut self, msg: Value) -> Result<(), EngineError> {
        let mut line = msg.to_string();
        line.push('\n');
        self.tx.write_all(line.as_bytes()).await.map_err(protocol)?;
        self.tx.flush().await.map_err(protocol)?;
        #[cfg(feature = "live-codex-test")]
        if let Some(start) = self.trace {
            crate::note!(
                "{}ms sent {} bytes={}",
                start.elapsed().as_millis(),
                msg["method"].as_str().unwrap_or("tool result"),
                line.len()
            );
        }
        Ok(())
    }

    async fn read(&mut self) -> Result<Value, EngineError> {
        let line = self
            .rx
            .next_line()
            .await
            .map_err(protocol)?
            .ok_or_else(|| protocol("connection closed"))?;
        let msg: Value = serde_json::from_str(&line).map_err(protocol)?;
        #[cfg(feature = "live-codex-test")]
        if let Some(start) = self.trace {
            crate::note!(
                "{}ms recv {} {}",
                start.elapsed().as_millis(),
                msg["method"].as_str().unwrap_or("response"),
                msg["params"]["item"]["type"]
                    .as_str()
                    .or_else(|| msg["params"]["tool"]
                        .as_str()
                        .filter(|name| self.tools.iter().any(|t| t == name)))
                    .unwrap_or("")
            );
        }
        // Startup can arrive during the handshake, before there is a turn to cancel.
        if msg["method"] == "mcpServer/startupStatus/updated" {
            return Err(EngineError::Forbidden("MCP server startup".into()));
        }
        Ok(msg)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, EngineError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"id": id, "method": method, "params": params}))
            .await?;
        let answer = async {
            loop {
                let msg = self.read().await?;
                if msg.get("method").is_some() {
                    self.queue.push_back(msg);
                } else if msg["id"] == id {
                    return match msg.get("error") {
                        Some(e) => Err(protocol(format!("{method}: {}", e["message"]))),
                        None => Ok(msg["result"].clone()),
                    };
                }
            }
        };
        timeout(REQUEST_TIMEOUT, answer)
            .await
            .map_err(|_| protocol(format!("timed out during {method}")))?
    }

    async fn handshake(&mut self) -> Result<Vec<Value>, EngineError> {
        self.request(
            "initialize",
            json!({
                "clientInfo": {"name": "highdive", "title": "Highdive", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"experimentalApi": true},
            }),
        )
        .await?;
        self.send(json!({"method": "initialized", "params": {}}))
            .await?;
        // A cold Codex can time out its first account lookup ("workspace routing discovery"); ask once more.
        let account = match self
            .request("account/read", json!({"refreshToken": false}))
            .await
        {
            Ok(a) => a,
            Err(_) => {
                self.request("account/read", json!({"refreshToken": false}))
                    .await?
            }
        };
        if account["account"]["type"] != "chatgpt" {
            return Err(EngineError::NotSignedIn);
        }
        let models = self.request("model/list", json!({})).await?;
        Ok(models["data"].as_array().cloned().unwrap_or_default())
    }

    /// Needs no thread and no model request.
    pub async fn plan_usage(&mut self) -> Result<PlanUsage, EngineError> {
        let reply = self
            .request(
                "account/rateLimits/read",
                json!({"excludeResetCreditDetails": true}),
            )
            .await?;
        let limits = &reply["rateLimits"];
        let windows = ["primary", "secondary"]
            .iter()
            .filter_map(|k| {
                let w = &limits[k];
                Some(UsageWindow {
                    used_percent: u8::try_from(w["usedPercent"].as_i64()?.clamp(0, 100)).ok()?,
                    minutes: w["windowDurationMins"].as_u64(),
                    resets_at: w["resetsAt"].as_i64(),
                })
            })
            .collect();
        Ok(PlanUsage {
            plan: limits["planType"].as_str().map(str::to_owned),
            windows,
        })
    }

    /// One warm thread for the session, with only the catalogue registered, on the model `pick` chooses.
    async fn open_thread(
        &mut self,
        models: &[Value],
        tools: &[ToolSpec],
        instructions: &str,
        chosen: Option<&str>,
    ) -> Result<(), EngineError> {
        let model = pick(models, chosen).ok_or_else(|| protocol("no model with image input"))?;
        let effort = if offers_low_vision(models, model) {
            // The same as its turns ask for: a thread opened at another one thought less than asked.
            json!({"model_reasoning_effort": self.thinking.name()})
        } else {
            json!({})
        };
        self.hears = audio(models).any(|id| id == model);
        self.start_thread(model, tools, instructions, effort)
            .await?;
        Ok(())
    }

    async fn start_thread(
        &mut self,
        model: &str,
        tools: &[ToolSpec],
        instructions: &str,
        mut config: Value,
    ) -> Result<Value, EngineError> {
        let mut instructions = instructions.to_owned();
        if self.coding_notes {
            instructions.push_str("\n\n");
            instructions.push_str(launch::CODING_NOTES);
        }
        config["web_search"] = json!("disabled");
        // Codex shortens the thread by itself, but only near the model's limit, and every reply reads
        // it all again.
        config["model_auto_compact_token_limit"] = json!(100_000);
        // Codex would tell the model its sandbox is read-only, which it reads as a limit on
        // Highdive's tools. The sandbox stays on; only the model-visible text is dropped.
        config["include_permissions_instructions"] = json!(false);
        config["include_environment_context"] = json!(false);
        // Models listed as code-mode-only would get our tools only inside a script runner, where a
        // screenshot is a string of base64 the model has to decode and show itself. Offer the tools
        // (they are in the default `functions` namespace) directly, so pictures arrive as pictures.
        config[DIRECT_TOOLS] = json!(["functions"]);
        for key in TOOLS_OFF {
            config[key] = json!(false);
        }
        if let Some(catalog) = &self.catalog {
            config[CATALOG] = json!(catalog.to_path_buf());
        }
        let dynamic: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "inputSchema": t.input_schema}))
            .collect();
        let mut params = json!({
            "model": model,
            "modelProvider": "openai",
            "ephemeral": true,
            "cwd": std::env::temp_dir(),
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "environments": [],
            "config": config,
            "baseInstructions": instructions,
            "dynamicTools": dynamic,
        });
        let started = match self.request("thread/start", params.clone()).await {
            // Another CLI version may reject any of these (code_mode as an on/off switch, say).
            // Worse pictures and unused extra tools are better than no task at all.
            Err(EngineError::Protocol(_)) => {
                if let Some(config) = params["config"].as_object_mut() {
                    for key in TOOLS_OFF.into_iter().chain([DIRECT_TOOLS, CATALOG]) {
                        config.remove(key);
                    }
                }
                self.request("thread/start", params).await?
            }
            started => started?,
        };
        self.thread = started["thread"]["id"]
            .as_str()
            .ok_or_else(|| protocol("thread/start returned no thread"))?
            .to_owned();
        self.tools = tools.iter().map(|t| t.name.clone()).collect();
        Ok(started)
    }

    async fn count(
        &mut self,
        turn: &str,
        host: &mut impl ToolHost,
        meter: &mut Meter,
    ) -> Result<(), EngineError> {
        loop {
            let msg = self.read().await?;
            if msg["method"] == "thread/tokenUsage/updated" && msg["params"]["turnId"] == turn {
                meter.see(&msg, host);
                return Ok(());
            }
            self.queue.push_back(msg);
        }
    }

    /// Add what the user said meanwhile to the running turn. The model reads it with the result of
    /// the call that is being answered. False when this CLI does not take it.
    async fn steer(&mut self, turn: &str, text: &str, recordings: &[Recording]) -> bool {
        let text = format!("{STEERED}\n{text}");
        let mut input = vec![json!({"type": "text", "text": text, "text_elements": []})];
        input.extend((recordings.iter()).map(|r| json!({"type": "audio", "url": r.data_url()})));
        let params = json!({"threadId": self.thread, "expectedTurnId": turn, "input": input});
        self.request("turn/steer", params).await.is_ok()
    }

    async fn cancel(&mut self, turn: &str) {
        let params = json!({"threadId": self.thread, "turnId": turn});
        let _ = self.request("turn/interrupt", params).await;
    }

    async fn call_tool(&self, p: &Value, host: &mut impl ToolHost) -> Value {
        host.progress(Phase::CallbackReceived);
        let name = p["tool"].as_str().unwrap_or_default();
        let reject = |why: String| json!({"success": false, "contentItems": [{"type": "inputText", "text": why}]});
        if p["namespace"].is_string() || !self.tools.iter().any(|t| t == name) {
            host.progress(Phase::UnknownTool);
            return reject(format!(
                "Unknown tool {name:?}. Use only the provided tools."
            ));
        }
        if !p["arguments"].is_object() {
            host.progress(Phase::InvalidToolArguments);
            return reject("Tool arguments must be a JSON object.".into());
        }
        let out = host.call(name, p["arguments"].clone()).await;
        let mut items = vec![json!({"type": "inputText", "text": out.text})];
        if let Some(image) = &out.image {
            items.push(json!({"type": "inputImage", "imageUrl": image.data_url()}));
        }
        json!({"success": out.ok, "contentItems": items})
    }

    /// Some(reply) when the turn is over.
    async fn handle(
        &mut self,
        msg: Value,
        turn: &str,
        reply: &mut String,
        host: &mut impl ToolHost,
        first_inbound: &mut bool,
        meter: &mut Meter,
    ) -> Result<Option<String>, EngineError> {
        let Some(method) = msg["method"].as_str() else {
            return Ok(None);
        };
        let p = &msg["params"];
        let ours = p["threadId"] == self.thread && (p["turnId"] == turn || p["turn"]["id"] == turn);
        if ours {
            meter.see(&msg, host);
        }
        match (method, msg.get("id")) {
            ("item/tool/call", Some(id)) => {
                if !host.sharing_allowed() {
                    let _ = timeout(INTERRUPT_WAIT, self.cancel(turn)).await;
                    return Err(EngineError::SharingChanged);
                }
                let result = if ours {
                    self.call_tool(p, host).await
                } else {
                    json!({"success": false, "contentItems": []})
                };
                if let Err(error) = host.desktop_ready().await {
                    let _ = timeout(INTERRUPT_WAIT, self.cancel(turn)).await;
                    return Err(error);
                }
                if !host.sharing_allowed() {
                    let _ = timeout(INTERRUPT_WAIT, self.cancel(turn)).await;
                    return Err(EngineError::SharingChanged);
                }
                if ours
                    && !host.finished()
                    && let Some((text, recordings)) = host.added()
                    && !self.steer(turn, &text, &recordings).await
                {
                    // It runs next instead, on the same thread.
                    host.add_later(text, recordings);
                    let _ = timeout(INTERRUPT_WAIT, self.cancel(turn)).await;
                    return Ok(Some(String::new()));
                }
                self.send(json!({"id": id, "result": result})).await?;
                if ours {
                    meter.sent = Instant::now();
                    host.progress(Phase::ResponseFlushed);
                    *first_inbound = true;
                }
                if ours && host.finished() {
                    // The last reply's token count is on its way; take it before interrupting.
                    let _ = timeout(INTERRUPT_WAIT, self.count(turn, host, meter)).await;
                    let _ = timeout(INTERRUPT_WAIT, self.cancel(turn)).await;
                    return Ok(Some(String::new()));
                }
            }
            // Approvals, elicitations and questions are how shell, patch and MCP calls ask to run.
            (_, Some(id)) => {
                let error = json!({"code": -32601, "message": "Unsupported request"});
                self.send(json!({"id": id, "error": error})).await?;
                if method.contains("pproval")
                    || method.starts_with("mcpServer/")
                    || method == "item/tool/requestUserInput"
                {
                    self.cancel(turn).await;
                    return Err(EngineError::Forbidden(method.into()));
                }
            }
            ("item/started" | "item/completed", None) if ours => {
                let kind = p["item"]["type"].as_str().unwrap_or_default();
                if !HARMLESS_ITEMS.contains(&kind) {
                    self.cancel(turn).await;
                    return Err(EngineError::Forbidden(kind.into()));
                }
                if method == "item/completed" && kind == "agentMessage" {
                    *reply = p["item"]["text"].as_str().unwrap_or_default().to_owned();
                    host.said(reply);
                }
            }
            ("turn/completed", None) if ours => {
                return match p["turn"]["status"].as_str() {
                    Some("completed") => Ok(Some(std::mem::take(reply))),
                    _ => Err(EngineError::Failed(
                        p["turn"]["error"]["message"]
                            .as_str()
                            .unwrap_or("interrupted")
                            .into(),
                    )),
                };
            }
            _ => {}
        }
        Ok(None)
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Codex<R, W> {
    pub async fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> Result<String, EngineError> {
        let mut input = Vec::new();
        if let Some(frame) = frame {
            input.push(json!({"type": "image", "url": frame.data_url()}));
        }
        input.push(json!({"type": "text", "text": request, "text_elements": []}));
        for recording in std::mem::take(&mut self.heard) {
            input.push(json!({"type": "audio", "url": recording.data_url()}));
        }
        let mut retried = false;
        let mut called = false;
        'turn: loop {
            host.desktop_ready().await?;
            if !host.sharing_allowed() {
                return Err(EngineError::SharingChanged);
            }
            let sent = Instant::now();
            let started = self
                .request(
                    "turn/start",
                    json!({"threadId": self.thread, "input": input, "effort": self.thinking.name()}),
                )
                .await?;
            let turn = started["turn"]["id"]
                .as_str()
                .ok_or_else(|| protocol("turn/start returned no turn"))?
                .to_owned();
            host.turn_started();
            let mut first_inbound = true;
            let mut reply = String::new();
            let mut meter = Meter {
                sent,
                reply: Reply::default(),
                open: false,
            };
            let patience = crate::budget::scaled(if retried { NO_ANSWER } else { NO_START });
            loop {
                // Queued messages may predate the flush. Only mark a fresh read.
                let msg = match self.queue.pop_front() {
                    Some(msg) => msg,
                    None => tokio::select! {
                        msg = self.read() => {
                            let msg = msg?;
                            if first_inbound {
                                host.progress(crate::task::Phase::FirstInbound);
                                first_inbound = false;
                            }
                            msg
                        },
                        () = host.stopped() => {
                            let _ = timeout(INTERRUPT_WAIT, self.cancel(&turn)).await;
                            return Ok(String::new());
                        }
                        // Every message restarts the wait; a running tool is not waited on here.
                        () = tokio::time::sleep(patience) => {
                            let _ = timeout(INTERRUPT_WAIT, self.cancel(&turn)).await;
                            if retried {
                                return Err(EngineError::Failed(
                                    "the model did not answer, twice. Try again.".into(),
                                ));
                            }
                            retried = true;
                            host.progress(Phase::NoAnswer);
                            // The thread keeps what ran, so it must not be asked to start over.
                            if called {
                                input = vec![json!({"type": "text", "text": "[No answer arrived. Continue from the current state; do not repeat actions that ran.]", "text_elements": []})];
                            }
                            continue 'turn;
                        }
                    },
                };
                called |= msg["method"] == "item/tool/call";
                let completed = msg["method"] == "turn/completed";
                if let Some(done) = self
                    .handle(msg, &turn, &mut reply, host, &mut first_inbound, &mut meter)
                    .await?
                {
                    meter.report(host);
                    if completed && let Some(note) = host.carry_on(&done) {
                        input = vec![json!({"type": "text", "text": note, "text_elements": []})];
                        continue 'turn;
                    }
                    return Ok(done);
                }
            }
        }
    }
}

mod launch;
#[cfg(test)]
mod tests;
