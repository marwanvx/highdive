//! Streamed execution: each call is validated and run as soon as its arguments are complete,
//! while the model is still writing the next one.
use crate::{
    desktop::Desktop,
    engine::{Chunk, Engine, Input, ToolResult},
    run::{CORRECTED, Tools},
    supervisor::State,
    tools::{Call, GROUP, Policy, Reject, parse_offered, step},
};
use std::{
    collections::{BTreeMap, HashSet},
    io,
};
use tokio::sync::mpsc;

/// Calls run per model round trip; the rest are cut so the model sees the screen again first.
pub const MAX_BATCH: usize = 8;

/// Finds the end of one JSON object in text that arrives in arbitrary pieces.
#[derive(Default)]
struct Scanner {
    depth: u32,
    in_string: bool,
    escaped: bool,
    closed: bool,
}

impl Scanner {
    /// True once the object is closed.
    fn push(&mut self, fragment: &str) -> bool {
        for c in fragment.chars() {
            if self.closed {
                // Text after the closing brace never reaches the call that already ran.
                break;
            }
            match (self.in_string, self.escaped, c) {
                (true, true, _) => self.escaped = false,
                (true, false, '\\') => self.escaped = true,
                (true, false, '"') => self.in_string = false,
                (true, false, _) => {}
                (false, _, '"') => self.in_string = true,
                (false, _, '{') => self.depth += 1,
                (false, _, '}') => {
                    self.depth = self.depth.saturating_sub(1);
                    self.closed = self.depth == 0;
                }
                _ => {}
            }
        }
        self.closed
    }
}

struct Pending {
    id: String,
    name: String,
    args: String,
    scan: Scanner,
    /// Arguments are all here: the object closed or the turn ended.
    complete: bool,
}

/// One provider response. Codex callbacks use a batch of one. No adapter decides
/// independently which actions can follow a handoff or when to send pixels.
#[derive(Default)]
pub(crate) struct Batch {
    /// The call that failed or ended the task; everything after it is skipped.
    failed: Option<String>,
    /// The call that changed the window; queued calls never retarget to it.
    changed_target: Option<String>,
    /// A call was skipped for the changed window, so `done` would claim work that never ran.
    skipped: bool,
    /// Typed text may have gone nowhere, so `done` has to wait for a look.
    unreceived: bool,
    refresh: bool,
    /// The newest picture in this batch was taken after its last action.
    current: bool,
    /// What this turn asked for and what came back, to tell progress from going in circles.
    calls: String,
    said: Vec<String>,
    acted: bool,
    /// Tool calls the model wrote, a grouped one counted as its steps.
    pub(crate) actions: u32,
    /// How many of those only looked or waited.
    pub(crate) looks: u32,
}

fn actions(name: &str, args: &str) -> (u32, u32) {
    let look = matches!(name, "screenshot" | "zoom" | "elements" | "read_text");
    if name != GROUP {
        return (1, u32::from(look));
    }
    let mut args: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
    crate::tools::tidy(name, &mut args);
    let Some(steps) = args["steps"].as_array() else {
        return (1, 0);
    };
    let waits = steps.iter().all(|s| s["op"] == "wait");
    let n = steps.len() as u32;
    (n, if waits { n } else { 0 })
}

/// A `do` of keyboard and waiting steps alone holds no position from the old view, so it may
/// follow the window an earlier `do` of the same reply opened.
fn keyboard_only(name: &str, args: &str) -> bool {
    let Ok(Call::Do { steps, .. }) = parse_offered(crate::tools::catalogue(), name, args) else {
        return false;
    };
    steps.iter().all(|s| {
        step(s).is_ok_and(|(_, calls)| {
            calls.iter().all(|(_, call)| {
                matches!(
                    call,
                    Call::TypeText { element: None, .. }
                        | Call::PressKeys { .. }
                        | Call::WaitForChange { .. }
                        | Call::Note { .. }
                )
            })
        })
    })
}

impl Batch {
    /// Whether a call of this batch got past the reply's skip rules.
    pub(crate) fn ran(&self) -> bool {
        !self.calls.is_empty()
    }

    /// A fresh batch for the next call of the same reply that still skips what this one would.
    pub(crate) fn rest(&self) -> Self {
        Self {
            failed: self.failed.clone(),
            changed_target: self.changed_target.clone(),
            skipped: self.skipped,
            unreceived: self.unreceived,
            ..Default::default()
        }
    }

    pub(crate) async fn dispatch<D: Desktop>(
        &mut self,
        tools: &mut Tools<D>,
        id: &str,
        name: &str,
        args: &str,
    ) -> ToolResult {
        let (asked, looks) = actions(name, args);
        self.actions += asked;
        self.looks += looks;
        if let Some(by) = &self.failed {
            return ToolResult::failed(
                id,
                format!(
                    "skipped: {by} failed or ended the task first. Calls before it ran and were not undone."
                ),
            );
        }
        // The window this reply's own `do` opened needs no look before `done`; after input, it does.
        let done = name == "done";
        if let Some(by) = &self.changed_target
            && !(by == GROUP
                && (done && !self.skipped && !tools.launch_unfocused || keyboard_only(name, args)))
        {
            self.skipped = true;
            return ToolResult::failed(
                id,
                format!(
                    "skipped: {by} changed the window first. Check the new target before continuing."
                ),
            );
        }
        if done && self.unreceived {
            return ToolResult::failed(
                id,
                "skipped: the typed text may not have arrived. Look before you finish.".into(),
            );
        }
        // Wait out typing; what was typed then rules out this call, `done` included.
        let supervisor = tools.supervisor();
        supervisor.hold().await;
        if supervisor.has_steer() {
            return ToolResult::failed(id, format!("skipped: {CORRECTED}."));
        }
        if done && supervisor.state() == State::Stopped {
            return ToolResult::failed(id, "skipped: the user stopped the task.".into());
        }
        self.calls.extend([name, args]);
        // Keys that follow need the new window shown first, as between two steps of one call.
        if self.changed_target.is_some()
            && !done
            && let Err(why) = tools.between_steps(true, None, false).await
        {
            self.failed = Some(name.to_owned());
            return ToolResult::failed(id, why);
        }
        let acted = std::mem::take(&mut self.acted);
        let mut finish = None;
        let mut result = match parse_offered(tools.offered(), name, args) {
            Ok(Call::Do { steps, done }) => {
                finish = done;
                tools.phase(highdive_core::task::Phase::CallValidated);
                let before = tools.shown_window();
                let result = tools.group(id, &steps).await;
                tools.phase(highdive_core::task::Phase::DispatchFinished);
                self.refresh = true;
                // A launch or focus step needs a look even if the window id stayed.
                let handoff = steps
                    .iter()
                    .any(|s| s["op"] == "open" || s["op"] == "focus");
                // A window that only appeared during a wait is not this reply's doing.
                let waited = steps.iter().all(|s| s["op"] == "wait");
                // Waiting again for something slow is looking, not repeating an action in vain.
                self.acted = !waited;
                // Once a window changed, later aimed calls stay skipped.
                self.changed_target = self.changed_target.take().or_else(|| {
                    (handoff || before != tools.shown_window())
                        .then(|| if waited { "a wait" } else { name }.to_owned())
                });
                result
            }
            Ok(Call::Script { code }) => {
                tools.phase(highdive_core::task::Phase::CallValidated);
                let before = tools.shown_window();
                let (result, ran) = tools.script(id, &code).await;
                tools.phase(highdive_core::task::Phase::DispatchFinished);
                self.refresh |= ran.looked;
                self.acted |= ran.acted;
                self.changed_target = (before != tools.shown_window()).then(|| name.to_owned());
                result
            }
            Ok(call) => {
                tools.phase(highdive_core::task::Phase::CallValidated);
                let policy = call.policy();
                self.acted |= policy.effect() || policy == Policy::Move;
                let before = tools.shown_window();
                // A screenshot is itself an observation, even when denied. Never retry
                // a denied capture automatically or reuse the pre-action view.
                let screenshot = matches!(call, Call::Screenshot {});
                let result = tools.run(id, call).await;
                if screenshot {
                    self.refresh = false;
                } else if policy != Policy::Handoff || result.ok {
                    self.refresh |= policy.needs_frame();
                }
                tools.phase(highdive_core::task::Phase::DispatchFinished);
                // A new native target has not been seen by the model yet, even if
                // it arrived via a screenshot or a wait rather than an explicit open.
                self.changed_target = (policy == Policy::Handoff || before != tools.shown_window())
                    .then(|| name.to_owned());
                result
            }
            Err(reject) => {
                use highdive_core::task::Phase;
                match &reject {
                    Reject::UnknownTool(_) => tools.phase(Phase::UnknownTool),
                    Reject::BadArguments { tool, why } => tools.invalid_arguments(tool, why),
                }
                ToolResult::failed(id, reject.to_string())
            }
        };
        self.unreceived |= tools.take_unreceived();
        if result.image.is_some() {
            self.current = true;
        } else if self.acted || matches!(name, "screenshot" | GROUP) {
            self.current = false;
        }
        self.acted |= acted;
        // Times and handles in a result are not news.
        if result.ok {
            self.said.push(
                result
                    .text
                    .chars()
                    .filter(|c| !c.is_ascii_digit())
                    .collect(),
            );
        }
        self.failed = (!result.ok || tools.has_ended()).then(|| name.to_owned());
        if self.failed.is_none()
            && let Some(summary) = finish
        {
            // As a `done` call of its own, so that every reason to refuse one holds here too.
            let args = serde_json::json!({"summary": summary, "success": true}).to_string();
            let end = Box::pin(self.dispatch(tools, id, "done", &args)).await;
            if !end.ok {
                result
                    .text
                    .push_str(&format!(" Not finished: {}", end.text));
            }
        }
        result
    }

    /// Keyed providers send only the last image. A skipped tail cannot
    /// supersede a fresh observation that itself caused the batch to stop.
    pub(crate) fn keep_final_observation(&self, results: &mut [ToolResult]) {
        let Some((last, older)) = results.split_last_mut() else {
            return;
        };
        if last.image.is_some() {
            return;
        }
        let seen = if self.current && !self.refresh {
            // No new view follows.
            older.iter_mut().rev().find(|r| r.image.is_some())
        } else if self.changed_target.is_some() && self.failed.is_none() {
            older.iter_mut().rev().find(|r| r.ok)
        } else {
            None
        };
        last.image = seen.and_then(|r| r.image.take());
    }

    pub(crate) async fn feedback<D: Desktop>(self, tools: &mut Tools<D>, last: &mut ToolResult) {
        if tools.has_ended() || tools.limited || tools.supervisor().state() != State::Running {
            return;
        }
        if self.refresh {
            tools.show_screen(last).await;
        }
        let said: Vec<_> = self.said.iter().map(String::as_str).collect();
        if tools.watch.turn(&self.calls, &said, self.acted) {
            tools.phase(highdive_core::task::Phase::ActionLimit);
            tools.stuck = true;
        }
    }
}

#[derive(Default)]
struct Turn {
    calls: BTreeMap<usize, Pending>,
    /// The next call to run. Calls run in the order written, even if a later one completes first.
    next: usize,
    batch: Batch,
    ids: HashSet<String>,
}

impl Turn {
    fn push(&mut self, chunk: Chunk) -> io::Result<()> {
        match chunk {
            Chunk::Start { index, id, name } => {
                if index != self.calls.len() || id.trim().is_empty() || !self.ids.insert(id.clone())
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "duplicate or invalid streamed tool call",
                    ));
                }
                let scan = Scanner::default();
                self.calls.insert(
                    index,
                    Pending {
                        id,
                        name,
                        args: String::new(),
                        scan,
                        complete: false,
                    },
                );
            }
            Chunk::Args { index, fragment } => {
                let p = self.calls.get_mut(&index).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "arguments before tool call")
                })?;
                if !p.complete {
                    p.args.push_str(&fragment);
                    p.complete = p.scan.push(&fragment);
                }
            }
            Chunk::Done => self.calls.values_mut().for_each(|p| p.complete = true),
            // Shown as it arrives, by the consumer.
            Chunk::Text(_) => {}
        }
        Ok(())
    }

    async fn run_ready<D: Desktop>(&mut self, tools: &mut Tools<D>, out: &mut Vec<ToolResult>) {
        while let Some(p) = self.calls.get(&self.next).filter(|p| p.complete) {
            let result = if self.next >= MAX_BATCH {
                ToolResult::failed(
                    &p.id,
                    format!(
                        "skipped: at most {MAX_BATCH} calls per batch; inspect feedback before continuing"
                    ),
                )
            } else {
                self.batch.dispatch(tools, &p.id, &p.name, &p.args).await
            };
            out.push(result);
            self.next += 1;
        }
    }

    /// The model stopped mid-call: nothing unfinished may run.
    fn abort(&mut self, out: &mut Vec<ToolResult>) {
        for p in self.calls.range(self.next..).map(|(_, p)| p) {
            out.push(ToolResult::failed(
                &p.id,
                "the engine stopped before this call was complete".into(),
            ));
        }
    }
}

/// One model round trip with streamed dispatch. Returns one result per call, in order.
pub async fn run_turn<E: Engine, D: Desktop>(
    engine: &mut E,
    tools: &mut Tools<D>,
    input: Input,
) -> io::Result<Vec<ToolResult>> {
    run_batch(engine, tools, input)
        .await
        .map(|(results, _)| results)
}

/// Keep feedback separate until the provider has finished and usage is settled.
pub(crate) async fn run_batch<E: Engine, D: Desktop>(
    engine: &mut E,
    tools: &mut Tools<D>,
    input: Input,
) -> io::Result<(Vec<ToolResult>, Batch)> {
    let (tx, mut rx) = mpsc::channel(64);
    let done = tx.clone();
    let offered = tools.offered();
    // Move the senders in: the consumer only stops once both are dropped.
    let produce = async move {
        let sent = engine.stream(offered, input, tx).await;
        if sent.is_ok() {
            let _ = done.send(Chunk::Done).await;
        }
        sent
    };
    let consume = async move {
        let (mut turn, mut results, mut finished) = (Turn::default(), vec![], false);
        while let Some(chunk) = rx.recv().await {
            finished |= chunk == Chunk::Done;
            if let Chunk::Text(text) = &chunk {
                tools.said(text);
            }
            turn.push(chunk)?;
            turn.run_ready(tools, &mut results).await;
        }
        if !finished {
            turn.abort(&mut results);
        }
        Ok::<_, io::Error>((results, turn.batch))
    };
    let (sent, results) = tokio::join!(produce, consume);
    let results = results?;
    sent?;
    Ok(results)
}

#[cfg(test)]
mod tests;
