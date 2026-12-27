//! Turn-based engines. An engine sees only the catalogue; whatever it returns is parsed by the
//! registry, so tools it brings along itself (shell, MCP, file-write) never reach execution.
use crate::image::Image;
use crate::spend::{Billing, Spend, Tokens};
use crate::tools::ToolSpec;
use highdive_core::{recording::Recording, task::Reply};
use std::io;
use tokio::sync::mpsc::Sender;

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
    /// What the model wrote to the user, ahead of the calls that follow it.
    Text(String),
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

    /// Whether the model takes the user's voice itself.
    fn hears(&self) -> bool {
        false
    }
    /// What the user said, part of the next request or correction. Only for an engine that hears.
    fn hear(&mut self, _recordings: Vec<Recording>) {}

    /// Whether a correction can join the running conversation.
    fn steerable(&self) -> bool {
        false
    }
    /// What the user typed while the last calls ran: their own words, sent after the results.
    fn steer(&mut self, _text: String) {}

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
            let calls = self.turn(tools, input).await?;
            let text = self.take_text();
            if !text.is_empty() {
                out.send(Chunk::Text(text))
                    .await
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            for (index, call) in calls.into_iter().enumerate() {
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
