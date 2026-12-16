//! Streamed execution: each call is validated and run as soon as its arguments are complete,
//! while the model is still writing the next one.
use crate::{
    desktop::Desktop,
    engine::{Chunk, Engine, Input, ToolResult},
    run::Tools,
    tools::{catalogue, parse},
};
use std::{collections::BTreeMap, io};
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
    /// Arguments are all here: the object closed, or the model moved on, or the turn ended.
    complete: bool,
}

#[derive(Default)]
struct Turn {
    calls: BTreeMap<usize, Pending>,
    /// The next call to run. Calls run in the order written, even if a later one completes first.
    next: usize,
    failed: bool,
}

impl Turn {
    fn push(&mut self, chunk: Chunk) {
        match chunk {
            Chunk::Start { index, id, name } => {
                for earlier in self.calls.range_mut(..index) {
                    earlier.1.complete = true;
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
                if let Some(p) = self.calls.get_mut(&index) {
                    p.args.push_str(&fragment);
                    p.complete |= p.scan.push(&fragment);
                }
            }
            Chunk::Done => self.calls.values_mut().for_each(|p| p.complete = true),
        }
    }

    async fn run_ready<D: Desktop>(&mut self, tools: &mut Tools<D>, out: &mut Vec<ToolResult>) {
        while let Some(p) = self.calls.get(&self.next).filter(|p| p.complete) {
            let result = match parse(&p.name, &p.args) {
                _ if self.next >= MAX_BATCH => ToolResult::failed(
                    &p.id,
                    format!(
                        "skipped: at most {MAX_BATCH} calls per batch; look at the new screenshot, then send the rest"
                    ),
                ),
                // After one failure the rest of the turn is stale: the screen may not be what the model assumed.
                _ if self.failed => ToolResult::skipped(&p.id),
                Ok(call) => tools.run(&p.id, call).await,
                Err(reject) => ToolResult::failed(&p.id, reject.to_string()),
            };
            self.failed |= !result.ok || tools.has_ended();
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
    let (tx, mut rx) = mpsc::channel(64);
    let done = tx.clone();
    // Move the senders in: the consumer only stops once both are dropped.
    let produce = async move {
        let sent = engine.stream(catalogue(), input, tx).await;
        if sent.is_ok() {
            let _ = done.send(Chunk::Done).await;
        }
        sent
    };
    let consume = async {
        let (mut turn, mut results, mut finished) = (Turn::default(), vec![], false);
        while let Some(chunk) = rx.recv().await {
            finished |= chunk == Chunk::Done;
            turn.push(chunk);
            turn.run_ready(tools, &mut results).await;
        }
        if !finished {
            turn.abort(&mut results);
        }
        results
    };
    let (sent, results) = tokio::join!(produce, consume);
    sent?;
    Ok(results)
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
