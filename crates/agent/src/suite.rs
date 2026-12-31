//! What the app suite ([`apps`]) shares with its runner: how one request is driven on this session's X
//! server, how a run is judged to have ended, and the report.
// A harness that reports to the person running it, not part of the daemon.
#![allow(clippy::print_stderr)]
use crate::{
    agent::{Agent, Outcome},
    engine::Engine,
    run::{Tools, facts},
    x11::X11Desktop,
};
use highdive_core::{
    Thinking,
    task::{Phase, Reply},
};
use highdive_desktop::{coords::Limit, x11::X11};
use serde_json::json;
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

pub mod apps;
mod wm;

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail(String),
    /// The session could not run here (no X server, no app): not the engine's fault.
    Skipped(String),
}

#[derive(Debug)]
pub struct Row {
    pub task: &'static str,
    pub category: &'static str,
    pub result: Status,
    pub ended: String,
    pub seconds: f32,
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

/// A solved check alone is not a completed task: the agent may still have asked the
/// user to finish, stopped, or failed. Conversely, an agent's success claim isn't evidence.
fn finish(checked: Result<(), String>, outcome: &io::Result<Outcome>) -> Status {
    if let Err(why) = checked {
        return Status::Fail(why);
    }
    // A text reply is a finished answer too; the check already matched.
    if matches!(outcome, Ok(Outcome::Done { success: true, .. }))
        || matches!(outcome, Ok(Outcome::Said(text)) if !text.trim().is_empty())
    {
        Status::Pass
    } else {
        Status::Fail("the check matched, but the agent did not finish successfully".into())
    }
}

/// What answers one request on a task's tools: any [`Engine`] through the agent loop, or Codex
/// on its warm thread (`CodexDrive`).
pub trait Drive {
    fn drive(
        self,
        tools: Tools<X11Desktop>,
        request: &str,
    ) -> impl Future<Output = io::Result<Outcome>>;

    /// The largest picture the desktop gives it, as the daemon sets it.
    fn limit(&self) -> Option<Limit> {
        None
    }
}

impl<E: Engine> Drive for E {
    async fn drive(self, tools: Tools<X11Desktop>, request: &str) -> io::Result<Outcome> {
        Agent::new(self, tools).run(request).await
    }
}

/// The user's signed-in Codex, as config.toml consents to it, with the instructions the daemon gives it.
pub struct CodexDrive(pub Thinking);

impl Drive for CodexDrive {
    fn limit(&self) -> Option<Limit> {
        Some(Limit::GPT)
    }

    async fn drive(self, tools: Tools<X11Desktop>, request: &str) -> io::Result<Outcome> {
        let consent = highdive_core::codex_consent()?
            .ok_or_else(|| io::Error::other("set engine = \"codex\" in config.toml"))?;
        let mut codex = highdive_core::engine::codex::Codex::spawn(
            &consent,
            &crate::host::tool_specs(),
            &format!(
                "{}{}{}",
                crate::host::INSTRUCTIONS,
                facts::system(),
                facts::save_folders()
            ),
            self.0,
        )
        .await
        .map_err(io::Error::other)?;
        crate::host::ask(&mut codex, &mut crate::host::Host::new(tools), request)
            .await
            .map_err(io::Error::other)
    }
}

type Replies = Arc<Mutex<Vec<Reply>>>;

/// Run `request` on this session's X server with `drive`, within the time limit. Err: no X server.
async fn on_x11(
    drive: impl Drive,
    request: &str,
    options: &Options,
    approvals: Arc<std::sync::atomic::AtomicUsize>,
    replies: &Replies,
) -> Result<io::Result<Outcome>, String> {
    let mut desktop = match X11::connect() {
        Ok(x11) => X11Desktop::new(x11),
        Err(e) => return Err(format!("no X server: {e}")),
    };
    desktop.limit = drive.limit();
    // The suite runs in a throwaway session and answers yes like an attentive user, counting the asks.
    let tools = Tools::new(desktop, move |_| {
        approvals.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::future::ready(true)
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
    let run = drive.drive(tools, request);
    Ok(match tokio::time::timeout(options.limit, run).await {
        Ok(o) => o,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "ran out of time")),
    })
}

pub struct Options {
    pub limit: Duration,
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
        "look_only_replies": replies.iter().filter(|r| r.actions > 0 && r.looks == r.actions).count(),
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
