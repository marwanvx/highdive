//! Turn-based engines. An engine sees only the catalogue; whatever it returns is parsed by the
//! registry, so tools it brings along itself (shell, MCP, file-write) never reach execution.
use crate::image::Image;
use crate::spend::{Billing, Spend, Tokens};
use crate::tools::{Call, Reject, ToolSpec, catalogue, parse};
use highdive_core::task::Reply;
use std::io;
use tokio::sync::mpsc::Sender;

#[cfg(target_os = "linux")]
pub mod keyed;

/// A tool call exactly as the model wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawCall {
    pub id: String,
    pub name: String,
    /// JSON object text.
    pub args: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResult {
    pub id: String,
    pub ok: bool,
    pub text: String,
    pub image: Option<Image>,
}

/// Added only by the adapter that actually sends the pixels, so it never outlives them.
#[cfg(target_os = "linux")]
pub(crate) fn image_caption(width: u32, height: u32) -> String {
    format!("Image attached ({width}x{height}).")
}

impl ToolResult {
    pub fn failed(id: &str, text: String) -> Self {
        Self {
            id: id.into(),
            ok: false,
            text,
            image: None,
        }
    }
}

pub enum Input {
    /// The user's final request, once.
    Request(String),
    /// What the previous calls did, so the model can decide the next round.
    Results(Vec<ToolResult>),
}

/// A piece of a streamed turn. Calls are numbered from 0 in the order the model wrote them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chunk {
    Start {
        index: usize,
        id: String,
        name: String,
    },
    /// A fragment of the argument JSON text, split anywhere.
    Args { index: usize, fragment: String },
    /// The turn ended cleanly. Only [`crate::stream::run_turn`] sends this, never an engine.
    Done,
}

pub trait Engine: Send {
    /// An opted-in visual model may receive a fresh, filtered view with the first turn.
    fn wants_view(&self) -> bool {
        false
    }
    fn set_view(&mut self, _view: Option<Image>) -> io::Result<()> {
        Ok(())
    }

    /// Close the last tool calls when no further model turn is needed.
    fn finish_turn(&mut self, _results: Vec<ToolResult>) {}

    /// How this engine's requests are paid for. A key-based engine must name its model, or its
    /// requests are metered at an estimated price.
    fn billing(&self) -> Billing {
        Billing::Plan
    }

    /// True if the transport records its own rounds, including ones that outlive the task.
    fn attach_spend(&mut self, _spend: &Spend) -> bool {
        false
    }

    /// Billed tokens of the rounds since the last call.
    fn take_usage(&mut self) -> Tokens {
        Tokens::default()
    }

    /// Times and tokens of the last finished reply; unknown where the engine does not say.
    fn take_reply(&mut self) -> Reply {
        Reply::default()
    }

    /// What the model said in its last round, for a turn that ended on text with no call.
    fn take_text(&mut self) -> String {
        String::new()
    }

    /// One model round trip.
    fn turn(
        &mut self,
        tools: &'static [ToolSpec],
        input: Input,
    ) -> impl Future<Output = io::Result<Vec<RawCall>>> + Send;

    /// The same round trip, sending calls as they arrive. Engines that cannot stream keep this
    /// default, which sends each call whole once the round trip is over.
    fn stream(
        &mut self,
        tools: &'static [ToolSpec],
        input: Input,
        out: Sender<Chunk>,
    ) -> impl Future<Output = io::Result<()>> + Send {
        async move {
            for (index, call) in self.turn(tools, input).await?.into_iter().enumerate() {
                let start = Chunk::Start {
                    index,
                    id: call.id,
                    name: call.name,
                };
                let args = Chunk::Args {
                    index,
                    fragment: call.args,
                };
                for chunk in [start, args] {
                    out.send(chunk)
                        .await
                        .map_err(|_| io::ErrorKind::BrokenPipe)?;
                }
            }
            Ok(())
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Parsed {
    pub id: String,
    pub call: Result<Call, Reject>,
}

/// Run one round and validate every call. A rejected call is returned, never executed.
pub async fn turn(engine: &mut impl Engine, input: Input) -> io::Result<Vec<Parsed>> {
    let calls = engine.turn(catalogue(), input).await?;
    Ok(calls
        .into_iter()
        .map(|c| Parsed {
            call: parse(&c.name, &c.args),
            id: c.id,
        })
        .collect())
}

#[cfg(test)]
mod tests;
