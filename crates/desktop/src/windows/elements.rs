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
        Foundation::{E_INVALIDARG, ERROR_TIMEOUT, GetLastError, HWND, LPARAM, WPARAM},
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
        atomic::{AtomicBool, AtomicUsize, Ordering},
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
/// One lookup, action or read-back. Longer than UI Automation waits for one call, so that a thread is given up on
/// (and its list with it) only when something is really stuck.
const BUDGET: Duration = Duration::from_millis(TRANSACTION as u64 + 500);
/// How long UI Automation itself may wait for another program, in milliseconds.
const CONNECT: u32 = 1000;
const TRANSACTION: u32 = 1500;
/// How long the window has to answer a message before it counts as not responding.
const PROBE: u32 = 500;
/// How long a click is waited for: one that opens a dialog may not return until the dialog is closed.
const PRESS: u32 = 500;
/// How long a search for password fields may take: every picture waits for it, and none is taken without it. A
/// page of 5000 rows takes Edge 0.4 s on the CI machine.
const PASSWORDS: u32 = 5000;
/// Threads still waiting inside an app that never answered. Past this no more are made until one returns.
const MAX_STUCK: usize = 4;

/// Threads given up on that have not returned yet.
static STUCK: AtomicUsize = AtomicUsize::new(0);

/// What a job and the caller waiting for it tell each other.
#[derive(Default)]
struct Flags {
    /// The caller stopped waiting: by Stop, or because it ran out of time.
    gone: AtomicBool,
    /// A call that can act has been made, or is being made.
    sent: Mutex<bool>,
}

impl Flags {
    /// Right before every call that can act: nothing is done for a caller that has left, and the call counts as
    /// sent from here on, as it may never return.
    fn effect(&self) -> io::Result<()> {
        let mut sent = self.sent.lock().unwrap();
        if self.gone.load(Ordering::SeqCst) {
            return Err(io::Error::other("stopped before it was done"));
        }
        *sent = true;
        Ok(())
    }

    fn sent(&self) -> bool {
        *self.sent.lock().unwrap()
    }
}

/// Dropped with the future that waits, however it ends.
struct Leave(Arc<Flags>);

impl Drop for Leave {
    fn drop(&mut self) {
        self.0.gone.store(true, Ordering::SeqCst);
    }
}

fn failed(error: Error) -> io::Error {
    if error.code().0 as u32 == UIA_E_TIMEOUT {
        return silent();
    }
    if error.code() == E_INVALIDARG {
        let why = "the control does not accept that value";
        return io::Error::new(io::ErrorKind::InvalidInput, why);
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
    /// Of the job that is running.
    flags: Arc<Flags>,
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
                UIA_AutomationIdPropertyId,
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
                flags: Default::default(),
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
        self.run_flagged(limit, Arc::default(), job).await
    }

    async fn run_flagged<T: Send + 'static>(
        &mut self,
        limit: Duration,
        flags: Arc<Flags>,
        job: impl FnOnce(&mut Session) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let thread = self.thread()?;
        let (answer, answered) = oneshot::channel();
        let _leave = Leave(flags.clone());
        let sent = thread.jobs.send(Box::new(move |session| {
            if !flags.gone.load(Ordering::SeqCst) {
                session.flags = flags;
                let _ = answer.send(job(session));
            }
        }));
        // Unsupported, and nothing else is: a caller may go on without accessibility.
        let unavailable = || {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "Windows accessibility is not available",
            )
        };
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

    fn thread(&mut self) -> io::Result<&Thread> {
        if self.thread.is_none() {
            if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
                return Err(silent());
            }
            self.epoch += 1;
            self.thread = Some(Thread::start(self.win32, self.epoch)?);
        }
        Ok(self.thread.as_ref().expect("just set"))
    }

    /// Reads the whole text of the focused field of `window` for the [`Injector`](super::Injector), which asks
    /// from inside its typing. None for a password field, a text that cannot be had whole, or no answer in time.
    pub fn reader(&mut self, window: u64) -> io::Result<super::ReadBack> {
        let jobs = self.thread()?.jobs.clone();
        Ok(Box::new(move || {
            let (answer, answered) = mpsc::sync_channel(1);
            jobs.send(Box::new(move |session| {
                let _ = answer.send(read::focused(session, Some(window), None, false));
            }))
            .ok()?;
            let sample = answered.recv_timeout(budget::scaled(BUDGET)).ok()?.ok()??;
            sample.target.is_some().then_some(sample.text)
        }))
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
        // One call may begin just before the time is up and take as long as UI Automation lets it.
        let outer = limit + Duration::from_millis(u64::from(TRANSACTION) + 500);
        let done = self
            .run(outer, move |s| {
                map::map(s, window, Instant::now() + limit, &filled)
            })
            .await;
        let mut found = std::mem::take(&mut *found.lock().unwrap());
        match done {
            Ok(()) => Ok(found),
            Err(why) if found.is_empty() => Err(why),
            Err(_) => {
                // The thread these were found on may be gone: the pointer operates them, not a number that
                // would be refused.
                if self.thread.is_none() {
                    found.iter_mut().for_each(|e| e.handle = None);
                }
                Ok(found)
            }
        }
    }

    /// Where the password fields of `window` and its pop-ups are, for the masks. An error means they could not be
    /// looked for.
    pub async fn passwords(&mut self, window: u64) -> io::Result<Vec<Rect>> {
        let limit = Duration::from_millis(u64::from(PASSWORDS) + 500);
        self.run(limit, move |s| map::passwords(s, window)).await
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
        let flags = Arc::<Flags>::default();
        let done = self
            .run_flagged(budget::scaled(BUDGET), flags.clone(), move |s| {
                act::operate(s, &element, &event)
            })
            .await;
        match done {
            // The click may have landed: an error would have it done a second time.
            Err(why) if why.kind() == io::ErrorKind::TimedOut && flags.sent() => Ok(()),
            done => done,
        }
    }

    /// Perform an authorized [`ElementOp`] on the element, and say what reading it back shows.
    pub async fn set(&mut self, element: &Element, op: &ElementOp) -> Outcome {
        let (element, op) = (element.clone(), op.clone());
        let flags = Arc::<Flags>::default();
        let done = self
            .run_flagged(budget::scaled(BUDGET) * 2, flags.clone(), move |s| {
                Ok(act::set(s, &element, &op))
            })
            .await;
        match done {
            Ok(outcome) => outcome,
            Err(_) if flags.sent() => Outcome::Unknown(None),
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

    /// Run by the test below: both count the threads given up on, so they take turns.
    async fn nothing_is_done_for_a_caller_that_has_left() {
        let mut values = Values::new(Win32::connect().unwrap());
        let (release, held) = mpsc::channel::<()>();
        let (report, reported) = mpsc::channel();
        let flags = Arc::<Flags>::default();
        // Stop drops the future while the job is inside an app.
        let waiting = values.run_flagged(Duration::from_secs(10), flags.clone(), move |s| {
            let _ = held.recv();
            report.send(s.flags.effect().is_err()).unwrap();
            Ok(())
        });
        let stopped = tokio::time::timeout(Duration::from_millis(100), waiting).await;
        assert!(stopped.is_err(), "{stopped:?}");
        // One left while still queued never begins.
        let began = Arc::new(AtomicBool::new(false));
        let ran = began.clone();
        let queued = values.run(Duration::from_secs(10), move |_| {
            ran.store(true, Ordering::SeqCst);
            Ok(())
        });
        let stopped = tokio::time::timeout(Duration::from_millis(100), queued).await;
        assert!(stopped.is_err());
        release.send(()).unwrap();
        values
            .run(Duration::from_secs(10), |_| Ok(()))
            .await
            .unwrap();
        assert!(reported.recv().unwrap(), "the effect was refused");
        assert!(!flags.sent());
        assert!(!began.load(Ordering::SeqCst));

        // A call that never returns was still sent.
        let (release, held) = mpsc::channel::<()>();
        let flags = Arc::<Flags>::default();
        let gave_up = values
            .run_flagged(Duration::from_millis(500), flags.clone(), move |s| {
                s.flags.effect()?;
                let _ = held.recv();
                Ok(())
            })
            .await;
        assert!(gave_up.is_err());
        assert!(flags.sent());
        release.send(()).unwrap();
        while STUCK.load(Ordering::SeqCst) != 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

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
        nothing_is_done_for_a_caller_that_has_left().await;
    }
}
