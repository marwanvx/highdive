//! The daemon's real session: the chosen engine (a plan, or a key-based provider) on the live desktop (X11, or the portal on Wayland).
use crate::{
    agent::{Agent, Outcome},
    desktop::Desktop,
    engine::{
        Engine,
        keyed::{self, Key, Keyed, Models},
    },
    host::{Host, ask, instructions, personal, tool_specs_offering},
    run::{Tools, facts, memory::Remembering},
    serve::{After, Link, Past, Session, Sharing, worker_with_startup_sharing},
    spend::Spend,
    tools::{FINISHES, GROUP, NUMBERS},
};
use highdive_core::engine::{
    EngineError, NO_PROVIDER,
    plan::{Ahead, Brief, Consent, Plan},
};
use highdive_core::providers::{PROVIDERS, Provider};
use highdive_core::recording::Recording;
use highdive_core::{ProviderConsent, RequestSettings, memory::Store, task::ToolCall};
use highdive_desktop::coords::Limit;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::sync::oneshot;
#[cfg(target_os = "linux")]
use {
    crate::{
        portal::{DesktopHealth, Gnome, PortalDesktop},
        supervisor::Supervisor,
        x11::X11Desktop,
    },
    highdive_core::Backend,
    highdive_desktop::{capture::filter::gnome::Shell, keys, x11::X11},
    std::time::Duration,
};

/// What the user told Highdive about themselves, as one conversation is started with it.
struct About {
    custom: String,
    instructions: String,
    memory: Option<Remembering>,
}

/// Read when a change is made, so that turning memory off holds at once.
fn memory_on() -> bool {
    highdive_core::personal_settings().is_ok_and(|p| p.memory)
}

impl About {
    fn read() -> Result<Self, String> {
        let settings = highdive_core::personal_settings().map_err(|e| e.to_string())?;
        let memory = if settings.memory {
            let store = Store::user().map_err(|e| e.to_string())?;
            Some(Remembering::new(store, memory_on))
        } else {
            None
        };
        let mut about = Self::new(settings.custom_instructions, memory);
        about.instructions.push_str(&facts::system());
        about.instructions.push_str(&facts::save_folders());
        Ok(about)
    }

    fn new(custom: String, memory: Option<Remembering>) -> Self {
        let entries = memory.as_ref().and_then(|m| m.known.as_deref());
        Self {
            instructions: instructions(&custom, entries.unwrap_or_default()),
            custom,
            memory,
        }
    }
}

/// What the user told Highdive about themselves and this computer, and the tools, for a live model that
/// gives at most `steps` steps in one `do`. The rest of the catalogue is for a task with an end.
pub fn for_live_model(steps: usize) -> Result<(String, Vec<Value>), String> {
    let settings = highdive_core::personal_settings().map_err(|e| e.to_string())?;
    let memories = if settings.memory {
        let store = Store::user().map_err(|e| e.to_string())?;
        Remembering::new(store, memory_on).known.unwrap_or_default()
    } else {
        Vec::new()
    };
    let about = [
        personal(&settings.custom_instructions, &memories),
        facts::system(),
        facts::save_folders(),
    ]
    .concat();
    Ok((about, live_tools(steps, settings.memory)))
}

fn live_tools(steps: usize, memory: bool) -> Vec<Value> {
    let wanted = ["do", "script", "elements", "read_text", "memory"];
    (tool_specs_offering(memory).into_iter())
        .filter(|tool| wanted.contains(&tool.name.as_str()))
        .map(|mut tool| {
            if tool.name == GROUP {
                tool.description = tool.description.replace(FINISHES, "");
                tool.input_schema["properties"]["steps"]["maxItems"] = steps.into();
                if let Some(all) = tool.input_schema["properties"].as_object_mut() {
                    all.remove("done");
                }
            }
            let all = json!({
                "type": "function",
                "name": tool.name,
                "description": tool.description,
                "parameters": tool.input_schema,
            });
            serde_json::from_str(&all.to_string().replace(NUMBERS, "")).unwrap_or(all)
        })
        .collect()
}

/// Whether a conversation started with `custom` still matches the settings: a change applies from
/// the next request, which then starts a new conversation.
fn about_current(custom: &str, memory_current: impl FnOnce(bool) -> bool) -> bool {
    highdive_core::personal_settings()
        .is_ok_and(|now| now.custom_instructions == custom && memory_current(now.memory))
}

/// Whether a plan conversation opened with these is still what the user has chosen.
fn plan_current(consent: &Consent, thinking: highdive_core::Thinking) -> bool {
    highdive_core::plan_consent().is_ok_and(|now| now.as_ref() == Some(consent))
        && highdive_core::request_settings().is_ok_and(|now| now.thinking == thinking)
}

pub struct PlanSession<D> {
    plan: Plan,
    consent: Consent,
    host: Host<D>,
    custom: String,
}

impl<D: Desktop> PlanSession<D> {
    fn new(
        plan: Plan,
        consent: Consent,
        tools: Tools<D>,
        sharing: Sharing,
        spend: Option<Spend>,
        about: About,
    ) -> Self {
        let mut host = Host::new(tools);
        host.sharing = Some(sharing);
        host.spend = spend;
        host.set_memory(about.memory);
        Self {
            plan,
            consent,
            host,
            custom: about.custom,
        }
    }
}

impl<D: Desktop> Session for PlanSession<D> {
    async fn replay(&mut self, call: ToolCall) -> io::Result<Outcome> {
        crate::replay::replay(self.host.tools(), call).await
    }

    async fn view(&mut self) -> io::Result<()> {
        crate::replay::view(self.host.tools()).await
    }

    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        let settings = highdive_core::request_settings()?;
        self.host.set_approvals(settings.approvals);
        self.host.set_glide(settings.glide);
        ask(&mut self.plan, &mut self.host, request)
            .await
            .map_err(io::Error::other)
    }

    async fn reusable(&self) -> bool {
        plan_current(&self.consent, self.plan.thinking())
            && about_current(&self.custom, |on| self.host.memory_current(on))
    }

    fn sharing(&self) -> Option<Sharing> {
        self.host.sharing.clone()
    }

    fn steerable(&self) -> bool {
        true
    }

    fn hears(&self) -> bool {
        self.plan.hears()
    }

    fn hear(&mut self, recordings: Vec<Recording>) {
        self.plan.hear(recordings);
    }

    async fn live_over(&mut self) {
        self.host.tools().release_marks().await;
    }

    async fn interrupted(&mut self) {
        self.host.clear_overlay().await;
    }

    // The conversation lives in the program: a turn that failed leaves it usable, a dropped one may
    // have cut the protocol in the middle of a message.
    fn after(&self, error: Option<&io::Error>) -> After {
        plan_after(error)
    }

    // A stopped turn is interrupted, which the program has to confirm. Still within the stop budget.
    fn wind_down(&self) -> std::time::Duration {
        std::time::Duration::from_millis(150)
    }
}

fn plan_after(error: Option<&io::Error>) -> After {
    match error.and_then(|e| e.get_ref()?.downcast_ref()) {
        // A conversation that no longer fits would fail the same way again.
        Some(EngineError::Failed(_, why))
            if !["context", "too long"]
                .iter()
                .any(|full| why.to_ascii_lowercase().contains(full)) =>
        {
            After::Keep
        }
        _ => After::Forget,
    }
}

struct KeySession<D> {
    agent: Agent<Keyed, D>,
    identity: KeyedIdentity,
    custom: String,
}

impl<D: Desktop> KeySession<D> {
    fn new(
        engine: Keyed,
        tools: Tools<D>,
        identity: KeyedIdentity,
        spend: Spend,
        about: About,
    ) -> Self {
        let grid = engine.grid;
        let mut agent = Agent::new(engine, tools).with_spend(spend);
        agent.tools.grid = grid;
        agent.tools.set_memory(about.memory);
        Self {
            agent,
            identity,
            custom: about.custom,
        }
    }
}

impl<D: Desktop> Session for KeySession<D> {
    async fn replay(&mut self, call: ToolCall) -> io::Result<Outcome> {
        crate::replay::replay(&mut self.agent.tools, call).await
    }

    async fn view(&mut self) -> io::Result<()> {
        crate::replay::view(&mut self.agent.tools).await
    }

    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        let settings = highdive_core::request_settings()?;
        self.agent.engine.set_thinking(settings.thinking);
        apply_request_settings(&mut self.agent, settings)?;
        self.agent.run_admitted(request).await
    }

    fn steerable(&self) -> bool {
        true
    }

    fn hears(&self) -> bool {
        self.agent.hears()
    }

    fn hear(&mut self, recordings: Vec<Recording>) {
        self.agent.hear(recordings);
    }

    async fn reusable(&self) -> bool {
        about_current(&self.custom, |on| self.agent.tools.memory_current(on))
            && keyed_identity_current(&self.identity, &self.agent.engine).await
    }

    fn warm(&self) {
        self.agent.engine.warm();
    }

    fn sharing(&self) -> Option<Sharing> {
        self.agent.engine.sharing.clone()
    }

    async fn live_over(&mut self) {
        self.agent.tools.release_marks().await;
    }

    async fn interrupted(&mut self) {
        interrupt_key_agent(&mut self.agent).await;
        self.agent.engine.drop_pending();
    }

    fn after(&self, error: Option<&io::Error>) -> After {
        match error {
            None => After::Rebuild,
            Some(error) if keyed::transient(error) => After::Keep,
            Some(_) => After::Forget,
        }
    }

    // A memory the user deleted must not go out again with the conversation that holds it.
    fn past(&mut self) -> Option<Past> {
        let current = self.agent.tools.memory_current(memory_on());
        current.then(|| Box::new(self.agent.engine.past()) as Past)
    }

    fn resume(&mut self, past: Past) -> bool {
        past.downcast()
            .is_ok_and(|past| self.agent.engine.resume(*past))
    }

    fn forgot(&mut self) -> bool {
        self.agent.engine.take_forgot()
    }
}

#[derive(Clone)]
struct KeyedIdentity {
    consent: ProviderConsent,
}

impl KeyedIdentity {
    fn matches(&self, engine: &str, consent: Option<&ProviderConsent>) -> bool {
        engine == self.consent.engine && consent == Some(&self.consent)
    }
}

async fn keyed_identity_current(identity: &KeyedIdentity, keyed: &Keyed) -> bool {
    let Ok(engine) = highdive_core::engine_name() else {
        return false;
    };
    let Ok(consent) = highdive_core::provider_consent() else {
        return false;
    };
    if !identity.matches(&engine, consent.as_ref()) {
        return false;
    }
    let Some(provider) = keyed::provider(&identity.consent.engine) else {
        return false;
    };
    let key = Key::read_async(provider, identity.consent.base_url.as_deref()).await;
    keyed.matches_key(key.as_ref())
}

fn apply_request_settings<E: Engine, D: Desktop>(
    agent: &mut Agent<E, D>,
    settings: RequestSettings,
) -> io::Result<()> {
    agent.tools.set_approvals(settings.approvals);
    agent.tools.set_glide(settings.glide);
    agent.set_spend_cap_cents(settings.cap_cents)
}

async fn interrupt_key_agent<E: Engine, D: Desktop>(agent: &mut Agent<E, D>) {
    agent.tools.clear_overlay().await;
    // A stopped provider round was still sent; count what it used before the session goes.
    let _ = agent.bill(true);
}

enum One<D> {
    Plan(Box<PlanSession<D>>),
    Key(Box<KeySession<D>>),
}

impl<D: Desktop> Session for One<D> {
    async fn replay(&mut self, call: ToolCall) -> io::Result<Outcome> {
        match self {
            Self::Plan(s) => s.replay(call).await,
            Self::Key(s) => s.replay(call).await,
        }
    }

    async fn view(&mut self) -> io::Result<()> {
        match self {
            Self::Plan(s) => s.view().await,
            Self::Key(s) => s.view().await,
        }
    }

    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        match self {
            Self::Plan(s) => s.ask(request).await,
            Self::Key(s) => s.ask(request).await,
        }
    }

    fn warm(&self) {
        match self {
            Self::Plan(_) => {}
            Self::Key(s) => s.warm(),
        }
    }

    fn steerable(&self) -> bool {
        match self {
            Self::Plan(s) => s.steerable(),
            Self::Key(s) => s.steerable(),
        }
    }

    fn hears(&self) -> bool {
        match self {
            Self::Plan(s) => s.hears(),
            Self::Key(s) => s.hears(),
        }
    }

    fn hear(&mut self, recordings: Vec<Recording>) {
        match self {
            Self::Plan(s) => s.hear(recordings),
            Self::Key(s) => s.hear(recordings),
        }
    }

    async fn reusable(&self) -> bool {
        match self {
            Self::Plan(s) => s.reusable().await,
            Self::Key(s) => s.reusable().await,
        }
    }

    fn sharing(&self) -> Option<Sharing> {
        match self {
            Self::Plan(s) => s.sharing(),
            Self::Key(s) => s.sharing(),
        }
    }

    async fn live_over(&mut self) {
        match self {
            Self::Plan(s) => s.live_over().await,
            Self::Key(s) => s.live_over().await,
        }
    }

    async fn interrupted(&mut self) {
        match self {
            Self::Plan(s) => s.interrupted().await,
            Self::Key(s) => s.interrupted().await,
        }
    }

    fn after(&self, error: Option<&io::Error>) -> After {
        match self {
            Self::Plan(s) => s.after(error),
            Self::Key(s) => s.after(error),
        }
    }

    fn wind_down(&self) -> std::time::Duration {
        match self {
            Self::Plan(s) => s.wind_down(),
            Self::Key(s) => s.wind_down(),
        }
    }

    fn past(&mut self) -> Option<Past> {
        match self {
            Self::Plan(s) => s.past(),
            Self::Key(s) => s.past(),
        }
    }

    fn resume(&mut self, past: Past) -> bool {
        match self {
            Self::Plan(s) => s.resume(past),
            Self::Key(s) => s.resume(past),
        }
    }

    fn forgot(&mut self) -> bool {
        match self {
            Self::Plan(s) => s.forgot(),
            Self::Key(s) => s.forgot(),
        }
    }
}

#[cfg(windows)]
type Live = One<crate::windows::desktop::WindowsDesktop>;

#[cfg(target_os = "linux")]
enum Live {
    X11(One<X11Desktop>),
    Portal(One<PortalDesktop<Gnome>>, DesktopHealth),
}

#[cfg(target_os = "linux")]
impl Session for Live {
    async fn replay(&mut self, call: ToolCall) -> io::Result<Outcome> {
        match self {
            Self::X11(s) => s.replay(call).await,
            Self::Portal(s, health) => health.during(s.replay(call)).await,
        }
    }

    async fn view(&mut self) -> io::Result<()> {
        match self {
            Self::X11(s) => s.view().await,
            Self::Portal(s, health) => health.during(s.view()).await,
        }
    }

    async fn ask(&mut self, request: &str) -> io::Result<Outcome> {
        match self {
            Self::X11(s) => s.ask(request).await,
            Self::Portal(s, health) => health.during(s.ask(request)).await,
        }
    }

    fn warm(&self) {
        match self {
            Self::X11(s) => s.warm(),
            Self::Portal(s, _) => s.warm(),
        }
    }

    fn steerable(&self) -> bool {
        match self {
            Self::X11(s) => s.steerable(),
            Self::Portal(s, _) => s.steerable(),
        }
    }

    fn hears(&self) -> bool {
        match self {
            Self::X11(s) => s.hears(),
            Self::Portal(s, _) => s.hears(),
        }
    }

    fn hear(&mut self, recordings: Vec<Recording>) {
        match self {
            Self::X11(s) => s.hear(recordings),
            Self::Portal(s, _) => s.hear(recordings),
        }
    }

    async fn reusable(&self) -> bool {
        match self {
            Self::X11(s) => s.reusable().await,
            // GNOME turns extensions off on the lock screen, and sharing can end between requests.
            Self::Portal(s, health) => health.check().is_ok() && s.reusable().await,
        }
    }

    fn sharing(&self) -> Option<Sharing> {
        match self {
            Self::X11(s) => s.sharing(),
            Self::Portal(s, _) => s.sharing(),
        }
    }

    async fn live_over(&mut self) {
        match self {
            Self::X11(s) => s.live_over().await,
            Self::Portal(s, _) => s.live_over().await,
        }
    }

    async fn interrupted(&mut self) {
        match self {
            Self::X11(s) => s.interrupted().await,
            Self::Portal(s, _) => s.interrupted().await,
        }
    }

    fn after(&self, error: Option<&io::Error>) -> After {
        match self {
            Self::X11(s) => s.after(error),
            Self::Portal(s, _) => s.after(error),
        }
    }

    fn wind_down(&self) -> Duration {
        match self {
            Self::X11(s) => s.wind_down(),
            Self::Portal(s, _) => s.wind_down(),
        }
    }

    fn past(&mut self) -> Option<Past> {
        match self {
            Self::X11(s) => s.past(),
            Self::Portal(s, _) => s.past(),
        }
    }

    fn resume(&mut self, past: Past) -> bool {
        match self {
            Self::X11(s) => s.resume(past),
            Self::Portal(s, _) => s.resume(past),
        }
    }

    fn forgot(&mut self) -> bool {
        match self {
            Self::X11(s) => s.forgot(),
            Self::Portal(s, _) => s.forgot(),
        }
    }
}

#[cfg(target_os = "linux")]
/// The portal desktop with the double Escape stop; GNOME shows a Wayland client no physical keys,
/// so the Shell extension reports Escape.
async fn portal(link: &Link, shell: Shell) -> Result<PortalDesktop<Gnome>, String> {
    let mut desktop = PortalDesktop::start(shell, link.clone())
        .await
        .map_err(|e| e.to_string())?;
    let supervisor = link.supervisor.clone();
    let watching = tokio::time::timeout(
        highdive_core::budget::scaled(Duration::from_millis(750)),
        desktop.watch_escape(double_escape, move || supervisor.stop()),
    )
    .await
    .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
    if let Err(error) = watching {
        highdive_core::note!("highdive: double Escape stop is unavailable: {error}");
    }
    desktop.check_available().map_err(|e| e.to_string())?;
    Ok(desktop)
}

#[cfg(target_os = "linux")]
fn x11(link: &Link) -> Result<X11Desktop, String> {
    let x11 = X11::connect().map_err(|e| e.to_string())?;
    Ok(X11Desktop::new(x11).with_overlay(link.clone()))
}

#[cfg(target_os = "linux")]
/// The backend for this session, from the session detector (not from `WAYLAND_DISPLAY`, which
/// XWayland and stale variables set on X11 too); a session nothing can drive is refused here, naming
/// what is missing, before any engine starts.
fn backend() -> Result<Backend, String> {
    highdive_core::DesktopSession::current()
        .backend()
        .map_err(|e| e.to_string())
}

fn keyed_config(name: &str) -> Result<(&'static Provider, ProviderConsent), String> {
    if name.is_empty() {
        return Err(NO_PROVIDER.into());
    }
    let provider = keyed::provider(name).ok_or_else(|| {
        let ids: Vec<_> = PROVIDERS.iter().map(|p| p.id).collect();
        format!(
            "engine {name:?} is not available; use one of {} in config.toml",
            ids.join(", ")
        )
    })?;
    let consent = highdive_core::provider_consent()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| NO_PROVIDER.to_owned())?;
    if consent.engine != name {
        return Err(format!(
            "engine changed while starting {name}; try the request again"
        ));
    }
    Ok((provider, consent))
}

/// A new plan conversation starts with the effort its turns will ask for.
fn thinking() -> highdive_core::Thinking {
    highdive_core::request_settings().map_or_else(|_| Default::default(), |now| now.thinking)
}

fn keyed_sharing(consent: &ProviderConsent) -> Sharing {
    let (engine_name, base_url) = (consent.engine.clone(), consent.base_url.clone());
    Arc::new(move || {
        highdive_core::provider_consent().is_ok_and(|current| {
            current.is_some_and(|c| c.engine == engine_name && c.base_url == base_url)
        })
    })
}

fn keyed_setup(
    provider: &Provider,
    consent: ProviderConsent,
    key: Option<Key>,
    sharing: Sharing,
    instructions: &str,
) -> Result<(Keyed, KeyedIdentity), String> {
    if key.is_none() && provider.needs_key() {
        return Err(format!(
            "no API key for {}: save it in Settings (it goes to your system keyring), unlock the keyring, or set {}",
            provider.id, provider.env_key
        ));
    }
    let mut engine = Keyed::new(&consent, key, instructions).map_err(|e| e.to_string())?;
    engine.sharing = Some(sharing);
    Ok((engine, KeyedIdentity { consent }))
}

async fn start_keyed(
    link: Link,
    name: &str,
    startup: oneshot::Sender<Sharing>,
    spend: io::Result<Spend>,
    about: About,
) -> Result<Live, String> {
    let (provider, consent) = keyed_config(name)?;
    let sharing = keyed_sharing(&consent);
    let _ = startup.send(sharing.clone());
    #[cfg(target_os = "linux")]
    let shell = if backend()? == Backend::GnomeWayland {
        Some(Shell::connect_ready().await.map_err(|e| e.to_string())?)
    } else {
        None
    };
    let key = Key::read_async(provider, consent.base_url.as_deref()).await;
    let (mut engine, identity) = keyed_setup(provider, consent, key, sharing, &about.instructions)?;
    engine.link = Some(link.clone());
    // The first request then finds the connection open: the desktop takes about as long to start.
    engine.warm();
    let spend = spend.map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    {
        if let Some(shell) = shell {
            let mut desktop = portal(&link, shell).await?;
            desktop.limit = engine.limit;
            let health = desktop.health();
            engine.desktop_health = Some(health.clone());
            let session = KeySession::new(engine, link.tools(desktop), identity, spend, about);
            return Ok(Live::Portal(One::Key(Box::new(session)), health));
        }
        let mut desktop = x11(&link)?;
        desktop.limit = engine.limit;
        let session = KeySession::new(engine, link.tools(desktop), identity, spend, about);
        Ok(Live::X11(One::Key(Box::new(session))))
    }
    #[cfg(windows)]
    {
        let mut desktop = crate::windows::desktop::connect(&link)?;
        desktop.limit = engine.limit;
        let session = KeySession::new(engine, link.tools(desktop), identity, spend, about);
        Ok(One::Key(Box::new(session)))
    }
}

pub async fn models() -> Result<Models, String> {
    let engine = highdive_core::engine_name().map_err(|e| e.to_string())?;
    if let Some(consent) = highdive_core::plan_consent().map_err(|e| e.to_string())? {
        // A plan lists only models that can do what Highdive asks of them.
        let ids = consent.models().await.map_err(|e| e.to_string())?;
        return Ok(Models {
            ids,
            unknown: false,
            hidden: Default::default(),
        });
    }
    let consent = highdive_core::provider_consent()
        .map_err(|e| e.to_string())?
        .filter(|c| c.engine == engine)
        .ok_or_else(|| NO_PROVIDER.to_owned())?;
    tokio::task::spawn_blocking(move || keyed::models(&consent))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn start(
    link: Link,
    startup: oneshot::Sender<Sharing>,
    spend: io::Result<Spend>,
    ahead: Option<Starting>,
) -> Result<Live, String> {
    let engine = highdive_core::engine_name().map_err(|e| e.to_string())?;
    let about = About::read()?;
    let Some(consent) = highdive_core::plan_consent().map_err(|e| e.to_string())? else {
        return start_keyed(link, &engine, startup, spend, about).await;
    };
    // Plan turns are only counted, never refused: a damaged spend file must not keep the program from starting.
    let spend = spend
        .inspect_err(|e| highdive_core::note!("highdive: usage is not counted: {e}"))
        .ok();
    // Another plan is another company: agreeing to one is not agreeing to the other.
    let sharing: Sharing =
        Arc::new(move || highdive_core::engine_name().is_ok_and(|current| current == engine));
    let _ = startup.send(sharing.clone());
    on_desktop(link, consent, sharing, spend, about, ahead).await
}

#[cfg(target_os = "linux")]
async fn on_desktop(
    link: Link,
    consent: Consent,
    sharing: Sharing,
    spend: Option<Spend>,
    about: About,
    ahead: Option<Starting>,
) -> Result<Live, String> {
    let limit = picture_limit(&consent);
    let brief = brief(&about);
    if backend()? == Backend::GnomeWayland {
        let shell = Shell::connect_ready().await.map_err(|e| e.to_string())?;
        // Each takes a good part of a second and neither needs the other; one that fails ends both.
        let (desktop, plan) = tokio::try_join!(
            async {
                let mut desktop = portal(&link, shell).await?;
                desktop.limit = limit;
                let health = desktop.health();
                let ready = health.during(desktop.ready()).await;
                ready.map(|()| desktop).map_err(|e| e.to_string())
            },
            plan(ahead, &consent, &brief),
        )?;
        desktop.check_available().map_err(|e| e.to_string())?;
        let health = desktop.health();
        let session = PlanSession::new(plan, consent, link.tools(desktop), sharing, spend, about);
        return Ok(Live::Portal(One::Plan(Box::new(session)), health));
    }
    let plan = plan(ahead, &consent, &brief).await?;
    let mut desktop = x11(&link)?;
    desktop.limit = limit;
    let tools = link.tools(desktop);
    let session = PlanSession::new(plan, consent, tools, sharing, spend, about);
    Ok(Live::X11(One::Plan(Box::new(session))))
}

#[cfg(windows)]
async fn on_desktop(
    link: Link,
    consent: Consent,
    sharing: Sharing,
    spend: Option<Spend>,
    about: About,
    ahead: Option<Starting>,
) -> Result<Live, String> {
    let mut desktop = crate::windows::desktop::connect(&link)?;
    desktop.limit = picture_limit(&consent);
    let brief = brief(&about);
    let plan = plan(ahead, &consent, &brief).await?;
    let session = PlanSession::new(plan, consent, link.tools(desktop), sharing, spend, about);
    Ok(One::Plan(Box::new(session)))
}

/// The Escape window in effect now. An unreadable config keeps the stop on.
pub(crate) fn double_escape() -> Option<std::time::Duration> {
    highdive_core::double_escape().unwrap_or(Some(std::time::Duration::from_millis(600)))
}

#[cfg(target_os = "linux")]
/// Double Escape stops the agent on X11, where the session shows physical keys (Wayland: see `portal`).
/// Says so when it cannot.
fn watch_escape(supervisor: Supervisor) {
    if keys::unavailable().is_some() {
        return;
    }
    if let Err(e) = keys::watch(double_escape, false, move || supervisor.stop()) {
        highdive_core::note!("highdive: double Escape stop is unavailable: {e}");
    }
}

fn shared_spend_for_session(shared: &mut Option<Spend>) -> io::Result<Spend> {
    // A canceled transfer can report usage after its replacement session is already running.
    if let Some(spend) = shared {
        return Ok(spend.clone());
    }
    let spend = Spend::from_config()?;
    *shared = Some(spend.clone());
    Ok(spend)
}

/// A plan's program being started for the request that is likely to follow.
type Starting = tokio::task::JoinHandle<Result<Ahead, EngineError>>;

/// Start it while the user is still typing or speaking. Nothing of theirs goes to a model with it, and
/// a failure is left for the request to meet and report.
fn start_ahead(slot: &mut Option<Starting>) {
    if slot.is_none()
        && let Ok(Some(consent)) = highdive_core::plan_consent()
        && let Ok(about) = About::read()
    {
        *slot = Some(tokio::spawn(Ahead::start(consent, brief(&about))));
    }
}

fn brief(about: &About) -> Brief {
    Brief {
        tools: tool_specs_offering(about.memory.is_some()),
        instructions: about.instructions.clone(),
        thinking: thinking(),
    }
}

/// The largest picture the plan's model gets whole.
pub(crate) fn picture_limit(consent: &Consent) -> Option<Limit> {
    match consent {
        Consent::Codex(_) => Some(Limit::GPT),
        Consent::Claude(consent) => {
            let model = consent.model.as_deref();
            let limit = model.and_then(keyed::claude_limit).unwrap_or(keyed::CLAUDE);
            // Claude Code itself shrinks what is larger.
            let edge = limit.edge.min(2000);
            Some(Limit {
                edge,
                short: edge,
                ..limit
            })
        }
        // Google names none, and it aims within 2 pixels on a 1920x1080 picture.
        Consent::Antigravity(_) => None,
    }
}

/// The session's conversation: on the program started ahead while it still serves, else on a new one.
async fn plan(ahead: Option<Starting>, consent: &Consent, brief: &Brief) -> Result<Plan, String> {
    let ahead = match ahead {
        Some(task) => task.await.ok().and_then(Result::ok),
        None => None,
    };
    Plan::open(ahead, consent, brief)
        .await
        .map_err(|e| e.to_string())
}

/// For `highdive_core::run_with_bar`: requests run on the configured provider and the live desktop.
pub fn live() -> impl FnOnce(highdive_core::task::Jobs) + Send {
    let mut shared_spend = None;
    let slot = Arc::new(std::sync::Mutex::new(None));
    let ahead = slot.clone();
    let work = worker_with_startup_sharing(
        move |link, startup| {
            let ahead = slot.lock().unwrap().take();
            let spend = shared_spend_for_session(&mut shared_spend);
            start(link, startup, spend, ahead)
        },
        move || start_ahead(&mut ahead.lock().unwrap()),
    );
    move |jobs: highdive_core::task::Jobs| {
        #[cfg(target_os = "linux")]
        watch_escape(jobs.supervisor());
        work(jobs)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_live_model_gets_the_tools_that_act_without_the_words_on_ending_a_task() {
        let tools = super::live_tools(1, true);
        let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["elements", "read_text", "script", "do", "memory"]);
        let act = tools.iter().find(|t| t["name"] == "do").unwrap();
        assert!(!act["description"].as_str().unwrap().contains("done is"));
        assert!(act["parameters"]["properties"]["done"].is_null());
        assert_eq!(act["parameters"]["properties"]["steps"]["maxItems"], 1);
        assert!(!format!("{tools:?}").contains("its number"));
        assert_eq!(super::live_tools(20, false).len(), 4);
    }

    use super::*;
    use crate::{
        engine::{Input, RawCall},
        fake,
        spend::{Billing, Meter, Tokens},
        tools::ToolSpec,
    };
    use highdive_core::{Approvals, ProviderConsent, engine::Program};
    use std::{
        collections::VecDeque,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_thinking_level_begins_a_new_plan_conversation() {
        const TEST: &str = "live::tests::a_new_thinking_level_begins_a_new_plan_conversation";
        // The settings are the user's, so this gets a process with a home of its own.
        if std::env::var_os("HIGHDIVE_TEST_THINKING").is_some() {
            use highdive_core::Thinking::{High, Medium};
            let consent = highdive_core::plan_consent().unwrap().unwrap();
            assert!(plan_current(&consent, High));
            assert!(!plan_current(&consent, Medium));
            return;
        }
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("highdive")).unwrap();
        let config = "engine = 'codex'\ncodex_consent = true\nthinking = 'high'\n";
        std::fs::write(home.path().join("highdive/config.toml"), config).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env("HIGHDIVE_TEST_THINKING", "1")
            .envs(
                ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]
                    .map(|var| (var, home.path())),
            )
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_conversation_is_told_the_system_and_where_saved_files_go() {
        const TEST: &str =
            "live::tests::a_conversation_is_told_the_system_and_where_saved_files_go";
        // Folders are the user's, so this gets a process with a home of its own.
        if std::env::var_os("HIGHDIVE_TEST_FOLDERS").is_some() {
            let told = About::read().unwrap().instructions;
            let (_, facts) = told.rsplit_once("\n\n").unwrap();
            let (system, folders) = facts.split_once('\n').unwrap();
            assert_eq!(folders, "Save folders: Documents ~/Dokumente");
            assert!(system.starts_with("System: "), "{system}");
            assert!(system.ends_with(", GNOME"), "{system}");
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let dirs = "XDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n";
        std::fs::write(home.path().join("user-dirs.dirs"), dirs).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env("HIGHDIVE_TEST_FOLDERS", "1")
            .env("XDG_CURRENT_DESKTOP", "GNOME")
            .envs(
                ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]
                    .map(|var| (var, home.path())),
            )
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
    }

    struct Script {
        calls: VecDeque<Vec<RawCall>>,
        requests: Arc<AtomicUsize>,
        billing: Billing,
        usage: Tokens,
        charge: Tokens,
    }

    impl Script {
        fn new(
            calls: Vec<Vec<RawCall>>,
            billing: Billing,
            charge: Tokens,
        ) -> (Self, Arc<AtomicUsize>) {
            let requests = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    calls: calls.into(),
                    requests: requests.clone(),
                    billing,
                    usage: Tokens::default(),
                    charge,
                },
                requests,
            )
        }
    }

    impl Engine for Script {
        fn billing(&self) -> Billing {
            self.billing.clone()
        }

        fn take_usage(&mut self) -> Tokens {
            std::mem::take(&mut self.usage)
        }

        async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
            self.requests.fetch_add(1, Ordering::SeqCst);
            self.usage = self.charge;
            Ok(self.calls.pop_front().unwrap_or_default())
        }
    }

    fn call(name: &str, args: &str) -> RawCall {
        RawCall {
            id: name.into(),
            name: name.into(),
            args: args.into(),
        }
    }

    fn settings(approvals: Approvals, glide: Duration, cap_cents: u64) -> RequestSettings {
        RequestSettings {
            approvals,
            glide,
            cap_cents,
            thinking: highdive_core::Thinking::Low,
        }
    }

    fn meter(cap_cents: u64) -> Spend {
        Spend::new(Meter::open(None, cap_cents, 0).unwrap())
    }

    #[test]
    fn keyed_identity_rejects_an_engine_or_consent_change_without_reading_a_key() {
        let expected = ProviderConsent {
            engine: "openai".into(),
            model: Some("gpt-6-luna".into()),
            base_url: None,
        };
        let identity = KeyedIdentity {
            consent: expected.clone(),
        };
        assert!(identity.matches("openai", Some(&expected)));
        assert!(!identity.matches("codex", Some(&expected)));
        assert!(!identity.matches("openai", None));
        assert!(!identity.matches(
            "openai",
            Some(&ProviderConsent {
                model: Some("other-model".into()),
                ..expected
            })
        ));
    }

    #[test]
    fn a_plan_conversation_is_kept_only_after_a_turn_that_failed_cleanly() {
        let failed = |why: &str| io::Error::other(EngineError::Failed(Program::Codex, why.into()));
        assert_eq!(
            plan_after(Some(&failed("stream disconnected"))),
            After::Keep
        );
        assert_eq!(
            plan_after(Some(&failed("Context window exceeded"))),
            After::Forget
        );
        assert_eq!(
            plan_after(Some(&failed("Prompt is too long"))),
            After::Forget
        );
        let broken = io::Error::other(EngineError::Protocol(Program::Codex, "closed".into()));
        assert_eq!(plan_after(Some(&broken)), After::Forget);
        assert_eq!(plan_after(None), After::Forget);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_lowered_cap_is_applied_before_the_next_provider_request() {
        let (tools, _) = fake::tools(true);
        let (engine, requests) = Script::new(
            vec![vec![], vec![]],
            Billing::Paid {
                provider: "openai".into(),
                model: "gpt-6-luna".into(),
            },
            Tokens {
                input: 1_000_000,
                ..Tokens::default()
            },
        );
        let spend = meter(100);
        let mut agent = Agent::new(engine, tools).with_spend(spend.clone());

        apply_request_settings(
            &mut agent,
            settings(Approvals::Dangerous, Duration::ZERO, 100),
        )
        .unwrap();
        assert!(matches!(
            agent.run("first").await.unwrap(),
            Outcome::Said(_)
        ));
        assert_eq!(spend.today().nano_usd, 100_000_000);

        apply_request_settings(
            &mut agent,
            settings(Approvals::Dangerous, Duration::ZERO, 5),
        )
        .unwrap();
        assert!(matches!(
            agent.run("second").await.unwrap(),
            Outcome::Refused(_)
        ));
        assert_eq!(
            requests.load(Ordering::SeqCst),
            1,
            "nothing was sent under the lower cap"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn approval_mode_is_refreshed_for_each_keyed_request() {
        let (tools, shared) = fake::tools(true);
        let (engine, _) = Script::new(
            vec![
                vec![call("do", r#"{"steps":[{"op":"paste_read"}]}"#)],
                vec![],
                vec![call("do", r#"{"steps":[{"op":"paste_read"}]}"#)],
                vec![],
            ],
            Billing::Plan,
            Tokens::default(),
        );
        let mut agent = Agent::new(engine, tools).with_spend(meter(100));

        apply_request_settings(
            &mut agent,
            settings(Approvals::Dangerous, Duration::ZERO, 100),
        )
        .unwrap();
        agent.run("read clipboard").await.unwrap();
        assert_eq!(*shared.approvals.lock().unwrap(), 1);

        apply_request_settings(&mut agent, settings(Approvals::Never, Duration::ZERO, 100))
            .unwrap();
        agent.run("read clipboard again").await.unwrap();
        assert_eq!(
            *shared.approvals.lock().unwrap(),
            1,
            "never must skip the prompt"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn glide_mode_is_refreshed_for_each_keyed_request() {
        let (tools, shared) = fake::tools(true);
        let (engine, _) = Script::new(
            vec![
                vec![call("screenshot", "{}")],
                vec![call(
                    "do",
                    r#"{"steps":[{"op":"hover","at":{"x":0,"y":0}}]}"#,
                )],
                vec![],
                vec![call("screenshot", "{}")],
                vec![call(
                    "do",
                    r#"{"steps":[{"op":"hover","at":{"x":400,"y":200}}]}"#,
                )],
                vec![],
            ],
            Billing::Plan,
            Tokens::default(),
        );
        let mut agent = Agent::new(engine, tools).with_spend(meter(100));

        apply_request_settings(
            &mut agent,
            settings(Approvals::Dangerous, Duration::ZERO, 100),
        )
        .unwrap();
        agent.run("move here").await.unwrap();
        let travel = |ms: u32| {
            let cues = shared.own_pointer.lock().unwrap();
            cues.iter().any(|cue| cue.ends_with(&format!(" {ms}ms")))
        };
        assert!(!travel(320), "the first request keeps the short default");

        apply_request_settings(
            &mut agent,
            settings(Approvals::Dangerous, Duration::from_millis(320), 100),
        )
        .unwrap();
        agent.run("move slowly").await.unwrap();
        assert!(travel(320), "our pointer takes the updated setting's time");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stopping_a_keyed_round_bills_usage_once() {
        let (tools, _) = fake::tools(true);
        let (mut engine, _) = Script::new(
            vec![],
            Billing::Paid {
                provider: "openai".into(),
                model: "gpt-6-luna".into(),
            },
            Tokens::default(),
        );
        engine.usage = Tokens {
            input: 1_000_000,
            ..Tokens::default()
        };
        let spend = meter(100);
        let mut agent = Agent::new(engine, tools).with_spend(spend.clone());
        interrupt_key_agent(&mut agent).await;
        assert_eq!(spend.today().paid_requests, 1);
        assert_eq!(spend.today().nano_usd, 100_000_000);
    }
}
