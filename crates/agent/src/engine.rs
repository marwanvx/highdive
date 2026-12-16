//! Turn-based engines. An engine sees only the catalogue; whatever it returns is parsed by the
//! registry, so tools it brings along itself (shell, MCP, file-write) never reach execution.
use crate::image::Image;
use crate::tools::{Call, Reject, ToolSpec, catalogue, parse};
use std::io;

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

pub enum Input {
    /// The user's final request, once.
    Request(String),
    /// What the previous calls did, so the model can decide the next round.
    Results(Vec<ToolResult>),
}

pub trait Engine: Send {
    /// One model round trip.
    fn turn(
        &mut self,
        tools: &'static [ToolSpec],
        input: Input,
    ) -> impl Future<Output = io::Result<Vec<RawCall>>> + Send;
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
