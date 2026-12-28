//! A scripted desktop shared by the tool and stream tests.
use crate::{
    desktop::{Desktop, Screens, View},
    image::Image,
    run::Tools,
};
use highdive_core::action::{Authorized, Control, Effect, InputEvent, Open, Target};
use highdive_core::overlay::Cue;
use highdive_desktop::{
    capture::filter::Rect as Bounds,
    coords::{Layout, ModelPoint, Rect, Stream},
    elements::{Element, FieldQuery, FieldSample, FieldTarget, Operability, Outcome},
    open_windows::Window,
};
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) fn window(x: f64) -> Stream {
    Stream::new(Rect::new(x, 50., 640., 360.), (1280, 720)).unwrap()
}

pub(crate) type Drawing = (Vec<highdive_core::overlay::Shape>, u32);

/// For `operate_error`: the app turned the action down and nothing happened.
pub const UNSUPPORTED: &str = "unsupported";

#[derive(Clone, Default)]
pub(crate) struct Shared {
    /// What the desktop says about the next input.
    pub heard: Arc<Mutex<Option<String>>>,
    pub focus_after_key: Arc<Mutex<Option<u64>>>,
    pub clipboard: Arc<Mutex<String>>,
    pub ocr_calls: Arc<Mutex<Vec<crate::ocr::Area>>>,
    pub readings: Arc<Mutex<std::collections::VecDeque<String>>>,
    pub capture_error: Arc<Mutex<bool>>,
    /// How many more asks find Highdive's own window with the keyboard; no picture until then.
    pub own_focus: Arc<Mutex<u32>>,
    pub no_ocr: Arc<Mutex<bool>>,
    /// One delay per scripted observation; an empty queue completes immediately.
    pub peek_delays: Arc<Mutex<VecDeque<Duration>>>,
    pub field_delays: Arc<Mutex<VecDeque<Duration>>>,
    /// A static screen: no new frame arrives, so a fresh look times out.
    pub quiet: Arc<Mutex<bool>>,
    /// What Highdive's own pointer was told, in order, with `picture` for each frame for the model.
    pub own_pointer: Arc<Mutex<Vec<String>>>,
    /// Where the user's pointer is, when the desktop can say.
    pub pointer: Arc<Mutex<Option<(f64, f64)>>>,
    /// The overlay draws, then answers with an error (a call that timed out after it took effect).
    pub draw_fails: Arc<Mutex<bool>>,
    /// Masks our pointer's way out of samples, as the real adapters do.
    pub trail: Arc<Mutex<crate::desktop::Trail>>,
    pub fixture: Arc<Mutex<Option<Image>>>,
    pub layout: Arc<Mutex<Layout>>,
    pub events: Arc<Mutex<Vec<InputEvent>>>,
    /// Receiver observed by the fake adapter, independent of what the tool result claims.
    pub covered: Arc<Mutex<Option<(f64, f64)>>>,
    pub click_windows: Arc<Mutex<Vec<Option<u64>>>>,
    pub approvals: Arc<Mutex<u32>>,
    pub context: Arc<Mutex<highdive_core::action::Context>>,
    /// What the window currently offers as controls; `None` means the map is unavailable.
    pub elements: Arc<Mutex<Option<Vec<Element>>>>,
    /// The numbers the last frame was asked to draw.
    pub marks: Arc<Mutex<Vec<u32>>>,
    /// Simulate pixels painted into a marked frame, as the GNOME capture path does.
    pub paint_marks: Arc<Mutex<bool>>,
    pub appears: Arc<Mutex<Option<Window>>>,
    /// What would have been started; nothing real is launched in tests.
    pub opened: Arc<Mutex<Vec<Open>>>,
    /// Windows the fake window system lists, and the controls it was asked for. Real audio and
    /// players are never touched by tests.
    pub windows: Arc<Mutex<Vec<Window>>>,
    /// Simulates an unresponsive window-list API; cancellation must still release the caller.
    pub windows_hang: Arc<Mutex<bool>>,
    pub controls: Arc<Mutex<Vec<Control>>>,
    /// Simulates a window manager that accepts activation but leaves focus elsewhere.
    pub activation_does_not_focus: Arc<Mutex<bool>>,
    /// Blue channel of the right part of every frame: a test changes the "screen" by setting it.
    pub tint: Arc<Mutex<u8>>,
    /// Frames still to come that differ from the one before, like a page that is still loading.
    pub animating: Arc<Mutex<u32>>,
    /// Woken after every dispatch, so a test can hold the engine until an action has started.
    pub dispatched: Arc<tokio::sync::Notify>,
    /// Shown on screen: input changes it unless `inert`, so verification has something to see.
    pub screen: Arc<Mutex<u8>>,
    pub inert: Arc<Mutex<bool>>,
    /// An editable field; None means it exposes no text.
    pub field: Arc<Mutex<Option<String>>>,
    pub field_selection: Arc<Mutex<Option<std::ops::Range<usize>>>>,
    /// An independent edit recorded immediately after the simulated input.
    pub unrelated_edit: Arc<Mutex<Option<String>>>,
    /// Positions of typed characters the field loses.
    pub lose: Arc<Mutex<Vec<usize>>>,
    /// The app receives text, but the adapter cannot acknowledge it to the caller.
    pub lose_text_ack: Arc<Mutex<bool>>,
    /// The accessibility text under any point, and the last point asked about.
    pub under: Arc<Mutex<Option<String>>>,
    pub asked: Arc<Mutex<Option<(f64, f64)>>>,
    /// The control with the keyboard, the selected text, how long the app takes to say which control,
    /// and where focus goes meanwhile.
    pub in_focus: Arc<Mutex<Option<highdive_core::action::Element>>>,
    pub selected: Arc<Mutex<Option<(String, bool)>>>,
    pub focus_read_delays: Arc<Mutex<VecDeque<Duration>>>,
    pub focus_moves_during_read: Arc<Mutex<Option<u64>>>,
    /// The drawing on the overlay now, and its lifetime in seconds.
    pub drawn: Arc<Mutex<Option<Drawing>>>,
    /// The subtitle style kept in place of the user's config.toml, and how many times it was written.
    pub style: Arc<Mutex<highdive_core::subtitle::SubtitleStyle>>,
    pub styled: Arc<Mutex<u32>>,
    /// What every element with a handle can be operated with (nothing: all input goes through the pointer).
    pub operable: Arc<Mutex<Operability>>,
    /// What the next element operations answer; once empty, each is confirmed.
    pub outcomes: Arc<Mutex<VecDeque<Outcome>>>,
    pub sets: Arc<Mutex<Vec<highdive_core::action::ElementOp>>>,
    /// Inputs delivered through accessibility, which never touch the pointer.
    pub operated: Arc<Mutex<Vec<InputEvent>>>,
    /// The bridge's model of one use of the seat pointer: opened by the agent's first move, closed by a release.
    pub pointer_session: Arc<Mutex<bool>>,
    pub pointer_released: Arc<Mutex<u32>>,
    /// The user moves their own mouse during the next input of this kind (false: pointer events).
    pub owner_moves_during: Arc<Mutex<Option<bool>>>,
    pub supervisor: Arc<Mutex<Option<highdive_core::supervisor::Supervisor>>>,
    /// The monitors and the shown window's place among them.
    pub screens: Arc<Mutex<Option<Screens>>>,
    /// An accessibility action the element refuses (it changed since the map, or [`UNSUPPORTED`]).
    pub operate_error: Arc<Mutex<Option<String>>>,
}

impl Shared {
    /// The user's own mouse motion. Like the Shell extension, the task only hears of it while
    /// the agent is using the one seat pointer.
    pub fn physical_motion(&self) {
        if *self.pointer_session.lock().unwrap()
            && let Some(supervisor) = &*self.supervisor.lock().unwrap()
        {
            supervisor.stop_current();
        }
    }

    fn owner_moves(&self, through_accessibility: bool) {
        if *self.owner_moves_during.lock().unwrap() == Some(through_accessibility) {
            self.physical_motion();
        }
    }
}

pub(crate) struct Fake {
    shared: Shared,
    shown: Option<u64>,
}

impl Fake {
    async fn screen_sample(&mut self) -> io::Result<Image> {
        wait_for_sample(&self.shared.peek_delays).await;
        if *self.shared.quiet.lock().unwrap() {
            return Err(highdive_desktop::capture::filter::denied(
                "acquisition_timeout",
            ));
        }
        if let Some(image) = self.shared.fixture.lock().unwrap().as_ref() {
            return Ok(image.clone());
        }
        {
            let mut left = self.shared.animating.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                let mut tint = self.shared.tint.lock().unwrap();
                *tint = tint.wrapping_add(40);
            }
        }
        // Input shifts the whole screen; the tint only the right part, so a test can change either.
        let shift = self.shared.screen.lock().unwrap().wrapping_mul(50);
        let tint = shift.wrapping_add(*self.shared.tint.lock().unwrap());
        let left = 7u8.wrapping_add(shift);
        // Drawn once per look: a debug build takes longer than the settle cap to draw it anew.
        static DRAWN: std::sync::LazyLock<Mutex<std::collections::HashMap<(u8, u8), Image>>> =
            std::sync::LazyLock::new(Default::default);
        let image = DRAWN
            .lock()
            .unwrap()
            .entry((left, tint))
            .or_insert_with(|| Image {
                width: 1280,
                height: 720,
                bgr: (0..720u32)
                    .flat_map(|y| {
                        (0..1280u32).flat_map(move |x| {
                            [x as u8, y as u8, if x >= 600 { tint } else { left }]
                        })
                    })
                    .collect(),
            })
            .clone();
        Ok(image)
    }
}

impl Desktop for Fake {
    type FrameTarget = Option<u64>;

    async fn clipboard(&mut self, authorized: Authorized) -> io::Result<String> {
        let mut clip = self.shared.clipboard.lock().unwrap();
        match authorized.into_action().effect {
            Effect::ClipboardRead => Ok(clip.clone()),
            Effect::ClipboardWrite(t) => {
                *clip = t.text;
                Ok("copied".into())
            }
            _ => panic!("wrong clipboard authorization"),
        }
    }
    async fn can_read(&mut self) -> bool {
        !*self.shared.no_ocr.lock().unwrap()
    }
    async fn ocr(&mut self, area: crate::ocr::Area) -> Option<String> {
        self.shared.ocr_calls.lock().unwrap().push(area);
        self.shared.readings.lock().unwrap().pop_front()
    }
    async fn capture(
        &mut self,
        marks: Vec<(u32, Bounds)>,
    ) -> io::Result<(View, Self::FrameTarget)> {
        let window = self.focused_window().await;
        if *self.shared.capture_error.lock().unwrap() || *self.shared.own_focus.lock().unwrap() > 0
        {
            return Err(io::Error::other("private title"));
        }
        *self.shared.marks.lock().unwrap() = marks.into_iter().map(|m| m.0).collect();
        self.shared
            .own_pointer
            .lock()
            .unwrap()
            .push("picture".into());
        let unmarked = self.peek().await?;
        let view = if *self.shared.paint_marks.lock().unwrap()
            && !self.shared.marks.lock().unwrap().is_empty()
        {
            let mut image = unmarked.clone();
            let badge = image.bgr.len().min(420);
            image.bgr[..badge].fill(255);
            View {
                image,
                unmarked: Some(unmarked),
                full: None,
            }
        } else {
            unmarked.into()
        };
        Ok((view, window))
    }

    fn frame_window(target: &Self::FrameTarget) -> Option<u64> {
        *target
    }

    fn clear_frame(&mut self) {
        self.shown = None;
    }

    async fn own_focus(&mut self) -> bool {
        let mut left = self.shared.own_focus.lock().unwrap();
        let ours = *left > 0;
        *left = left.saturating_sub(1);
        ours
    }

    fn screens(&mut self) -> Option<Screens> {
        self.shared.screens.lock().unwrap().clone()
    }

    fn show_frame(&mut self, _: Self::FrameTarget) {
        let mut layout = self.shared.layout.lock().unwrap();
        layout.replace(vec![window(100.)]);
        self.shown = Some(layout.generation());
    }

    async fn peek(&mut self) -> io::Result<Image> {
        let trail = self.shared.trail.lock().unwrap().clone();
        trail.settle().await;
        let mut image = self.screen_sample().await?;
        // Where a point of the frame is on screen, to mask the pointer's way as the adapters do.
        let Some(shown) = self.shown else {
            return Ok(image);
        };
        let layout = self.shared.layout.lock().unwrap();
        let at = |x, y| layout.to_logical(&ModelPoint::new(shown, 0, x, y));
        let (Ok(a), Ok(b)) = (at(0., 0.), at(100., 100.)) else {
            return Ok(image);
        };
        let (sx, sy) = ((b.0 - a.0) / 100., (b.1 - a.1) / 100.);
        for r in trail.masks() {
            let span = |from: i32, len: i32, origin: f64, scale: f64, max: u32| {
                let to = |v: i32| (((f64::from(v) - origin) / scale).max(0.) as u32).min(max);
                to(from)..to(from + len)
            };
            for y in span(r.y, r.height, a.1, sy, image.height) {
                for x in span(r.x, r.width, a.0, sx, image.width) {
                    let i = ((y * image.width + x) * 3) as usize;
                    image.bgr[i..i + 3].fill(0);
                }
            }
        }
        Ok(image)
    }
    async fn focused_control(&mut self, _: u64) -> Option<highdive_core::action::Element> {
        wait_for_sample(&self.shared.focus_read_delays).await;
        if let Some(id) = self.shared.focus_moves_during_read.lock().unwrap().take() {
            *self.shared.context.lock().unwrap() = highdive_core::action::Context::focused(id);
        }
        self.shared.in_focus.lock().unwrap().clone()
    }

    async fn selected_text(&mut self, _: u64) -> Option<(String, bool)> {
        self.shared.selected.lock().unwrap().clone()
    }

    async fn field_text(&mut self, query: FieldQuery<'_>) -> io::Result<Option<FieldSample>> {
        wait_for_sample(&self.shared.field_delays).await;
        let window = self.focused_window().await;
        let field = self.shared.field.lock().unwrap();
        Ok(field.as_ref().map(|text| FieldSample {
            text: text.clone(),
            target: window
                .map(|id| FieldTarget::new(id, 1, ":1.1".into(), "/win".into(), "/field".into())),
            edit: matches!(query, FieldQuery::Before).then(|| {
                self.shared
                    .field_selection
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or(text.len()..text.len())
            }),
        }))
    }

    async fn text_at(&mut self, at: (f64, f64)) -> io::Result<Option<String>> {
        *self.shared.asked.lock().unwrap() = Some(at);
        Ok(self.shared.under.lock().unwrap().clone())
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let shown = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let layout = self.shared.layout.lock().unwrap();
        Ok(layout.to_logical(&ModelPoint::new(shown, 0, x, y))?)
    }

    async fn input_context(&mut self, at: Option<(f64, f64)>) -> highdive_core::action::Context {
        if at.is_some() && at == *self.shared.covered.lock().unwrap() {
            return Default::default();
        }
        self.shared.context.lock().unwrap().clone()
    }
    /// Like the real backends, only `input_context` looks the element up.
    async fn context(&mut self, _: Option<(f64, f64)>) -> highdive_core::action::Context {
        let mut context = self.shared.context.lock().unwrap().clone();
        context.element = None;
        context
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        // evdev codes.
        match c {
            'l' => Ok(38),
            's' => Ok(31),
            'a' => Ok(30),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        (self.shared.elements.lock().unwrap().clone())
            .ok_or_else(|| io::Error::other("no accessibility bus"))
    }

    async fn heard(&mut self, _typing: bool) -> Option<String> {
        self.shared.heard.lock().unwrap().take()
    }

    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        if *self.shared.windows_hang.lock().unwrap() {
            std::future::pending::<()>().await
        }
        Ok(self.shared.windows.lock().unwrap().clone())
    }

    async fn activate(&mut self, authorized: Authorized) -> io::Result<()> {
        let id = crate::desktop::focus_id(authorized)?;
        if !*self.shared.activation_does_not_focus.lock().unwrap()
            && let Some(window) = self.shared.context.lock().unwrap().window.as_mut()
        {
            window.id = id;
        }
        self.shared.controls.lock().unwrap().push(Control::Focus {
            app: String::new(),
            id,
        });
        Ok(())
    }

    async fn volume(&mut self, authorized: Authorized) -> io::Result<String> {
        let Effect::Control(c) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.controls.lock().unwrap().push(c);
        Ok("volume 30%".into())
    }

    async fn media(&mut self, authorized: Authorized) -> io::Result<String> {
        self.volume(authorized)
            .await
            .map(|_| "Playing: \"Song\"".into())
    }

    async fn annotate(&mut self, authorized: Authorized) -> io::Result<()> {
        *self.shared.drawn.lock().unwrap() = Some(crate::desktop::drawing(authorized)?);
        if *self.shared.draw_fails.lock().unwrap() {
            return Err(io::Error::other("timed out"));
        }
        Ok(())
    }

    async fn clear_annotations(&mut self) -> io::Result<()> {
        *self.shared.drawn.lock().unwrap() = None;
        Ok(())
    }

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        Ok(*self.shared.pointer.lock().unwrap())
    }

    async fn draw_pointer(&mut self, authorized: Authorized) -> io::Result<()> {
        let Cue::Point { x, y, ms, click } = crate::desktop::pointing(authorized)? else {
            unreachable!("only a point is authorized");
        };
        self.shared
            .trail
            .lock()
            .unwrap()
            .cue(Cue::Point { x, y, ms, click });
        self.shared.own_pointer.lock().unwrap().push(format!(
            "point {x},{y} {ms}ms{}",
            if click { " click" } else { "" }
        ));
        if *self.shared.draw_fails.lock().unwrap() {
            return Err(io::Error::other("timed out"));
        }
        Ok(())
    }

    async fn hide_pointer(&mut self, hidden: bool) {
        let cue = if hidden { "hide" } else { "show" };
        self.shared
            .trail
            .lock()
            .unwrap()
            .cue(Cue::Hide { on: hidden });
        self.shared.own_pointer.lock().unwrap().push(cue.into());
    }

    async fn remove_pointer(&mut self) {
        self.shared.trail.lock().unwrap().cue(Cue::Gone);
        self.shared.own_pointer.lock().unwrap().push("gone".into());
    }

    async fn default_browser(&mut self) -> Option<String> {
        Some("google-chrome.desktop".into())
    }

    async fn handler(&mut self, target: &Open) -> Option<String> {
        match target {
            Open::Url(_) => Some("org.mozilla.firefox.desktop".into()),
            Open::File(_) => Some("org.gnome.TextEditor.desktop".into()),
            _ => None,
        }
    }

    async fn launch(&mut self, authorized: Authorized) -> io::Result<()> {
        let Effect::Open(open) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        if let Some(w) = self.shared.appears.lock().unwrap().take() {
            self.shared.windows.lock().unwrap().push(w);
        }
        self.shared.opened.lock().unwrap().push(open);
        Ok(())
    }

    async fn operability(&mut self, element: &Element) -> Operability {
        if element.handle.is_some() {
            *self.shared.operable.lock().unwrap()
        } else {
            Operability::default()
        }
    }

    async fn set(&mut self, authorized: Authorized, _: &Element) -> Outcome {
        use highdive_core::action::ElementOp;
        let action = authorized.into_action();
        assert!(action.target == Target::Element, "only element inputs");
        let Effect::Input(InputEvent::Element(op)) = action.effect else {
            panic!("only element operations");
        };
        self.shared.sets.lock().unwrap().push(op.clone());
        let outcome = self.shared.outcomes.lock().unwrap().pop_front();
        let outcome = outcome.unwrap_or(Outcome::Confirmed(None));
        if matches!(outcome, Outcome::Confirmed(_)) {
            let mut field = self.shared.field.lock().unwrap();
            match (&op, field.as_mut()) {
                (ElementOp::Replace(t), Some(field)) => field.clone_from(&t.text),
                (ElementOp::SelectText, Some(field)) => {
                    *self.shared.field_selection.lock().unwrap() = Some(0..field.len());
                }
                _ => {}
            }
        }
        outcome
    }

    async fn operate(&mut self, authorized: Authorized, _: &Element) -> io::Result<()> {
        let action = authorized.into_action();
        assert!(action.target == Target::Element, "only element inputs");
        let Effect::Input(event) = action.effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.owner_moves(true);
        if let Some(why) = self.shared.operate_error.lock().unwrap().clone() {
            return Err(if why == UNSUPPORTED {
                io::ErrorKind::Unsupported.into()
            } else {
                io::Error::other(why)
            });
        }
        self.change(&event);
        self.shared.operated.lock().unwrap().push(event);
        self.shared.dispatched.notify_one();
        Ok(())
    }

    async fn release_pointer(&mut self) {
        *self.shared.pointer_session.lock().unwrap() = false;
        *self.shared.pointer_released.lock().unwrap() += 1;
    }

    async fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> io::Result<Option<highdive_desktop::adapters::HeldButton>> {
        let action = authorized.into_action();
        assert!(
            action.target != Target::Element,
            "an element input must not reach the pointer path"
        );
        let Effect::Input(event) = action.effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.owner_moves(false);
        if matches!(event, InputEvent::Move { .. }) {
            *self.shared.pointer_session.lock().unwrap() = true;
        }
        self.change(&event);
        if matches!(event, InputEvent::Click(_) | InputEvent::DoubleClick(_)) {
            let receiver = self.focused_window().await;
            self.shared.click_windows.lock().unwrap().push(receiver);
        }
        if matches!(event, InputEvent::Chord(_))
            && let Some(id) = self.shared.focus_after_key.lock().unwrap().take()
        {
            *self.shared.context.lock().unwrap() = highdive_core::action::Context::focused(id);
        }
        let text = matches!(event, InputEvent::Text(_));
        self.shared.events.lock().unwrap().push(event);
        self.shared.dispatched.notify_one();
        if text && *self.shared.lose_text_ack.lock().unwrap() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "scripted input acknowledgement lost",
            ));
        }
        Ok(None)
    }
}

impl Fake {
    fn change(&self, event: &InputEvent) {
        if let (InputEvent::Text(t), Some(field)) = (event, &mut *self.shared.field.lock().unwrap())
        {
            let lose = self.shared.lose.lock().unwrap();
            let kept = t
                .text
                .chars()
                .enumerate()
                .filter(|(i, _)| !lose.contains(i));
            let kept: String = kept.map(|(_, c)| c).collect();
            if !kept.is_empty() {
                if let Some(range) = self.shared.field_selection.lock().unwrap().take() {
                    field.replace_range(range, &kept);
                } else {
                    field.push_str(&kept);
                }
            }
            if let Some(edit) = self.shared.unrelated_edit.lock().unwrap().take() {
                field.push_str(&edit);
            }
        }
        if !*self.shared.inert.lock().unwrap() {
            let mut screen = self.shared.screen.lock().unwrap();
            *screen = screen.wrapping_add(1);
        }
    }
}

async fn wait_for_sample(delays: &Mutex<VecDeque<Duration>>) {
    let delay = delays.lock().unwrap().pop_front().unwrap_or_default();
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
}

pub(crate) fn desktop() -> (Fake, Shared) {
    let shared = Shared::default();
    *shared.context.lock().unwrap() = highdive_core::action::Context::focused(1);
    let fake = Fake {
        shared: shared.clone(),
        shown: None,
    };
    (fake, shared)
}

pub(crate) fn tools(approve: bool) -> (Tools<Fake>, Shared) {
    let (desktop, shared) = desktop();
    let counted = shared.approvals.clone();
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/applications");
    let tools = Tools::new(desktop, move |_| {
        *counted.lock().unwrap() += 1;
        std::future::ready(approve)
    })
    .with_app_dirs(vec![fixtures]);
    *shared.supervisor.lock().unwrap() = Some(tools.supervisor());
    let (kept, written) = (shared.style.clone(), shared.styled.clone());
    let tools = tools.with_style_store(move |patch| {
        let mut style = kept.lock().unwrap();
        *style = style.patched(patch).map_err(io::Error::other)?;
        *written.lock().unwrap() += 1;
        Ok(style.clone())
    });
    (tools, shared)
}
