//! The loop: the model writes a batch of calls, each runs through the executor as it arrives,
//! and the next round starts from what happened plus a fresh frame.
use crate::{
    desktop::Desktop,
    engine::{Engine, Input},
    run::{End, Tools},
    spend::{Spend, Tokens},
    stream::run_batch,
    supervisor::State,
};
use highdive_core::task::{Phase, Reply};
use std::io;

/// A safety ceiling on actions and on model turns, far above ordinary work: what normally ends a
/// task that goes nowhere is the progress check. A separate round permits a final metered response.
pub const DEFAULT_ROUNDS: usize = 200;

pub(crate) const STUCK: &str =
    "Paused: the last steps changed nothing on screen and found nothing new. Say continue.";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The model called `done`.
    Done {
        summary: String,
        success: bool,
    },
    /// The model called `ask_user`: show the question, and send the answer as the next request.
    Asked(String),
    Partial(String),
    /// The model ended its turn with text and no `done`. Nothing says the task succeeded.
    Said(String),
    /// The round limit or the user's pause; the engine keeps its context and a new request carries on.
    Paused(String),
    Stopped,
    /// Sharing or spending rules prevent the agent from sending anything further.
    Refused(String),
}

fn interruption(state: State) -> Option<Outcome> {
    match state {
        State::Stopped => Some(Outcome::Stopped),
        State::Paused => Some(Outcome::Paused("Paused. Say continue.".into())),
        State::Running => None,
    }
}

impl<D: Desktop> Tools<D> {
    /// Explicit outcomes take precedence over transport text on both routes.
    pub(crate) fn outcome(&mut self) -> Option<Outcome> {
        match self.take_end() {
            Some(End::Done { summary, success }) => Some(Outcome::Done { summary, success }),
            Some(End::Partial(text)) => Some(Outcome::Partial(text)),
            Some(End::Asked(question)) => Some(Outcome::Asked(question)),
            None => interruption(self.supervisor().state()),
        }
    }

    /// A text reply ends the request: the model's answer, with nothing added to it.
    pub(crate) fn reply(&mut self, text: String) -> Outcome {
        self.closed = true;
        Outcome::Said(text)
    }
}

pub struct Agent<E, D> {
    pub engine: E,
    pub tools: Tools<D>,
    rounds: usize,
    spend: Option<Spend>,
    transport_bills: bool,
}

impl<E: Engine, D: Desktop> Agent<E, D> {
    pub fn new(engine: E, tools: Tools<D>) -> Self {
        Self {
            engine,
            tools,
            rounds: DEFAULT_ROUNDS,
            spend: None,
            transport_bills: false,
        }
    }

    pub fn rounds(mut self, rounds: usize) -> Self {
        self.rounds = rounds;
        self
    }

    /// Count every round and refuse paid ones at the daily cap. Reflexes never pass through here.
    pub fn with_spend(mut self, spend: Spend) -> Self {
        self.transport_bills = self.engine.attach_spend(&spend);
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
        self.run_admitted(request).await
    }

    /// The daemon has already admitted this request. A stop during startup must survive.
    pub(crate) async fn run_admitted(&mut self, request: impl Into<String>) -> io::Result<Outcome> {
        let mut request = request.into();
        if let Some(note) = self.tools.begin_request(self.rounds) {
            request = format!("{request}\n{note}");
        }
        let mut input = Input::Request(request);
        // Reserve a metered final response after the last action.
        for round in 0..=self.rounds {
            if let Some(end) = interruption(self.tools.supervisor().state()) {
                return Ok(end);
            }
            if let Some(spend) = &self.spend
                && let Err(refusal) = spend.admit(&self.engine.billing())
            {
                return Ok(Outcome::Refused(refusal.to_string()));
            }
            if round == 0 && self.engine.wants_view() {
                let view = self.tools.frame().await.ok();
                if let Some(end) = interruption(self.tools.supervisor().state()) {
                    return Ok(end);
                }
                if view.is_some()
                    && let Input::Request(text) = &mut input
                {
                    self.tools.name_controls(text);
                }
                self.engine
                    .set_view(view)
                    .inspect_err(|_| self.tools.reject_frame())?;
            }
            let ready = self.tools.desktop_ready().await;
            if let Some(end) = interruption(self.tools.supervisor().state()) {
                return Ok(end);
            }
            ready?;
            // A failed round was still sent, and the provider billed what it used.
            self.tools.phase(Phase::Round);
            let turn = run_batch(&mut self.engine, &mut self.tools, input).await;
            let billed = self.bill(turn.is_err());
            let (mut results, batch) = turn.inspect_err(|_| self.tools.invalidate_view())?;
            self.tools.phase(Phase::Reply(Reply {
                actions: batch.actions,
                looks: batch.looks,
                ..self.engine.take_reply()
            }));
            billed?;
            self.tools.desktop_available()?;
            if let Some(end) = self.tools.outcome() {
                if !results.is_empty() {
                    self.engine.finish_turn(results);
                }
                return Ok(end);
            }
            batch.keep_final_observation(&mut results);
            let Some(last) = results.last_mut() else {
                self.tools.release_marks().await;
                return Ok(self.tools.reply(self.engine.take_text()));
            };
            if self.tools.limited || round == self.rounds {
                self.engine.finish_turn(results);
                break;
            }
            batch.feedback(&mut self.tools, last).await;
            if self.tools.stuck {
                self.engine.finish_turn(results);
                return Ok(Outcome::Paused(STUCK.into()));
            }
            if let Some(text) = self.tools.supervisor().take_steer() {
                self.tools.phase(Phase::Correction);
                self.engine.steer(text);
            }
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
        if self.transport_bills {
            return Ok(());
        }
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
