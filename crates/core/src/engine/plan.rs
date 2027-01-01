//! The engines that run on the user's own plan, in the user's own program.
use super::{EngineError, Image, ToolHost, ToolSpec, antigravity, claude, codex};
use crate::{Thinking, recording::Recording};
use tokio::process::{ChildStdin, ChildStdout};

/// An engine that runs the conversation itself and calls back for every tool.
pub trait PlanEngine {
    fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> impl Future<Output = Result<String, EngineError>>;
}

impl<R, W> PlanEngine for codex::Codex<R, W>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    async fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> Result<String, EngineError> {
        self.run(request, frame, host).await
    }
}

/// Which plan the user chose, and the model on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Consent {
    Codex(codex::Consent),
    Claude(claude::Consent),
    Antigravity(antigravity::Consent),
}

impl Consent {
    /// The models the plan offers for this work. Runs none.
    pub async fn models(&self) -> Result<Vec<String>, EngineError> {
        match self {
            Self::Codex(consent) => codex::Codex::models(consent).await,
            Self::Claude(consent) => claude::Claude::models(consent).await,
            Self::Antigravity(consent) => antigravity::Antigravity::models(consent).await,
        }
    }
}

/// What one conversation is started with.
#[derive(Clone, Debug, PartialEq)]
pub struct Brief {
    pub tools: Vec<ToolSpec>,
    pub instructions: String,
    pub thinking: Thinking,
}

type Codex = codex::Codex<ChildStdout, ChildStdin>;
type Claude = claude::Claude<ChildStdout, ChildStdin>;
type Antigravity = antigravity::Antigravity<ChildStdout, ChildStdin>;

pub enum Plan {
    Codex(Box<Codex>),
    Claude(Box<Claude>),
    Antigravity(Box<Antigravity>),
}

/// A program started while the user is still typing or speaking. Nothing has gone to its model.
pub enum Ahead {
    Codex(Box<codex::Ahead>),
    /// These take what the conversation starts with when they start themselves.
    Claude(Box<Claude>, claude::Consent, Brief),
    Antigravity(Box<Antigravity>, antigravity::Consent, Brief),
}

impl Ahead {
    pub async fn start(consent: Consent, brief: Brief) -> Result<Self, EngineError> {
        Ok(match consent {
            Consent::Codex(consent) => Self::Codex(Box::new(Codex::ahead(consent).await?)),
            Consent::Claude(consent) => {
                let claude =
                    Claude::spawn(&consent, &brief.tools, &brief.instructions, brief.thinking)
                        .await?;
                Self::Claude(Box::new(claude), consent, brief)
            }
            Consent::Antigravity(consent) => {
                let Brief {
                    tools,
                    instructions,
                    thinking,
                } = &brief;
                let agy = Antigravity::spawn(&consent, tools, instructions, *thinking).await?;
                Self::Antigravity(Box::new(agy), consent, brief)
            }
        })
    }

    /// The conversation, if this was started for what the user has chosen now.
    async fn open(self, consent: &Consent, brief: &Brief) -> Option<Plan> {
        match (self, consent) {
            (Self::Codex(ahead), Consent::Codex(now)) if ahead.fits(now) => {
                let opened = ahead.open(&brief.tools, &brief.instructions, brief.thinking);
                Some(Plan::Codex(Box::new(opened.await.ok()?)))
            }
            (Self::Claude(claude, started, with), Consent::Claude(now))
                if started == *now && with == *brief =>
            {
                Some(Plan::Claude(claude))
            }
            (Self::Antigravity(agy, started, with), Consent::Antigravity(now))
                if started == *now && with == *brief =>
            {
                Some(Plan::Antigravity(agy))
            }
            _ => None,
        }
    }
}

impl Plan {
    /// The conversation: on the program started ahead while it still serves, else on a new one.
    pub async fn open(
        ahead: Option<Ahead>,
        consent: &Consent,
        brief: &Brief,
    ) -> Result<Self, EngineError> {
        if let Some(ahead) = ahead
            && let Some(plan) = ahead.open(consent, brief).await
        {
            return Ok(plan);
        }
        let Brief {
            tools,
            instructions,
            thinking,
        } = brief;
        Ok(match consent {
            Consent::Codex(consent) => Self::Codex(Box::new(
                Codex::spawn(consent, tools, instructions, *thinking).await?,
            )),
            Consent::Claude(consent) => Self::Claude(Box::new(
                Claude::spawn(consent, tools, instructions, *thinking).await?,
            )),
            Consent::Antigravity(consent) => Self::Antigravity(Box::new(
                Antigravity::spawn(consent, tools, instructions, *thinking).await?,
            )),
        })
    }

    pub fn thinking(&self) -> Thinking {
        match self {
            Self::Codex(codex) => codex.thinking(),
            Self::Claude(claude) => claude.thinking(),
            Self::Antigravity(agy) => agy.thinking(),
        }
    }

    /// Whether the model takes the user's voice itself.
    pub fn hears(&self) -> bool {
        match self {
            Self::Codex(codex) => codex.hears(),
            Self::Claude(_) | Self::Antigravity(_) => false,
        }
    }

    pub fn hear(&mut self, recordings: Vec<Recording>) {
        if let Self::Codex(codex) = self {
            codex.hear(recordings);
        }
    }
}

impl PlanEngine for Plan {
    async fn run(
        &mut self,
        request: &str,
        frame: Option<&Image>,
        host: &mut impl ToolHost,
    ) -> Result<String, EngineError> {
        match self {
            Self::Codex(codex) => codex.run(request, frame, host).await,
            Self::Claude(claude) => claude.run(request, frame, host).await,
            Self::Antigravity(agy) => agy.run(request, frame, host).await,
        }
    }
}
