//! One conversation: the microphone goes out as it comes, the model's voice comes back, and its
//! tool calls go to the daemon's door. The loop never waits for any of them.
use super::{Call, Command, Event, Failure};
use crate::{FRAME_SIZE, Gate};
use highdive_core::{
    commands::Phrases,
    debuglog::{self, Entry},
    live::Model,
    task::TaskEvent,
};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
    time::{Instant, MissedTickBehavior, interval, timeout},
};

/// 20 ms at 16 kHz.
const CHUNK: usize = 320;
/// Speech after the model's voice was held: shorter than this is a "yes" or "uh-huh" and it goes
/// on; longer takes the floor.
const TAKES_FLOOR: Duration = Duration::from_millis(600);
const QUIET_AGAIN: Duration = Duration::from_millis(300);
/// After a cut, what still arrives of the old reply is dropped until it pauses, but never longer
/// than this.
const STALE_GAP: Duration = Duration::from_millis(500);
const STALE_MOST: Duration = Duration::from_secs(3);
const SILENCE: Duration = Duration::from_secs(120);
/// The user spoke and the server has said nothing at all since.
const UNANSWERED: Duration = Duration::from_secs(30);
/// A tool result that takes longer is answered "still running".
const PATIENCE: Duration = Duration::from_secs(10);
/// GPT-Live delegates before the last words of the request are transcribed.
const SETTLE: Duration = Duration::from_millis(600);
const REPLY_MOST: usize = 2000;
const TICK: Duration = Duration::from_millis(50);

/// Where the model's voice goes.
pub trait Speaker: Send {
    fn play(&mut self, pcm: &[i16], rate: u32);
    /// Fall silent, keeping what is queued; false goes on.
    fn hold(&mut self, on: bool);
    /// Forget what is queued.
    fn cut(&mut self);
    fn playing(&self) -> bool;
    /// The device went away.
    fn lost(&self) -> bool {
        false
    }
}

/// The other end of a connection to a model: [`super::socket::open`], or a script in tests.
pub struct Link {
    pub maker: &'static str,
    pub output_rate: u32,
    pub calls_tools: bool,
    pub takes_news: bool,
    pub pictures: bool,
    pub audio: mpsc::Sender<Vec<i16>>,
    pub commands: mpsc::UnboundedSender<Command>,
    pub events: mpsc::Receiver<Event>,
    pub done: JoinHandle<Result<(), Failure>>,
}

/// See [`Session::status`].
pub type Status = Box<dyn FnMut(&str, &str) + Send>;

pub struct Session {
    pub model: &'static Model,
    /// Send the screen while talking.
    pub screen: bool,
    /// The daemon's socket.
    pub daemon: PathBuf,
    /// Echo-free 16 kHz audio. Closing it ends the session; an error is the sentence to end with.
    pub mic: mpsc::Receiver<Result<Vec<f32>, String>>,
    pub speaker: Box<dyn Speaker>,
    /// Adds spending in nano-USD; an error is why no more may be spent.
    pub charge: Box<dyn FnMut(u64) -> Result<(), String> + Send>,
    /// A state name and, for "ended", why.
    pub status: Status,
    pub phrases: Phrases,
}

/// What a tool's run reports back to the loop.
enum Note {
    /// It waits for the user's click.
    Waiting(u64),
    Progress(String),
    Done(u64, bool, String),
    Picture(Option<Vec<u8>>, Option<Call>),
    Stops(Option<u64>),
}

/// Who is told how a run ended.
enum Asker {
    /// A tool call still to be answered.
    Call(Call),
    /// Already answered, or GPT-Live's delegation.
    News(Option<String>),
}

struct Run {
    id: u64,
    asker: Asker,
    /// When to answer "still running" if it has not ended.
    patience: Instant,
}

struct State {
    link: Link,
    daemon: PathBuf,
    screen: bool,
    speaker: Box<dyn Speaker>,
    notes: mpsc::UnboundedSender<Note>,
    jobs: JoinSet<()>,
    runs: Vec<Run>,
    next: u64,
    ready: bool,
    waiting: bool,
    said_state: &'static str,
    gate: Gate,
    frame: Vec<f32>,
    chunk: Vec<i16>,
    held: Option<Held>,
    /// When the old reply was cut, and when a piece of it last came.
    stale: Option<(Instant, Instant)>,
    /// What the user said since the model last spoke, for the reflex words.
    utterance: String,
    /// And since the last delegation, for the request.
    asked: String,
    delegation: Option<(String, Instant)>,
    /// Updates a model that takes none gets with its next result.
    unsaid: String,
    told: Instant,
    active: Instant,
    spoke: Option<Instant>,
    stops: Option<u64>,
    looking: bool,
}

/// Sample counts, so that a test's audio decides, not its clock.
struct Held {
    voiced: usize,
    quiet: usize,
}

fn samples(time: Duration) -> usize {
    (time.as_millis() as usize) * 16
}

fn record(what: &'static str) {
    debuglog::record(Entry::Live { what, code: None });
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(REPLY_MOST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

impl Session {
    /// Talk until someone ends it, and give the sentence that says why. Runs started meanwhile
    /// are waited for after the connection and the speaker are let go.
    pub async fn run(mut self, link: Link) -> String {
        record("started");
        let (notes, mut noted) = mpsc::unbounded_channel();
        let now = Instant::now();
        let maker = link.maker;
        let mut s = State {
            link,
            daemon: self.daemon,
            screen: self.screen && self.model.screen,
            speaker: self.speaker,
            notes,
            jobs: JoinSet::new(),
            runs: Vec::new(),
            next: 0,
            ready: false,
            waiting: false,
            said_state: "",
            gate: Gate::default(),
            frame: Vec::new(),
            chunk: Vec::new(),
            held: None,
            stale: None,
            utterance: String::new(),
            asked: String::new(),
            delegation: None,
            unsaid: String::new(),
            told: now,
            active: now,
            spoke: None,
            stops: None,
            looking: false,
        };
        // Both calls are admission: nothing is connected to when the limit is spent.
        let minute = if s.screen {
            self.model.minute_screen
        } else {
            self.model.minute
        };
        let (mut seconds, mut counted, mut charged) = (0u64, 0u64, 0u64);
        let mut tick = interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut ticks = 0u64;
        let why = match (self.charge)(0) {
            Err(why) => why,
            Ok(()) => loop {
                s.say(&mut self.status);
                tokio::select! {
                    heard = self.mic.recv() => match heard {
                        Some(Ok(audio)) => s.microphone(&audio),
                        Some(Err(why)) => break why,
                        None => break "Live conversation ended.".into(),
                    },
                    event = s.link.events.recv() => match event {
                        Some(Event::Cost(total)) => counted = counted.max(total),
                        Some(event) => s.event(event, &self.phrases),
                        None => break match (&mut s.link.done).await {
                            Ok(Err(why)) => why.sentence(maker),
                            _ => Failure::Closed.sentence(maker),
                        },
                    },
                    Some(note) = noted.recv() => if let Some(why) = s.note(note) {
                        break why;
                    },
                    Some(_) = s.jobs.join_next() => {}
                    _ = tick.tick() => {
                        ticks += 1;
                        if let Some(why) = s.tick(ticks) {
                            break why;
                        }
                        // Once a second: the time open at the list price, or the maker's own
                        // count where that is more.
                        if s.ready && ticks.is_multiple_of(20) {
                            seconds += 1;
                            let total = counted.max(seconds * minute / 60);
                            if total > charged {
                                // Recorded even when admission then refuses more.
                                let delta = total - charged;
                                charged = total;
                                if let Err(why) = (self.charge)(delta) {
                                    break why;
                                }
                            }
                        }
                    }
                }
            },
        };
        s.speaker.cut();
        drop(self.mic);
        // Ask for the end and take the last usage counts, so that nothing goes on billing.
        let _ = s.link.commands.send(Command::End);
        let _ = timeout(Duration::from_secs(5), async {
            while let Some(event) = s.link.events.recv().await {
                if let Event::Cost(total) = event {
                    counted = counted.max(total);
                }
            }
        })
        .await;
        s.link.done.abort();
        if counted > charged {
            let _ = (self.charge)(counted - charged);
        }
        record("ended");
        (self.status)("ended", &why);
        // Hanging up on a run would cancel it.
        while s.jobs.join_next().await.is_some() {}
        why
    }
}

impl State {
    fn say(&mut self, status: &mut (dyn FnMut(&str, &str) + Send)) {
        let state = if !self.ready {
            "connecting"
        } else if self.waiting {
            "waiting"
        } else if self.speaker.playing() && self.held.is_none() {
            "speaking"
        } else if !self.runs.is_empty() {
            "working"
        } else {
            "listening"
        };
        if state != self.said_state {
            self.said_state = state;
            status(state, "");
        }
    }

    /// Out as it came, in 20 ms chunks: no gate holds back a first word. The gate only watches
    /// for the user speaking over the model.
    fn microphone(&mut self, audio: &[f32]) {
        for &sample in audio {
            self.chunk.push((sample.clamp(-1., 1.) * 32767.) as i16);
            if self.chunk.len() == CHUNK {
                // Full only when the line is stuck, and old sound is worth nothing.
                let _ = self.link.audio.try_send(std::mem::replace(
                    &mut self.chunk,
                    Vec::with_capacity(CHUNK),
                ));
            }
            self.frame.push(sample);
            if self.frame.len() == FRAME_SIZE {
                let mut frame = [0.; FRAME_SIZE];
                frame.copy_from_slice(&self.frame);
                self.frame.clear();
                self.voice(frame);
            }
        }
    }

    fn voice(&mut self, frame: crate::Frame) {
        let onset = self.gate.push(frame) == Some(crate::Event::Onset);
        let voiced = self.gate.remaining > 0 && self.gate.remaining == self.gate.hang;
        if voiced {
            self.active = Instant::now();
            self.spoke.get_or_insert(self.active);
        }
        if onset {
            self.utterance.clear();
            if self.speaker.playing() && self.held.is_none() {
                self.speaker.hold(true);
                self.held = Some(Held {
                    voiced: 0,
                    quiet: 0,
                });
            }
        }
        let Some(held) = &mut self.held else {
            return;
        };
        if voiced {
            held.voiced += FRAME_SIZE;
            held.quiet = 0;
        } else {
            held.quiet += FRAME_SIZE;
        }
        if held.voiced >= samples(TAKES_FLOOR) {
            self.cut();
            let now = Instant::now();
            self.stale = Some((now, now));
        } else if held.quiet >= samples(QUIET_AGAIN) {
            self.held = None;
            self.speaker.hold(false);
        }
    }

    fn cut(&mut self) {
        record("interrupted");
        self.held = None;
        self.speaker.cut();
        self.speaker.hold(false);
    }

    fn event(&mut self, event: Event, phrases: &Phrases) {
        self.spoke = None;
        match event {
            Event::Ready => {
                record("ready");
                self.ready = true;
                self.active = Instant::now();
            }
            Event::Audio(pcm) => {
                let now = Instant::now();
                if pcm.iter().any(|s| s.unsigned_abs() > 200) {
                    self.active = now;
                }
                if let Some((since, last)) = self.stale
                    && now - last < STALE_GAP
                    && now - since < STALE_MOST
                {
                    self.stale = Some((since, now));
                    return;
                }
                self.stale = None;
                self.speaker.play(&pcm, self.link.output_rate);
            }
            // The maker's own word that the old reply is over: what follows is new.
            Event::Interrupted => {
                self.cut();
                self.stale = None;
            }
            Event::Heard(words) => {
                self.active = Instant::now();
                self.utterance.push_str(&words);
                self.asked.push_str(&words);
                // Said over a run, "stop" must not wait for the model.
                if !self.runs.is_empty() && phrases.reflex(&self.utterance).is_some() {
                    self.utterance.clear();
                    self.asked.clear();
                    self.stop();
                }
            }
            Event::Said(_) => {
                self.active = Instant::now();
                self.utterance.clear();
            }
            Event::Call(call) => self.call(call),
            Event::Delegated(id) => {
                record("delegated");
                self.delegation = Some((id, Instant::now() + SETTLE));
            }
            Event::Cost(_) => {}
        }
    }

    fn call(&mut self, call: Call) {
        self.active = Instant::now();
        match call.name.as_str() {
            "act" => {
                record("tool_act");
                match call.args["steps"].as_array().cloned() {
                    Some(steps) => self.start(Asker::Call(call), Work::Act(steps), PATIENCE),
                    None => self.answer(call, false, "act needs steps"),
                }
            }
            "task" => {
                record("tool_task");
                let request = call.args["request"].as_str().unwrap_or_default().trim();
                if request.is_empty() {
                    return self.answer(call, false, "task needs a request");
                }
                let work = Work::Task(request.into());
                if self.link.takes_news {
                    self.answer(call, true, "Started. You will be told how it ends.");
                    self.start(Asker::News(None), work, PATIENCE);
                } else {
                    // Only a result reaches this model, so wait for one a little longer.
                    self.start(Asker::Call(call), work, PATIENCE + PATIENCE / 2);
                }
            }
            "stop" => {
                record("tool_stop");
                self.stop();
                self.answer(call, true, "Stopped.");
            }
            "look" => {
                record("tool_look");
                self.picture(Some(call));
            }
            _ => self.answer(call, false, "There is no such tool."),
        }
    }

    fn answer(&mut self, call: Call, ok: bool, text: &str) {
        let mut text = text.to_owned();
        if !self.unsaid.is_empty() {
            text = format!("{text}\nAlso: {}", std::mem::take(&mut self.unsaid));
        }
        let _ = self.link.commands.send(Command::Result {
            call,
            ok,
            text: clip(&text),
        });
    }

    fn news(&mut self, text: String, speak: bool, delegation: Option<String>) {
        if self.link.takes_news {
            let _ = self.link.commands.send(Command::News {
                text: clip(&text),
                speak,
                delegation,
            });
        } else if speak {
            self.unsaid = clip(&text);
        }
    }

    fn start(&mut self, asker: Asker, work: Work, patience: Duration) {
        self.next += 1;
        let id = self.next;
        self.runs.push(Run {
            id,
            asker,
            patience: Instant::now() + patience,
        });
        let (daemon, notes) = (self.daemon.clone(), self.notes.clone());
        self.jobs.spawn(async move {
            let mut lines = Vec::new();
            let on = |event: &TaskEvent| match event {
                TaskEvent::Approve { .. } => {
                    let _ = notes.send(Note::Waiting(id));
                }
                TaskEvent::Call { text } => {
                    let _ = notes.send(Note::Progress(text.clone()));
                }
                TaskEvent::Result { text, .. } => lines.push(text.clone()),
                _ => {}
            };
            let act = matches!(work, Work::Act(_));
            let ended = match work {
                Work::Act(steps) => highdive_core::act_at(&daemon, steps, on).await,
                Work::Task(request) => highdive_core::task_at(&daemon, &request, on).await,
            };
            let (ok, text) = match ended {
                // An act's own step results say what happened; a task's end does.
                Ok(end) if act && !lines.is_empty() => (end.success, lines.join("\n")),
                Ok(end) => (end.success, end.text),
                Err(_) => (false, "Highdive did not answer.".into()),
            };
            let _ = notes.send(Note::Done(id, ok, text));
        });
    }

    fn note(&mut self, note: Note) -> Option<String> {
        match note {
            Note::Waiting(id) => {
                self.waiting = true;
                const ASK: &str =
                    "Waiting for the user's click in the Highdive bar. It is not done yet.";
                self.defer(id, ASK, true);
            }
            Note::Progress(text) => {
                self.waiting = false;
                if self.link.takes_news && self.told.elapsed() >= Duration::from_secs(5) {
                    self.told = Instant::now();
                    self.news(format!("Running: {text}"), false, None);
                }
            }
            Note::Done(id, ok, text) => {
                self.waiting = false;
                self.active = Instant::now();
                if let Some(at) = self.runs.iter().position(|r| r.id == id) {
                    match self.runs.swap_remove(at).asker {
                        Asker::Call(call) => self.answer(call, ok, &text),
                        Asker::News(delegation) if ok && text == "Added to the running task." => {
                            self.news(text, true, delegation);
                        }
                        Asker::News(delegation) => {
                            let how = if ok { "Finished" } else { "Not done" };
                            self.news(format!("{how}: {text}"), true, delegation);
                        }
                    }
                }
            }
            Note::Picture(jpeg, call) => {
                self.looking = false;
                let sent = self.link.pictures
                    && jpeg.is_some_and(|jpeg| {
                        self.link.commands.send(Command::Picture(jpeg)).is_ok()
                    });
                if let Some(call) = call {
                    let text = if sent {
                        "The current picture of the screen was sent."
                    } else {
                        "There is no picture of the screen right now."
                    };
                    self.answer(call, sent, text);
                }
            }
            Note::Stops(stops) => {
                if let Some(stops) = stops
                    && self
                        .stops
                        .replace(stops)
                        .is_some_and(|before| before != stops)
                {
                    return Some("Stopped.".into());
                }
            }
        }
        None
    }

    /// Answer a call that is still running, and turn its end into news.
    fn defer(&mut self, id: u64, text: &str, speak: bool) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == id) else {
            return;
        };
        match std::mem::replace(&mut run.asker, Asker::News(None)) {
            Asker::Call(call) => self.answer(call, true, text),
            Asker::News(delegation) => {
                if let Some(run) = self.runs.iter_mut().find(|r| r.id == id) {
                    run.asker = Asker::News(delegation.clone());
                }
                self.news(text.into(), speak, delegation);
            }
        }
    }

    fn stop(&mut self) {
        // Our own stop must not read as the user pressing Stop, which ends the session.
        self.stops = None;
        let daemon = self.daemon.clone();
        self.jobs.spawn(async move {
            let _ = highdive_core::halt_at(&daemon, false).await;
        });
    }

    fn picture(&mut self, call: Option<Call>) {
        if !self.link.pictures {
            if let Some(call) = call {
                self.answer(call, false, "There is no picture of the screen right now.");
            }
            return;
        }
        self.looking = true;
        let (daemon, notes) = (self.daemon.clone(), self.notes.clone());
        self.jobs.spawn(async move {
            let jpeg = highdive_core::picture_at(&daemon).await.ok().flatten();
            let _ = notes.send(Note::Picture(jpeg, call));
        });
    }

    fn tick(&mut self, ticks: u64) -> Option<String> {
        let now = Instant::now();
        if self.speaker.lost() {
            return Some("The speaker is gone. Live conversation ended.".into());
        }
        // Stop, every quarter second.
        if ticks % 5 == 1 {
            let (daemon, notes) = (self.daemon.clone(), self.notes.clone());
            self.jobs.spawn(async move {
                let context = highdive_core::context_at(&daemon).await;
                let _ = notes.send(Note::Stops(context.ok().and_then(|c| c.stops)));
            });
        }
        if let Some((id, at)) = &self.delegation
            && now >= *at
        {
            let id = id.clone();
            self.delegation = None;
            let request = std::mem::take(&mut self.asked).trim().to_owned();
            if request.is_empty() {
                self.news("I did not catch that.".into(), true, Some(id));
            } else {
                self.start(Asker::News(Some(id)), Work::Task(request), PATIENCE);
            }
        }
        let late: Vec<u64> = (self.runs.iter())
            .filter(|r| matches!(r.asker, Asker::Call(_)) && now >= r.patience)
            .map(|r| r.id)
            .collect();
        for id in late {
            self.defer(
                id,
                "Still running. Highdive shows the result in the bar.",
                false,
            );
        }
        if self.ready && self.screen && !self.looking && ticks.is_multiple_of(20) {
            self.picture(None);
        }
        if self.spoke.is_some_and(|at| now - at >= UNANSWERED) {
            return Some(Failure::Silent.sentence(self.link.maker));
        }
        if self.speaker.playing() || !self.runs.is_empty() {
            self.active = now;
        }
        (now - self.active >= SILENCE)
            .then(|| "Live conversation ended after two quiet minutes.".into())
    }
}

enum Work {
    Act(Vec<Value>),
    Task(String),
}
