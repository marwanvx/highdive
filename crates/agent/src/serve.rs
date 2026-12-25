//! The worker behind the daemon: it owns the desktop and the engine and runs each request the daemon
//! hands over as one task, reporting every tool call and asking the user for approvals through the
//! control socket.
use crate::{
    agent::{Agent, Outcome},
    desktop::Desktop,
    engine::{Engine, ToolResult},
    run::Tools,
    supervisor::{State, Supervisor},
};
use highdive_core::{
    action::{Effect, MemoryChange, Open, Preview},
    engine::EngineError,
    task::{Answer, EndKind, Ended, Job, Jobs, MAX_LINE_TEXT, Phase, TaskEvent, clip},
};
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

/// How often a waiting prompt looks at the supervisor, so a stop does not wait for an answer.
const POLL: Duration = Duration::from_millis(20);

/// What a stopped task gets to finish by itself (an effect already on its way) before it is
/// dropped and the stop is reported. An engine that waits for a model never finishes in time.
const WIND_DOWN: Duration = Duration::from_millis(50);

/// A fresh check that the configured destination may still receive task data.
pub type Sharing = Arc<dyn Fn() -> bool + Send + Sync>;

/// Something that runs one request after another and keeps its conversation between them.
pub trait Session {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>>;
    /// Stop reaches a task that is running.
    fn supervisor(&self) -> Supervisor;
    /// Whether the session still matches the config (engine, consent, key): one that does not is
    /// dropped before the next request, which then starts a new one or says why it cannot.
    fn current(&self) -> bool {
        true
    }
    /// Async identity checks must not delay a stop while waiting on the desktop's keyring.
    fn reusable(&self) -> impl Future<Output = bool> {
        async { self.current() }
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
    /// The task was stopped, paused or failed: take down what it left on screen.
    fn interrupted(&mut self) -> impl Future<Output = ()> {
        async {}
    }
}

impl<E: Engine, D: Desktop> Session for Agent<E, D> {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>> {
        self.run_admitted(request)
    }

    fn supervisor(&self) -> Supervisor {
        self.tools.supervisor()
    }

    fn steerable(&self) -> bool {
        self.engine.steerable()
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
}

/// Where the running task reports to. Tools made by [`Link::tools`] show their calls and ask the
/// user's approval through whichever task is current.
#[derive(Clone)]
pub struct Link {
    active: Arc<Mutex<Option<Active>>>,
    /// Reset by the serial worker per job. Only its tools can mark adapter entry.
    text_attempted: Arc<AtomicBool>,
    /// What this job remembered or forgot, for its reply to say.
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

    fn finish(&self, outcome: io::Result<Outcome>) -> Ended {
        if let Err(error) = &outcome
            && let Some(error) = error
                .get_ref()
                .and_then(|e| e.downcast_ref::<EngineError>())
        {
            let phase = match error {
                EngineError::NoConsent | EngineError::SharingChanged => Phase::SharingDenied,
                EngineError::DesktopUnavailable(_) => Phase::DesktopUnavailable,
                EngineError::Launch(_) => Phase::EngineLaunchFailed,
                EngineError::NotSignedIn => Phase::SignInRequired,
                EngineError::Forbidden(_) => Phase::ForbiddenTool,
                EngineError::Protocol(_) => Phase::ProtocolError,
                EngineError::Failed(_) => Phase::EngineFailed,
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
            let text: String = end.text.chars().take(room).collect();
            end.text = clip(&format!("{text}\n{remembered}"));
        }
        end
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
            let _ = events.send(TaskEvent::Approve { text, id });
            let mut answers = answers.lock().await;
            let deadline = tokio::time::sleep(wait);
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    () = &mut deadline => return false,
                    () = interrupted(&supervisor) => return false,
                    answer = answers.recv() => match answer {
                        Some(Answer { id: answered, yes }) if answered == id => return yes,
                        Some(_) => {}
                        None => return false,
                    },
                }
            }
        }
    }

    /// Tools whose calls are reported and whose confirmations go to the user of the task.
    pub fn tools<D: Desktop>(&self, desktop: D) -> Tools<D> {
        let (approve, observe) = (self.clone(), self.clone());
        let progress = self.clone();
        let announce = self.clone();
        let remembered = self.remembered.clone();
        let attempted = self.text_attempted.clone();
        Tools::new(desktop, move |preview| approve.approve(preview))
            .with_progress(move |phase| progress.event(TaskEvent::Progress { phase }))
            .with_text_dispatch(move || attempted.store(true, Ordering::Relaxed))
            .with_marker()
            .with_memory_notice(move |line| remembered.lock().unwrap().push(line))
            .with_supervisor(self.supervisor.clone())
            .with_announcement(move |preview| {
                let text = match &preview.action().effect {
                    Effect::Input(_) => {
                        let ctx = preview.context();
                        let name = ctx.element.as_ref().map(|e| e.name.as_str()).unwrap_or("");
                        let window = ctx.window.as_ref().map(|w| w.title.as_str()).unwrap_or("");
                        let action = if highdive_core::risk::sending(ctx) {
                            "Sending message".to_string()
                        } else if name.is_empty() {
                            prompt(preview)
                        } else {
                            format!("Activating {name:?}")
                        };
                        if window.is_empty() {
                            action
                        } else {
                            format!("{action} in {window:?}")
                        }
                    }
                    Effect::Files(_) | Effect::Network(_) => {
                        format!("Running: {}", prompt(preview))
                    }
                    _ => format!("Starting {}", prompt(preview)),
                };
                announce.event(TaskEvent::Risky { text: clip(&text) });
            })
            .with_observer(move |call, result: Option<&ToolResult>| {
                observe.event(match result {
                    None => TaskEvent::Call { text: clip(call) },
                    Some(r) => TaskEvent::Result {
                        ok: r.ok,
                        text: if call == "clipboard_read" && r.ok {
                            "read clipboard text".into()
                        } else {
                            clip(&r.text)
                        },
                    },
                });
            })
    }
}

/// Ready once the task is stopped or paused; neither state is a yes.
async fn interrupted(supervisor: &Supervisor) {
    while supervisor.state() == State::Running {
        tokio::time::sleep(POLL).await;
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
        tokio::time::sleep(POLL).await;
    }
}

/// What is about to happen and what it lands on, in words; typed text is never shown.
pub(crate) fn prompt(preview: &Preview) -> String {
    let what = match &preview.action().effect {
        Effect::Input(event) => format!("{event:?}"),
        Effect::Open(Open::App { name, .. }) => format!("open the app {name}"),
        Effect::Open(Open::Url(url)) => format!("open {url}"),
        Effect::Open(Open::Program(path)) => format!("open the program {path}"),
        Effect::Open(Open::File(path)) => format!("open the file {path}"),
        Effect::Open(Open::Folder(path)) => format!("open the folder {path}"),
        Effect::Control(control) => format!("{control:?}"),
        Effect::ClipboardRead => "read the clipboard".into(),
        Effect::Network(path) => {
            format!("reach {path} over the network, which signs you in to that computer")
        }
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
            let names = files.paths.iter().take(3).cloned().collect::<Vec<_>>();
            what = format!("{what}: {}", names.join(", "));
            if count > 3 {
                what.push_str(&format!(" and {} more", count - 3));
            }
            what
        }
        Effect::Memory(MemoryChange::Save(text)) => format!("remember “{text}”"),
        // The new text first: the end of a long question is what a screen cuts off.
        Effect::Memory(MemoryChange::Replace { from, to }) => {
            format!("remember “{to}” in place of “{from}”")
        }
        Effect::Memory(MemoryChange::Forget(text)) => format!("forget “{text}”"),
        _ => "an action".into(),
    };
    let context = preview.context();
    let on = context
        .element
        .as_ref()
        .map(|e| format!(" on {} {:?}", e.role, e.name))
        .unwrap_or_default();
    let window = context
        .window
        .as_ref()
        .map(|w| format!(" in {} {:?}", w.app, w.title))
        .unwrap_or_default();
    format!("{what}{on}{window}")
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

fn sharing_refusal() -> (io::Result<Outcome>, bool) {
    (
        Ok(Outcome::Refused(EngineError::SharingChanged.to_string())),
        true,
    )
}

fn task_result(outcome: io::Result<Outcome>) -> (io::Result<Outcome>, bool) {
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
        outcome => (outcome, false),
    }
}

/// A stopped task gets a moment to end by itself, then is dropped: the stop is reported either way.
async fn wind_down(
    task: Pin<&mut impl Future<Output = io::Result<Outcome>>>,
) -> (io::Result<Outcome>, bool) {
    let discard = !matches!(timeout(WIND_DOWN, task).await, Ok(Ok(_)));
    (Ok(Outcome::Stopped), discard)
}

async fn prepare_session<S: Session, F>(
    previous: Option<S>,
    make: impl FnOnce(oneshot::Sender<Sharing>) -> F,
    cancel: &mut oneshot::Receiver<()>,
    supervisor: &Supervisor,
    checks: &Arc<Semaphore>,
) -> Result<S, Ended>
where
    F: Future<Output = Result<S, String>>,
{
    let (startup, guard) = oneshot::channel();
    let prepare = async {
        if let Some(live) = previous
            && live.reusable().await
        {
            return Ok(live);
        }
        make(startup).await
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
        made = prepare => made.map_err(|why| {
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
    worker_with_startup_sharing(move |link, _| make(link))
}

/// Lets the factory install the destination guard before it waits for the provider or desktop.
pub(crate) fn worker_with_startup_sharing<S, F>(
    make: impl FnMut(Link, oneshot::Sender<Sharing>) -> F + Send + 'static,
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
        runtime.block_on(serve_with_startup_sharing(jobs, make));
    }
}

pub async fn serve<S, F>(jobs: Jobs, mut make: impl FnMut(Link) -> F)
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    serve_with_startup_sharing(jobs, move |link, _| make(link)).await
}

async fn serve_with_startup_sharing<S, F>(
    mut jobs: Jobs,
    mut make: impl FnMut(Link, oneshot::Sender<Sharing>) -> F,
) where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    let supervisor = jobs.supervisor();
    let (link, mut session): (Link, Option<S>) = (Link::new(supervisor.clone()), None);
    let sharing_checks = Arc::new(Semaphore::new(1));
    loop {
        let job = tokio::select! {
            biased;
            job = jobs.next() => job,
            () = supervisor.opened() => {
                if let Some(live) = &session {
                    live.warm();
                }
                continue;
            }
        };
        let Some(Job {
            request,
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
        *link.active.lock().unwrap() = Some(Active {
            events: events.clone(),
            answers: Arc::new(AsyncMutex::new(answers)),
        });
        let ready = prepare_session(
            session.take(),
            |startup| make(link.clone(), startup),
            &mut cancel,
            &supervisor,
            &sharing_checks,
        )
        .await;
        match ready {
            Ok(made) => session = Some(made),
            Err(end) => {
                if end.kind == EndKind::Failed {
                    link.event(TaskEvent::Progress {
                        phase: Phase::SessionStartFailed,
                    });
                }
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
        let (outcome, discard) = {
            let live = session.as_mut().expect("just made");
            if live.steerable() {
                supervisor.open();
            }
            let mut request = request;
            loop {
                let sharing = live.sharing();
                let (outcome, discard) = {
                    let task = live.ask(&request);
                    tokio::pin!(task);
                    tokio::select! {
                        biased;
                        () = supervisor.stopped() => wind_down(task.as_mut()).await,
                        _ = &mut cancel => {
                            supervisor.stop_current();
                            wind_down(task.as_mut()).await
                        }
                        () = sharing_revoked(sharing, &sharing_checks) => {
                            supervisor.stop_current();
                            let _ = wind_down(task.as_mut()).await;
                            sharing_refusal()
                        }
                        outcome = &mut task => task_result(outcome),
                    }
                };
                // A correction too late for this answer runs next, in the same session.
                if !discard
                    && matches!(
                        outcome,
                        Ok(Outcome::Done { .. }
                            | Outcome::Partial(_)
                            | Outcome::Asked(_)
                            | Outcome::Said(_))
                    )
                    && let Some(next) = supervisor.next_or_close()
                {
                    link.event(TaskEvent::Result {
                        ok: true,
                        text: clip(&describe(outcome).text),
                    });
                    request = next;
                    continue;
                }
                break (outcome, discard);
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
        // A broken, unresponsive or revoked session must never keep its provider context.
        if outcome.is_err() || discard {
            session = None;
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
        let _ = events.send(TaskEvent::End(end));
    }
}

#[cfg(test)]
mod tests;
