//! The loop: the model writes a batch of calls, each runs through the executor as it arrives,
//! and the next round starts from what happened plus a fresh frame.
use crate::{
    desktop::Desktop,
    engine::{Engine, Input},
    run::{End, Tools},
    spend::{Spend, Tokens},
    stream::run_turn,
    supervisor::State,
};
use std::io;

/// Model round trips per request before the agent pauses.
pub const DEFAULT_ROUNDS: usize = 40;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The model called `done`.
    Done {
        summary: String,
        success: bool,
    },
    /// The model called `ask_user`: show the question, and send the answer as the next request.
    Asked(String),
    /// The model ended its turn with text and no `done`. Nothing says the task succeeded.
    Said(String),
    /// The round limit or the user's pause; the engine keeps its context and a new request carries on.
    Paused(String),
    Stopped,
    /// The daily cap is reached or the model has no price: nothing was sent.
    Refused(String),
}

pub struct Agent<E, D> {
    pub engine: E,
    pub tools: Tools<D>,
    rounds: usize,
    spend: Option<Spend>,
}

impl<E: Engine, D: Desktop> Agent<E, D> {
    pub fn new(engine: E, tools: Tools<D>) -> Self {
        Self {
            engine,
            tools,
            rounds: DEFAULT_ROUNDS,
            spend: None,
        }
    }

    pub fn rounds(mut self, rounds: usize) -> Self {
        self.rounds = rounds;
        self
    }

    /// Count every round and refuse paid ones at the daily cap. Reflexes never pass through here.
    pub fn with_spend(mut self, spend: Spend) -> Self {
        self.spend = Some(spend);
        self
    }

    pub(crate) fn set_spend_cap_cents(&self, cap_cents: u64) -> io::Result<()> {
        let spend = self
            .spend
            .as_ref()
            .ok_or_else(|| io::Error::other("paid engine has no spend meter"))?;
        spend.set_cap_cents(cap_cents);
        Ok(())
    }

    /// A new request. The engine keeps its own conversation, so an answer to `ask_user` goes here too.
    pub async fn run(&mut self, request: impl Into<String>) -> io::Result<Outcome> {
        self.tools.supervisor().reset();
        self.tools.begin_request();
        let mut input = Input::Request(request.into());
        for _ in 0..self.rounds {
            match self.tools.supervisor().state() {
                State::Stopped => return Ok(Outcome::Stopped),
                State::Paused => return Ok(Outcome::Paused("Paused. Say continue.".into())),
                State::Running => {}
            }
            if let Some(spend) = &self.spend
                && let Err(refusal) = spend.admit(&self.engine.billing())
            {
                return Ok(Outcome::Refused(refusal.to_string()));
            }
            // A failed round was still sent, and the provider billed what it used.
            let turn = run_turn(&mut self.engine, &mut self.tools, input).await;
            let billed = self.bill(turn.is_err());
            let mut results = turn?;
            billed?;
            match self.tools.take_end() {
                Some(End::Done { summary, success }) => {
                    return Ok(Outcome::Done { summary, success });
                }
                Some(End::Asked(question)) => return Ok(Outcome::Asked(question)),
                None => {}
            }
            let Some(last) = results.last_mut() else {
                return Ok(Outcome::Said(self.engine.take_text()));
            };
            self.tools.show_screen(last).await;
            input = Input::Results(results);
        }
        Ok(Outcome::Paused(format!(
            "Paused after {} steps. Say continue.",
            self.rounds
        )))
    }

    /// Count what the engine used since the last call. `only_used` is for a round that never
    /// finished (dropped or failed): without tokens there is nothing to count.
    pub(crate) fn bill(&mut self, only_used: bool) -> io::Result<()> {
        let used = self.engine.take_usage();
        match &self.spend {
            Some(spend) if !only_used || used != Tokens::default() => {
                spend.record(&self.engine.billing(), used)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
