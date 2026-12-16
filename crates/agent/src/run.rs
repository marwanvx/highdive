//! Runs validated calls on a desktop. Every effect passes the action-safety executor first; a
//! call it blocks never reaches the desktop and the model is told why.
use crate::{
    control::{State, Supervisor},
    desktop::Desktop,
    engine::ToolResult,
    image::Image,
    tools::{Call, ClickKind, Direction, MAX_TEXT, Point, Region, describe},
};
use highdive_core::action::{
    Action, Authorized, Blocked, Button, Context, Effect, Executor, InputEvent, Preview, Source,
    Target, Text,
};
use std::time::{Duration, Instant};

/// Wheel notches when the model gives no amount.
const DEFAULT_SCROLL: u32 = 3;

/// How long the screen or a field gets to show an action's effect before it counts as missing.
const SETTLE: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(20);
/// Half the side of the box ignored around a point the pointer moved to (the cursor is in frames).
const CURSOR: f64 = 24.;

/// Evdev codes of keys that do not depend on the layout.
fn fixed_key(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
        && (1..=10).contains(&n)
    {
        return Some(58 + n);
    }
    Some(match name {
        "ctrl" | "control" => 29,
        "shift" => 42,
        "alt" => 56,
        "super" | "meta" | "win" => 125,
        "esc" | "escape" => 1,
        "backspace" => 14,
        "tab" => 15,
        "enter" | "return" => 28,
        "space" => 57,
        "home" => 102,
        "up" => 103,
        "pageup" => 104,
        "left" => 105,
        "right" => 106,
        "end" => 107,
        "down" => 108,
        "pagedown" => 109,
        "delete" => 111,
        "f11" => 87,
        "f12" => 88,
        _ => return None,
    })
}

fn is_modifier(code: u32) -> bool {
    [29, 42, 56, 125].contains(&code)
}

/// How a task ended by the model's own call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Done { summary: String, success: bool },
    Asked(String),
}

type Observer = Box<dyn FnMut(&str, Option<&ToolResult>) + Send>;

pub struct Tools<D> {
    desktop: D,
    supervisor: Supervisor,
    ended: Option<End>,
    /// The trusted prompt. Told what is about to happen, answers whether the user agrees.
    approve: Box<dyn FnMut(&Preview) -> bool + Send>,
    last: Option<Image>,
    /// Told of every call before it runs (no result) and after it ended (with the result).
    observe: Option<Observer>,
}

impl<D: Desktop> Tools<D> {
    pub fn new(desktop: D, approve: impl FnMut(&Preview) -> bool + Send + 'static) -> Self {
        Self {
            desktop,
            supervisor: Supervisor::default(),
            ended: None,
            approve: Box::new(approve),
            last: None,
            observe: None,
        }
    }

    /// Show what the agent does, for a terminal or the bar.
    pub fn observe(mut self, f: impl FnMut(&str, Option<&ToolResult>) + Send + 'static) -> Self {
        self.observe = Some(Box::new(f));
        self
    }

    /// Pause and stop for this task. Clones share one state.
    pub fn supervisor(&self) -> Supervisor {
        self.supervisor.clone()
    }

    /// A fresh frame of the focused window, if looking is allowed right now.
    pub async fn frame(&mut self) -> Result<Image, String> {
        self.look().await.cloned()
    }

    pub fn has_ended(&self) -> bool {
        self.ended.is_some()
    }

    /// Set by `done` or `ask_user`; reading it clears it.
    pub fn take_end(&mut self) -> Option<End> {
        self.ended.take()
    }

    /// What the model sees at the end of a batch: a frame, unless the result already carries one.
    pub async fn show_screen(&mut self, result: &mut ToolResult) {
        if result.image.is_some() {
            return;
        }
        match self.look().await {
            Ok(image) => result.image = Some(image.clone()),
            Err(why) => result
                .text
                .push_str(&format!(" (no new screenshot: {why})")),
        }
    }

    pub async fn run(&mut self, id: &str, call: Call) -> ToolResult {
        let seen = self.observe.is_some().then(|| describe(&call));
        if let (Some(f), Some(seen)) = (&mut self.observe, &seen) {
            f(seen, None);
        }
        let (ok, text, image) = match self.call(call).await {
            Ok((text, image)) => (true, text, image),
            Err(why) => (false, why, None),
        };
        let result = ToolResult {
            id: id.into(),
            ok,
            text,
            image,
        };
        if let (Some(f), Some(seen)) = (&mut self.observe, &seen) {
            f(seen, Some(&result));
        }
        result
    }

    /// One fresh executor per effect: scope is that exact effect, approval cannot be reused.
    fn gate(
        &mut self,
        target: Target,
        effect: Effect,
        context: Context,
    ) -> Result<Authorized, String> {
        let action = Action {
            source: Source::Planner,
            target: target.clone(),
            effect: effect.clone(),
        };
        let mut executor = Executor::new(target, effect);
        let state = self.supervisor.state();
        if state != State::Running {
            executor.pause();
        }
        match executor.execute_in(action.clone(), context.clone(), |a| a) {
            Ok(a) => Ok(a),
            Err(Blocked::Confirm(preview)) => {
                if !(self.approve)(&preview) {
                    return Err("the user did not approve this action".into());
                }
                executor.approve(preview);
                executor
                    .execute_in(action, context, |a| a)
                    .map_err(|_| "blocked after approval".to_string())
            }
            Err(Blocked::HandBack) => {
                // The executor here lives for one effect, so the pause has to outlive it.
                self.supervisor.pause();
                Err("credentials and payments are for the user to do; stop and ask them".into())
            }
            Err(Blocked::Deny) => Err(match state {
                State::Paused => "paused by the user".into(),
                State::Stopped => "stopped by the user".into(),
                State::Running => "refused by the safety policy".into(),
            }),
        }
    }

    /// `at` is the global point the input lands on; None for the focused element.
    async fn input(
        &mut self,
        target: Target,
        event: InputEvent,
        at: Option<(f64, f64)>,
    ) -> Result<(), String> {
        let context = self.desktop.context(at).await;
        let authorized = self.gate(target, Effect::Input(event), context)?;
        self.desktop
            .dispatch(authorized)
            .await
            .map_err(|e| e.to_string())
    }

    async fn look(&mut self) -> Result<&Image, String> {
        self.gate(Target::Focused, Effect::Observe, Context::default())?;
        let image = self.desktop.frame().await.map_err(|e| e.to_string())?;
        Ok(self.last.insert(image))
    }

    async fn baseline(&mut self) -> Option<Image> {
        self.desktop.peek().await.ok()
    }

    /// Whether the screen changed outside the ignored boxes within [`SETTLE`]; None when it cannot be seen.
    async fn changed_since(&mut self, before: &Option<Image>, ignore: &[Region]) -> Option<bool> {
        let before = before.as_ref()?;
        let end = Instant::now() + SETTLE;
        loop {
            let now = self.desktop.peek().await.ok()?;
            if before.changed(&now, ignore) {
                return Some(true);
            }
            if Instant::now() >= end {
                return Some(false);
            }
            tokio::time::sleep(POLL).await;
        }
    }

    /// An action that should change the screen did not: report it, never success.
    async fn expect_change(
        &mut self,
        before: &Option<Image>,
        ignore: &[Region],
        no_change: &str,
    ) -> Result<&'static str, String> {
        match self.changed_since(before, ignore).await {
            Some(true) => Ok(""),
            Some(false) => Err(no_change.into()),
            None => Ok(" (not verified: no frame to compare)"),
        }
    }

    /// Reads the field until it holds the typed text. None when it has no readable value.
    async fn read_back(&mut self, typed: &str, before: &str) -> Option<Result<(), String>> {
        let end = Instant::now() + SETTLE;
        loop {
            let after = self.desktop.field_text().await.ok().flatten()?;
            if after.contains(typed) && after != before {
                return Some(Ok(()));
            }
            if Instant::now() >= end {
                let tail: Vec<char> = after.chars().rev().take(80).collect();
                let shown: String = tail.into_iter().rev().collect();
                return Some(Err(format!(
                    "typing did not arrive intact: {} characters were typed, the field ends with {shown:?}. Retry once or ask the user.",
                    typed.chars().count()
                )));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    fn point(at: Option<Point>, element: Option<String>) -> Result<Point, String> {
        if element.is_some() {
            return Err("no element map yet: use x and y from the screenshot".into());
        }
        at.ok_or_else(|| "no point given".into())
    }

    /// Moves the pointer and returns where it went, in global logical points.
    async fn move_to(&mut self, p: Point) -> Result<(f64, f64), String> {
        let (x, y) = self
            .desktop
            .locate(p.x, p.y)
            .await
            .map_err(|e| e.to_string())?;
        self.input(Target::Pointer, InputEvent::Move { x, y }, Some((x, y)))
            .await?;
        Ok((x, y))
    }

    fn chord(&mut self, keys: &[String]) -> Result<Vec<u32>, String> {
        let mut codes: Vec<u32> = vec![];
        for key in keys {
            let name = key.to_lowercase();
            let code = match (
                fixed_key(&name),
                name.chars().collect::<Vec<_>>().as_slice(),
            ) {
                (Some(code), _) => code,
                (None, [c]) => self
                    .desktop
                    .key_code(*c)
                    .map_err(|e| format!("key {key:?}: {e}"))?,
                _ => return Err(format!("unknown key {key:?}")),
            };
            // Modifiers first, so the chord reads as a shortcut and releases in reverse.
            if codes.last().is_some_and(|&last| !is_modifier(last)) || codes.contains(&code) {
                return Err("modifiers first, then one key, no repeats".into());
            }
            codes.push(code);
        }
        Ok(codes)
    }

    async fn call(&mut self, call: Call) -> Result<(String, Option<Image>), String> {
        let said = |text: &str| Ok((text.to_string(), None));
        match call {
            Call::Screenshot {} => {
                let image = self.look().await?.clone();
                let text = format!(
                    "{}x{} image of the focused window; x and y count pixels from its top left",
                    image.width, image.height
                );
                Ok((text, Some(image)))
            }
            Call::Zoom { region } => {
                self.gate(Target::Focused, Effect::Observe, Context::default())?;
                let last = self.last.as_ref().ok_or("take a screenshot first")?;
                let crop = last
                    .crop(&region)
                    .ok_or("the region is outside the screenshot")?;
                let text = format!(
                    "{}x{} crop; keep using x and y of the full screenshot for clicks",
                    crop.width, crop.height
                );
                Ok((text, Some(crop)))
            }
            Call::Move { at, element } => {
                self.move_to(Self::point(at, element)?).await?;
                said("moved")
            }
            Call::Click {
                at,
                element,
                button,
            } => {
                let spot = self.move_to(Self::point(at, element)?).await?;
                let kind = button.unwrap_or_default();
                let b = if kind == ClickKind::Right {
                    Button::Right
                } else {
                    Button::Left
                };
                let event = if kind == ClickKind::Double {
                    InputEvent::DoubleClick(b)
                } else {
                    InputEvent::Click(b)
                };
                let before = self.baseline().await;
                self.input(Target::Pointer, event, Some(spot)).await?;
                let note = self
                    .expect_change(
                        &before,
                        &[],
                        "no visible change after the click: it may have missed, or the control changes nothing on screen. Take a screenshot to check.",
                    )
                    .await?;
                said(&format!("clicked{note}"))
            }
            Call::Drag { from, to } => {
                self.move_to(from).await?;
                let (x, y) = self
                    .desktop
                    .locate(to.x, to.y)
                    .await
                    .map_err(|e| e.to_string())?;
                let before = self.baseline().await;
                self.input(Target::Pointer, InputEvent::Drag { x, y }, None)
                    .await?;
                // The cursor itself moved from one end to the other.
                let near = |p: Point| Region {
                    x: p.x - CURSOR,
                    y: p.y - CURSOR,
                    w: 2. * CURSOR,
                    h: 2. * CURSOR,
                };
                let note = self
                    .expect_change(
                        &before,
                        &[near(from), near(to)],
                        "no visible change after the drag: it may have missed. Take a screenshot to check.",
                    )
                    .await?;
                said(&format!("dragged{note}"))
            }
            Call::TypeText { text, sensitive } => {
                let sensitive = sensitive.unwrap_or(false);
                // Secrets are never read back, and a newline or tab moves focus or submits instead of landing in the value.
                let readable = !sensitive && !text.contains(['\n', '\r', '\t']);
                let typed = text.clone();
                let field = if readable {
                    self.desktop.field_text().await.ok().flatten()
                } else {
                    None
                };
                let before = self.baseline().await;
                let text = Text { text, sensitive };
                self.input(Target::Focused, InputEvent::Text(text), None)
                    .await?;
                if let Some(field) = field
                    && let Some(read) = self.read_back(&typed, &field).await
                {
                    read?;
                    return said("typed, and the field holds the text");
                }
                let note = self
                    .expect_change(
                        &before,
                        &[],
                        "no visible change after typing: the field may not have focus. Take a screenshot to check.",
                    )
                    .await?;
                said(&format!("typed{note} (the field's text is not readable)"))
            }
            Call::PressKeys { keys } => {
                let codes = self.chord(&keys)?;
                let before = self.baseline().await;
                self.input(Target::Focused, InputEvent::Chord(codes), None)
                    .await?;
                // Shortcuts often change nothing visible, so a missing change is a note, not a failure.
                if self.changed_since(&before, &[]).await == Some(false) {
                    return said("pressed (no visible change)");
                }
                said("pressed")
            }
            Call::Scroll {
                direction,
                amount,
                at,
                element,
            } => {
                let aim = if at.is_some() || element.is_some() {
                    Self::point(at, element)?
                } else {
                    // The wheel acts under the pointer, so default to the middle of the focused window.
                    let image = match &self.last {
                        Some(image) => image,
                        None => self.look().await?,
                    };
                    Point {
                        x: f64::from(image.width) / 2.,
                        y: f64::from(image.height) / 2.,
                    }
                };
                self.move_to(aim).await?;
                let n =
                    i32::try_from(amount.unwrap_or(DEFAULT_SCROLL)).map_err(|e| e.to_string())?;
                let (dx, dy) = match direction {
                    Direction::Up => (0, -n),
                    Direction::Down => (0, n),
                    Direction::Left => (-n, 0),
                    Direction::Right => (n, 0),
                };
                let before = self.baseline().await;
                self.input(Target::Pointer, InputEvent::Scroll { dx, dy }, None)
                    .await?;
                let note = self
                    .expect_change(
                        &before,
                        &[],
                        "no visible change after scrolling: the page may already be at its end.",
                    )
                    .await?;
                said(&format!("scrolled{note}"))
            }
            Call::Elements {} => Err("no element map yet: use the screenshot".into()),
            Call::ReadText { element, region } => {
                if element.is_some() {
                    return Err("no element map yet: give a region of the screenshot".into());
                }
                let region = region.ok_or("give a region")?;
                self.gate(Target::Focused, Effect::Observe, Context::default())?;
                let (x, y) = self
                    .desktop
                    .locate(region.x + region.w / 2., region.y + region.h / 2.)
                    .await
                    .map_err(|e| e.to_string())?;
                // shortcut: no OCR engine is installed, so text that is not in the accessibility tree is not read; add a cropped-region OCR here (agent-loop 2.5a).
                let text = self
                    .desktop
                    .text_at((x, y))
                    .await
                    .map_err(|e| e.to_string())?;
                let Some(text) = text else {
                    return said("no text: the element exposes none, read it from the screenshot");
                };
                let shown: String = text.chars().take(MAX_TEXT).collect();
                said(&format!("text: {shown:?}"))
            }
            Call::Done { summary, success } => {
                self.ended = Some(End::Done { summary, success });
                said("done")
            }
            Call::AskUser { question } => {
                self.ended = Some(End::Asked(question));
                said("waiting for the user's answer")
            }
            _ => Err("not available yet".into()),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
