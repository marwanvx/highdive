//! Controls through UI Automation, on a thread of its own: its calls go into other programs and can block, so
//! the caller only ever waits with a deadline. Names and texts come from applications: untrusted data. Password
//! fields are never read and never listed.
use super::{Win32, hwnd};
use crate::{
    capture::filter::Rect,
    elements::{Element, FieldQuery, FieldSample, Operability, Outcome},
};
use ::windows::{
    Win32::{
        Foundation::{ERROR_TIMEOUT, GetLastError, HWND, LPARAM, WPARAM},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{
                IsHungAppWindow, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NULL,
            },
        },
    },
    core::Error,
};
use highdive_core::{
    action::{self, ElementOp, InputEvent},
    budget,
};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

mod act;
mod map;
mod read;

/// A cap, not a wait: a map cut short costs the model a blind reply, which takes seconds.
const LIST_BUDGET: Duration = Duration::from_millis(1000);
/// One lookup, action or read-back.
const BUDGET: Duration = Duration::from_millis(1000);
/// How long UI Automation itself may wait for another program, in milliseconds.
const CONNECT: u32 = 1000;
const TRANSACTION: u32 = 1500;
/// How long the window has to answer a message before it counts as not responding.
const PROBE: u32 = 500;
/// Threads still waiting inside an app that never answered. Past this no more are made until one returns.
const MAX_STUCK: usize = 4;

/// Threads given up on that have not returned yet.
static STUCK: AtomicUsize = AtomicUsize::new(0);

fn failed(error: Error) -> io::Error {
    if error.code().0 as u32 == UIA_E_TIMEOUT {
        return silent();
    }
    io::Error::other(format!(
        "Windows accessibility failed: {} (0x{:08X})",
        error.message(),
        error.code().0
    ))
}

fn silent() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "that app is not responding")
}

fn changed() -> io::Error {
    io::Error::other("the element changed since the map: look again")
}

/// Refuses a window whose program takes no messages: UI Automation would only wait on it.
fn answering(window: HWND) -> io::Result<()> {
    // SAFETY: a message without pointers, to a handle that may be of a closed window.
    let hung = unsafe {
        IsHungAppWindow(window).as_bool()
            || SendMessageTimeoutW(
                window,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                PROBE,
                None,
            )
            .0 == 0
                && GetLastError() == ERROR_TIMEOUT
    };
    if hung { Err(silent()) } else { Ok(()) }
}

/// What lives on the thread: COM objects never leave it.
struct Session {
    win32: Win32,
    uia: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
    /// Everything [`map`](map::map) reads, in one cached answer.
    listing: IUIAutomationCacheRequest,
    /// Everything an action or a lookup reads about one element.
    acting: IUIAutomationCacheRequest,
    listed: IUIAutomationCondition,
    /// The elements of the last map, by their handle, with the window each was found under.
    found: std::collections::HashMap<String, (IUIAutomationElement, u64)>,
    heard: Option<read::Before>,
    /// Counts the threads: what one remembered about a field is nothing to the next.
    epoch: u64,
    /// Chromium windows whose pages have been waited for.
    settled: std::collections::HashSet<u64>,
}

impl Session {
    fn new(win32: Win32, epoch: u64) -> ::windows::core::Result<Self> {
        // SAFETY: COM calls on the thread that initialized COM, with constants of the types asked for.
        unsafe {
            let uia: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            uia.SetConnectionTimeout(CONNECT)?;
            uia.SetTransactionTimeout(TRANSACTION)?;
            let listing = uia.CreateCacheRequest()?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ProcessIdPropertyId,
                UIA_IsKeyboardFocusablePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_FrameworkIdPropertyId,
            ] {
                listing.AddProperty(property)?;
            }
            let acting = listing.Clone()?;
            for property in [
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_ClassNamePropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_NativeWindowHandlePropertyId,
                UIA_CulturePropertyId,
                UIA_LegacyIAccessibleStatePropertyId,
                UIA_IsDialogPropertyId,
                UIA_WindowIsModalPropertyId,
                UIA_AriaRolePropertyId,
            ] {
                acting.AddProperty(property)?;
            }
            for pattern in [
                UIA_InvokePatternId,
                UIA_TogglePatternId,
                UIA_SelectionItemPatternId,
                UIA_ExpandCollapsePatternId,
                UIA_ValuePatternId,
                UIA_RangeValuePatternId,
                UIA_ScrollItemPatternId,
                UIA_TextPatternId,
            ] {
                acting.AddPattern(pattern)?;
            }
            let listed = map::listed(&uia)?;
            Ok(Self {
                win32,
                walker: uia.ControlViewWalker()?,
                uia,
                listing,
                acting,
                listed,
                found: Default::default(),
                heard: None,
                epoch,
                settled: Default::default(),
            })
        }
    }
}

type Job = Box<dyn FnOnce(&mut Session) + Send>;

struct Thread {
    jobs: mpsc::Sender<Job>,
    /// Set when the thread is given up on, so that its return is counted.
    abandoned: Arc<Mutex<bool>>,
}

impl Thread {
    fn start(win32: Win32, epoch: u64) -> io::Result<Self> {
        let (jobs, next) = mpsc::channel::<Job>();
        let abandoned = Arc::new(Mutex::new(false));
        let gone = abandoned.clone();
        std::thread::Builder::new()
            .name("ui-automation".into())
            .spawn(move || {
                // SAFETY: balanced below, after every COM object of the session is released.
                let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if started.is_ok() {
                    // Without a session the jobs are dropped, which their callers see.
                    if let Ok(mut session) = Session::new(win32, epoch) {
                        while let Ok(job) = next.recv() {
                            job(&mut session);
                            if *gone.lock().unwrap() {
                                break;
                            }
                        }
                    }
                    // SAFETY: as above.
                    unsafe { CoUninitialize() };
                }
                if *gone.lock().unwrap() {
                    STUCK.fetch_sub(1, Ordering::SeqCst);
                }
            })?;
        Ok(Self { jobs, abandoned })
    }
}

/// The accessibility side of the Windows desktop, with the thread it runs on.
pub struct Values {
    win32: Win32,
    thread: Option<Thread>,
    /// How many threads there have been.
    epoch: u64,
}

impl Values {
    pub fn new(win32: Win32) -> Self {
        Self {
            win32,
            thread: None,
            epoch: 0,
        }
    }

    /// Runs `job` on the thread, waiting at most `limit`. A thread that overruns it is left to finish and
    /// replaced, so that one app cannot hold up the next.
    async fn run<T: Send + 'static>(
        &mut self,
        limit: Duration,
        job: impl FnOnce(&mut Session) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        if self.thread.is_none() {
            if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
                return Err(silent());
            }
            self.epoch += 1;
            self.thread = Some(Thread::start(self.win32, self.epoch)?);
        }
        let thread = self.thread.as_ref().expect("just set");
        let (answer, answered) = oneshot::channel();
        let sent = thread.jobs.send(Box::new(move |session| {
            let _ = answer.send(job(session));
        }));
        let unavailable = || io::Error::other("Windows accessibility is not available");
        if sent.is_err() {
            self.thread = None;
            return Err(unavailable());
        }
        match tokio::time::timeout(limit, answered).await {
            Ok(Ok(done)) => done,
            Ok(Err(_)) => {
                self.thread = None;
                Err(unavailable())
            }
            Err(_) => {
                self.abandon();
                Err(silent())
            }
        }
    }

    fn abandon(&mut self) {
        if let Some(thread) = self.thread.take() {
            let mut gone = thread.abandoned.lock().unwrap();
            *gone = true;
            STUCK.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The controls of `window` and of the menus and pop-ups its program has over it, at most
    /// [`MAX_ELEMENTS`](crate::elements::MAX_ELEMENTS). What arrived in time when the app is slow.
    pub async fn map(&mut self, window: u64) -> io::Result<Vec<Element>> {
        let limit = budget::scaled(LIST_BUDGET);
        let found = Arc::new(Mutex::new(Vec::new()));
        let filled = found.clone();
        // The thread stops itself between the parts; the longer wait is for one part that hangs.
        let done = self
            .run(limit + Duration::from_millis(500), move |s| {
                map::map(s, window, Instant::now() + limit, &filled)
            })
            .await;
        let found = std::mem::take(&mut *found.lock().unwrap());
        match done {
            Ok(()) => Ok(found),
            Err(_) if !found.is_empty() => Ok(found),
            Err(why) => Err(why),
        }
    }

    /// Where the password fields of `window` and its pop-ups are, for the masks. An error means they could not be
    /// looked for.
    pub async fn passwords(&mut self, window: u64) -> io::Result<Vec<Rect>> {
        self.run(budget::scaled(BUDGET), move |s| map::passwords(s, window))
            .await
    }

    /// The message of a dialog in front, for [`action::Window::dialog`]; empty when there is none.
    pub async fn dialog(&mut self, window: u64) -> String {
        self.run(budget::scaled(BUDGET), move |s| map::dialog(s, window))
            .await
            .unwrap_or_default()
    }

    /// How this element can be operated without the pointer right now; nothing when it cannot be read in time.
    pub async fn operability(&mut self, element: &Element) -> Operability {
        let element = element.clone();
        self.run(budget::scaled(BUDGET), move |s| {
            act::operability(s, &element)
        })
        .await
        .unwrap_or_default()
    }

    /// Perform an authorized left click on the element. Text is left to the keyboard: UI Automation can only
    /// replace a whole value, not insert at the caret.
    pub async fn operate(&mut self, element: &Element, event: &InputEvent) -> io::Result<()> {
        let (element, event) = (element.clone(), event.clone());
        self.run(
            budget::scaled(BUDGET) + Duration::from_millis(500),
            move |s| act::operate(s, &element, &event),
        )
        .await
    }

    /// Perform an authorized [`ElementOp`] on the element, and say what reading it back shows.
    pub async fn set(&mut self, element: &Element, op: &ElementOp) -> Outcome {
        let (element, op) = (element.clone(), op.clone());
        let sent = Arc::new(Mutex::new(false));
        let went = sent.clone();
        let done = self
            .run(budget::scaled(BUDGET) * 2, move |s| {
                Ok(act::set(s, &element, &op, &went))
            })
            .await;
        match done {
            Ok(outcome) => outcome,
            Err(_) if *sent.lock().unwrap() => Outcome::Unknown(None),
            Err(why) => Outcome::NotSent(why),
        }
    }

    /// Role and label of what an input lands on: the element at the point, or the focused one. Never its value.
    pub async fn target(&mut self, window: u64, at: Option<(f64, f64)>) -> Option<action::Element> {
        self.run(budget::scaled(BUDGET), move |s| read::target(s, window, at))
            .await
            .ok()
            .flatten()
    }

    /// The value of the focused editable field of `window`, never of a password field.
    pub async fn focused(
        &mut self,
        window: Option<u64>,
        query: FieldQuery<'_>,
    ) -> io::Result<Option<FieldSample>> {
        let (want, before) = match query {
            FieldQuery::Before => (None, true),
            FieldQuery::After(target) => (target.cloned(), false),
        };
        self.run(budget::scaled(BUDGET), move |s| {
            read::focused(s, window, want, before)
        })
        .await
    }

    /// The text of the element at this point. A password field gives PermissionDenied.
    pub async fn at(&mut self, x: f64, y: f64) -> io::Result<Option<String>> {
        self.run(budget::scaled(BUDGET), move |s| read::text_at(s, x, y))
            .await
    }

    /// Where the focused field of `window` is, for text recognition; none for a password field.
    pub async fn field_bounds(&mut self, window: u64) -> Option<Rect> {
        self.run(budget::scaled(BUDGET), move |s| {
            read::field_bounds(s, window)
        })
        .await
        .ok()
        .flatten()
    }

    /// Before an input: note who has the keyboard and what it holds.
    pub async fn listen(&mut self) {
        let _ = self.run(budget::scaled(BUDGET), read::listen).await;
    }

    /// After an input: where the keyboard went, or which field got the text. None when nothing shows it.
    pub async fn heard(&mut self, typing: bool) -> Option<String> {
        self.run(budget::scaled(BUDGET), move |s| read::heard(s, typing))
            .await
            .ok()
            .flatten()
    }
}

/// The window handle of an id, checked to answer.
fn live(window: u64) -> io::Result<HWND> {
    let window = hwnd(window);
    answering(window)?;
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_thread_stuck_in_an_app_is_replaced_and_counted_until_it_returns() {
        let mut values = Values::new(Win32::connect().unwrap());
        let (release, held) = mpsc::channel::<()>();
        let start = Instant::now();
        let gave_up = values
            .run(Duration::from_millis(500), move |_| {
                let _ = held.recv();
                Ok(())
            })
            .await
            .unwrap_err();
        assert_eq!(gave_up.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(STUCK.load(Ordering::SeqCst), 1);
        // The next request gets a thread of its own.
        let next = values.run(Duration::from_secs(10), |s| Ok(s.epoch)).await;
        assert_eq!(next.unwrap(), 2);
        release.send(()).unwrap();
        while STUCK.load(Ordering::SeqCst) != 0 {
            assert!(start.elapsed() < Duration::from_secs(30), "never returned");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn diag_what_grows() {
        use ::windows::Win32::{
            System::{
                ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
                Threading::GetCurrentProcess,
            },
            UI::WindowsAndMessaging::FindWindowW,
        };
        let mem = || {
            let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
            // SAFETY: the structure says its size.
            unsafe {
                let _ = K32GetProcessMemoryInfo(
                    GetCurrentProcess(),
                    (&raw mut m).cast(),
                    size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                );
            }
            m.PrivateUsage / 1024
        };
        let mut child = std::process::Command::new(
            std::env::current_exe()
                .unwrap()
                .ancestors()
                .map(|f| f.join("examples/testwin.exe"))
                .find(|p| p.is_file())
                .unwrap(),
        )
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
        let mut window = 0;
        for _ in 0..400 {
            // SAFETY: a constant class name.
            if let Ok(w) = unsafe { FindWindowW(::windows::core::w!("HighdiveTestWindow"), None) } {
                window = super::super::id(w);
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_secs(2));
        let mut values = Values::new(Win32::connect().unwrap());
        for stage in [1, 3, 6] {
            for round in 0..2 {
                let before = mem();
                let start = Instant::now();
                let count = values
                    .run(Duration::from_secs(120), move |s| {
                        let mut n = 0;
                        for _ in 0..100 {
                            if stage == 0 {
                                n += s.win32.tops().map_or(0, |t| t.len());
                                continue;
                            }
                            if stage == 6 {
                                let out = Mutex::new(Vec::new());
                                map::map(s, window, Instant::now() + Duration::from_secs(1), &out)?;
                                n += out.lock().unwrap().len();
                                continue;
                            }
                            // SAFETY: the session's own objects.
                            unsafe {
                                let root = s
                                    .uia
                                    .ElementFromHandleBuildCache(hwnd(window), &s.listing)
                                    .map_err(failed)?;
                                n += 1;
                                if stage == 1 {
                                    continue;
                                }
                                let view = s.uia.ControlViewCondition().map_err(failed)?;
                                let parts = root
                                    .FindAllBuildCache(TreeScope_Children, &view, &s.listing)
                                    .map_err(failed)?;
                                for part in map::all(&parts) {
                                    n += 1;
                                    if stage == 2 {
                                        continue;
                                    }
                                    let below = part
                                        .FindAllBuildCache(
                                            TreeScope_Descendants,
                                            &s.listed,
                                            &s.listing,
                                        )
                                        .map_err(failed)?;
                                    for e in map::all(&below) {
                                        n += 1;
                                        if stage >= 4 {
                                            n += usize::from(map::runtime_id(&e).is_some());
                                        }
                                        if stage == 5 {
                                            let _ =
                                                s.walker.GetParentElementBuildCache(&e, &s.listing);
                                        }
                                    }
                                }
                            }
                        }
                        Ok(n)
                    })
                    .await
                    .unwrap();
                println!(
                    "DIAG stage {stage} round {round}: {count} things, {:?}, {before} -> {} KiB",
                    start.elapsed(),
                    mem()
                );
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        let code = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = 'diagcombo'; $c = New-Object Windows.Forms.ComboBox; $c.DropDownStyle = 'DropDownList'; $null = $c.Items.AddRange(@('Small','Large')); $c.SelectedIndex = 0; $f.Controls.Add($c); [Windows.Forms.Application]::Run($f)";
        let mut ps = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", code])
            .spawn()
            .unwrap();
        let mut window = 0;
        for _ in 0..800 {
            // SAFETY: a constant title.
            if let Ok(w) = unsafe { FindWindowW(None, ::windows::core::w!("diagcombo")) } {
                window = super::super::id(w);
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_secs(2));
        values
            .run(Duration::from_secs(60), move |s| {
                // SAFETY: the session's own objects.
                unsafe {
                    let root = s
                        .uia
                        .ElementFromHandleBuildCache(hwnd(window), &s.acting)
                        .map_err(failed)?;
                    let all = s.uia.RawViewCondition().map_err(failed)?;
                    let found = root
                        .FindAllBuildCache(TreeScope_Descendants, &all, &s.acting)
                        .map_err(failed)?;
                    for e in map::all(&found) {
                        let patterns: Vec<bool> = [
                            UIA_InvokePatternId,
                            UIA_ExpandCollapsePatternId,
                            UIA_ValuePatternId,
                            UIA_SelectionItemPatternId,
                            UIA_SelectionPatternId,
                        ]
                        .iter()
                        .map(|&p| e.GetCurrentPattern(p).is_ok())
                        .collect();
                        println!(
                            "DIAG combo type {} {:?} class {:?} fw {:?} inv/exp/val/item/sel {patterns:?}",
                            map::control_type(&e),
                            map::name(&e),
                            e.CachedClassName().map(|c| c.to_string()),
                            e.CachedFrameworkId().map(|c| c.to_string()),
                        );
                    }
                }
                Ok(())
            })
            .await
            .unwrap();
        let _ = ps.kill();
        let _ = ps.wait();
    }
}
