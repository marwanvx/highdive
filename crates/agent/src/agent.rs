//! The loop: the model writes a batch of calls, each runs through the executor as it arrives,
//! and the next round starts from what happened plus a fresh frame.
use crate::{
    control::State,
    desktop::Desktop,
    engine::{Engine, Input},
    run::{End, Tools},
    stream::run_turn,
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
    /// The round limit or the user's pause; context is kept and [`Agent::resume`] carries on.
    Paused(String),
    Stopped,
}

pub struct Agent<E, D> {
    pub engine: E,
    pub tools: Tools<D>,
    rounds: usize,
    /// The round that was about to be sent when the task paused.
    pending: Option<Input>,
}

impl<E: Engine, D: Desktop> Agent<E, D> {
    pub fn new(engine: E, tools: Tools<D>) -> Self {
        Self {
            engine,
            tools,
            rounds: DEFAULT_ROUNDS,
            pending: None,
        }
    }

    pub fn rounds(mut self, rounds: usize) -> Self {
        self.rounds = rounds;
        self
    }

    /// A new request. The engine keeps its own conversation, so an answer to `ask_user` goes here too.
    pub async fn run(&mut self, request: impl Into<String>) -> io::Result<Outcome> {
        self.tools.supervisor().reset();
        self.pending = None;
        self.go(Input::Request(request.into())).await
    }

    /// "Continue" after a pause: the saved round goes to the engine with a fresh round budget.
    pub async fn resume(&mut self) -> io::Result<Outcome> {
        self.tools.supervisor().resume();
        let input = self
            .pending
            .take()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "nothing is paused"))?;
        self.go(input).await
    }

    async fn go(&mut self, mut input: Input) -> io::Result<Outcome> {
        for _ in 0..self.rounds {
            match self.tools.supervisor().state() {
                State::Stopped => return Ok(Outcome::Stopped),
                State::Paused => {
                    self.pending = Some(input);
                    return Ok(Outcome::Paused("Paused. Say continue.".into()));
                }
                State::Running => {}
            }
            let mut results = run_turn(&mut self.engine, &mut self.tools, input).await?;
            match self.tools.take_end() {
                Some(End::Done { summary, success }) => {
                    return Ok(Outcome::Done { summary, success });
                }
                Some(End::Asked(question)) => return Ok(Outcome::Asked(question)),
                None => {}
            }
            let Some(last) = results.last_mut() else {
                return Ok(Outcome::Said(String::new()));
            };
            self.tools.show_screen(last).await;
            input = Input::Results(results);
        }
        self.pending = Some(input);
        Ok(Outcome::Paused(format!(
            "Paused after {} steps. Say continue.",
            self.rounds
        )))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
