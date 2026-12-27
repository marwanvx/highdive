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
use highdive_core::{
    engine::{ANSWER_SHOWN, EMPTY_REPLY},
    task::{Phase, Reply},
};
use std::{io, time::SystemTime};

/// A safety ceiling on actions and on model turns, far above ordinary work: what normally ends a
/// task that goes nowhere is the progress check.
pub const DEFAULT_ROUNDS: usize = 200;

pub(crate) const STUCK: &str =
    "Paused: the last steps changed nothing on screen and found nothing new. Say continue.";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done {
        summary: String,
        success: bool,
    },
    /// The model called `ask_user`: show the question, and send the answer as the next request.
    Asked(String),
    Partial(String),
    /// The model ended its turn with text and no `done`. Nothing says the task succeeded.
    Said(String),
    /// The task stopped early; the engine keeps its context and a new request carries on.
    Paused(String),
    Stopped,
    /// Sharing or spending rules prevent the agent from sending anything further.
    Refused(String),
}

const HANDED_BACK: &str =
    "Paused: fill in the password or payment field yourself, then say continue.";
const NO_ANSWER: &str = "Paused: the provider did not answer. Say continue to try again.";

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
            None => match interruption(self.supervisor().state()) {
                Some(Outcome::Paused(_)) if self.handed_back => {
                    Some(Outcome::Paused(HANDED_BACK.into()))
                }
                end => end,
            },
        }
    }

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
        let ran = self.run_rounds(request).await;
        // However the rounds ended, the pointer of the task goes with them.
        self.tools.release_marks().await;
        ran
    }

    async fn run_rounds(&mut self, request: String) -> io::Result<Outcome> {
        let mut input = Input::Request(request);
        let mut asked_again = false;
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
            let mut seen = false;
            if round == 0 && self.engine.wants_view() {
                let view = self.tools.frame().await.ok();
                seen = view.is_some();
                if let Some(end) = interruption(self.tools.supervisor().state()) {
                    return Ok(end);
                }
                self.engine
                    .set_view(view)
                    .inspect_err(|_| self.tools.reject_frame())?;
            }
            if let Input::Request(text) = &mut input {
                let now = SystemTime::now();
                self.tools.add_context(text, seen, now).await;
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
            let turn = turn.inspect_err(|_| self.tools.invalidate_view());
            // The conversation stays, so a provider that is silent for a while costs little work.
            if turn
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
            {
                // A call that already ran may have ended or paused the task itself.
                let end = self.tools.outcome();
                return Ok(end.unwrap_or_else(|| Outcome::Paused(NO_ANSWER.into())));
            }
            let (mut results, batch) = turn?;
            let answered = self.tools.reply_over();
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
                let text = self.engine.take_text();
                // Go on after a reply that only answered what the user sent, and ask once more for
                // one that says nothing at all.
                let note = if answered {
                    Some(ANSWER_SHOWN)
                } else if text.is_empty()
                    && self.engine.steerable()
                    && !std::mem::replace(&mut asked_again, true)
                {
                    Some(EMPTY_REPLY)
                } else {
                    None
                };
                if let Some(note) = note.filter(|_| round < self.rounds) {
                    self.engine.steer(note.into());
                    input = Input::Results(Vec::new());
                    continue;
                }
                return Ok(self.tools.reply(text));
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
            if let Some((text, recordings)) = self.tools.supervisor().take_steer() {
                self.tools.phase(Phase::Correction);
                self.engine.hear(recordings);
                self.engine.steer(text);
                self.tools.answering = true;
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

#[cfg(test)]
mod tests;
