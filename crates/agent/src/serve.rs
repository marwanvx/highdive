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
    action::{Effect, Preview},
    task::{EndKind, Ended, Job, Jobs, TaskEvent, clip},
};
use std::{
    io,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

/// How long an approval prompt waits for the user before it counts as a no.
pub const APPROVAL_WAIT: Duration = Duration::from_secs(60);

/// Something that runs one request after another and keeps its conversation between them.
pub trait Session {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>>;
    /// Stop reaches a task that is running.
    fn supervisor(&self) -> Supervisor;
}

impl<E: Engine, D: Desktop> Session for Agent<E, D> {
    fn ask(&mut self, request: &str) -> impl Future<Output = io::Result<Outcome>> {
        self.run(request)
    }

    fn supervisor(&self) -> Supervisor {
        self.tools.supervisor()
    }
}

struct Active {
    events: tokio::sync::mpsc::UnboundedSender<TaskEvent>,
    answers: mpsc::Receiver<bool>,
}

/// Where the running task reports to. Tools made by [`Link::tools`] show their calls and ask the
/// user's approval through whichever task is current.
#[derive(Clone, Default)]
pub struct Link(Arc<Mutex<Option<Active>>>);

impl Link {
    fn event(&self, event: TaskEvent) {
        if let Some(active) = &*self.0.lock().unwrap() {
            let _ = active.events.send(event);
        }
    }

    /// Blocks the worker until the client answers; no client, no answer or no time is a no.
    fn approve(&self, preview: &Preview) -> bool {
        let guard = self.0.lock().unwrap();
        let Some(active) = &*guard else { return false };
        let _ = active.events.send(TaskEvent::Approve {
            text: clip(&prompt(preview)),
        });
        active.answers.recv_timeout(APPROVAL_WAIT).unwrap_or(false)
    }

    /// Tools whose calls are reported and whose confirmations go to the user of the task.
    pub fn tools<D: Desktop>(&self, desktop: D) -> Tools<D> {
        let (approve, observe) = (self.clone(), self.clone());
        Tools::new(desktop, move |preview| approve.approve(preview)).with_observer(
            move |call, result: Option<&ToolResult>| {
                observe.event(match result {
                    None => TaskEvent::Call { text: clip(call) },
                    Some(r) => TaskEvent::Result {
                        ok: r.ok,
                        text: clip(&r.text),
                    },
                });
            },
        )
    }
}

/// What is about to happen and what it lands on, in words; typed text is never shown.
fn prompt(preview: &Preview) -> String {
    let what = match &preview.action().effect {
        Effect::Input(event) => format!("{event:?}"),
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
        Ok(Outcome::Asked(question)) => ended(EndKind::Asked, question, false),
        Ok(Outcome::Said(text)) => ended(EndKind::Said, text, false),
        Ok(Outcome::Paused(text)) => ended(EndKind::Paused, text, false),
        Ok(Outcome::Stopped) => ended(EndKind::Stopped, "Stopped", false),
        Ok(Outcome::Refused(why)) => ended(EndKind::Refused, why, false),
        Err(e) => ended(EndKind::Failed, e.to_string(), false),
    }
}

/// Runs the tasks of `jobs` on a runtime of its own until the daemon goes away. `make` builds the
/// session on the first request (and again after a failure), so a daemon starts without a desktop.
pub fn worker<S, F>(make: impl FnMut(Link) -> F + Send + 'static) -> impl FnOnce(Jobs) + Send
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    move |jobs| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the agent");
        runtime.block_on(serve(jobs, make));
    }
}

pub async fn serve<S, F>(mut jobs: Jobs, mut make: impl FnMut(Link) -> F)
where
    S: Session,
    F: Future<Output = Result<S, String>>,
{
    let (link, mut session): (Link, Option<S>) = (Link::default(), None);
    while let Some(Job {
        request,
        events,
        answers,
        mut cancel,
    }) = jobs.next().await
    {
        *link.0.lock().unwrap() = Some(Active {
            events: events.clone(),
            answers,
        });
        if session.is_none() {
            match make(link.clone()).await {
                Ok(made) => session = Some(made),
                Err(why) => {
                    let _ = events.send(TaskEvent::End(ended(EndKind::Failed, clip(&why), false)));
                    *link.0.lock().unwrap() = None;
                    continue;
                }
            }
        }
        let outcome = {
            let live = session.as_mut().expect("just made");
            let supervisor = live.supervisor();
            let task = live.ask(&request);
            tokio::pin!(task);
            tokio::select! {
                outcome = &mut task => outcome,
                Ok(()) = &mut cancel => {
                    supervisor.stop();
                    task.await
                }
            }
        };
        // A broken session (a dead engine process) is rebuilt for the next request.
        if outcome.is_err() {
            session = None;
        }
        *link.0.lock().unwrap() = None;
        let mut end = describe(outcome);
        end.text = clip(&end.text);
        let _ = events.send(TaskEvent::End(end));
    }
}

#[cfg(test)]
mod tests;
