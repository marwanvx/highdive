//! The daemon's real session: the user's Codex on the live desktop (X11, or the portal on Wayland).
use crate::{
    agent::{Agent, Outcome},
    codex::{Host, INSTRUCTIONS, ask, tool_specs},
    desktop::Desktop,
    engine::keyed::{Key, Keyed, Provider},
    portal::{Gnome, PortalDesktop},
    serve::{Link, Session, worker},
    spend::Spend,
    supervisor::Supervisor,
    x11::X11Desktop,
};
use highdive_core::engine::{EngineError, codex::Codex};
use highdive_desktop::{keys, x11::X11};
use std::io;
use tokio::process::{ChildStdin, ChildStdout};

/// Codex, the registry and one desktop.
pub struct CodexSession<D> {
    codex: Codex<ChildStdout, ChildStdin>,
    host: Host<D>,
    spend: Spend,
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
        ask(&mut self.codex, &mut self.host, request, Some(&self.spend))
            .await
            .map_err(io::Error::other)
    }

    fn supervisor(&self) -> Supervisor {
        self.host.supervisor()
    }

    async fn interrupted(&mut self) {
        self.host.clear_overlay().await;
    }
}

/// A key-based engine (OpenAI, Claude, Gemini, OpenAI-compatible) and one desktop.
pub struct KeySession<D>(Agent<Keyed, D>);

impl<D: Desktop> Session for KeySession<D> {
    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        self.0
            .tools
            .set_teach_me(highdive_core::teach_me().unwrap_or(true));
        self.0.run(request).await
    }

    fn supervisor(&self) -> Supervisor {
        self.0.tools.supervisor()
    }

    async fn interrupted(&mut self) {
        self.0.tools.clear_overlay().await;
    }
}

enum Live {
    X11(Box<CodexSession<X11Desktop>>),
    Portal(Box<CodexSession<PortalDesktop<Gnome>>>),
    KeyX11(Box<KeySession<X11Desktop>>),
    KeyPortal(Box<KeySession<PortalDesktop<Gnome>>>),
}

impl Session for Live {
    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        match self {
            Self::X11(s) => s.ask(request).await,
            Self::Portal(s) => s.ask(request).await,
            Self::KeyX11(s) => s.ask(request).await,
            Self::KeyPortal(s) => s.ask(request).await,
        }
    }

    fn supervisor(&self) -> Supervisor {
        match self {
            Self::X11(s) => s.supervisor(),
            Self::Portal(s) => s.supervisor(),
            Self::KeyX11(s) => s.supervisor(),
            Self::KeyPortal(s) => s.supervisor(),
        }
    }

    async fn interrupted(&mut self) {
        match self {
            Self::X11(s) => s.interrupted().await,
            Self::Portal(s) => s.interrupted().await,
            Self::KeyX11(s) => s.interrupted().await,
            Self::KeyPortal(s) => s.interrupted().await,
        }
    }
}

/// The portal desktop with the double Escape stop; GNOME shows a Wayland client no physical keys,
/// so the Shell extension reports Escape.
async fn portal(link: &Link) -> Result<PortalDesktop<Gnome>, String> {
    let mut desktop = PortalDesktop::start().await.map_err(|e| e.to_string())?;
    if let Ok(Some(window)) = highdive_core::double_escape() {
        let supervisor = link.supervisor.clone();
        if let Err(e) = desktop
            .watch_escape(window, move || supervisor.stop())
            .await
        {
            eprintln!("highdive: double Escape stop is unavailable: {e}");
        }
    }
    Ok(desktop)
}

fn x11(link: &Link) -> Result<X11Desktop, String> {
    let x11 = X11::connect().map_err(|e| e.to_string())?;
    Ok(X11Desktop::new(x11).with_overlay(link.clone()))
}

/// Wayland sessions also have an XWayland DISPLAY, so ask for Wayland first.
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// The key-based engine of config.toml, once the user agreed to it (`provider_consent`) and a key is stored.
pub fn keyed_engine(name: &str) -> Result<Keyed, String> {
    let provider = Provider::parse(name).ok_or_else(|| {
        format!(
            "engine {name:?} is not available; use codex, openai, anthropic, gemini or compatible in config.toml"
        )
    })?;
    let consent = highdive_core::provider_consent()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| {
            format!("set provider_consent = true to let highdive send requests to {name}; nothing is sent before")
        })?;
    let key = Key::read(provider);
    if key.is_none() && provider != Provider::Compatible {
        return Err(format!(
            "no API key for {name}: store it with `secret-tool store --label=highdive service highdive provider {name}` or set {}",
            provider.env_key()
        ));
    }
    Keyed::new(&consent, key, INSTRUCTIONS).map_err(|e| e.to_string())
}

async fn start_keyed(link: Link, name: &str) -> Result<Live, String> {
    let engine = keyed_engine(name)?;
    let spend = Spend::from_config().map_err(|e| e.to_string())?;
    if wayland() {
        let tools = link.tools(portal(&link).await?);
        let agent = Agent::new(engine, tools).with_spend(spend);
        return Ok(Live::KeyPortal(Box::new(KeySession(agent))));
    }
    let tools = link.tools(x11(&link)?);
    let agent = Agent::new(engine, tools).with_spend(spend);
    Ok(Live::KeyX11(Box::new(KeySession(agent))))
}

async fn start(link: Link) -> Result<Live, String> {
    let engine = highdive_core::engine_name().map_err(|e| e.to_string())?;
    if engine != "codex" {
        return start_keyed(link, &engine).await;
    }
    let consent = highdive_core::codex_consent()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| EngineError::NoConsent.to_string())?;
    let spend = Spend::from_config().map_err(|e| e.to_string())?;
    let codex = Codex::spawn(consent, &tool_specs(), INSTRUCTIONS)
        .await
        .map_err(|e| e.to_string())?;
    if wayland() {
        let host = Host::new(link.tools(portal(&link).await?));
        return Ok(Live::Portal(Box::new(CodexSession { codex, host, spend })));
    }
    let desktop = x11(&link)?;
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
