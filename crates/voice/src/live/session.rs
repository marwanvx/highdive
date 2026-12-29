//! One conversation: the microphone goes out as it comes, the model's voice comes back, and its
//! tool calls go to the daemon's door. The loop never waits for any of them.
use super::{Call, Command, Event, Failed, Failure};
use crate::{FRAME_SIZE, Gate, mic::Meter};
use highdive_core::{
    commands::Phrases,
    live::Model,
    task::{EndKind, TaskEvent},
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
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
/// A silent picture for a request's start, at most this often.
const SILENT_EVERY: Duration = Duration::from_secs(3);
/// What an action changed is painted by then.
const PAINTED: Duration = Duration::from_millis(500);
/// A model that takes only video drops a second frame within this, without a word.
const FRAME: Duration = Duration::from_secs(1);
const NO_PICTURE: &str = "There is no picture of the screen right now.";
/// A task that ended in words only: its own report proves nothing.
const UNPROVEN: &str = "Answered, nothing confirms that anything was done";
/// The daemon's answer to a request it handed to the task that runs.
const ADDED: &str = "Added to the running task.";
const RETRIES: u8 = 2;
const AGAIN: &str =
    "Your answer to what I just said got lost and nothing was done. Do what I asked.";
const REPLY_MOST: usize = 2000;
/// How much of the talk a new session is told.
const TALK: usize = 3000;
const TICK: Duration = Duration::from_millis(50);
/// On a slow line a video frame is made smaller, down to this longer side. A picture the model is
/// to read keeps the second, and gets several frames' room.
const VIDEO_SIDE: u32 = 640;
const SHARP_SIDE: u32 = 1366;
const SHARP_LEAST: usize = 200_000;
/// Nothing but zeros from the start this long (15 s at 16 kHz) is a muted or dead microphone. Some
/// give zeros in a quiet room too, so one that was heard once is never called silent.
const MUTE: usize = 240_000;
/// The model's words are shown as they come, this often at most.
const SHOWN: Duration = Duration::from_millis(250);
/// Words after a longer pause than this are a new reply.
const PAUSE: Duration = Duration::from_millis(1500);
const NO_SOUND: &str = "Your microphone gives no sound. Check that it is not muted.";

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

/// What the connection's line takes: told by the connection, read before a picture is made.
#[derive(Default)]
pub struct Line {
    /// A picture still waits or is on its way, so no video frame is wanted.
    pub busy: AtomicBool,
    /// The bytes a video frame may have; 0 for no limit.
    pub room: AtomicUsize,
}

/// The other end of a connection to a model: [`super::socket::open`], or a script in tests.
pub struct Link {
    pub maker: &'static str,
    pub output_rate: u32,
    pub calls_tools: bool,
    pub takes_news: bool,
    pub pictures: bool,
    /// A full-size picture can be sent as its own message ([`Command::Show`]).
    pub stills: bool,
    /// Sound comes all the time, silence too.
    pub unbroken: bool,
    pub audio: mpsc::Sender<Vec<i16>>,
    pub commands: mpsc::UnboundedSender<Command>,
    pub events: mpsc::Receiver<Event>,
    pub done: JoinHandle<Result<(), Failed>>,
    pub line: Arc<Line>,
}

/// See [`Session::status`].
pub type Status = Box<dyn FnMut(&str, &str, bool) + Send>;

pub struct Session {
    pub model: &'static Model,
    /// Send the screen while talking.
    pub screen: bool,
    /// The daemon's socket.
    pub daemon: PathBuf,
    /// Echo-free 16 kHz audio. Closing it ends the session; an error is the sentence to end with.
    pub mic: mpsc::Receiver<Result<Vec<f32>, String>>,
    pub speaker: Box<dyn Speaker>,
    /// Play the model's voice. Its words are shown either way.
    pub aloud: bool,
    /// How loud the microphone is, 0 to 100, some fifteen times a second.
    pub level: Box<dyn FnMut(u8) + Send>,
    /// Adds spending in nano-USD; an error is why no more may be spent.
    pub charge: Box<dyn FnMut(u64) -> Result<(), String> + Send>,
    /// A state name, what to tell the user (why it ended, or why it cannot see) and whether the
    /// model sees the screen. The state "said" is not one: its text is what the model said.
    pub status: Status,
    pub phrases: Phrases,
}

/// What a tool's run reports back to the loop.
enum Note {
    /// It waits for the user's click.
    Waiting(u64),
    Progress(String),
    /// The run, whether it succeeded, what it said and how to put that.
    Done(u64, bool, String, &'static str),
    /// A picture with its number, what it was asked for and which request it was.
    Picture(Option<Seen>, Want, u64),
    Stops(Option<u64>),
}

/// A picture's number, its JPEG and the open apps.
type Seen = (u64, Vec<u8>, String);

enum Want {
    /// The next video frame.
    Video,
    Look(Call),
    /// For a request that just began: the model is not to answer it.
    Silent,
    /// To go with asking for a lost answer.
    Again,
    /// The screen after an action, and what is still to be told about it.
    After {
        report: String,
        ok: bool,
    },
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
    act: bool,
    /// Send the screen once it ends.
    show: bool,
}

struct State {
    link: Link,
    daemon: PathBuf,
    screen: bool,
    /// Said with the next state.
    note: String,
    /// The model's words of this reply, when the last came, and when they were last shown, if all
    /// were not.
    said: String,
    replied: Instant,
    unshown: Option<Instant>,
    /// The connection being made is to a new session.
    anew: bool,
    /// The end of the talk so far, for that, and whether the user spoke last. In memory only.
    talk: String,
    heard: bool,
    aloud: bool,
    speaker: Box<dyn Speaker>,
    notes: mpsc::UnboundedSender<Note>,
    jobs: JoinSet<()>,
    runs: Vec<Run>,
    next: u64,
    ready: bool,
    waiting: bool,
    said_state: &'static str,
    gate: Gate,
    meter: Meter,
    level: Box<dyn FnMut(u8) + Send>,
    /// Frames since the last level, samples of zero from the start, and whether that was said or
    /// a sound was heard.
    unsent: u8,
    zeros: usize,
    told_mute: bool,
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
    /// A video frame is being taken.
    looking: bool,
    looked: Option<Instant>,
    /// Pictures asked for so far; after Stop, those up to `dropped` are not sent after all.
    pictures: u64,
    dropped: u64,
    /// The number of the last picture sent, which positions are on, and when it went.
    seen: Option<u64>,
    sent: Option<Instant>,
    silent: Option<Instant>,
    /// When the last act ended: what was captured before it shows the screen it changed.
    acted_at: Option<Instant>,
    /// The positions last clicked, and the picture request after which one shows their effect.
    clicked: Option<(Vec<[Value; 2]>, u64)>,
    /// Samples of silence received in a row.
    hushed: usize,
    /// The model never stops sending sound.
    unbroken: bool,
    /// Steps the model may give one act.
    most_steps: usize,
    /// Since the user last began to speak: lost answers asked again, and whether anything ran.
    retries: u8,
    acted: bool,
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
    super::record(what, None);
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
        let screen = self.screen && self.model.screen && link.pictures;
        let unbroken = self.model.duplex() || link.unbroken;
        let mut s = State {
            link,
            daemon: self.daemon,
            screen,
            note: String::new(),
            said: String::new(),
            replied: now,
            unshown: None,
            anew: false,
            talk: String::new(),
            heard: false,
            aloud: self.aloud,
            speaker: self.speaker,
            notes,
            jobs: JoinSet::new(),
            runs: Vec::new(),
            next: 0,
            ready: false,
            waiting: false,
            said_state: "",
            gate: Gate::default(),
            meter: Meter::default(),
            level: self.level,
            unsent: 0,
            zeros: 0,
            told_mute: false,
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
            looked: None,
            pictures: 0,
            dropped: 0,
            seen: None,
            sent: None,
            silent: None,
            clicked: None,
            acted_at: None,
            hushed: 0,
            unbroken,
            most_steps: self.model.steps(),
            retries: 0,
            acted: false,
        };
        // Both calls are admission: nothing is connected to when the limit is spent.
        let (mut clock, mut counted, mut charged) = (0u64, 0u64, 0u64);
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
                            let minute = if s.screen {
                                self.model.minute_screen
                            } else {
                                self.model.minute
                            };
                            clock += minute;
                            let total = counted.max(clock / 60);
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
        (self.status)("ended", &why, false);
        // Hanging up on a run would cancel it.
        while s.jobs.join_next().await.is_some() {}
        why
    }
}

impl State {
    fn say(&mut self, status: &mut (dyn FnMut(&str, &str, bool) + Send)) {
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
        if self.unshown.is_some_and(|at| at.elapsed() >= SHOWN) {
            self.unshown = None;
            status("said", &clip(self.said.trim()), self.screen);
        }
        if state != self.said_state {
            self.said_state = state;
            let note = std::mem::take(&mut self.note);
            status(state, &note, self.screen);
        }
    }

    /// Out as it came, in 20 ms chunks: no gate holds back a first word. The gate only watches
    /// for the user speaking over the model.
    fn microphone(&mut self, audio: &[f32]) {
        for &sample in audio {
            let heard = (sample.clamp(-1., 1.) * 32767.) as i16;
            self.zeros += 1;
            self.told_mute |= heard != 0;
            self.chunk.push(heard);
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
                let percent = self.meter.update(&frame);
                self.unsent += 1;
                if self.unsent == 4 {
                    self.unsent = 0;
                    (self.level)(percent);
                }
                self.voice(frame);
            }
        }
        if self.zeros >= MUTE && !self.told_mute {
            self.told_mute = true;
            self.note = NO_SOUND.into();
            self.said_state = "";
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
            (self.retries, self.acted) = (0, false);
            // So that a position in the request has a picture to be on. Not the user speaking,
            // and no reason to stay: it touches neither clock.
            if self.screen
                && self.link.stills
                && self.ready
                && self.runs.is_empty()
                && self.silent.is_none_or(|at| at.elapsed() >= SILENT_EVERY)
            {
                self.silent = Some(Instant::now());
                self.picture(Want::Silent, Duration::ZERO);
            }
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
                if std::mem::take(&mut self.anew) {
                    self.note = "Connected again. Say the last thing once more.".into();
                }
                self.active = Instant::now();
            }
            Event::Audio(pcm) => {
                let now = Instant::now();
                if pcm.iter().any(|s| s.unsigned_abs() > 200) {
                    self.active = now;
                    self.hushed = 0;
                } else {
                    self.hushed += pcm.len();
                }
                let second = self.link.output_rate as usize;
                // One that sends sound without a break pauses only in silence.
                if let Some((since, last)) = self.stale
                    && now - last < STALE_GAP
                    && now - since < STALE_MOST
                    && !(self.unbroken && self.hushed >= second / 2)
                {
                    self.stale = Some((since, now));
                    return;
                }
                self.stale = None;
                // Queued, endless silence would be "speaking" for ever.
                if self.aloud && self.hushed <= second {
                    self.speaker.play(&pcm, self.link.output_rate);
                }
            }
            // The maker's own word that the old reply is over: what follows is new.
            Event::Interrupted => {
                self.said.clear();
                self.cut();
                self.stale = None;
            }
            Event::Heard(words) => {
                self.active = Instant::now();
                self.utterance.push_str(&words);
                self.asked.push_str(&words);
                self.remember(true, &words);
                self.said.clear();
                self.unshown = None;
                // Said over a run, "stop" must not wait for the model.
                if !self.runs.is_empty() && phrases.reflex(&self.utterance).is_some() {
                    self.utterance.clear();
                    self.asked.clear();
                    self.stop();
                }
            }
            Event::Said(words) => {
                self.active = Instant::now();
                self.utterance.clear();
                self.remember(false, &words);
                if self.replied.elapsed() >= PAUSE && !self.speaker.playing() {
                    self.said.clear();
                }
                self.said.push_str(&words);
                self.replied = self.active;
                self.unshown.get_or_insert(self.active);
            }
            Event::Call(call) => self.call(call),
            Event::Delegated(id) => {
                record("delegated");
                self.delegation = Some((id, Instant::now() + SETTLE));
            }
            Event::Cost(_) => {}
            Event::Lost => self.again(),
            Event::Blind(why) => self.blind(why),
            Event::Away(why) => {
                if self.ready {
                    self.note = match why {
                        Failure::Slow => {
                            "Your internet is too slow for this right now. Connecting again…".into()
                        }
                        // Also when the maker asks for a new connection, which is no trouble.
                        Failure::Closed => String::new(),
                        _ => "The connection was lost. Connecting again…".into(),
                    };
                }
                self.ready = false;
            }
            // It knows none of the calls that still run: how they end is news to it.
            Event::Anew => {
                self.anew = true;
                self.dropped = self.pictures;
                for run in &mut self.runs {
                    run.asker = Asker::News(None);
                }
                if !self.talk.is_empty() {
                    let talk = self.talk.trim();
                    let text = format!(
                        "The connection was lost. The talk before that, to know and not to answer:\n{talk}"
                    );
                    self.show(None, 0, text, true);
                }
            }
        }
    }

    fn remember(&mut self, user: bool, words: &str) {
        if self.talk.is_empty() || self.heard != user {
            self.heard = user;
            self.talk
                .push_str(if user { "\nUser: " } else { "\nYou: " });
        }
        self.talk.push_str(words);
        let extra = self.talk.chars().count().saturating_sub(TALK);
        if let Some((cut, _)) = self.talk.char_indices().nth(extra) {
            self.talk.drain(..cut);
        }
    }

    /// The screen could not be connected: stop taking pictures, and have both the bar and the model
    /// say so.
    fn blind(&mut self, why: String) {
        self.screen = false;
        let told = format!(
            "Tell the user now: {why} You cannot see their screen; the talk goes on with sound only."
        );
        self.news(told, true, None);
        self.note = format!("{why} It cannot see your screen.");
        self.said_state = "";
    }

    /// Ask once more for an answer that did not come, never after an action: it could run twice.
    fn again(&mut self) {
        record("lost");
        if self.acted || !self.runs.is_empty() || self.retries == RETRIES {
            return;
        }
        self.retries += 1;
        if self.screen {
            self.picture(Want::Again, Duration::ZERO);
        } else {
            self.show(None, 0, AGAIN.into(), false);
        }
    }

    fn call(&mut self, call: Call) {
        self.active = Instant::now();
        match call.name.as_str() {
            "act" => {
                record("tool_act");
                let Some(steps) = call.args["steps"].as_array().cloned() else {
                    return self.answer(call, false, "act needs steps");
                };
                if steps.len() > self.most_steps {
                    let why = "One step per act: call act again for the next, or task for more.";
                    return self.answer(call, false, why);
                }
                let at: Vec<[Value; 2]> = (steps.iter())
                    .filter(|s| s["op"] == "click" && s.get("x").is_some())
                    .map(|s| [s["x"].clone(), s["y"].clone()])
                    .collect();
                if !at.is_empty() {
                    let again = |(before, _): &(Vec<_>, u64)| at.iter().any(|p| before.contains(p));
                    if self.clicked.as_ref().is_some_and(again) {
                        let why = "That click was already made. Look at the new picture first.";
                        return self.answer(call, false, why);
                    }
                    self.clicked = Some((at, u64::MAX));
                }
                self.start(Asker::Call(call), Work::Act(steps), PATIENCE);
            }
            "task" => {
                record("tool_task");
                let request = call.args["request"].as_str().unwrap_or_default().trim();
                if request.is_empty() {
                    return self.answer(call, false, "task needs a request");
                }
                let work = Work::Task(request.into());
                if self.link.takes_news {
                    let started = "Started, not done yet. You will be told how it ends.";
                    self.answer(call, true, started);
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
                if self.link.pictures {
                    self.picture(Want::Look(call), Duration::ZERO);
                } else {
                    self.answer(call, false, NO_PICTURE);
                }
            }
            _ => self.answer(call, false, "There is no such tool."),
        }
    }

    fn answer(&mut self, call: Call, ok: bool, text: &str) {
        self.reply(call, ok, text, false);
    }

    /// `shows`: a picture follows, which is what the model should answer.
    fn reply(&mut self, call: Call, ok: bool, text: &str, shows: bool) {
        let mut text = text.to_owned();
        if !self.unsaid.is_empty() {
            text = format!("{text}\nAlso: {}", std::mem::take(&mut self.unsaid));
        }
        let _ = self.link.commands.send(Command::Result {
            call,
            ok,
            text: clip(&text),
            shows,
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
        self.acted = true;
        let id = self.next;
        self.runs.push(Run {
            id,
            asker,
            patience: Instant::now() + patience,
            act: matches!(work, Work::Act(_)),
            show: matches!(work, Work::Act(_)) && self.screen && self.link.stills,
        });
        let (daemon, notes, seen) = (self.daemon.clone(), self.notes.clone(), self.seen);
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
                Work::Act(steps) => highdive_core::act_at(&daemon, steps, seen, on).await,
                Work::Task(request) => highdive_core::task_at(&daemon, &request, on).await,
            };
            let how = |ok| if ok { "Finished" } else { "Not done" };
            let (ok, text, how) = match ended {
                // An act's own step results say what happened; a task's end does.
                Ok(end) if act && !lines.is_empty() => {
                    (end.success, lines.join("\n"), how(end.success))
                }
                Ok(end) if end.kind == EndKind::Said && end.text != ADDED => {
                    (end.success, end.text, UNPROVEN)
                }
                Ok(end) => (end.success, end.text, how(end.success)),
                Err(_) => (false, "Highdive did not answer.".into(), how(false)),
            };
            let _ = notes.send(Note::Done(id, ok, text, how));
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
            Note::Done(id, ok, text, how) => self.done(id, ok, text, how),
            Note::Picture(picture, want, ticket) => self.pictured(picture, want, ticket),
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

    fn done(&mut self, id: u64, ok: bool, text: String, how: &str) {
        self.waiting = false;
        // Also for a run the user has spoken since: its news is no reason to ask for it again.
        self.acted = true;
        self.active = Instant::now();
        let Some(at) = self.runs.iter().position(|r| r.id == id) else {
            return;
        };
        let run = self.runs.swap_remove(at);
        if run.act {
            self.acted_at = Some(Instant::now());
            if let Some((_, after)) = &mut self.clicked
                && *after == u64::MAX
            {
                *after = self.pictures;
            }
        }
        let report = match run.asker {
            Asker::Call(call) => {
                let text = if how == UNPROVEN {
                    format!("{how}: {text}")
                } else {
                    text
                };
                self.reply(call, ok, &text, run.show);
                String::new()
            }
            Asker::News(delegation) if ok && text == ADDED => {
                return self.news(text, true, delegation);
            }
            Asker::News(delegation) => {
                let report = format!("{how}: {text}");
                if !run.show {
                    return self.news(report, true, delegation);
                }
                // With the picture, so that the model answers once.
                format!("{report}\n")
            }
        };
        if run.show {
            self.picture(Want::After { report, ok }, PAINTED);
        }
    }

    fn pictured(&mut self, picture: Option<Seen>, want: Want, ticket: u64) {
        let apps = (picture.as_ref()).map_or_else(String::new, |(.., apps)| apps.clone());
        let early = !self.link.stills && self.sent.is_some_and(|at| at.elapsed() < FRAME);
        match want {
            Want::Video => {
                self.looking = false;
                if !early {
                    self.video(picture, ticket);
                }
            }
            Want::Look(call) if self.link.stills => {
                if picture.is_none() {
                    return self.answer(call, false, NO_PICTURE);
                }
                self.reply(call, true, "The picture of the screen follows.", true);
                self.show(
                    picture,
                    ticket,
                    format!("This is the screen now.{apps}"),
                    false,
                );
            }
            Want::Look(call) if early => {
                let text = "You have a picture of the screen from less than a second ago.";
                self.answer(call, true, text);
            }
            Want::Look(call) => {
                if self.video(picture, ticket) {
                    let text = format!("The current picture of the screen was sent.{apps}");
                    self.answer(call, true, &text);
                } else {
                    self.answer(call, false, NO_PICTURE);
                }
            }
            Want::Again => self.show(picture, ticket, format!("{AGAIN}{apps}"), false),
            Want::Silent => {
                if picture.is_some() {
                    self.show(picture, ticket, apps.trim().into(), true);
                }
            }
            Want::After { report, ok } => {
                if ticket <= self.dropped {
                    return;
                }
                let words = match (&picture, ok) {
                    (None, _) => "No picture of the screen could be taken.",
                    (_, true) => {
                        "The screen after that step. If the request has another step, do it now."
                    }
                    (_, false) => "The screen now, after that step failed.",
                };
                self.show(picture, ticket, format!("{report}{words}{apps}"), false);
            }
        }
    }

    /// One frame of video.
    fn video(&mut self, picture: Option<Seen>, ticket: u64) -> bool {
        let Some((number, jpeg, _)) = picture else {
            return false;
        };
        let sent = self.link.commands.send(Command::Picture(jpeg)).is_ok();
        if sent {
            self.gave(number);
            // Where full pictures go, a frame taken before the change was painted is no news.
            if !self.link.stills {
                self.seen_since(ticket);
            }
        }
        sent
    }

    /// A full picture as a message of its own.
    fn show(&mut self, picture: Option<Seen>, ticket: u64, text: String, silent: bool) {
        let jpeg = picture.map(|(number, jpeg, _)| {
            self.gave(number);
            self.seen_since(ticket);
            jpeg
        });
        let _ = (self.link.commands).send(Command::Show { jpeg, text, silent });
    }

    fn gave(&mut self, number: u64) {
        self.seen = Some(number);
        self.sent = Some(Instant::now());
    }

    /// The model has a picture from request `ticket`: one after a click shows what it did.
    fn seen_since(&mut self, ticket: u64) {
        if (self.clicked.as_ref()).is_some_and(|(_, after)| ticket > *after) {
            self.clicked = None;
        }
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
        self.dropped = self.pictures;
        self.runs.iter_mut().for_each(|run| run.show = false);
        let daemon = self.daemon.clone();
        self.jobs.spawn(async move {
            let _ = highdive_core::halt_at(&daemon, false).await;
        });
    }

    fn picture(&mut self, want: Want, after: Duration) {
        self.pictures += 1;
        let ticket = self.pictures;
        let (daemon, notes) = (self.daemon.clone(), self.notes.clone());
        let fresh = !after.is_zero() || self.acted_at.is_some_and(|at| at.elapsed() < FRAME);
        let line = self.link.line.clone();
        self.jobs.spawn(async move {
            sleep(after).await;
            let mut picture = highdive_core::picture_at(&daemon, fresh)
                .await
                .ok()
                .flatten();
            let room = line.room.load(Ordering::Relaxed);
            let (most, side) = match want {
                Want::Video => (room, VIDEO_SIDE),
                Want::Silent => (room, SHARP_SIDE),
                _ => ((room * 3).max(SHARP_LEAST), SHARP_SIDE),
            };
            if room > 0
                && let Some((number, jpeg, apps)) =
                    picture.take_if(|(_, jpeg, _)| jpeg.len() > most)
            {
                // Not on the thread that carries the voice.
                let smaller = tokio::task::spawn_blocking(move || {
                    highdive_desktop::capture::fit_jpeg(&jpeg, most, side).unwrap_or(jpeg)
                });
                picture = smaller.await.ok().map(|jpeg| (number, jpeg, apps));
            }
            let _ = notes.send(Note::Picture(picture, want, ticket));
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
                "Still running, not done yet. Highdive shows the result in the bar.",
                false,
            );
        }
        if self.ready
            && self.screen
            && self.link.pictures
            && !self.looking
            && !self.link.line.busy.load(Ordering::Relaxed)
            && self.looked.is_none_or(|at| at.elapsed() >= FRAME)
        {
            self.looking = true;
            self.looked = Some(now);
            self.picture(Want::Video, Duration::ZERO);
        }
        if self.ready && self.spoke.is_some_and(|at| now - at >= UNANSWERED) {
            record("unanswered");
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
