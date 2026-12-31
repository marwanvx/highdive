//! Watching the user while Highdive acts: one thread with low-level keyboard and mouse hooks. It passes every
//! event on and only counts. Of the keys it keeps just whether one was Escape or the talk key; which other key
//! was pressed is neither stored nor logged.
use super::{input, layout};
use crate::keys::{EscapeTwice, Shortcut, ShortcutKey};
use ::windows::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, LRESULT, POINT, WPARAM},
    System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use std::{
    cell::RefCell,
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Escape twice: stop the task.
    Stop,
    /// The talk key went down (true) or up.
    Talk(bool),
    /// The mouse moved while Highdive held the pointer: stop the task.
    TookOver,
    /// Windows stopped giving us the events. They are asked for again; pause the task and say so.
    Lost,
}

enum Seen {
    Escape(Instant),
    OtherKey,
    Talk(bool),
    Moved,
    Touched,
    Lost,
}

#[derive(Default)]
struct Counts {
    /// Keys and buttons the user pressed, and turns of the wheel.
    actions: AtomicU64,
    /// The same, and movements of the mouse.
    touches: AtomicU64,
    /// Our own events, which show that the hooks still run.
    own_keys: AtomicU64,
    own_mouse: AtomicU64,
    pointer_held: AtomicBool,
    touch_wanted: AtomicBool,
}

struct Hook {
    counts: Arc<Counts>,
    seen: mpsc::Sender<Seen>,
    escape_down: bool,
    talk: Option<(u16, Shortcut)>,
    talking: bool,
}

thread_local! {
    /// The hook procedures take no context; Windows calls them on the thread that installed them.
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes no pointer.
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}

fn modifiers(s: Shortcut) -> bool {
    down(VK_CONTROL) == s.ctrl
        && down(VK_MENU) == s.alt
        && down(VK_SHIFT) == s.shift
        && (down(VK_LWIN) || down(VK_RWIN)) == s.logo
}

fn is_modifier(key: VIRTUAL_KEY, s: Shortcut) -> bool {
    (s.ctrl && [VK_LCONTROL, VK_RCONTROL].contains(&key))
        || (s.alt && [VK_LMENU, VK_RMENU].contains(&key))
        || (s.shift && [VK_LSHIFT, VK_RSHIFT].contains(&key))
        || (s.logo && [VK_LWIN, VK_RWIN].contains(&key))
}

impl Hook {
    fn key(&mut self, key: VIRTUAL_KEY, pressed: bool, extra: usize) {
        if extra == input::marker() {
            self.counts.own_keys.fetch_add(1, SeqCst);
            return;
        }
        if pressed {
            self.counts.actions.fetch_add(1, SeqCst);
            self.counts.touches.fetch_add(1, SeqCst);
        }
        // A send only fails once the watch is being dropped.
        if key == VK_ESCAPE {
            // A held key repeats: only the first press counts.
            if pressed && !self.escape_down {
                let _ = self.seen.send(Seen::Escape(Instant::now()));
            }
            self.escape_down = pressed;
        } else if pressed {
            let _ = self.seen.send(Seen::OtherKey);
        }
        let Some((talk, shortcut)) = self.talk else {
            return;
        };
        let talking = if key.0 == talk {
            pressed && (self.talking || modifiers(shortcut))
        } else {
            self.talking && (pressed || !is_modifier(key, shortcut))
        };
        if talking != self.talking {
            self.talking = talking;
            let _ = self.seen.send(Seen::Talk(talking));
        }
    }

    fn mouse(&mut self, message: u32, at: POINT, extra: usize) {
        if extra == input::marker() {
            self.counts.own_mouse.fetch_add(1, SeqCst);
            return;
        }
        if message == WM_MOUSEMOVE {
            // The cursor is still where it was: a "move" to the same place is not the user's hand.
            let mut was = POINT::default();
            // SAFETY: the pointer is to a local.
            if unsafe { GetCursorPos(&mut was) }.is_ok() && was == at {
                return;
            }
            if self.counts.pointer_held.swap(false, SeqCst) {
                let _ = self.seen.send(Seen::Moved);
            }
        } else if matches!(
            message,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        ) {
            self.counts.actions.fetch_add(1, SeqCst);
        } else {
            return;
        }
        self.counts.touches.fetch_add(1, SeqCst);
        if self.counts.touch_wanted.swap(false, SeqCst) {
            let _ = self.seen.send(Seen::Touched);
        }
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for this code the parameter points at the event, for the length of the call.
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        HOOK.with_borrow_mut(|hook| {
            if let Some(hook) = hook {
                hook.key(
                    VIRTUAL_KEY(event.vkCode as u16),
                    !event.flags.contains(LLKHF_UP),
                    event.dwExtraInfo,
                );
            }
        });
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: as above.
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        HOOK.with_borrow_mut(|hook| {
            if let Some(hook) = hook {
                hook.mouse(wparam.0 as u32, event.pt, event.dwExtraInfo);
            }
        });
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn install() -> io::Result<[HHOOK; 2]> {
    // SAFETY: the procedures have the signature their hook wants and live as long as the program.
    unsafe {
        let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0)?;
        match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) {
            Ok(mouse) => Ok([keys, mouse]),
            Err(refused) => {
                let _ = UnhookWindowsHookEx(keys);
                Err(refused.into())
            }
        }
    }
}

fn remove(hooks: &mut Option<[HHOOK; 2]>) {
    for hook in hooks.take().into_iter().flatten() {
        // SAFETY: a hook installed above; Windows may have removed it already, which only fails the call.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

const REINSTALL: u32 = WM_APP + 1;
const TALK_KEY: u32 = WM_APP + 2;
const REMOVE: u32 = WM_APP + 3;

type TalkRequest = (u16, Shortcut, mpsc::SyncSender<io::Result<()>>);

fn register_talk_key(key: u16, s: Shortcut) -> io::Result<()> {
    let mut held = MOD_NOREPEAT;
    for (wanted, flag) in [
        (s.ctrl, MOD_CONTROL),
        (s.alt, MOD_ALT),
        (s.shift, MOD_SHIFT),
        (s.logo, MOD_WIN),
    ] {
        if wanted {
            held |= flag;
        }
    }
    // SAFETY: no window: the hotkey belongs to this thread and ends with it.
    unsafe {
        let _ = UnregisterHotKey(None, 1);
        RegisterHotKey(None, 1, held, key.into()).map_err(|refused| {
            if refused.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "Windows or another program already uses that key combination",
                )
            } else {
                refused.into()
            }
        })
    }
}

/// The hook thread: nothing but its hooks and its message queue, so that it always answers in time.
fn run(
    hook: Hook,
    requests: mpsc::Receiver<TalkRequest>,
    ready: mpsc::SyncSender<io::Result<u32>>,
) {
    let mut message = MSG::default();
    // SAFETY: plain calls on this thread; the first one creates its message queue, so that messages posted
    // from now on arrive.
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    HOOK.set(Some(hook));
    let mut hooks = match install() {
        Ok(hooks) => Some(hooks),
        Err(refused) => return drop(ready.send(Err(refused))),
    };
    // SAFETY: takes no pointer.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // SAFETY: the pointer is to a local that each call fills. The hooks are called from inside this.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            REINSTALL => {
                remove(&mut hooks);
                hooks = install().ok();
            }
            REMOVE => remove(&mut hooks),
            TALK_KEY => {
                for (key, shortcut, done) in requests.try_iter() {
                    let registered = register_talk_key(key, shortcut);
                    HOOK.with_borrow_mut(|hook| {
                        if let Some(hook) = hook {
                            hook.talk = registered.is_ok().then_some((key, shortcut));
                            hook.talking = false;
                        }
                    });
                    let _ = done.send(registered);
                }
            }
            // The talk key's own message is not needed: the hook sees both its edges, in order.
            _ => {}
        }
    }
    remove(&mut hooks);
    HOOK.set(None);
}

struct Thread {
    id: u32,
    requests: mpsc::Sender<TalkRequest>,
    join: Option<thread::JoinHandle<()>>,
}

impl Thread {
    fn post(&self, message: u32) {
        // SAFETY: a message without pointers, to a thread that lives as long as this value.
        let _ = unsafe { PostThreadMessageW(self.id, message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        self.post(WM_QUIT);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

type OnTouch = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

#[derive(Clone)]
pub struct KeyWatch {
    on_touch: OnTouch,
    thread: Arc<Thread>,
    counts: Arc<Counts>,
    seen: mpsc::Sender<Seen>,
}

impl KeyWatch {
    /// `escape_window` is asked at each Escape how close two presses must be, None for off. `notify` is
    /// called on a thread of its own, so it may take its time.
    pub fn start(
        escape_window: impl Fn() -> Option<Duration> + Send + 'static,
        mut notify: impl FnMut(Notice) + Send + 'static,
    ) -> io::Result<Self> {
        let counts = Arc::new(Counts::default());
        let (seen, events) = mpsc::channel();
        let (requests, asked) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let hook = Hook {
            counts: counts.clone(),
            seen: seen.clone(),
            escape_down: false,
            talk: None,
            talking: false,
        };
        let join = thread::Builder::new()
            .name("key watch".into())
            .spawn(move || run(hook, asked, ready))?;
        let id = started
            .recv()
            .map_err(|_| io::Error::other("the key watch thread ended"))??;
        let on_touch = OnTouch::default();
        let touched = on_touch.clone();
        thread::spawn(move || {
            let mut twice = EscapeTwice::new(Duration::ZERO);
            for event in events {
                match event {
                    Seen::Escape(at) => {
                        if twice.press_if_on(true, at, &escape_window) {
                            notify(Notice::Stop);
                        }
                    }
                    Seen::OtherKey => {
                        twice.press(false, Instant::now());
                    }
                    Seen::Talk(down) => notify(Notice::Talk(down)),
                    Seen::Moved => notify(Notice::TookOver),
                    Seen::Touched => {
                        let call = touched.lock().unwrap().take();
                        if let Some(call) = call {
                            call();
                        }
                    }
                    Seen::Lost => notify(Notice::Lost),
                }
            }
        });
        Ok(Self {
            on_touch,
            thread: Arc::new(Thread {
                id,
                requests,
                join: Some(join),
            }),
            counts,
            seen,
        })
    }

    pub fn talk_key(&self, text: &str) -> io::Result<()> {
        let unknown = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{text:?} is not a key Highdive knows; write it like Ctrl+Alt+Space"),
            )
        };
        let shortcut = Shortcut::parse(text).ok_or_else(unknown)?;
        let key = match shortcut.key {
            ShortcutKey::Space => VK_SPACE.0,
            ShortcutKey::Enter => VK_RETURN.0,
            ShortcutKey::Escape => VK_ESCAPE.0,
            ShortcutKey::Tab => VK_TAB.0,
            ShortcutKey::Function(n) => VK_F1.0 + u16::from(n) - 1,
            ShortcutKey::Char(c) => layout::own_virtual_key(c).ok_or_else(unknown)?,
        };
        let (done, registered) = mpsc::sync_channel(1);
        let gone = || io::Error::other("the key watch thread ended");
        self.thread
            .requests
            .send((key, shortcut, done))
            .map_err(|_| gone())?;
        self.thread.post(TALK_KEY);
        registered.recv().map_err(|_| gone())?
    }

    /// How often the user pressed a key or button or turned the wheel.
    pub fn actions(&self) -> u64 {
        self.counts.actions.load(SeqCst)
    }

    /// The same, counting movements of the mouse too.
    pub fn touches(&self) -> u64 {
        self.counts.touches.load(SeqCst)
    }

    /// While held, a movement of the user's mouse is reported as taking over.
    pub fn hold_pointer(&self, held: bool) {
        self.counts.pointer_held.store(held, SeqCst);
    }

    /// Calls this once, when the user next moves, clicks or scrolls the mouse. A later call replaces it.
    pub(super) fn when_touched(&self, call: impl FnOnce() + Send + 'static) {
        *self.on_touch.lock().unwrap() = Some(Box::new(call));
        self.counts.touch_wanted.store(true, SeqCst);
    }

    /// Windows removes a hook that answered too late without saying so. Sends a movement to where the pointer is
    /// and the release of a key that does not exist, and expects to see both. A movement by nothing would not do:
    /// it never reaches a hook.
    pub fn probe(&self) -> io::Result<()> {
        let own = || {
            [
                self.counts.own_mouse.load(SeqCst),
                self.counts.own_keys.load(SeqCst),
            ]
        };
        let [mouse, keys] = own();
        let mut at = POINT::default();
        // SAFETY: the pointer is to a local.
        unsafe { GetCursorPos(&mut at) }?;
        input::send(&[
            input::absolute(at.x.into(), at.y.into())?,
            input::unused_key_up(),
        ])?;
        let end = Instant::now() + Duration::from_millis(500);
        while own()[0] == mouse || own()[1] == keys {
            if Instant::now() >= end {
                self.thread.post(REINSTALL);
                let _ = self.seen.send(Seen::Lost);
                return Err(io::Error::other(
                    "Windows stopped Highdive's watch for Escape, so nothing was sent; it has been set up again",
                ));
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// Takes the hooks away as Windows does, without a word, for the tests.
    #[doc(hidden)]
    pub fn remove_hooks(&self) {
        self.thread.post(REMOVE);
    }
}
