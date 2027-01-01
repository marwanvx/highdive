//! Input as a task sends it: only to the window the model saw, only while the user keeps their hands off, text
//! paced so that none is lost, and afterwards a word about what could not be confirmed.
use super::{KeyWatch, Win32, guard, hwnd, id, input};
use crate::{
    adapters::{Aim, HeldButton, Input, InputEvent, TAKEN, released},
    capture::filter::Rect,
    keys,
    typing::{self, Arrival},
};
use ::windows::Win32::{
    Foundation::{LPARAM, POINT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
        },
        WindowsAndMessaging::*,
    },
};
use highdive_core::action::{Authorized, Effect};
use std::{
    io::{self, Error, ErrorKind, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

/// How long a group of characters may take to show up in its field.
const SHOWS_WITHIN: Duration = Duration::from_secs(3);

/// A field that shows a rewritten text and has not changed for this long is done changing.
const RESTS: Duration = Duration::from_millis(500);

/// Reads the content of the field that has the keyboard, none when it cannot (a password field must not).
/// It must end by itself in good time.
pub type ReadBack = Box<dyn FnMut() -> Option<String> + Send + Sync>;

#[derive(Clone, Copy)]
struct Frame {
    window: u64,
    rect: Option<Rect>,
    touches: u64,
    actions: u64,
}

#[derive(Default)]
struct Holding {
    held: Vec<String>,
    guard: Option<Child>,
}

impl Holding {
    fn tell(&mut self) {
        let line = self.held.join(" ");
        if let Some(pipe) = self.guard.as_mut().and_then(|g| g.stdin.as_mut())
            && writeln!(pipe, "{line}")
                .and_then(|()| pipe.flush())
                .is_err()
        {
            highdive_core::note!(
                "highdive: the process that releases held keys after a crash is gone"
            );
            self.guard = None;
            guard::show_pointer(true);
        }
    }

    fn show_pointer(&mut self) {
        if self.held.iter().any(|held| held == guard::POINTER) {
            self.held.retain(|held| held != guard::POINTER);
            self.tell();
        }
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        if let Some(mut guard) = self.guard.take() {
            // Closing its input ends it.
            drop(guard.stdin.take());
            let _ = guard.wait();
        }
    }
}

pub struct Injector {
    desktop: Win32,
    watch: KeyWatch,
    frame: Option<Frame>,
    /// The real pointer while a click, scroll, hover or drag of ours has it.
    aim: Option<Aim>,
    /// Highdive's own pointer is on the screen.
    arrow: bool,
    note: Option<String>,
    read: Option<ReadBack>,
    holding: Arc<Mutex<Holding>>,
    /// Between characters where the field cannot be read back.
    pub pause: Duration,
}

fn foreground() -> u64 {
    // SAFETY: takes no pointer.
    id(unsafe { GetForegroundWindow() })
}

fn cursor() -> Option<POINT> {
    let mut at = POINT::default();
    // SAFETY: the pointer is to a local.
    unsafe { GetCursorPos(&mut at) }.ok().map(|()| at)
}

/// A window that has closed is not one that hangs.
fn answers(window: u64) -> bool {
    // SAFETY: a message without pointers; the call returns after the time given at the latest.
    unsafe {
        SendMessageTimeoutW(
            hwnd(window),
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            500,
            None,
        )
        .0 != 0
            || !IsWindow(Some(hwnd(window))).as_bool()
    }
}

/// Whether the window at a point is the one of the frame: itself, or a menu or dialog of its program.
fn belongs(desktop: &Win32, window: u64, x: i32, y: i32) -> bool {
    // The same rule the pictures go by, so that what is masked and what is clicked agree.
    let Some(there) = desktop.window_at(x, y).map(hwnd) else {
        return false;
    };
    // SAFETY: the calls accept a null or closed window; the pointers are to locals.
    unsafe {
        let program = |w| {
            let mut pid = 0;
            GetWindowThreadProcessId(w, Some(&mut pid));
            pid
        };
        desktop.is_shell(window)
            || GetAncestor(there, GA_ROOTOWNER) == GetAncestor(hwnd(window), GA_ROOTOWNER)
            || program(there) == program(hwnd(window))
    }
}

fn button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        // SAFETY: takes no pointer.
        .any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
}

fn anything_down() -> bool {
    // Mouse buttons and keys alike; 0 is no key. The keys left out only switch an input method's mode (kana,
    // kanji, Hankaku/Zenkaku, Eisu) or stand for its work, and some never report a release, so Windows would
    // show them held for good. Caps, Num and Scroll Lock that are merely on are not down.
    (1..255)
        .filter(|key| !matches!(key, 0x15..=0x1A | 0x1F | 0xE5 | 0xF0..=0xF5))
        // SAFETY: takes no pointer.
        .any(|key| unsafe { GetAsyncKeyState(key) } < 0)
}

fn refuse(why: &'static str) -> Error {
    Error::new(ErrorKind::Interrupted, why)
}

impl Injector {
    pub fn new(desktop: Win32, watch: KeyWatch) -> Self {
        Self {
            desktop,
            watch,
            frame: None,
            aim: None,
            arrow: false,
            note: None,
            read: None,
            holding: Arc::default(),
            pause: typing::PAUSE,
        }
    }

    /// Starts the process that releases held keys and buttons should this one be killed. `command` must run
    /// [`release_guard`](super::release_guard).
    pub fn guard(&mut self, mut command: Command) -> io::Result<()> {
        // No console window, and no Ctrl+C meant for us.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0200;
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
            .spawn()?;
        self.holding.lock().unwrap().guard = Some(child);
        Ok(())
    }

    /// Highdive's own pointer appeared or left. While it is there our movement hides the user's, which would cover
    /// it, until the user touches the mouse.
    pub fn arrow(&mut self, up: bool) {
        self.arrow = up;
        if !up {
            self.holding.lock().unwrap().show_pointer();
        }
    }

    fn hide_pointer(&self) {
        let mut holding = self.holding.lock().unwrap();
        // Without the process that shows it again it is never hidden.
        if holding.guard.is_none() || holding.held.iter().any(|held| held == guard::POINTER) {
            return;
        }
        holding.held.push(guard::POINTER.to_owned());
        holding.tell();
        drop(holding);
        let holding: Weak<_> = Arc::downgrade(&self.holding);
        self.watch.when_touched(move || {
            if let Some(holding) = holding.upgrade() {
                holding.lock().unwrap().show_pointer();
            }
        });
    }

    /// The model was shown this window: input goes to it as long as it stays as it is and the user keeps away.
    pub fn saw(&mut self, window: u64) {
        self.frame = Some(Frame {
            window,
            rect: self.desktop.rect(window),
            touches: self.watch.touches(),
            actions: self.watch.actions(),
        });
    }

    pub fn forget(&mut self) {
        self.frame = None;
    }

    /// The user answered a question of ours: what they did to answer it is not taking over.
    pub fn acknowledge(&mut self) {
        if let Some(frame) = &mut self.frame {
            frame.touches = self.watch.touches();
            frame.actions = self.watch.actions();
        }
    }

    /// A step is over. The pointer stays where it is.
    pub fn release_pointer(&mut self) {
        self.watch.hold_pointer(false);
        if self.aim.take().is_some() {
            self.forgive_motion();
        }
    }

    /// While the pointer is ours, the user moving their mouse is not taking over; a key, a button
    /// or the wheel still is.
    fn forgive_motion(&mut self) {
        if let Some(frame) = &mut self.frame
            && frame.actions == self.watch.actions()
        {
            frame.touches = self.watch.touches();
        }
    }

    /// Before a click or a scroll: the pointer is where it was sent, and the app has noticed it.
    async fn aim(&mut self, scroll: bool) -> io::Result<()> {
        let Some(mut aim) = self.aim else {
            return Ok(());
        };
        tokio::time::sleep(aim.notice(scroll)).await;
        if let Some(now) = cursor().map(|at| (at.x, at.y))
            && now != aim.target()
        {
            aim.moved_again();
            self.aim = Some(aim);
            let (x, y) = aim.target();
            self.desktop.inject(InputEvent::Move {
                x: x.into(),
                y: y.into(),
            })?;
        }
        Ok(())
    }

    pub fn read_back(&mut self, read: ReadBack) {
        self.read = Some(read);
    }

    /// What nothing confirmed about the last input, for the model. Not a failure.
    pub fn take_note(&mut self) -> Option<String> {
        self.note.take()
    }

    fn check(&self, event: &InputEvent) -> io::Result<()> {
        self.desktop.reachable(event)?;
        // Windows shows a lower-rights hook nothing while a window with higher rights has the keyboard, so the
        // watch cannot be relied on then, wherever the input goes.
        let front = foreground();
        if front != 0
            && let Some(block) = self.desktop.blocked(Some(front))
        {
            return Err(block.into());
        }
        let holding = !self.holding.lock().unwrap().held.is_empty();
        if let Some(frame) = self.frame {
            // The hand on the mouse matters only while a button or key of ours is down: a click or a
            // scroll puts the pointer where it belongs first, and typing does not depend on it.
            let used = if holding {
                self.watch.touches() != frame.touches
            } else {
                self.watch.actions() != frame.actions
            };
            if used {
                return Err(refuse(
                    "the keyboard or mouse was used since the screenshot, so nothing was sent: take a new one",
                ));
            }
            // A drag or a held key may itself move windows and the focus.
            if !holding {
                if foreground() != frame.window {
                    return Err(refuse(
                        "another window is in front than in the screenshot, so nothing was sent: take a new one",
                    ));
                }
                if self.desktop.rect(frame.window) != frame.rect {
                    return Err(refuse(
                        "the window moved since the screenshot, so nothing was sent: take a new one",
                    ));
                }
                let at = match event {
                    InputEvent::Click(_)
                    | InputEvent::DoubleClick(_)
                    | InputEvent::Scroll { .. }
                    | InputEvent::Drag { .. } => cursor(),
                    _ => None,
                };
                if at.is_some_and(|at| !belongs(&self.desktop, frame.window, at.x, at.y)) {
                    return Err(refuse(
                        "another window is over that point, so nothing was sent: take a new screenshot",
                    ));
                }
            }
        }
        if !holding && anything_down() {
            return Err(refuse(
                "a key or mouse button is being held down, so nothing was sent: release it first",
            ));
        }
        self.watch.probe()
    }

    /// Presses what stays down until the returned value lets go of it. The guard is told before the press, so
    /// that there is no moment at which a kill leaves it down.
    fn press_held(
        &mut self,
        what: Vec<String>,
        event: InputEvent,
    ) -> io::Result<Option<HeldButton>> {
        {
            let mut holding = self.holding.lock().unwrap();
            holding.held.extend_from_slice(&what);
            holding.tell();
        }
        let holding = self.holding.clone();
        let forget = move || {
            let mut holding = holding.lock().unwrap();
            holding.held.retain(|h| !what.contains(h));
            holding.tell();
        };
        match self.desktop.inject(event) {
            Ok(held) => Ok(held.map(|release| {
                HeldButton::new(move || {
                    let released = release.release();
                    forget();
                    released
                })
            })),
            Err(refused) => {
                forget();
                Err(refused)
            }
        }
    }

    /// Stops a long input as soon as it would go somewhere else than it was aimed.
    fn interrupted(&self, window: u64, actions: u64, sent: usize, all: usize) -> io::Result<()> {
        let why = if self.watch.actions() != actions {
            "the keyboard or mouse was used"
        } else if foreground() != window {
            "another window came to the front"
        } else {
            return Ok(());
        };
        Err(Error::new(
            ErrorKind::Interrupted,
            format!(
                "{why} while typing: {sent} of {all} characters were sent and the rest was not; look before typing more"
            ),
        ))
    }

    /// Lets the runtime see a Stop, which drops this future: nothing is held between two characters.
    async fn breathe(pause: Duration) {
        // The runtime's timer is only as fine as the system tick; the thread's sleep is not.
        std::thread::sleep(pause);
        tokio::task::yield_now().await;
    }

    async fn write(&mut self, text: &str, mut read: Option<ReadBack>) -> io::Result<()> {
        keys::strokes(text).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                "the text has a control character that no key types",
            )
        })?;
        // The window that was checked, not one that came to the front since.
        let window = self.frame.map_or_else(foreground, |frame| frame.window);
        let actions = self.watch.actions();
        let all = text.chars().count();
        let mut sent = 0;
        let unreadable = "not confirmed: the text was sent, but this field cannot be read back";
        let silent = "not confirmed: the app did not answer after the text was sent";
        for part in text.split_inclusive(['\n', '\t']) {
            let body = part.strip_suffix(['\n', '\t']).unwrap_or(part);
            let chars: Vec<char> = body.chars().collect();
            let mut before = read.as_mut().and_then(|read| read());
            if before.is_none() {
                read = None;
            }
            let mut done = 0;
            // From where `before` is compared: it starts anew after the field rewrote something.
            let mut base = 0;
            while done < chars.len() {
                self.interrupted(window, actions, sent, all)?;
                let step = if read.is_some() {
                    typing::GROUP.min(chars.len() - done)
                } else {
                    1
                };
                let group: String = chars[done..done + step].iter().collect();
                input::send(&input::typed(&group)?)?;
                done += step;
                sent += step;
                let Some((reader, was)) = read.as_mut().zip(before.as_deref()) else {
                    Self::breathe(self.pause).await;
                    // Asked now and then, so that a long text stops soon after its app hangs.
                    if sent % 64 == 0 && sent < all && !answers(window) {
                        return Err(Error::new(
                            ErrorKind::TimedOut,
                            format!(
                                "not confirmed: the app stopped answering after {sent} of {all} characters; the rest was not sent"
                            ),
                        ));
                    }
                    continue;
                };
                let typed: String = chars[base..done].iter().collect();
                let end = Instant::now() + SHOWS_WITHIN;
                let mut last = (String::new(), Instant::now());
                let shown = loop {
                    let Some(now) = reader() else { break None };
                    let arrival = typing::arrival(was, &now, &typed);
                    if now != last.0 {
                        last = (now, Instant::now());
                    }
                    if arrival == Arrival::Complete
                        || Instant::now() >= end
                        // A rewrite never completes: once the field rests, waiting longer adds nothing.
                        || arrival.rewritten(done - base) && last.1.elapsed() >= RESTS
                    {
                        break Some(arrival);
                    }
                    Self::breathe(Duration::from_millis(2)).await;
                    self.interrupted(window, actions, sent, all)?;
                };
                match shown {
                    Some(Arrival::Complete) => {}
                    // The field went away: go on one character at a time.
                    None => read = None,
                    Some(arrival) if arrival.rewritten(done - base) => {
                        self.note = Some(
                            "not confirmed: the field shows something other than what was typed, as after autocorrect; look at it".into(),
                        );
                        before = Some(last.0);
                        base = done;
                    }
                    Some(Arrival::Short(missing)) => {
                        return Err(Error::other(format!(
                            "the text arrived wrong: about {missing} characters are missing after {sent} of {all} were sent; nothing is typed again, look at the field first"
                        )));
                    }
                    Some(Arrival::Nothing) if sent == all => {
                        self.note = Some("not confirmed: the field did not change".into());
                    }
                    Some(_) => {
                        return Err(Error::other(format!(
                            "not confirmed: the field did not change, so only {sent} of {all} characters were sent"
                        )));
                    }
                }
            }
            if body.len() < part.len() {
                self.interrupted(window, actions, sent, all)?;
                input::send(&input::typed(&part[body.len()..])?)?;
                sent += 1;
                Self::breathe(self.pause).await;
            }
        }
        if !answers(window) {
            self.note = Some(silent.into());
        } else if read.is_none() && self.note.is_none() {
            self.note = Some(unreadable.into());
        }
        Ok(())
    }
}

impl Input for Injector {
    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<Option<HeldButton>> {
        let Effect::Input(event) = authorized.into_action().effect else {
            return Err(ErrorKind::InvalidInput.into());
        };
        self.note = None;
        // For this input only, also when it is refused: the next one may go to another field.
        let read = self.read.take();
        let pressed = matches!(
            event,
            InputEvent::Click(_) | InputEvent::DoubleClick(_) | InputEvent::Scroll { .. }
        );
        let dragging = self.aim.is_some_and(|aim| aim.is_drag());
        if pressed || matches!(event, InputEvent::Move { .. }) && !dragging {
            released(|| Ok(button_down())).await?;
        }
        if pressed {
            self.aim(matches!(event, InputEvent::Scroll { .. })).await?;
        }
        let sent = self.send(event, read).await;
        if pressed && self.aim.is_some() {
            tokio::time::sleep(TAKEN).await;
        }
        sent
    }
}

impl Injector {
    async fn send(
        &mut self,
        event: InputEvent,
        read: Option<ReadBack>,
    ) -> io::Result<Option<HeldButton>> {
        if self.aim.is_some_and(|aim| !aim.is_drag()) {
            self.forgive_motion();
        }
        self.check(&event)?;
        // Only a drag is stopped by the user's hand: its button is down.
        if matches!(event, InputEvent::Drag { .. }) {
            self.watch.hold_pointer(true);
            if let Some(aim) = &mut self.aim {
                aim.drag();
            }
        }
        let held = match event {
            InputEvent::Text(text) => {
                self.write(&text.text, read).await?;
                None
            }
            InputEvent::Hold(ref codes) => {
                let what = codes.iter().map(u32::to_string).collect();
                self.press_held(what, event)?
            }
            InputEvent::Drag { button, .. } => {
                self.press_held(vec![guard::name(button).to_owned()], event)?
            }
            InputEvent::Move { x, y } => {
                self.desktop.inject(event)?;
                if self.arrow {
                    self.hide_pointer();
                }
                let to = (x.round() as i32, y.round() as i32);
                self.aim = Some(Aim::moving(self.aim, to));
                if cursor().is_none_or(|at| (at.x, at.y) != to) {
                    self.note = Some("not confirmed: the pointer is not where it was sent".into());
                }
                None
            }
            _ => {
                let pointed = !matches!(event, InputEvent::Chord(_));
                self.desktop.inject(event)?;
                let receiver = match cursor() {
                    // SAFETY: the calls accept any point and a null window.
                    Some(at) if pointed => id(unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) }),
                    _ => foreground(),
                };
                if !answers(receiver) {
                    self.note = Some("not confirmed: the app did not answer".into());
                }
                None
            }
        };
        Ok(held)
    }
}
