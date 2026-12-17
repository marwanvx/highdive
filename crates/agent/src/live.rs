//! The daemon's real session: the user's Codex on the live desktop (X11, or the portal on Wayland).
use crate::{
    agent::Outcome,
    codex::{Host, INSTRUCTIONS, ask, tool_specs},
    desktop::Desktop,
    portal::{Gnome, PortalDesktop},
    serve::{Link, Session, worker},
    spend::Spend,
    supervisor::Supervisor,
    x11::X11Desktop,
};
use highdive_core::engine::{
    EngineError,
    codex::{Codex, Consent},
};
use highdive_desktop::{keys, x11::X11};
use std::io;
use tokio::process::{ChildStdin, ChildStdout};

/// Codex, the registry and one desktop.
pub struct CodexSession<D> {
    codex: Codex<ChildStdout, ChildStdin>,
    host: Host<D>,
    spend: Option<Spend>,
}

impl<D: Desktop> Session for CodexSession<D> {
    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        // Read per request, so changing config.toml takes effect on the next one; unreadable means on.
        self.host
            .set_teach_me(highdive_core::teach_me().unwrap_or(true));
        self.host
            .set_approvals(highdive_core::approvals().unwrap_or_default());
        self.host
            .set_glide(highdive_core::pointer_glide().unwrap_or_default());
        self.codex
            .set_speed(highdive_core::speed().unwrap_or_default());
        ask(
            &mut self.codex,
            &mut self.host,
            request,
            self.spend.as_ref(),
        )
        .await
        .map_err(io::Error::other)
    }

    fn supervisor(&self) -> Supervisor {
        self.host.supervisor()
    }

    fn current(&self) -> bool {
        codex_allowed().is_ok()
    }

    async fn interrupted(&mut self) {
        self.host.clear_overlay().await;
    }
}

enum Live {
    X11(Box<CodexSession<X11Desktop>>),
    Portal(Box<CodexSession<PortalDesktop<Gnome>>>),
}

impl Session for Live {
    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        match self {
            Self::X11(s) => s.ask(request).await,
            Self::Portal(s) => s.ask(request).await,
        }
    }

    fn supervisor(&self) -> Supervisor {
        match self {
            Self::X11(s) => s.supervisor(),
            Self::Portal(s) => s.supervisor(),
        }
    }

    fn current(&self) -> bool {
        match self {
            Self::X11(s) => s.current(),
            Self::Portal(s) => s.current(),
        }
    }

    async fn interrupted(&mut self) {
        match self {
            Self::X11(s) => s.interrupted().await,
            Self::Portal(s) => s.interrupted().await,
        }
    }
}

/// The engine and the user's consent as the config says now.
fn codex_allowed() -> Result<Consent, String> {
    let engine = highdive_core::engine_name().map_err(|e| e.to_string())?;
    if engine != "codex" {
        return Err(format!(
            "engine {engine:?} is not available yet; set engine = \"codex\" in config.toml"
        ));
    }
    highdive_core::codex_consent()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| EngineError::NoConsent.to_string())
}

async fn start(link: Link) -> Result<Live, String> {
    let consent = codex_allowed()?;
    // Plan turns are only counted, never refused: a damaged spend file must not keep Codex from starting.
    let spend = Spend::from_config()
        .inspect_err(|e| eprintln!("highdive: usage is not counted: {e}"))
        .ok();
    let codex = Codex::spawn(consent, &tool_specs(), INSTRUCTIONS)
        .await
        .map_err(|e| e.to_string())?;
    // Wayland sessions also have an XWayland DISPLAY, so ask for Wayland first.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let mut desktop = PortalDesktop::start().await.map_err(|e| e.to_string())?;
        // GNOME shows a Wayland client no physical keys: the Shell extension reports Escape.
        if let Ok(Some(window)) = highdive_core::double_escape() {
            let supervisor = link.supervisor.clone();
            if let Err(e) = desktop
                .watch_escape(window, move || supervisor.stop())
                .await
            {
                eprintln!("highdive: double Escape stop is unavailable: {e}");
            }
        }
        let host = Host::new(link.tools(desktop));
        return Ok(Live::Portal(Box::new(CodexSession { codex, host, spend })));
    }
    let desktop =
        X11Desktop::new(X11::connect().map_err(|e| e.to_string())?).with_overlay(link.clone());
    let host = Host::new(link.tools(desktop));
    Ok(Live::X11(Box::new(CodexSession { codex, host, spend })))
}

/// Double Escape stops the agent on X11, where the session shows physical keys (Wayland: see `start`).
/// Says so when it cannot.
fn watch_escape(supervisor: Supervisor) {
    let window = match highdive_core::double_escape() {
        Ok(Some(window)) => window,
        Ok(None) => return,
        Err(e) => return eprintln!("highdive: double Escape stop is off: {e}"),
    };
    if keys::unavailable().is_some() {
        return;
    }
    if let Err(e) = keys::watch(window, false, move || supervisor.stop()) {
        eprintln!("highdive: double Escape stop is unavailable: {e}");
    }
}

/// For `highdive_core::run`: every request runs on the user's Codex and the live desktop.
pub fn live() -> impl FnOnce(highdive_core::task::Jobs) + Send {
    let work = worker(start);
    move |jobs| {
        watch_escape(jobs.supervisor());
        work(jobs)
    }
}
