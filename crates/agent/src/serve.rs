//! The worker behind the daemon: it owns the desktop and the engine and runs each request the daemon
//! hands over as one task, reporting every tool call and asking the user for approvals through the
//! control socket.
use crate::{
    agent::{Agent, Outcome},
    desktop::Desktop,
    engine::{Engine, ToolResult},
    run::Tools,
    supervisor::Supervisor,
};
use highdive_core::{
    action::{
        Button, Context, Control, Display, Effect, ElementOp, InputEvent, MemoryChange, Open,
        Preview, Text, Window,
    },
    engine::EngineError,
    task::{
        Answer, EndKind, Ended, Job, JobKind, Jobs, MAX_LINE_TEXT, MAX_RESULT, Phase, TaskEvent,
        ToolCall, clip, clip_to,
    },
};
use highdive_core::{
    chats,
    recording::{IN_RECORDING, Recording},
};
use serde_json::json;
use std::{
    io,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex as AsyncMutex, Semaphore, mpsc::UnboundedReceiver, oneshot},
    time::timeout,
};

/// How long an approval prompt waits for the user before it counts as a no.
pub const APPROVAL_WAIT: Duration = Duration::from_secs(60);

/// How often a running task checks that its provider is still the chosen one: each check reads and
/// parses the settings file. Every send checks as well.
const SHARING_POLL: Duration = Duration::from_millis(250);

/// What a stopped task gets to finish by itself (an effect already on its way) before it is
/// dropped and the stop is reported. An engine that waits for a model never finishes in time.
const WIND_DOWN: Duration = Duration::from_millis(50);

const NEW_AFTER_STOP: &str =
    "This task began a new conversation: the last task did not stop in time.";
const NEW_AFTER_ERROR: &str =
    "This task began a new conversation: the last one ended with an error.";
const NEW_AFTER_CHANGE: &str =
    "This task began a new conversation: your settings or memories changed.";
const NEW_AFTER_SHARING: &str =
    "This task began a new conversation: sharing with the AI provider was turned off.";
const NEW_AFTER_QUIET: &str = "This task began a new conversation: more than two hours had passed.";

fn record_session(state: &'static str, why: &'static str) {
    highdive_core::debuglog::record(highdive_core::debuglog::Entry::Session { state, why });
}

/// Which of the notices about a lost conversation this is.
fn lost_because(notice: &str) -> &'static str {
    match notice {
        NEW_AFTER_STOP => "stopped",
        NEW_AFTER_ERROR => "error",
        NEW_AFTER_CHANGE => "settings_changed",
        NEW_AFTER_SHARING => "sharing_off",
        NEW_AFTER_QUIET => "quiet",
        _ => "other",
    }
}

/// A conversation that a session hands to the one replacing it.
pub type Past = Box<dyn std::any::Any + Send>;

/// What becomes of a session after a task that failed or had to be dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// It goes on as it is.
    Keep,
    /// It is made anew before the next request, and takes the conversation over.
    Rebuild,
    /// It goes, with its conversation.
    Forget,
}

/// How the running task was left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    Ended,
    Dropped,
    Revoked,
}

/// A fresh check that the configured destination may still receive task data.
pub type Sharing = Arc<dyn Fn() -> bool + Send + Sync>;

/// Said when a recording reaches a model that takes none.
pub(crate) const CANNOT_HEAR: &str = "Nothing was sent: this AI model cannot hear. Choose a model marked Audio under Model in Settings, or another way to hear under Voice and microphone.";

/// Something that runs one request after another and keeps its conversation between them.
pub trait Session {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>>;
    /// Run a live model's tool call.
    fn replay(&mut self, _call: ToolCall) -> impl Future<Output = io::Result<Outcome>> {
        async { Err(io::Error::other("this session cannot act by itself")) }
    }
    /// Take a filtered view, which the desktop publishes while one is wanted.
    fn view(&mut self) -> impl Future<Output = io::Result<()>> {
        async { Err(io::Error::other("this session cannot look")) }
    }
    /// Whether the session still matches the config (engine, consent, key) and its desktop is still
    /// there: one that does not is dropped before the next request, which then starts a new one or
    /// says why it cannot. Async, so that a stop does not wait for the desktop's keyring.
    fn reusable(&self) -> impl Future<Output = bool> {
        async { true }
    }
    /// What becomes of it after a task that failed with `error`, or was dropped unfinished (None).
    fn after(&self, _error: Option<&io::Error>) -> After {
        After::Forget
    }
    /// How long a stopped task is given to end by itself.
    fn wind_down(&self) -> Duration {
        WIND_DOWN
    }
    /// The conversation, for the session that replaces this one. It may be refused there.
    fn past(&mut self) -> Option<Past> {
        None
    }
    /// Go on with the conversation of the session before. False: it cannot.
    fn resume(&mut self, _past: Past) -> bool {
        false
    }
    /// Whether it started a new conversation by itself since this was last asked.
    fn forgot(&mut self) -> bool {
        false
    }
    /// A live model's request is over: Highdive's own pointer leaves the screen.
    fn live_over(&mut self) -> impl Future<Output = ()> {
        async {}
    }
    /// A request is likely to follow soon: get ready without sending anything of the user's.
    fn warm(&self) {}
    /// No guard is needed for a session that does not send data to a provider.
    fn sharing(&self) -> Option<Sharing> {
        None
    }
    /// Whether a correction typed while a task runs can reach it; otherwise it queues.
    fn steerable(&self) -> bool {
        false
    }
    /// Whether the model takes the user's voice itself.
    fn hears(&self) -> bool {
        false
    }
    /// What the user said, part of the next `ask`. Only for a session that hears.
    fn hear(&mut self, _recordings: Vec<Recording>) {}
    /// The task was stopped, paused or failed: take down what it left on screen.
    fn interrupted(&mut self) -> impl Future<Output = ()> {
        async {}
    }
}

impl<E: Engine, D: Desktop> Session for Agent<E, D> {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>> {
        self.run_admitted(request)
    }

    fn replay(&mut self, call: ToolCall) -> impl Future<Output = io::Result<Outcome>> {
        crate::replay::replay(&mut self.tools, call)
    }

    fn view(&mut self) -> impl Future<Output = io::Result<()>> {
        crate::replay::view(&mut self.tools)
    }

    fn steerable(&self) -> bool {
        self.engine.steerable()
    }

    fn hears(&self) -> bool {
        self.engine.hears()
    }

    fn hear(&mut self, recordings: Vec<Recording>) {
        self.engine.hear(recordings);
    }

    async fn live_over(&mut self) {
        self.tools.release_marks().await;
    }

    async fn interrupted(&mut self) {
        self.tools.clear_overlay().await;
        // A round dropped mid-flight was still sent: count what it used before the session goes.
        let _ = self.bill(true);
    }
}

struct Active {
    events: tokio::sync::mpsc::UnboundedSender<TaskEvent>,
    answers: Arc<AsyncMutex<UnboundedReceiver<Answer>>>,
    /// Results go to a live model, which gets them no other way: whole, also what was pasted.
    live: bool,
}

/// Where the running task reports to. Tools made by [`Link::tools`] show their calls and ask the
/// user's approval through whichever task is current.
#[derive(Clone)]
pub struct Link {
    active: Arc<Mutex<Option<Active>>>,
    /// Reset by the serial worker per job. Only its tools can mark adapter entry.
    text_attempted: Arc<AtomicBool>,
    remembered: Arc<Mutex<Vec<String>>>,
    /// The daemon's own, so a stop from the socket reaches the tools without this thread.
    pub(crate) supervisor: Supervisor,
    wait: Duration,
    /// Numbers the prompts, so an answer belongs to one action and a late one allows nothing.
    prompts: Arc<AtomicU64>,
}

impl Link {
    pub fn new(supervisor: Supervisor) -> Self {
        Self {
            active: Arc::default(),
            text_attempted: Arc::default(),
            remembered: Arc::default(),
            supervisor,
            wait: APPROVAL_WAIT,
            prompts: Arc::default(),
        }
    }

    pub fn with_approval_wait(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    // Blocking reads can outlive Stop. Pin their diagnostics to this job only.
    pub(crate) fn task_sender(&self) -> Option<tokio::sync::mpsc::UnboundedSender<TaskEvent>> {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| a.events.clone())
    }

    pub(crate) fn event(&self, event: TaskEvent) {
        if let Some(active) = &*self.active.lock().unwrap() {
            let _ = active.events.send(event);
        }
    }

    fn live(&self) -> bool {
        (self.active.lock().unwrap().as_ref()).is_some_and(|active| active.live)
    }

    fn finish(&self, outcome: io::Result<Outcome>) -> Ended {
        if let Err(error) = &outcome
            && let Some(error) = error
                .get_ref()
                .and_then(|e| e.downcast_ref::<EngineError>())
        {
            let phase = match error {
                EngineError::NoConsent | EngineError::SharingChanged => Phase::SharingDenied,
                EngineError::DesktopUnavailable(_) => Phase::DesktopUnavailable,
                EngineError::Launch(..) => Phase::EngineLaunchFailed,
                EngineError::NotSignedIn(_) => Phase::SignInRequired,
                EngineError::Forbidden(..) => Phase::ForbiddenTool,
                EngineError::Protocol(..) => Phase::ProtocolError,
                EngineError::Failed(..) => Phase::EngineFailed,
            };
            self.event(TaskEvent::Progress { phase });
        }
        *self.active.lock().unwrap() = None;
        let text_attempted = self.text_attempted.swap(false, Ordering::Relaxed);
        let mut end = describe(outcome);
        if end.kind == EndKind::Failed && text_attempted {
            // Put the warning first so a long error doesn't hide it in the bar.
            end.text = format!(
                "Some text may already have been entered. Check the app before retrying. {}",
                end.text
            );
        }
        let remembered = std::mem::take(&mut *self.remembered.lock().unwrap()).join("\n");
        end.text = clip(&end.text);
        if !remembered.is_empty() {
            // Room for the notice first, so a long reply cannot cut it off.
            let room = MAX_LINE_TEXT.saturating_sub(remembered.chars().count() + 1);
            let text = clip_to(&end.text, room, &format!("\n{remembered}"));
            end.text = clip(&format!("{text}\n{remembered}"));
        }
        end
    }

    /// What the task waits for the user to do, shown until the returned value is dropped.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))] // Windows holds tasks up so far.
    pub(crate) fn waiting(&self) -> Waiting {
        Waiting {
            link: self.clone(),
            told: "",
        }
    }

    /// Waits for the client's answer without holding the runtime, so a stop (or the Escape watcher)
    /// on the same thread still runs; no client, no answer, no time, a stop or a pause is a no.
    fn approve(&self, preview: &Preview) -> impl Future<Output = bool> + Send + use<> {
        let text = clip(&prompt(preview));
        let active = self
            .active
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| (a.events.clone(), a.answers.clone()));
        let id = self.prompts.fetch_add(1, Ordering::SeqCst) + 1;
        let (supervisor, wait) = (self.supervisor.clone(), self.wait);
        async move {
            let Some((events, answers)) = active else {
                return false;
            };
            let question = text.clone();
            let _ = events.send(TaskEvent::Approve { text, id });
            let mut answers = answers.lock().await;
            let deadline = tokio::time::sleep(wait);
            tokio::pin!(deadline);
            let allowed = loop {
                tokio::select! {
                    () = &mut deadline => break false,
                    // Neither state is a yes.
                    () = supervisor.interrupted() => break false,
                    answer = answers.recv() => match answer {
                        Some(Answer { id: answered, yes }) if answered == id => break yes,
                        Some(_) => {}
                        None => break false,
                    },
                }
            };
            chats::record(json!({"event": "asked", "question": question, "allowed": allowed}));
            allowed
        }
    }

    pub fn tools<D: Desktop>(&self, desktop: D) -> Tools<D> {
        let (approve, observe) = (self.clone(), self.clone());
        let progress = self.clone();
        let announce = self.clone();
        let answer = self.clone();
        let remembered = self.remembered.clone();
        let attempted = self.text_attempted.clone();
        Tools::new(desktop, move |preview| approve.approve(preview))
            .with_progress(move |phase| progress.event(TaskEvent::Progress { phase }))
            .with_chat(chats::record)
            .with_text_dispatch(move || attempted.store(true, Ordering::Relaxed))
            .with_answer(move |text| answer.event(TaskEvent::Answer { text: clip(text) }))
            .with_memory_notice(move |line| remembered.lock().unwrap().push(line))
            .with_supervisor(self.supervisor.clone())
            .with_announcement(move |preview| {
                let context = preview.context();
                let text = match &preview.action().effect {
                    Effect::Input(_) if highdive_core::risk::sending(context) => {
                        format!("Sending message{}", place(context.window.as_ref()))
                    }
                    _ => format!("Running: {}", prompt(preview)),
                };
                announce.event(TaskEvent::Risky { text: clip(&text) });
            })
            .with_observer(move |call, result: Option<&ToolResult>| {
                observe.event(match result {
                    None => TaskEvent::Call { text: clip(call) },
                    Some(r) => TaskEvent::Result {
                        ok: r.ok,
                        text: if observe.live() {
                            r.text.chars().take(MAX_RESULT).collect()
                        } else if call == "clipboard_read" && r.ok {
                            "read clipboard text".into()
                        } else {
                            clip(&r.text)
                        },
                    },
                });
            })
    }
}

/// A wait that only the user can end. Dropping it says it is over, also when a stop dropped the
/// task in the middle of it.
pub(crate) struct Waiting {
    link: Link,
    told: &'static str,
}

impl Waiting {
    /// Say what is waited for, unless that was said already.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub(crate) fn tell(&mut self, text: &'static str, administrator: bool) {
        if std::mem::replace(&mut self.told, text) != text {
            self.link.event(TaskEvent::Waiting {
                text: text.into(),
                administrator,
            });
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.tell("", false);
    }
}

async fn sharing_revoked(sharing: Option<Sharing>, checks: &Arc<Semaphore>) {
    let Some(allowed) = sharing else {
        return std::future::pending().await;
    };
    loop {
        // A blocking config read can outlive a canceled poll. Keep one pending read per worker.
        let Ok(permit) = checks.clone().acquire_owned().await else {
            return;
        };
        let allowed = allowed.clone();
        let check = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            allowed()
        });
        if !check.await.unwrap_or(false) {
            return;
        }
        tokio::time::sleep(SHARING_POLL).await;
    }
}

/// Longest app, title, control or option name in a question, and longest path or address.
const NAME: usize = 40;
const PATH: usize = 80;
/// Longest command in a question; of a longer one, the start and the end.
const COMMAND: usize = 200;

/// What is about to happen and what it lands on, in a sentence. Typed text is shown only where it runs
/// as a command, since the command is what is approved, and never a secret.
pub(crate) fn prompt(preview: &Preview) -> String {
    question(&preview.action().effect, preview.context(), preview.keys())
}

fn question(effect: &Effect, context: &Context, keys: &str) -> String {
    let what = match effect {
        Effect::Observe => "look at the screen".into(),
        Effect::ClipboardRead => "read the clipboard".into(),
        Effect::ClipboardWrite(text) => format!("copy {} to the clipboard", amount(text)),
        Effect::Input(event) => input(event, context, keys),
        Effect::Open(Open::App { name, .. }) => format!("open the app {}", name_of(name)),
        Effect::Open(Open::Url(url)) => format!("open the address {}", path_of(url)),
        Effect::Open(Open::Program(path)) => format!("open the program {}", path_of(path)),
        Effect::Open(Open::File(path)) => format!("open the file {}", path_of(path)),
        Effect::Open(Open::Folder(path)) => format!("open the folder {}", path_of(path)),
        Effect::Control(control) => match control {
            Control::Focus { app, .. } => format!("switch to a window of {}", name_of(app)),
            Control::VolumeUp => "turn the volume up".into(),
            Control::VolumeDown => "turn the volume down".into(),
            Control::VolumeSet(percent) => format!("set the volume to {percent}%"),
            Control::ToggleMute => "mute or unmute the sound".into(),
            Control::PlayPause => "play or pause media".into(),
            Control::Next => "skip to the next track".into(),
            Control::Previous => "go to the previous track".into(),
        },
        Effect::Display(Display::Annotate { .. }) => "draw on the screen".into(),
        Effect::Display(Display::Pointer { .. }) => "show Highdive's pointer".into(),
        Effect::Display(Display::Subtitles(_)) => "change how subtitles look".into(),
        Effect::Network(path) => format!(
            "reach {} over the network, which signs you in to that computer",
            path_of(path)
        ),
        Effect::Files(files) => {
            let count = files.paths.len();
            let mut what = format!("{} {count} item", files.verb);
            if count != 1 {
                what.push('s');
            }
            if files.destroys > 0 && !matches!(files.verb, "delete" | "overwrite") {
                what.push_str(&format!(", overwriting {}", files.destroys));
            }
            if files.hidden {
                what.push_str(" (hidden)");
            }
            if files.program {
                what.push_str(" (a program file)");
            }
            // A move or copy is "from\0to": each end is bounded by itself, so neither is cut away.
            // Two ends each, so one item fewer is shown to fit the bar.
            let shown = if files.paths.iter().any(|p| p.contains('\0')) {
                2
            } else {
                3
            };
            let names: Vec<_> = files
                .paths
                .iter()
                .take(shown)
                .map(|p| p.split('\0').map(path_of).collect::<Vec<_>>().join(" to "))
                .collect();
            what = format!("{what}: {}", names.join(", "));
            if count > shown {
                what.push_str(&format!(" and {} more", count - shown));
            }
            what
        }
        // What will be remembered is what is approved, so it is shown whole.
        Effect::Memory(MemoryChange::Save(text)) => format!("remember {}", all_of(text)),
        // The new text first: the end of a long question is what a screen cuts off.
        Effect::Memory(MemoryChange::Replace { from, to }) => {
            format!("remember {} in place of {}", all_of(to), all_of(from))
        }
        Effect::Memory(MemoryChange::Forget(text)) => format!("forget {}", all_of(text)),
    };
    format!("{what}{}", place(context.window.as_ref()))
}

fn input(event: &InputEvent, context: &Context, keys: &str) -> String {
    let element = context.element.as_ref();
    let runs = highdive_core::risk::in_terminal(context)
        || element.is_some_and(|e| e.structure.runs_typed);
    let amount = |text: &Text| match quoted(&text.text, COMMAND) {
        Some(command) if runs && !text.sensitive => command,
        _ => amount(text),
    };
    let name = element.and_then(|e| quoted(&e.name, NAME));
    let control = || name.clone().unwrap_or_else(|| "an unnamed control".into());
    let after = |word: &str| {
        name.as_ref()
            .map_or(String::new(), |n| format!(" {word} {n}"))
    };
    let keys = |codes: &[u32]| match keys {
        "" => key_names(codes),
        keys => keys.to_owned(),
    };
    match event {
        InputEvent::Move { .. } => "move the pointer".into(),
        InputEvent::Click(button) | InputEvent::DoubleClick(button) => {
            let double = matches!(event, InputEvent::DoubleClick(_));
            let verb = match (button, double) {
                (Button::Left, false) => "click",
                (Button::Left, true) => "double-click",
                (Button::Right, false) => "right-click",
                (Button::Right, true) => "double right-click",
                (Button::Middle, false) => "middle-click",
                (Button::Middle, true) => "double middle-click",
            };
            match element {
                Some(_) => format!("{verb} {}", control()),
                None => verb.into(),
            }
        }
        InputEvent::Scroll { .. } => "scroll".into(),
        InputEvent::Drag { .. } => format!("drag{}", after("from")),
        InputEvent::Chord(codes) => format!("press {}{}", keys(codes), after("on")),
        InputEvent::Hold(codes) => format!("hold down {}{}", keys(codes), after("on")),
        InputEvent::Text(text) => {
            format!("type {}{}{}", amount(text), acting(text), after("into"))
        }
        InputEvent::Element(op) => match op {
            ElementOp::Replace(text) => format!(
                "replace the text of {} with {}{}",
                control(),
                amount(text),
                acting(text)
            ),
            ElementOp::Number(_) => format!("change the value of {}", control()),
            ElementOp::SelectText => format!("select the text in {}", control()),
            ElementOp::Select => format!("select {}", control()),
            ElementOp::Choose(item) => {
                let item = if item.sensitive {
                    "a secret".into()
                } else {
                    quoted(&item.text, NAME).unwrap_or_else(|| "an unnamed option".into())
                };
                let list = name.map_or("a list".into(), |n| format!("the list {n}"));
                format!("choose {item} in {list}")
            }
        },
    }
}

/// The keys that sit in the same place on every layout, for a chord that came without names.
fn key_names(codes: &[u32]) -> String {
    let names = codes.iter().map(|code| match code {
        1 => "Escape",
        15 => "Tab",
        28 | 96 => "Enter",
        29 | 97 => "Ctrl",
        42 | 54 => "Shift",
        56 | 100 => "Alt",
        57 => "Space",
        111 => "Delete",
        125 | 126 => "Super",
        _ => "a key",
    });
    names.collect::<Vec<_>>().join("+")
}

fn amount(text: &Text) -> String {
    match text.text.chars().count() {
        _ if text.sensitive => "a secret".into(),
        1 => "1 character".into(),
        n => format!("{n} characters"),
    }
}

/// The keys among typed text that act by themselves.
fn acting(text: &Text) -> &'static str {
    let enter = text.text.contains(['\n', '\r']);
    match (enter, text.text.contains('\t')) {
        (true, true) => ", including Tab and Enter,",
        (true, false) => ", including Enter,",
        (false, true) => ", including Tab,",
        (false, false) => "",
    }
}

fn place(window: Option<&Window>) -> String {
    let Some(window) = window else {
        return String::new();
    };
    match (quoted(&window.app, NAME), quoted(&window.title, NAME)) {
        (Some(app), Some(title)) => format!(" in {app} (window {title})"),
        (Some(app), None) => format!(" in {app}"),
        (None, Some(title)) => format!(" in the window {title}"),
        (None, None) => String::new(),
    }
}

fn name_of(name: &str) -> String {
    quoted(name, NAME).unwrap_or_else(|| "with no name".into())
}

fn path_of(path: &str) -> String {
    quoted(path, PATH).unwrap_or_else(|| "with no name".into())
}

fn all_of(text: &str) -> String {
    quoted(text, usize::MAX).unwrap_or_else(|| "nothing".into())
}

/// Text from an app or the model inside a question: quoted, on one line, at most `max` characters
/// with the middle left out, and unable to close its quote or reorder the words around it. None when
/// nothing visible is left.
fn quoted(text: &str, max: usize) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: Vec<char> = line
        .chars()
        .filter(|&c| !c.is_control() && !unseen(c))
        .map(|c| match c {
            '"' | '“' | '”' | '„' | '‟' | '＂' => '\'',
            c => c,
        })
        .collect();
    if clean
        .iter()
        .all(|c| matches!(c, ' ' | '\u{200c}' | '\u{200d}'))
    {
        return None;
    }
    let short: String = if clean.len() > max {
        let tail = max / 3;
        let head = clean[..max - tail - 1].iter();
        head.chain(&['…'])
            .chain(&clean[clean.len() - tail..])
            .collect()
    } else {
        clean.iter().collect()
    };
    // An isolate of our own keeps right-to-left names from moving the English around them.
    Some(format!("“\u{2068}{short}\u{2069}”"))
}

/// Characters that draw nothing, or change the order of the characters around them. The zero-width
/// joiners stay: several scripts and emoji need them.
fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

fn ended(kind: EndKind, text: impl Into<String>, success: bool) -> Ended {
    Ended {
        kind,
        text: text.into(),
        success,
    }
}

fn describe(outcome: io::Result<Outcome>) -> Ended {
    match outcome {
        Ok(Outcome::Done { summary, success }) => ended(EndKind::Done, summary, success),
        Ok(Outcome::Partial(text)) => ended(EndKind::Partial, text, false),
        Ok(Outcome::Asked(question)) => ended(EndKind::Asked, question, false),
        Ok(Outcome::Said(text)) => {
            let mut reply = ended(EndKind::Said, text, false);
            reply.success = reply.succeeded();
            reply
        }
        Ok(Outcome::Paused(text)) => ended(EndKind::Paused, text, false),
        Ok(Outcome::Stopped) => ended(EndKind::Stopped, "Stopped", false),
        Ok(Outcome::Refused(why)) => ended(EndKind::Refused, why, false),
        Err(e) => ended(EndKind::Failed, e.to_string(), false),
    }
}

/// How a task ended, for the saved chat.
fn saved_end(end: &Ended) {
    chats::record(json!({
        "event": "end", "how": end.kind, "success": end.success, "text": end.text,
    }));
}

fn sharing_refusal() -> (io::Result<Outcome>, Left) {
    (
        Ok(Outcome::Refused(EngineError::SharingChanged.to_string())),
        Left::Revoked,
    )
}

fn task_result(outcome: io::Result<Outcome>) -> (io::Result<Outcome>, Left) {
    match outcome {
        Err(error)
            if matches!(
                error
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<EngineError>()),
                Some(EngineError::SharingChanged)
            ) =>
        {
            sharing_refusal()
        }
        outcome => (outcome, Left::Ended),
    }
}

/// A stopped task gets a moment to end by itself, then is dropped: the stop is reported either way.
async fn wind_down(
    task: Pin<&mut impl Future<Output = io::Result<Outcome>>>,
    grace: Duration,
) -> (io::Result<Outcome>, Left) {
    // One that failed on its way out is no more to be trusted than one that never ended.
    let left = match timeout(grace, task).await {
        Ok(Ok(_)) => Left::Ended,
        Ok(failed) => match task_result(failed).1 {
            Left::Revoked => Left::Revoked,
            _ => Left::Dropped,
        },
        Err(_) => Left::Dropped,
    };
    (Ok(Outcome::Stopped), left)
}

/// The session for the next request: the previous one if it still holds, else a new one, with
/// whether a conversation was left behind. `past` is kept until a session exists to take it.
async fn prepare_session<S: Session, F>(
    previous: Option<S>,
    stale: bool,
    past: &mut Option<Option<Past>>,
    make: impl FnOnce(oneshot::Sender<Sharing>) -> F,
    cancel: &mut oneshot::Receiver<()>,
    supervisor: &Supervisor,
    checks: &Arc<Semaphore>,
) -> Result<(S, bool), Ended>
where
    F: Future<Output = Result<S, String>>,
{
    let (startup, guard) = oneshot::channel();
    let prepare = async {
        if let Some(mut live) = previous {
            if !stale && live.reusable().await {
                return Ok((live, false));
            }
            *past = Some(live.past());
        }
        let mut made = make(startup).await?;
        let left_behind = past
            .take()
            .is_some_and(|past| !past.is_some_and(|past| made.resume(past)));
        Ok((made, left_behind))
    };
    let revoked = async { sharing_revoked(guard.await.ok(), checks).await };
    tokio::select! {
        biased;
        _ = cancel => Err(ended(EndKind::Stopped, "Stopped", false)),
        () = supervisor.stopped() => Err(ended(EndKind::Stopped, "Stopped", false)),
        () = revoked => {
            supervisor.stop_current();
            Err(describe(sharing_refusal().0))
        }
        made = prepare => made.map_err(|why: String| {
            if why.is_empty() {
                ended(EndKind::Stopped, "Stopped", false)
            } else {
                ended(EndKind::Failed, clip(&why), false)
            }
        }),
    }
}

/// Runs the tasks of `jobs` on a runtime of its own until the daemon goes away. `make` builds the
/// session on the first request (and again after a failure), so a daemon starts without a desktop.
pub fn worker<S, F>(mut make: impl FnMut(Link) -> F + Send + 'static) -> impl FnOnce(Jobs) + Send
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    worker_with_startup_sharing(move |link, _| make(link), || {})
}

/// Lets the factory install the destination guard before it waits for the provider or desktop.
/// `ahead` runs when a request is likely and no session exists yet.
pub(crate) fn worker_with_startup_sharing<S, F>(
    make: impl FnMut(Link, oneshot::Sender<Sharing>) -> F + Send + 'static,
    ahead: impl FnMut() + Send + 'static,
) -> impl FnOnce(Jobs) + Send
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    move |jobs| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the agent");
        runtime.block_on(serve_with_startup_sharing(jobs, make, ahead));
    }
}

pub async fn serve<S, F>(jobs: Jobs, mut make: impl FnMut(Link) -> F)
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    serve_with_startup_sharing(jobs, move |link, _| make(link), || {}).await
}

async fn serve_with_startup_sharing<S, F>(
    mut jobs: Jobs,
    mut make: impl FnMut(Link, oneshot::Sender<Sharing>) -> F,
    mut ahead: impl FnMut(),
) where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    let supervisor = jobs.supervisor();
    let (link, mut session): (Link, Option<S>) = (Link::new(supervisor.clone()), None);
    let sharing_checks = Arc::new(Semaphore::new(1));
    // A session to make anew, the conversation between two of them, whether there is one to lose,
    // and what the user has not been told about losing it.
    let (mut stale, mut past, mut talked, mut lost) = (false, None, false, None);
    loop {
        let job = tokio::select! {
            biased;
            job = jobs.next() => job,
            () = supervisor.opened() => {
                match &session {
                    Some(live) => live.warm(),
                    None => ahead(),
                }
                continue;
            }
            () = supervisor.live_ended() => {
                if let Some(live) = &mut session {
                    live.live_over().await;
                }
                continue;
            }
        };
        let Some(Job {
            request,
            recording,
            kind,
            events,
            answers,
            mut cancel,
            stops,
        }) = job
        else {
            break;
        };
        // A stop belongs to the task it stopped; the count is read after the reset so that a stop
        // racing the reset is either seen here or leaves the state stopped for the task.
        supervisor.reset();
        if supervisor.stops() != stops {
            let _ = events.send(TaskEvent::End(ended(EndKind::Stopped, "Stopped", false)));
            continue;
        }
        link.text_attempted.store(false, Ordering::Relaxed);
        link.remembered.lock().unwrap().clear();
        // None held and none to hand on: the model knows nothing of what was said before. A live
        // model's step comes in the middle of its talk.
        if session.is_none() && past.is_none() && kind == JobKind::Ask {
            chats::new_conversation();
        }
        if kind == JobKind::Ask {
            let (provider, model) = highdive_core::engine_ids();
            let text = if recording.is_some() {
                chats::SPOKEN
            } else {
                &request
            };
            chats::record(json!({
                "event": "user", "text": text, "provider": provider, "model": model,
                "thinking": highdive_core::request_settings().ok().map(|s| s.thinking.name()),
                "version": env!("CARGO_PKG_VERSION"), "system": std::env::consts::OS,
                "session": std::env::var("XDG_SESSION_TYPE").ok(),
            }));
        }
        *link.active.lock().unwrap() = Some(Active {
            events: events.clone(),
            answers: Arc::new(AsyncMutex::new(answers)),
            live: matches!(kind, JobKind::Tool(_)),
        });
        let ready = prepare_session(
            session.take(),
            std::mem::take(&mut stale),
            &mut past,
            |startup| make(link.clone(), startup),
            &mut cancel,
            &supervisor,
            &sharing_checks,
        )
        .await;
        match ready {
            Ok((made, left_behind)) => {
                session = Some(made);
                if left_behind && std::mem::take(&mut talked) {
                    lost = Some(NEW_AFTER_CHANGE);
                }
            }
            Err(end) => {
                if end.kind == EndKind::Refused {
                    past = None;
                    lost = std::mem::take(&mut talked).then_some(NEW_AFTER_SHARING);
                }
                if end.kind == EndKind::Failed {
                    link.event(TaskEvent::Progress {
                        phase: Phase::SessionStartFailed,
                    });
                }
                saved_end(&end);
                let _ = events.send(TaskEvent::End(end));
                *link.active.lock().unwrap() = None;
                continue;
            }
        }
        if !matches!(
            cancel.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ) {
            *link.active.lock().unwrap() = None;
            continue;
        }
        if kind == JobKind::View {
            let live = session.as_mut().expect("just made");
            let seen = tokio::select! {
                biased;
                () = supervisor.stopped() => false,
                seen = live.view() => seen.is_ok(),
            };
            let kind = if seen { EndKind::Done } else { EndKind::Failed };
            let _ = events.send(TaskEvent::End(ended(kind, "", seen)));
            *link.active.lock().unwrap() = None;
            continue;
        }
        if let JobKind::Tool(call) = kind {
            let live = session.as_mut().expect("just made");
            let grace = live.wind_down();
            let (outcome, _) = {
                let task = live.replay(call);
                tokio::pin!(task);
                tokio::select! {
                    biased;
                    () = supervisor.stopped() => wind_down(task.as_mut(), grace).await,
                    _ = &mut cancel => {
                        supervisor.stop_current();
                        wind_down(task.as_mut(), grace).await
                    }
                    outcome = &mut task => task_result(outcome),
                }
            };
            // No model took part, so whatever happened the conversation stands.
            let failed = !matches!(outcome, Ok(Outcome::Done { .. }));
            if failed {
                live.interrupted().await;
            }
            let end = link.finish(outcome);
            // A step that worked is all told by its calls.
            if failed {
                saved_end(&end);
            }
            let _ = events.send(TaskEvent::End(end));
            continue;
        }
        let (outcome, left) = {
            let live = session.as_mut().expect("just made");
            if live.steerable() {
                supervisor.open();
                if live.hears() {
                    supervisor.hearing();
                }
            }
            let mut request = request;
            let mut recordings = Vec::from_iter(recording);
            if !recordings.is_empty() {
                // The label the bar showed is not what the user said.
                request = IN_RECORDING.into();
            }
            loop {
                if !recordings.is_empty() {
                    // Refused before anything goes to the provider, not even the screen.
                    if !live.hears() {
                        break (Ok(Outcome::Refused(CANNOT_HEAR.into())), Left::Ended);
                    }
                    live.hear(std::mem::take(&mut recordings));
                }
                let sharing = live.sharing();
                let grace = live.wind_down();
                let (outcome, left) = {
                    let task = live.ask(&request);
                    tokio::pin!(task);
                    tokio::select! {
                        biased;
                        () = supervisor.stopped() => wind_down(task.as_mut(), grace).await,
                        _ = &mut cancel => {
                            supervisor.stop_current();
                            wind_down(task.as_mut(), grace).await
                        }
                        () = sharing_revoked(sharing, &sharing_checks) => {
                            supervisor.stop_current();
                            let _ = wind_down(task.as_mut(), grace).await;
                            sharing_refusal()
                        }
                        outcome = &mut task => task_result(outcome),
                    }
                };
                // A correction too late for this answer runs next, in the same session.
                if left == Left::Ended
                    && matches!(
                        outcome,
                        Ok(Outcome::Done { .. }
                            | Outcome::Partial(_)
                            | Outcome::Asked(_)
                            | Outcome::Said(_))
                    )
                    && let Some(next) = supervisor.next_or_close()
                {
                    let text = describe(outcome).text;
                    if !text.trim().is_empty() {
                        link.event(TaskEvent::Answer { text: clip(&text) });
                    }
                    (request, recordings) = next;
                    continue;
                }
                break (outcome, left);
            }
        };
        let unread = supervisor.close();
        // A task that did not end by itself leaves nothing drawn behind.
        if !matches!(
            outcome,
            Ok(Outcome::Done { .. } | Outcome::Partial(_) | Outcome::Asked(_) | Outcome::Said(_))
        ) && let Some(live) = session.as_mut()
        {
            live.interrupted().await;
        }
        if let Some(live) = session.as_mut() {
            talked = true;
            if live.forgot() {
                lost = Some(NEW_AFTER_QUIET);
            }
        }
        // Told with this reply, unless there is none to show it with.
        if let Some(why) = lost {
            record_session("lost", lost_because(why));
        }
        if !matches!(&outcome, Ok(Outcome::Said(text)) if text.is_empty())
            && let Some(notice) = lost.take()
        {
            link.remembered.lock().unwrap().push(notice.into());
        }
        // A broken or unresponsive session is not used again, and a revoked one must not keep its
        // provider context.
        if let Some(live) = &session {
            let (after, why) = match (left, &outcome) {
                (Left::Revoked, _) => (After::Forget, NEW_AFTER_SHARING),
                (Left::Dropped, _) => (live.after(None), NEW_AFTER_STOP),
                (Left::Ended, Err(error)) => (live.after(Some(error)), NEW_AFTER_ERROR),
                (Left::Ended, Ok(_)) => (After::Keep, ""),
            };
            let how = match left {
                Left::Revoked => "sharing_off",
                Left::Dropped => "stopped",
                Left::Ended if outcome.is_err() => "error",
                Left::Ended => "task_ended",
            };
            record_session(
                match after {
                    After::Keep => "kept",
                    After::Rebuild => "rebuilt",
                    After::Forget => "dropped",
                },
                how,
            );
            match after {
                After::Keep => {}
                After::Rebuild => stale = true,
                After::Forget => {
                    session = None;
                    lost = std::mem::take(&mut talked).then_some(why);
                }
            }
        }
        let mut end = link.finish(outcome);
        if let Some(unread) = unread
            && matches!(
                end.kind,
                EndKind::Paused | EndKind::Failed | EndKind::Refused
            )
        {
            end.text = clip(&format!("{} Correction not applied: {unread}", end.text));
        }
        saved_end(&end);
        let _ = events.send(TaskEvent::End(end));
    }
}

#[cfg(test)]
mod tests;
