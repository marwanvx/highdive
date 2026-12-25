//! Task-scoped authorization. Only trusted user intent establishes scope.
//! Screen observations and planner output may propose actions but never approve them.
pub use crate::risk::{Context, Element, Structure, Window};
use crate::{commands::Scroll, risk};
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Focused,
    Pointer,
    /// An element of the window's map, operated through accessibility. The pointer never moves.
    Element,
    Window {
        app: String,
        id: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// Global logical coordinates.
    Move {
        x: f64,
        y: f64,
    },
    Click(Button),
    DoubleClick(Button),
    /// Wheel notches, positive right and down.
    Scroll {
        dx: i32,
        dy: i32,
    },
    /// Physical evdev key codes, pressed in order and released in reverse.
    Chord(Vec<u32>),
    /// The same keys, held down until the dispatcher's guard is released.
    Hold(Vec<u32>),
    /// Press the button at the pointer and hold it until the guard is released; the point is
    /// where the drag ends.
    Drag {
        x: f64,
        y: f64,
        button: Button,
    },
    /// Unicode text for the focused field, resolved against the active layout at dispatch.
    Text(Text),
    /// Set a result on one mapped element through accessibility; never the pointer or keyboard.
    Element(ElementOp),
}

/// What to do to an element in one step.
#[derive(Clone, PartialEq)]
pub enum ElementOp {
    /// Replace the whole value of an editable text field.
    Replace(Text),
    /// The value of a slider or spin button.
    Number(f64),
    /// Select all of a text.
    SelectText,
    /// Make a list item, tab or tree item the selected one.
    Select,
    /// Select the item with this name in a combo box, without opening it.
    Choose(Text),
    /// Scroll the element into view.
    Reveal,
}

// A value is typed content: shape only, like `Text`.
impl std::fmt::Debug for ElementOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Replace(t) => write!(f, "Replace({t:?})"),
            Self::Number(_) => f.write_str("Number"),
            Self::SelectText => f.write_str("SelectText"),
            Self::Select => f.write_str("Select"),
            Self::Choose(t) => write!(f, "Choose({t:?})"),
            Self::Reveal => f.write_str("Reveal"),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Text {
    pub text: String,
    /// Passwords and other secrets: never goes through the clipboard.
    pub sensitive: bool,
}

// Typed content must not reach logs, so Debug shows only the shape.
impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Text({} chars, sensitive: {})",
            self.text.chars().count(),
            self.sensitive
        )
    }
}

/// What a launch opens, already resolved, so the prompt shows what really starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// An installed application: its display name and desktop entry file.
    App { name: String, entry: String },
    /// Any address with a scheme; http, https and mailto are the web and mail, the rest start a handler.
    Url(String),
    /// An existing file that cannot run code, by absolute path.
    File(String),
    /// An existing file that can run code (executable, script, desktop entry, AppImage, installer).
    Program(String),
    /// An existing folder by absolute path.
    Folder(String),
}

impl Open {
    /// Local file URLs have already been resolved to a file, program or folder. Every scheme but
    /// the web and mail starts some other handler, and the list of those never ends.
    fn asks(&self) -> bool {
        match self {
            Open::Program(_) => true,
            Open::Url(u) => !matches!(
                u.split_once(':')
                    .map(|(scheme, _)| scheme.to_ascii_lowercase())
                    .as_deref(),
                Some("http" | "https" | "mailto")
            ),
            _ => false,
        }
    }
}

/// Window focus, system volume and media playback: small, undoable and never a command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// Raise and focus one window the window system listed.
    Focus {
        app: String,
        id: u64,
    },
    VolumeUp,
    VolumeDown,
    /// Percent of the maximum, 0 to 100.
    VolumeSet(u8),
    ToggleMute,
    PlayPause,
    Next,
    Previous,
}

/// What the `script` tool is about to do with files, in one call. Paths are resolved (symlinks and
/// `..`), so an approval covers exactly these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// "read", "create", "move" and the like, for the prompt.
    pub verb: &'static str,
    /// Every item of the call, those that made it risky first.
    pub paths: Vec<String>,
    pub writes: bool,
    /// How many existing files are overwritten or moved to the trash.
    pub destroys: usize,
    /// A name starting with a dot: keys, tokens and autostart files live there.
    pub hidden: bool,
    /// Writes something that can run code: the rule for programs.
    pub program: bool,
    /// Highdive's own settings or state: a script could change its own approvals.
    pub protected: bool,
}

/// What the agent shows on the overlay: no input is sent and taking it down undoes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Display {
    /// Shapes in global logical pixels for this many seconds; replaces an earlier drawing.
    Annotate {
        shapes: Vec<crate::overlay::Shape>,
        seconds: u32,
    },
    /// How the bar's subtitles look, kept in config.toml.
    Subtitles(crate::subtitle::StylePatch),
}

/// What the model wants to do to what Highdive remembers about the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryChange {
    Save(String),
    Replace { from: String, to: String },
    Forget(String),
}

#[derive(Clone, PartialEq)]
pub enum Effect {
    /// Read the screen. Nothing changes, but a paused or out-of-scope task still cannot look.
    Observe,
    ClipboardRead,
    ClipboardWrite(Text),
    Input(InputEvent),
    Scroll(Scroll),
    /// Start an app or hand a URL, file or folder to its default app. Never a command line.
    Open(Open),
    Control(Control),
    Display(Display),
    Files(Files),
    /// Look at a path on another computer. Windows signs the user in to that server by looking, so
    /// this goes out like data does and is asked before anything looks.
    Network(String),
    /// It outlives the task, so a page the model read must not be able to plant it: always asked.
    Memory(MemoryChange),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Reversible,
    Irreversible,
    Manual,
    Forbidden,
}

#[derive(Clone, PartialEq)]
pub struct Action {
    pub target: Target,
    pub effect: Effect,
}

impl Action {
    /// Risk follows the normalized effect and what it lands on. Callers cannot downgrade it.
    pub fn risk_in(&self, context: &Context) -> Risk {
        match &self.effect {
            Effect::ClipboardWrite(text) if text.sensitive => Risk::Forbidden,
            Effect::ClipboardRead => Risk::Irreversible,
            Effect::ClipboardWrite(_) | Effect::Observe | Effect::Scroll(_) => Risk::Reversible,
            Effect::Input(event) => risk::input_risk(event, context),
            Effect::Open(open) if open.asks() => Risk::Irreversible,
            Effect::Open(_) => Risk::Reversible,
            Effect::Files(f) if f.writes && f.protected => Risk::Forbidden,
            Effect::Files(f) if f.destroys > 0 || f.hidden || f.program => Risk::Irreversible,
            Effect::Files(_) => Risk::Reversible,
            Effect::Network(_) | Effect::Memory(_) => Risk::Irreversible,
            Effect::Control(_) | Effect::Display(_) => Risk::Reversible,
        }
    }
}

impl Action {
    /// With nothing known about the target.
    pub fn risk(&self) -> Risk {
        self.risk_in(&Context::default())
    }
}

/// An action and what it lands on: an approval covers both, so a changed target needs a new one.
#[derive(PartialEq)]
struct Request {
    action: Action,
    context: Context,
}

/// Only the executor can mint this single-use input to a desktop adapter.
pub struct Authorized(Action);

impl Authorized {
    pub fn into_action(self) -> Action {
        self.0
    }

    /// What was authorized, for an adapter that needs to look before it consumes it.
    pub fn action(&self) -> &Action {
        &self.0
    }
}

pub struct Preview(Arc<Request>);

impl Preview {
    pub fn action(&self) -> &Action {
        &self.0.action
    }

    pub fn context(&self) -> &Context {
        &self.0.context
    }
}

pub enum Blocked {
    UnknownFocus,
    Confirm(Preview),
    Deny,
    HandBack,
}

enum State {
    Ready,
    Pending(Arc<Request>),
    Approved(Arc<Request>),
    Paused,
}

pub struct Executor {
    target: Target,
    intent: Effect,
    state: State,
    teach_me: bool,
}

impl Executor {
    /// Create once per trusted task. Only pass proposed actions to execute.
    pub fn new(target: Target, intent: Effect) -> Self {
        Self {
            target,
            intent,
            state: State::Ready,
            teach_me: false,
        }
    }

    /// Teach-me mode: the agent shows, the user does. Only looking and drawing on the overlay run;
    /// every other effect is refused here, whatever tool or model asked for it.
    pub fn teach_me(mut self, on: bool) -> Self {
        self.teach_me = on;
        self
    }

    pub fn pause(&mut self) {
        self.state = State::Paused;
    }

    /// Trusted prompt handler only. Even identical previews from another task
    /// or an earlier prompt have a different identity.
    pub fn approve(&mut self, preview: Preview) {
        if let State::Pending(current) = &self.state
            && Arc::ptr_eq(current, &preview.0)
        {
            self.state = State::Approved(preview.0);
        }
    }

    fn in_scope(&self, action: &Action) -> bool {
        if self.target != action.target {
            return false;
        }
        match (&self.intent, &action.effect) {
            (Effect::Input(a), Effect::Input(b)) if a == b => match a {
                InputEvent::Chord(_) | InputEvent::Hold(_) => self.target == Target::Focused,
                InputEvent::Text(_) => matches!(self.target, Target::Focused | Target::Element),
                InputEvent::Click(_) => matches!(self.target, Target::Pointer | Target::Element),
                InputEvent::Element(_) => self.target == Target::Element,
                _ => self.target == Target::Pointer,
            },
            (Effect::Observe, Effect::Observe) | (Effect::ClipboardRead, Effect::ClipboardRead) => {
                true
            }
            (Effect::ClipboardWrite(a), Effect::ClipboardWrite(b)) => a == b,
            (Effect::Scroll(a), Effect::Scroll(b)) => a == b,
            (Effect::Open(a), Effect::Open(b)) => a == b,
            (Effect::Control(a), Effect::Control(b)) => a == b,
            (Effect::Display(a), Effect::Display(b)) => a == b,
            (Effect::Files(a), Effect::Files(b)) => a == b,
            (Effect::Network(a), Effect::Network(b)) => a == b,
            (Effect::Memory(a), Effect::Memory(b)) => a == b,
            _ => false,
        }
    }

    /// For an action whose target is unknown.
    pub fn execute<T>(
        &mut self,
        action: Action,
        dispatch: impl FnOnce(Authorized) -> T,
    ) -> Result<T, Blocked> {
        self.execute_in(action, Context::default(), dispatch)
    }

    /// `context` is what the input lands on, from the accessibility tree or window manager.
    pub fn execute_in<T>(
        &mut self,
        action: Action,
        context: Context,
        dispatch: impl FnOnce(Authorized) -> T,
    ) -> Result<T, Blocked> {
        if matches!(self.state, State::Paused) {
            return Err(Blocked::Deny);
        }
        // Every attempt consumes any previous approval, even on dispatch failure.
        let prior = std::mem::replace(&mut self.state, State::Ready);
        if self.teach_me
            && !matches!(
                action.effect,
                Effect::Observe
                    | Effect::ClipboardRead
                    | Effect::Display(_)
                    | Effect::Memory(_)
                    | Effect::Files(Files { writes: false, .. })
            )
        {
            return Err(Blocked::Deny);
        }
        if matches!(action.effect, Effect::Input(_)) && context.window.is_none() {
            return Err(Blocked::UnknownFocus);
        }
        match action.risk_in(&context) {
            Risk::Manual => {
                self.pause();
                return Err(Blocked::HandBack);
            }
            Risk::Forbidden => return Err(Blocked::Deny),
            _ if !self.in_scope(&action) => return Err(Blocked::Deny),
            Risk::Irreversible if !matches!(&prior, State::Approved(a) if a.action == action && a.context == context) =>
            {
                let preview = Arc::new(Request { action, context });
                self.state = State::Pending(preview.clone());
                return Err(Blocked::Confirm(Preview(preview)));
            }
            // Losing the label during review cannot turn an approved commit into an ordinary click.
            Risk::Reversible if matches!(&prior, State::Approved(a) if a.context != context) => {
                return Err(Blocked::Deny);
            }
            Risk::Reversible | Risk::Irreversible => {}
        }
        Ok(dispatch(Authorized(action)))
    }
}

/// A complete user scroll command is itself the scope for one attended step.
pub fn instant_scroll<T>(
    target: Target,
    direction: Scroll,
    dispatch: impl FnOnce(Authorized) -> T,
) -> Result<T, Blocked> {
    let effect = Effect::Scroll(direction);
    Executor::new(target.clone(), effect.clone()).execute(Action { target, effect }, dispatch)
}

/// A complete volume or media command is its own scope, like a scroll: reversible, one step, the same
/// executor and policy as the agent's `volume` and `media` steps of `do`.
pub fn instant_control<T>(
    control: Control,
    dispatch: impl FnOnce(Authorized) -> T,
) -> Result<T, Blocked> {
    let effect = Effect::Control(control);
    Executor::new(Target::Focused, effect.clone()).execute(
        Action {
            target: Target::Focused,
            effect,
        },
        dispatch,
    )
}

#[cfg(test)]
mod tests;
