//! One conversation: the microphone goes out as it comes, the model's voice comes back, and its
//! tool calls go to the daemon's door. The loop never waits for any of them.
use super::{Call, Command, Event, Failed, Failure};
use crate::{FRAME_SIZE, Gate, mic::Meter};
use highdive_core::{
    commands::Phrases,
    live::Model,
    task::{EndKind, TaskEvent},
};
use highdive_desktop::elements::{Controls, new_names};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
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
/// With the microphone closed: the next typed request starts a new one that knows the talk.
const TYPED_SILENCE: Duration = Duration::from_secs(60);
/// How long the model may take over its next step or word before it no longer counts as working.
const THINKS: Duration = Duration::from_secs(20);
/// The user spoke and the server has said nothing at all since.
const UNANSWERED: Duration = Duration::from_secs(30);
/// A tool result that takes longer is answered "still running", unless a picture is to follow it:
/// told so in the middle of a drawing, the model went on without seeing it.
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
/// Its points are on the picture from before the first.
const ONE_AT_A_TIME: &str = "Not sent. Send one do at a time and look at the new picture before the \
next.";
/// The daemon's answer to a request it handed to the task that runs.
const ADDED: &str = "Added to the running task.";
const RETRIES: u8 = 2;
const AGAIN: &str =
    "Your answer to what I just said got lost and nothing was done. Do what I asked.";
/// To a new session, which was told the talk: the connection went while a request was worked on.
const GO_ON: &str = "The connection was lost while you worked on my last request. Look how far it \
got, then finish it.";
/// The longest of its words shown at once: the bar takes no more.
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
/// In the middle of a request, words are kept back until the model has been silent this long, or
/// has talked for longer than a remark on its next step: a call that comes first drops them.
const NO_CALL: Duration = Duration::from_millis(600);
const REMARK: Duration = Duration::from_secs(2);
/// The model's words are shown as they come, this often at most.
const SHOWN: Duration = Duration::from_millis(250);
/// Words after a longer pause than this are a new reply, as are those after a step. Google's models
/// were seen to leave 4 s between two parts of one sentence.
const PAUSE: Duration = Duration::from_secs(5);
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
/// Takes a piece of what was said: by the model when the flag is set.
pub type Words = Box<dyn FnMut(bool, &str) + Send>;

pub struct Session {
    pub model: &'static Model,
    /// Send the screen while talking.
    pub screen: bool,
    /// The daemon's socket.
    pub daemon: PathBuf,
    /// Echo-free 16 kHz audio. Closing it ends the session; an error is the sentence to end with.
    pub mic: mpsc::Receiver<Result<Vec<f32>, String>>,
    /// Whether the microphone is open: else the session is only for what is typed.
    pub hears: bool,
    /// What the user types.
    pub typed: mpsc::UnboundedReceiver<String>,
    /// The end of the talk so far, also of sessions before this one. In memory only.
    pub talk: Arc<Mutex<String>>,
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
    /// Every piece of what the user said (false) and what the model said (true), shown or not.
    pub words: Words,
    pub phrases: Phrases,
}

/// What a tool's run reports back to the loop.
enum Note {
    /// It waits for the user's click.
    Waiting(u64),
    /// A step runs, so nothing is waited for any more.
    Runs,
    /// The run, whether it succeeded, what it said and how to put that.
    Done(u64, bool, String, &'static str),
    /// A picture with its number, what it was asked for and which request it was.
    Picture(Option<Seen>, Want, u64),
    Stops(Option<u64>),
}

/// A picture's number, its JPEG, the open apps, and its controls by name with their window.
type Seen = (u64, Vec<u8>, String, Controls);

enum Want {
    /// The next video frame.
    Video,
    Look(Call),
    /// For a request that just began: the model is not to answer it.
    Silent,
    /// To go with asking for a lost answer.
    Again,
    /// To go with what the user typed.
    Typed(String),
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

/// What the model said after a step, not shown or played yet.
struct Aside {
    since: Instant,
    last: Instant,
    words: String,
    pcm: Vec<i16>,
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
    aside: Option<Aside>,
    /// Since its last call the model said more than an aside.
    talks: bool,
    /// The connection being made is to a new session.
    anew: bool,
    /// For that, and whether the user spoke last.
    talk: Arc<Mutex<String>>,
    heard: bool,
    hears: bool,
    /// Typed before the model was ready.
    early: Vec<String>,
    /// Since when the model owes its next step or word.
    owes: Option<Instant>,
    aloud: bool,
    speaker: Box<dyn Speaker>,
    words: Words,
    notes: mpsc::UnboundedSender<Note>,
    jobs: JoinSet<()>,
    runs: Vec<Run>,
    /// Calls made while one runs, for after it.
    queue: VecDeque<Call>,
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
    /// The picture after a step is on its way.
    awaits: bool,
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
    /// The controls the model was last told of.
    told: Controls,
    /// Samples of silence received in a row.
    hushed: usize,
    /// The model never stops sending sound.
    unbroken: bool,
    /// The model was told the talk before this session.
    known: bool,
    /// Steps the model may give one `do`.
    most_steps: usize,
    /// The one size every picture must have, for a model whose video may not change resolution.
    fixed_frame: Option<(u32, u32)>,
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

/// Whether any of these steps aims at a point of a picture.
fn aimed(steps: &Value) -> bool {
    let point = |step: &Value| {
        ["at", "from", "x"]
            .iter()
            .any(|key| step.get(key).is_some())
    };
    steps
        .as_array()
        .is_some_and(|steps| steps.iter().any(point))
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
            aside: None,
            talks: false,
            anew: false,
            talk: self.talk,
            heard: false,
            hears: self.hears,
            early: Vec::new(),
            owes: None,
            aloud: self.aloud,
            speaker: self.speaker,
            words: self.words,
            notes,
            jobs: JoinSet::new(),
            runs: Vec::new(),
            queue: VecDeque::new(),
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
            awaits: false,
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
            told: Default::default(),
            acted_at: None,
            hushed: 0,
            unbroken,
            most_steps: super::prompt::steps(self.model),
            fixed_frame: self.model.frame,
            known: false,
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
                        None => break "The talk ended.".into(),
                    },
                    event = s.link.events.recv() => match event {
                        Some(Event::Cost(total)) => counted = counted.max(total),
                        Some(event) => s.event(event, &self.phrases),
                        None => break match (&mut s.link.done).await {
                            Ok(Err(why)) => why.sentence(maker),
                            _ => Failure::Closed.sentence(maker),
                        },
                    },
                    Some(text) = self.typed.recv() => s.typed(text),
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
        } else if !self.runs.is_empty() || self.owes.is_some_and(|at| at.elapsed() < THINKS) {
            "working"
        } else if self.hears {
            "listening"
        } else {
            "ready"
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
        self.aside = None;
        self.speaker.cut();
        self.speaker.hold(false);
    }

    fn event(&mut self, event: Event, phrases: &Phrases) {
        self.spoke = None;
        match event {
            Event::Ready => {
                record("ready");
                if !std::mem::replace(&mut self.known, true) {
                    self.recall("The talk before this one, to know and not to answer:");
                }
                self.ready = true;
                let early = std::mem::take(&mut self.early);
                if std::mem::take(&mut self.anew) && early.is_empty() {
                    if self.owes.is_some() {
                        self.owes = Some(Instant::now());
                        self.show(None, 0, GO_ON.into(), false);
                    } else {
                        let how = if self.hears { "Say" } else { "Type" };
                        self.note = format!("Connected again. {how} the last thing once more.");
                    }
                }
                for text in early {
                    self.typed(text);
                }
                self.active = Instant::now();
            }
            Event::Audio(pcm) => {
                let now = Instant::now();
                let loud = pcm.iter().any(|s| s.unsigned_abs() > 200);
                if loud {
                    if !self.keeps_back() {
                        self.owes = None;
                    }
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
                if self.keeps_back() {
                    if loud || self.aside.is_some() {
                        self.aside().pcm.extend(pcm);
                    }
                    return;
                }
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
                (self.words)(false, &words);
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
                (self.words)(true, &words);
                self.active = Instant::now();
                self.utterance.clear();
                self.remember(false, &words);
                if self.keeps_back() {
                    self.aside().words.push_str(&words);
                    return;
                }
                self.owes = None;
                self.reply_shown(&words);
            }
            Event::Call(call) => {
                self.aside = None;
                self.talks = false;
                self.said.clear();
                self.call(call);
            }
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
                self.queue.clear();
                self.told = Default::default();
                self.anew = true;
                self.dropped = self.pictures;
                for run in &mut self.runs {
                    run.asker = Asker::News(None);
                }
                self.recall(
                    "The connection was lost. The talk before that, to know and not to answer:",
                );
            }
        }
    }

    /// Whether what the model says now may only be a remark on its next step.
    fn keeps_back(&self) -> bool {
        self.aside.is_some()
            || (self.acted && !self.talks && self.link.calls_tools && !self.unbroken)
    }

    fn aside(&mut self) -> &mut Aside {
        let now = Instant::now();
        let aside = self.aside.get_or_insert_with(|| Aside {
            since: now,
            last: now,
            words: String::new(),
            pcm: Vec::new(),
        });
        aside.last = now;
        aside
    }

    /// No call followed: it was meant for the user.
    fn speak_up(&mut self) {
        let Some(aside) = self.aside.take() else {
            return;
        };
        self.talks = true;
        self.owes = None;
        if self.aloud && !aside.pcm.is_empty() {
            self.speaker.play(&aside.pcm, self.link.output_rate);
        }
        if !aside.words.is_empty() {
            self.reply_shown(&aside.words);
        }
    }

    fn reply_shown(&mut self, words: &str) {
        if self.replied.elapsed() >= PAUSE && !self.speaker.playing() {
            self.said.clear();
        }
        self.said.push_str(words);
        self.replied = Instant::now();
        self.unshown.get_or_insert(self.replied);
    }

    fn remember(&mut self, user: bool, words: &str) {
        let mut talk = self.talk.lock().unwrap();
        if talk.is_empty() || self.heard != user {
            self.heard = user;
            talk.push_str(if user { "\nUser: " } else { "\nYou: " });
        }
        talk.push_str(words);
        let extra = talk.chars().count().saturating_sub(TALK);
        if let Some((cut, _)) = talk.char_indices().nth(extra) {
            talk.drain(..cut);
        }
    }

    fn recall(&mut self, what: &str) {
        let talk = self.talk.lock().unwrap().trim().to_owned();
        if !talk.is_empty() {
            self.show(None, 0, format!("{what}\n{talk}"), true);
        }
    }

    /// What the user typed, with the screen as it is now. The daemon has already taken a "stop" and
    /// the answer to a question.
    fn typed(&mut self, text: String) {
        if !self.ready {
            return self.early.push(text);
        }
        record("typed");
        self.cut();
        self.said.clear();
        self.unshown = None;
        // A new line even after the user's own last words.
        self.heard = false;
        self.remember(true, &text);
        let now = Instant::now();
        (self.active, self.spoke, self.owes) = (now, Some(now), Some(now));
        (self.retries, self.acted) = (0, false);
        if self.screen {
            self.picture(Want::Typed(text), Duration::ZERO);
        } else {
            self.show(None, 0, text, false);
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

    fn answering(&self) -> bool {
        (self.runs.iter()).any(|run| matches!(run.asker, Asker::Call(_)))
    }

    fn call(&mut self, call: Call) {
        // Several made at once run one after another, as any model's do.
        if call.name != "stop" && self.answering() {
            return self.queue.push_back(call);
        }
        self.active = Instant::now();
        // After a look it goes on.
        self.owes = (call.name == "look").then(Instant::now);
        match call.name.as_str() {
            // Aimed on the picture before the one that is on its way.
            "do" if self.awaits && aimed(&call.args["steps"]) => {
                self.reply(call, false, ONE_AT_A_TIME, true);
            }
            "do" => {
                record("tool_do");
                let Some(steps) = call.args["steps"].as_array() else {
                    return self.answer(call, false, "do needs steps");
                };
                if steps.len() > self.most_steps {
                    let why = "One step per do: call do again for the next.";
                    return self.answer(call, false, why);
                }
                let at: Vec<[Value; 2]> = (steps.iter())
                    .filter(|s| s["op"] == "click" && s.get("at").is_some())
                    .map(|s| [s["at"]["x"].clone(), s["at"]["y"].clone()])
                    .collect();
                if !at.is_empty() {
                    let again = |(before, _): &(Vec<_>, u64)| at.iter().any(|p| before.contains(p));
                    if self.clicked.as_ref().is_some_and(again) {
                        let why = "That click was already made. Look at the new picture first.";
                        return self.answer(call, false, why);
                    }
                    self.clicked = Some((at, u64::MAX));
                }
                let work = Work::Tool(call.name.clone(), call.args.clone());
                self.start(Asker::Call(call), work, PATIENCE);
            }
            "script" | "elements" | "read_text" | "memory" => {
                record("tool_other");
                let work = Work::Tool(call.name.clone(), call.args.clone());
                self.start(Asker::Call(call), work, PATIENCE);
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
            text,
            shows,
        });
    }

    fn news(&mut self, text: String, speak: bool, delegation: Option<String>) {
        if self.link.takes_news {
            let _ = self.link.commands.send(Command::News {
                text,
                speak,
                delegation,
            });
        } else if speak {
            self.unsaid = text;
        }
    }

    fn start(&mut self, asker: Asker, work: Work, patience: Duration) {
        self.next += 1;
        self.acted = true;
        let id = self.next;
        // What only reads changes nothing on the screen.
        let act = matches!(&work, Work::Tool(name, _) if name == "do" || name == "script");
        // A script works on files; if it did more, the model can look.
        let show =
            self.screen && self.link.stills && matches!(&work, Work::Tool(name, _) if name == "do");
        if show {
            // The model went on without the picture of its last step. That one, sent late, would be
            // answered with the same step again.
            self.dropped = self.pictures;
        }
        self.runs.push(Run {
            id,
            asker,
            patience: Instant::now() + patience,
            act,
            show,
        });
        let (daemon, notes, seen) = (self.daemon.clone(), self.notes.clone(), self.seen);
        self.jobs.spawn(async move {
            let mut lines = Vec::new();
            let on = |event: &TaskEvent| match event {
                TaskEvent::Approve { .. } => {
                    let _ = notes.send(Note::Waiting(id));
                }
                TaskEvent::Call { .. } => {
                    let _ = notes.send(Note::Runs);
                }
                TaskEvent::Result { text, .. } => lines.push(text.clone()),
                _ => {}
            };
            let act = matches!(work, Work::Tool(..));
            let ended = match work {
                Work::Tool(name, args) => {
                    highdive_core::tool_at(&daemon, name, args, seen, on).await
                }
                Work::Task(request) => highdive_core::task_at(&daemon, &request, on).await,
            };
            let how = |ok| if ok { "Finished" } else { "Not done" };
            let (ok, text, how) = match ended {
                // An act's own step results say what happened. The end of a failed one also says why
                // it stopped and what did not run.
                Ok(end) if act && end.success && !lines.is_empty() => {
                    (true, lines.join("\n"), how(true))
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
            Note::Runs => self.waiting = false,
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
        self.owes = Some(Instant::now());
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
                if run.show {
                    let (late, rest): (VecDeque<Call>, _) = (std::mem::take(&mut self.queue)
                        .into_iter())
                    .partition(|call| call.name == "do");
                    self.queue = rest;
                    for call in late {
                        self.reply(call, false, ONE_AT_A_TIME, true);
                    }
                }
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
            self.awaits = true;
            self.picture(Want::After { report, ok }, PAINTED);
        }
    }

    fn pictured(&mut self, picture: Option<Seen>, want: Want, ticket: u64) {
        let apps = (picture.as_ref()).map_or_else(String::new, |(_, _, apps, _)| apps.clone());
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
            Want::Typed(text) => {
                // Without them the first click on an icon is a guess from its drawing.
                // A request of the user's names them all.
                self.told = Default::default();
                let controls = self.name_news(picture.as_ref());
                let text = if controls.is_empty() {
                    format!("{text}{apps}")
                } else {
                    format!("{text}\n\n[Added by Highdive, not the user's words]{apps}{controls}")
                };
                self.show(picture, ticket, text, false)
            }
            Want::Silent => {
                if picture.is_some() {
                    self.show(picture, ticket, apps.trim().into(), true);
                }
            }
            Want::After { report, ok } => {
                self.awaits = false;
                if ticket <= self.dropped {
                    // Nothing to see, so the result need not wait for it any longer.
                    return self.show(None, ticket, String::new(), true);
                }
                let words = match (&picture, ok) {
                    (None, _) => "No picture of the screen could be taken.",
                    (_, true) => {
                        "The screen after that step. Check on it that it worked. If something of the request is left, do the next step now, without a word."
                    }
                    (_, false) => "The screen now, after that step failed.",
                };
                // In a window the step opened it would else aim by eye.
                let controls = self.name_news(picture.as_ref());
                self.show(
                    picture,
                    ticket,
                    format!("{report}{words}{apps}{controls}"),
                    false,
                );
            }
        }
    }

    /// The names of the picture's controls that are new to the model, as a line of their own.
    fn name_news(&mut self, picture: Option<&Seen>) -> String {
        let Some((.., controls)) = picture else {
            return String::new();
        };
        let news = new_names(&mut self.told, controls.clone());
        news.strip_prefix(' ')
            .map_or_else(String::new, |news| format!("\n{news}"))
    }

    fn picture(&mut self, want: Want, after: Duration) {
        self.pictures += 1;
        let ticket = self.pictures;
        let (daemon, notes) = (self.daemon.clone(), self.notes.clone());
        let fresh = !after.is_zero() || self.acted_at.is_some_and(|at| at.elapsed() < FRAME);
        let line = self.link.line.clone();
        let frame = self.fixed_frame;
        self.jobs.spawn(async move {
            sleep(after).await;
            let mut picture = highdive_core::picture_at(&daemon, fresh)
                .await
                .ok()
                .flatten();
            // A model whose video may not change resolution gets every picture at its one size,
            // however small it already is, so that no frame ever differs from the last.
            if let Some(frame) = frame {
                if let Some((number, jpeg, apps, controls)) = picture {
                    let smaller = tokio::task::spawn_blocking(move || {
                        highdive_desktop::capture::fixed_jpeg(&jpeg, frame).unwrap_or(jpeg)
                    });
                    picture = smaller
                        .await
                        .ok()
                        .map(|jpeg| (number, jpeg, apps, controls));
                }
            } else {
                let room = line.room.load(Ordering::Relaxed);
                let (most, side) = match want {
                    Want::Video => (room, VIDEO_SIDE),
                    Want::Silent => (room, SHARP_SIDE),
                    _ => ((room * 3).max(SHARP_LEAST), SHARP_SIDE),
                };
                if room > 0
                    && let Some((number, jpeg, apps, controls)) =
                        picture.take_if(|(_, jpeg, ..)| jpeg.len() > most)
                {
                    // Not on the thread that carries the voice.
                    let smaller = tokio::task::spawn_blocking(move || {
                        highdive_desktop::capture::fit_jpeg(&jpeg, most, side).unwrap_or(jpeg)
                    });
                    picture = smaller
                        .await
                        .ok()
                        .map(|jpeg| (number, jpeg, apps, controls));
                }
            }
            let _ = notes.send(Note::Picture(picture, want, ticket));
        });
    }

    /// One frame of video.
    fn video(&mut self, picture: Option<Seen>, ticket: u64) -> bool {
        let Some((number, jpeg, ..)) = picture else {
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
        let jpeg = picture.map(|(number, jpeg, ..)| {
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
        for call in std::mem::take(&mut self.queue) {
            self.answer(call, false, "Stopped before it ran.");
        }
        let daemon = self.daemon.clone();
        self.jobs.spawn(async move {
            let _ = highdive_core::halt_at(&daemon, false).await;
        });
    }

    fn tick(&mut self, ticks: u64) -> Option<String> {
        let now = Instant::now();
        if self.speaker.lost() {
            return Some("The speaker is gone, so the talk ended.".into());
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
        if (self.aside.as_ref()).is_some_and(|a| now - a.last >= NO_CALL || now - a.since >= REMARK)
        {
            self.speak_up();
        }
        let late: Vec<u64> = (self.runs.iter())
            .filter(|r| matches!(r.asker, Asker::Call(_)) && !r.show && now >= r.patience)
            .map(|r| r.id)
            .collect();
        for id in late {
            self.defer(
                id,
                "Still running, not done yet. The result follows.",
                false,
            );
        }
        if !self.answering()
            && let Some(call) = self.queue.pop_front()
        {
            self.call(call);
        }
        // Typed requests bring their own picture.
        if self.ready
            && self.hears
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
        if !self.hears {
            return (now - self.active >= TYPED_SILENCE).then(String::new);
        }
        (now - self.active >= SILENCE).then(|| "The talk ended after two quiet minutes.".into())
    }
}

enum Work {
    /// A tool's name and arguments.
    Tool(String, Value),
    Task(String),
}
