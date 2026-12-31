//! Pause and stop for a running task. Every tool call reads it before the executor sees the
//! effect, so a pause or stop reaches calls that were already streamed in. The daemon holds the
//! same handle, so a stop never waits for the agent, the engine or the bar.
use crate::{
    chats::{self, SPOKEN},
    recording::{IN_RECORDING, Recording, VOICE_REQUEST},
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};

/// How long an open text box holds actions back, in case the bar dies with it open.
const COMPOSING: Duration = Duration::from_secs(60);

fn saved(correction: &str) {
    chats::record(serde_json::json!({"event": "correction", "text": correction}));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Running,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct Supervisor(
    watch::Sender<State>,
    Arc<AtomicU64>,
    Arc<Mutex<Typed>>,
    Arc<Notify>,
    Arc<Mutex<Look>>,
    Arc<Notify>,
);

/// The newest filtered view of the desktop, kept only while a live session asks for one.
#[derive(Debug, Default)]
struct Look {
    wanted: Option<Instant>,
    picture: Option<(Instant, u64, Arc<Vec<u8>>)>,
    /// Pictures published so far; each one's number.
    count: u64,
    apps: String,
    /// The controls in the picture above, by role and name, and their window.
    controls: (Option<u64>, Vec<String>),
}

/// How long after a request a view is still wanted, and how old a given one may be.
const LOOKING: Duration = Duration::from_secs(10);

/// What the user types while a task runs.
#[derive(Debug, Default)]
struct Typed {
    /// Corrections the task has not read; None while no task takes them.
    mail: Option<Vec<String>>,
    /// The recordings that the lines of `mail` stand for, and whether the task can hear one.
    recordings: Vec<Recording>,
    hearing: bool,
    /// The bar's text box is open until then at the latest.
    composing: Option<Instant>,
}

impl Supervisor {
    pub fn state(&self) -> State {
        *self.0.borrow()
    }

    fn look(&self) -> MutexGuard<'_, Look> {
        self.4.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn want_view(&self) {
        self.look().wanted = Some(Instant::now());
    }

    pub fn view_wanted(&self) -> bool {
        self.look().wanted.is_some_and(|at| at.elapsed() < LOOKING)
    }

    /// A JPEG of what a provider would be shown: already filtered. Gives its number, by which a
    /// position on it is found again.
    pub fn viewed(&self, jpeg: Vec<u8>) -> u64 {
        let mut look = self.look();
        look.count += 1;
        look.controls = Default::default();
        let count = look.count;
        look.picture = Some((Instant::now(), count, Arc::new(jpeg)));
        count
    }

    /// What is open behind that view, as a line for the model.
    pub fn name_apps(&self, apps: String) {
        self.look().apps = apps;
    }

    pub fn apps(&self) -> String {
        self.look().apps.clone()
    }

    /// The names of the controls in the last view.
    pub fn name_controls(&self, controls: (Option<u64>, Vec<String>)) {
        self.look().controls = controls;
    }

    pub fn controls(&self) -> (Option<u64>, Vec<String>) {
        self.look().controls.clone()
    }

    pub fn views(&self) -> u64 {
        self.look().count
    }

    pub fn view(&self) -> Option<(u64, Arc<Vec<u8>>)> {
        let look = self.look();
        let fresh = look
            .picture
            .as_ref()
            .filter(|(at, ..)| at.elapsed() < LOOKING);
        fresh.map(|(_, number, jpeg)| (*number, jpeg.clone()))
    }

    fn change(&self, from: State, to: State) {
        self.0.send_if_modified(|state| {
            let applies = *state == from;
            if applies {
                *state = to;
            }
            applies
        });
    }

    /// A stopped task stays stopped: only a new request ([`Supervisor::reset`]) runs again.
    pub fn pause(&self) {
        self.change(State::Running, State::Paused);
    }

    pub fn resume(&self) {
        self.change(State::Paused, State::Running);
    }

    /// Stop the running task and every request already queued behind it: a request remembers
    /// [`Supervisor::stops`] when it is queued and does not start once that has moved on. The count
    /// moves before the state, so a worker that resets and then compares never misses a stop.
    pub fn stop(&self) {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.send_replace(State::Stopped);
        *self.typed() = Typed::default();
    }

    fn typed(&self) -> MutexGuard<'_, Typed> {
        self.2.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The task that starts now takes corrections.
    pub fn open(&self) {
        let mut typed = self.typed();
        typed.mail = Some(Vec::new());
        typed.recordings.clear();
        typed.hearing = false;
    }

    /// The running task's model hears, so a recording can correct it too.
    pub fn hearing(&self) {
        self.typed().hearing = true;
    }

    /// Hand a spoken correction to the running task; false when none takes it, so it queues.
    pub fn steer_recording(&self, recording: &Recording) -> bool {
        let typed = &mut *self.typed();
        let Some(mail) = typed.mail.as_mut().filter(|_| typed.hearing) else {
            return false;
        };
        mail.push(IN_RECORDING.into());
        typed.recordings.push(recording.clone());
        saved(SPOKEN);
        true
    }

    /// Hand a correction to the running task; false when none takes it.
    pub fn steer(&self, text: &str) -> bool {
        let mut typed = self.typed();
        // Past this many unread ones it waits its turn: a client cannot fill the memory.
        let mail = typed.mail.as_mut().filter(|m| m.len() < 32);
        let taken = mail.map(|m| m.push(text.into())).is_some();
        if taken {
            saved(text);
        }
        taken
    }

    pub fn has_steer(&self) -> bool {
        self.typed().mail.as_ref().is_some_and(|m| !m.is_empty())
    }

    /// The unread corrections, and the recordings among them.
    pub fn take_steer(&self) -> Option<(String, Vec<Recording>)> {
        let typed = &mut *self.typed();
        let mail = typed.mail.as_mut().filter(|m| !m.is_empty())?;
        let text = std::mem::take(mail).join("\n");
        Some((text, std::mem::take(&mut typed.recordings)))
    }

    /// The engine could not add these to its running turn: they run next.
    pub fn put_back(&self, text: String, recordings: Vec<Recording>) {
        let typed = &mut *self.typed();
        if let Some(mail) = &mut typed.mail {
            mail.insert(0, text);
            typed.recordings.splice(0..0, recordings);
        }
    }

    /// What arrived too late for the task, which goes on taking more; with nothing, it closes in
    /// the same step so that no correction falls between.
    pub fn next_or_close(&self) -> Option<(String, Vec<Recording>)> {
        let typed = &mut *self.typed();
        match typed.mail.as_mut().filter(|m| !m.is_empty()) {
            Some(mail) => {
                let text = std::mem::take(mail).join("\n");
                Some((text, std::mem::take(&mut typed.recordings)))
            }
            None => {
                typed.mail = None;
                None
            }
        }
    }

    /// Stop taking corrections; returns the unread ones.
    pub fn close(&self) -> Option<String> {
        let mail = self.typed().mail.take()?;
        (!mail.is_empty()).then(|| mail.join("\n").replace(IN_RECORDING, VOICE_REQUEST))
    }

    pub fn compose(&self, open: bool) {
        self.typed().composing = open.then(|| Instant::now() + COMPOSING);
        if open {
            self.expect();
        }
    }

    /// A request is likely to follow: the text box opened or the talk key went down.
    pub fn expect(&self) {
        self.3.notify_one();
    }

    /// A live model's request is over: it listens again, or its session ended.
    pub fn live_over(&self) {
        self.5.notify_one();
    }

    /// Ready when a live model's request is over (see [`Supervisor::live_over`]).
    pub async fn live_ended(&self) {
        self.5.notified().await;
    }

    /// Stop only the running task (its client hung up); requests queued behind it still run.
    pub fn stop_current(&self) {
        self.0.send_replace(State::Stopped);
    }

    /// How many times [`Supervisor::stop`] was called: the token a queued request carries.
    pub fn stops(&self) -> u64 {
        self.1.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.0.send_replace(State::Running);
    }
}

#[cfg(any(target_os = "linux", windows))]
impl Supervisor {
    pub async fn stopped(&self) {
        self.reached(|state| state == State::Stopped).await;
    }

    pub async fn interrupted(&self) {
        self.reached(|state| state != State::Running).await;
    }

    async fn reached(&self, wanted: impl Fn(State) -> bool) {
        // An error means every sender is gone, and this holds one.
        let _ = self.0.subscribe().wait_for(|state| wanted(*state)).await;
    }

    /// Ready once the running task has something from the user to read.
    pub async fn messaged(&self) {
        while !self.has_steer() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Ready when a request is likely to follow (see [`Supervisor::expect`]).
    pub async fn opened(&self) {
        self.3.notified().await;
    }

    /// Wait while the user is typing, so their keystrokes do not land in the app an action focuses.
    pub async fn hold(&self) {
        while self.state() == State::Running
            && self
                .typed()
                .composing
                .is_some_and(|until| Instant::now() < until)
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_cannot_be_undone_by_resume() {
        let s = Supervisor::default();
        s.pause();
        assert_eq!(s.state(), State::Paused);
        s.resume();
        assert_eq!(s.state(), State::Running);
        s.stop();
        s.pause();
        s.resume();
        assert_eq!(s.state(), State::Stopped);
        s.reset();
        assert_eq!(s.state(), State::Running);
    }

    /// On a paused clock a poll would need the time to move; an event does not.
    #[tokio::test(start_paused = true)]
    async fn a_stop_or_pause_from_another_thread_wakes_who_waits_at_once() {
        let s = Supervisor::default();
        let began = tokio::time::Instant::now();
        let other = s.clone();
        let (stopped, interrupted) = (s.stopped(), s.interrupted());
        tokio::pin!(stopped);
        tokio::select! {
            biased;
            () = &mut stopped => panic!("only paused"),
            () = interrupted => {}
            () = async {
                std::thread::spawn(move || other.pause()).join().unwrap();
                std::future::pending().await
            } => {}
        }
        s.stop();
        stopped.await;
        assert_eq!(began.elapsed(), Duration::ZERO);
    }

    #[test]
    fn a_correction_is_taken_only_while_a_task_takes_them_and_stop_discards_it() {
        let s = Supervisor::default();
        assert!(!s.steer("too early"));
        s.open();
        assert!(s.steer("one") && s.steer("two"));
        assert_eq!(s.next_or_close().map(|m| m.0).as_deref(), Some("one\ntwo"));
        assert!(s.steer("three"), "still open for the follow-up");
        s.stop();
        assert_eq!(s.close(), None);
        assert!(!s.steer("after stop"));
        s.open();
        assert_eq!(s.next_or_close(), None);
        assert!(!s.steer("late"), "it queues as a request instead");
    }

    #[test]
    fn a_recording_corrects_only_a_task_that_can_hear_it() {
        let s = Supervisor::default();
        let said = Recording::from_pcm(&[1]).unwrap();
        s.open();
        assert!(!s.steer_recording(&said), "it queues instead");
        s.hearing();
        assert!(s.steer("typed") && s.steer_recording(&said));
        let (text, recordings) = s.take_steer().unwrap();
        assert_eq!(text, format!("typed\n{IN_RECORDING}"));
        assert_eq!(recordings, std::slice::from_ref(&said));
        assert!(s.steer_recording(&said));
        assert_eq!(s.close().as_deref(), Some(VOICE_REQUEST));
    }

    #[test]
    fn only_a_stop_moves_the_token_a_queued_request_carries() {
        let s = Supervisor::default();
        let queued = s.stops();
        s.pause();
        s.stop_current();
        assert_eq!(s.stops(), queued, "a hang-up stops one task, not the queue");
        s.stop();
        assert_ne!(s.stops(), queued);
        s.reset();
        assert_ne!(
            s.stops(),
            queued,
            "a reset does not forgive a queued request"
        );
    }
}
