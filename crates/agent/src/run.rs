//! Runs validated calls on a desktop. Every effect passes the action-safety executor first; a
//! call it blocks never reaches the desktop and the model is told why.
use crate::{
    control::{State, Supervisor},
    desktop::Desktop,
    engine::ToolResult,
    image::Image,
    tools::{Call, ClickKind, Direction, Point},
};
use highdive_core::action::{
    Action, Authorized, Blocked, Button, Effect, Executor, InputEvent, Source, Target, Text,
};

/// Wheel notches when the model gives no amount.
const DEFAULT_SCROLL: u32 = 3;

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

pub struct Tools<D> {
    desktop: D,
    supervisor: Supervisor,
    ended: Option<End>,
    /// The trusted prompt. Told what is about to happen, answers whether the user agrees.
    approve: Box<dyn FnMut(&Action) -> bool + Send>,
    last: Option<Image>,
}

impl<D: Desktop> Tools<D> {
    pub fn new(desktop: D, approve: impl FnMut(&Action) -> bool + Send + 'static) -> Self {
        Self {
            desktop,
            supervisor: Supervisor::default(),
            ended: None,
            approve: Box::new(approve),
            last: None,
        }
    }

    /// Pause and stop for this task. Clones share one state.
    pub fn supervisor(&self) -> Supervisor {
        self.supervisor.clone()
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
        let (ok, text, image) = match self.call(call).await {
            Ok((text, image)) => (true, text, image),
            Err(why) => (false, why, None),
        };
        ToolResult {
            id: id.into(),
            ok,
            text,
            image,
        }
    }

    /// One fresh executor per effect: scope is that exact effect, approval cannot be reused.
    fn gate(&mut self, target: Target, effect: Effect) -> Result<Authorized, String> {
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
        match executor.execute(action.clone(), |a| a) {
            Ok(a) => Ok(a),
            Err(Blocked::Confirm(preview)) => {
                if !(self.approve)(preview.action()) {
                    return Err("the user did not approve this action".into());
                }
                executor.approve(preview);
                executor
                    .execute(action, |a| a)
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

    async fn input(&mut self, target: Target, event: InputEvent) -> Result<(), String> {
        let authorized = self.gate(target, Effect::Input(event))?;
        self.desktop
            .dispatch(authorized)
            .await
            .map_err(|e| e.to_string())
    }

    async fn look(&mut self) -> Result<&Image, String> {
        self.gate(Target::Focused, Effect::Observe)?;
        let image = self.desktop.frame().await.map_err(|e| e.to_string())?;
        Ok(self.last.insert(image))
    }

    fn point(at: Option<Point>, element: Option<String>) -> Result<Point, String> {
        if element.is_some() {
            return Err("no element map yet: use x and y from the screenshot".into());
        }
        at.ok_or_else(|| "no point given".into())
    }

    async fn move_to(&mut self, p: Point) -> Result<(), String> {
        let (x, y) = self
            .desktop
            .locate(p.x, p.y)
            .await
            .map_err(|e| e.to_string())?;
        self.input(Target::Pointer, InputEvent::Move { x, y }).await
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
                self.gate(Target::Focused, Effect::Observe)?;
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
                self.move_to(Self::point(at, element)?).await?;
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
                self.input(Target::Pointer, event).await?;
                said("clicked")
            }
            Call::Drag { from, to } => {
                self.move_to(from).await?;
                let (x, y) = self
                    .desktop
                    .locate(to.x, to.y)
                    .await
                    .map_err(|e| e.to_string())?;
                self.input(Target::Pointer, InputEvent::Drag { x, y })
                    .await?;
                said("dragged")
            }
            Call::TypeText { text, sensitive } => {
                let text = Text {
                    text,
                    sensitive: sensitive.unwrap_or(false),
                };
                self.input(Target::Focused, InputEvent::Text(text)).await?;
                said("typed")
            }
            Call::PressKeys { keys } => {
                let codes = self.chord(&keys)?;
                self.input(Target::Focused, InputEvent::Chord(codes))
                    .await?;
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
                self.input(Target::Pointer, InputEvent::Scroll { dx, dy })
                    .await?;
                said("scrolled")
            }
            Call::Elements {} => Err("no element map yet: use the screenshot".into()),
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
