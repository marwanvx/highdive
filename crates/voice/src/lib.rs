// The daemon runs this code, and must survive an error output that nothing reads any more.
#![cfg_attr(not(test), deny(clippy::print_stderr))]
mod archive;
mod confidence;
mod flux;
pub mod found;
mod keyterms;
pub mod live;
mod mic;
pub mod models;
mod record;
mod resample;
#[cfg(any(target_os = "linux", windows))]
pub mod speech;
pub mod transcribe;
pub mod whisper;
#[cfg(windows)]
mod windows;
use earshot::{Detector, FRAME_SIZE};
use highdive_core::recording::Recording;
#[cfg(test)]
mod injection;
#[cfg(test)]
mod replay;
mod turn;
use std::{
    collections::VecDeque,
    path::Path,
    sync::mpsc::{self, TrySendError},
    thread,
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Frame = [f32; FRAME_SIZE];
const PAUSE: usize = 21;
/// Weight of the newest frame in the smoothed voice probability.
const SMOOTHING: f32 = 0.4;
/// Smoothed probability at which speech starts. Earshot's own segmenter attacks at 0.6, but real speech
/// under noise sits near 0.5. It must hold for three frames, so that a single spike (measured up to 0.95
/// on white noise) opens no utterance.
const ATTACK: f32 = 0.5;
/// The raw (unsmoothed) probability that holds an utterance open: the 336 ms pause is tuned to it, and
/// smoothing lag must not split a mid-sentence pause.
const HOLD: f32 = 0.5;
const ATTACK_FRAMES: usize = 3;
/// Bounds sustained noise and a lost key release; what was heard by then is sent.
const MAX_UTTERANCE_FRAMES: usize = 18750; // 5 min of 16 ms frames
/// Frames a busy decoder may fall behind before audio is lost (60 s, about 4 MB).
const BACKLOG: usize = 3750;
/// The least speech an open microphone sends as a recording: a cough must not become a request.
const MIN_RECORDED: Duration = Duration::from_millis(250);
/// Audio kept from before the onset, so a soft first word survives: about 500 ms.
const PRE_ROLL: usize = 31;
/// A local engine gets a long utterance in parts, cut at a pause after the first length or
/// anywhere at the second: whisper.rs refuses more than a minute.
const SEGMENT: usize = 2812; // 45 s
const SEGMENT_MAX: usize = 3437; // 55 s
/// A local model gives no text while someone speaks, so a short utterance such as "stop" is also
/// decoded this many quiet frames into its first pause, and that text is used if no voice follows.
const EARLY: usize = 12; // 192 ms
/// Utterances with less voice than this are short: decoding one twice costs little.
const SHORT: Duration = Duration::from_millis(1500);
/// What an old setting for the engine Highdive dropped says.
pub const RETIRED: &str = "Highdive no longer uses Moonshine. Choose a speech model again in Settings → Voice and microphone";

#[derive(Debug, PartialEq)]
pub enum Event {
    Onset,
    EndOfSpeech,
}

pub struct Gate {
    detector: Detector,
    remaining: usize,
    smooth: f32,
    attack: usize,
    /// Quiet frames that end an utterance.
    hang: usize,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            detector: Detector::default(),
            remaining: 0,
            smooth: 0.,
            attack: 0,
            hang: PAUSE,
        }
    }
}

impl Gate {
    /// For a caller that ends utterances itself: `remaining == hang` then says this frame is voice.
    fn open_ended() -> Self {
        Self {
            hang: usize::MAX,
            ..Self::default()
        }
    }

    pub fn push(&mut self, frame: Frame) -> Option<Event> {
        let score = self.detector.predict(frame).as_f32();
        self.smooth = SMOOTHING * score + (1. - SMOOTHING) * self.smooth;
        self.advance(self.smooth >= ATTACK, score >= HOLD)
    }

    fn advance(&mut self, attack: bool, voice: bool) -> Option<Event> {
        if self.remaining > 0 {
            if voice {
                self.remaining = self.hang;
                return None;
            }
            self.remaining -= 1;
            return (self.remaining == 0).then_some(Event::EndOfSpeech);
        }
        if attack {
            self.attack += 1;
            if self.attack >= ATTACK_FRAMES {
                self.attack = 0;
                self.remaining = self.hang;
                return Some(Event::Onset);
            }
        } else {
            self.attack = 0;
        }
        None
    }
}

/// What the listener tells the recognizer. The microphone is wanted while either is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// Talk key down (true) or up: the hold is one utterance, sent on release.
    Key(bool),
    /// Microphone button: while on, turn detection decides where each request ends.
    Open(bool),
    /// The key session is gone, so a held utterance has no release and is dropped.
    Lost,
}

/// Immediate capture feedback, ordered with physical talk-key edges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalkFeedback {
    Push(bool),
    Level(u8),
    TimedOut {
        through: Instant,
    },
    /// An utterance is over: a fixed word for why, and how long it was.
    Ended {
        why: &'static str,
        ms: u64,
    },
}

impl TalkFeedback {
    fn ended(why: &'static str, frames: usize) -> Self {
        let ms = frames as u64 * FRAME_TIME.as_millis() as u64;
        Self::Ended { why, ms }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechError {
    Consent,
    Key,
    Keyring,
    MissingKey,
    Network,
    Timeout,
    /// This and the two below are told apart on Windows.
    NoMicrophone,
    /// Windows' privacy settings refuse desktop apps the microphone.
    MicrophoneBlocked,
    /// The microphone could not be opened, or stopped sending sound.
    Microphone,
    NoWords,
    /// A library a local engine needs is not on this computer. Windows only.
    Runtime,
    /// An engine cannot be given the path of its files. Windows only.
    ModelPath,
    Decoder,
}

impl std::fmt::Display for SpeechError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Consent => "Speech settings changed. Restart the microphone.",
            Self::Key => "Deepgram rejected the key. Check Settings → Voice and microphone.",
            Self::MissingKey => "Save a Deepgram key in Settings → Voice and microphone.",
            Self::Keyring => {
                "Highdive could not read your Deepgram key: the system keyring is locked or not running. Unlock it, then try again."
            }
            Self::Network => "Deepgram connection failed. Check your network.",
            Self::Timeout => "Deepgram timed out. Try again.",
            Self::NoMicrophone => {
                "No microphone found. Connect one, or choose it in Windows Settings → System → Sound."
            }
            Self::MicrophoneBlocked => {
                "Windows is blocking the microphone. Turn it on in Settings → Privacy & security → Microphone, including access for desktop apps."
            }
            Self::Microphone => {
                "The microphone stopped working. Check it in Windows Settings → System → Sound."
            }
            Self::NoWords => "I didn't hear any words.",
            Self::Runtime => {
                "A speech library file is missing. Install the Microsoft Visual C++ Redistributable, or download the speech engine again in Settings → Voice and microphone."
            }
            Self::ModelPath => {
                "The speech engine cannot open a file with these characters in its name or folder. Rename it, or choose another engine in Settings → Voice and microphone."
            }
            Self::Decoder => "Speech recognition failed. Check Settings → Voice and microphone.",
        })
    }
}
impl std::error::Error for SpeechError {}

pub struct Final {
    pub error: Option<SpeechError>,
    /// Producer clock at the last voiced frame, before the pause and decoder backlog.
    pub speech_end: Instant,
    /// Empty when `incomplete`: partials are discarded, never shown or routed.
    pub text: String,
    /// What was said, instead of `text`, when the model is to hear it itself.
    pub recording: Option<Recording>,
    /// Audio was lost or the key session ended during a hold.
    /// The caller asks for a repeat rather than acting on a possibly truncated command.
    pub incomplete: bool,
    pub talk_timed_out: bool,
    /// False: the caller shows what was heard and waits for a repeat (see `confidence`).
    pub confident: bool,
    /// Wall time from the last frame delivered to the recognizer through final decode.
    pub latency: Duration,
}

enum Mode<'a> {
    #[cfg(test)]
    Live,
    Microphone(&'a mut dyn FnMut(TalkFeedback)),
    Offline,
    Paced(Instant),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The talk key went down; its audio, if any, follows.
    Press,
    Audio,
    /// The utterance is over. Carries no audio.
    End,
    /// The microphone has long been closed: a loaded model can be freed.
    Idle,
}

struct Packet {
    kind: Kind,
    speech_end: Instant,
    frame: Frame,
    /// Which utterance this is, for the decoder's hints back to the producer.
    turn: u64,
    /// Frames since speech.
    quiet: usize,
    /// Audio was lost, or this is the cancellation marker of a hold.
    gap: bool,
    talk_timed_out: bool,
    voiced: bool,
}

impl Packet {
    fn marker(kind: Kind, speech_end: Instant, turn: u64) -> Self {
        Self {
            kind,
            speech_end,
            frame: [0.; FRAME_SIZE],
            turn,
            quiet: 0,
            gap: false,
            talk_timed_out: false,
            voiced: false,
        }
    }
}

#[derive(Clone)]
// Frames dominate the stream; boxing them would allocate on the audio thread.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Input {
    Frame(Frame),
    Gap,
    /// Talk key down (true) or up.
    Key(bool),
    /// Open microphone on or off.
    Open(bool),
    Cancel,
    /// The microphone has been closed for a long while.
    Idle,
}

/// How the producer ends utterances. `open` is the microphone's state at the start.
#[derive(Clone, Default)]
struct Turns {
    open: bool,
    /// The engine says when an open turn is over; the local pause is only a fallback.
    engine_ends: bool,
    hints: turn::Hints,
}

/// One utterance in progress.
#[derive(Default)]
struct Turn {
    frames: usize,
    voiced: usize,
    quiet: usize,
    longest_pause: usize,
    /// Frames for which the engine has said that this turn is over.
    ended: usize,
}

fn produce(
    inputs: impl Iterator<Item = Result<Input>>,
    mut due: Option<Instant>,
    turns: Turns,
    mut feedback: Option<&mut dyn FnMut(TalkFeedback)>,
    mut send: impl FnMut(Packet) -> Result<()>,
) -> Result<()> {
    let mut gate = Gate::open_ended();
    let mut history = VecDeque::new();
    let mut speech_end = Instant::now();
    // Nothing is heard unless the key is down or the microphone is on.
    let mut held = false;
    let mut open = turns.open;
    let mut discard_hold = false;
    let mut talking: Option<Turn> = None;
    let mut number = 0u64;
    let mut gap = false;
    let mut meter = mic::Meter::default();
    let mut last_level = Instant::now();
    let tell = |feedback: &mut Option<&mut dyn FnMut(TalkFeedback)>, event| {
        if let Some(feedback) = feedback {
            feedback(event);
        }
    };
    for input in inputs {
        let frame = match input? {
            Input::Frame(frame) => frame,
            Input::Gap => {
                meter = mic::Meter::default();
                // Idle gaps only cost onset history; a spoiled utterance is marked.
                if talking.is_some() {
                    gap = true;
                } else {
                    history.clear();
                }
                continue;
            }
            Input::Idle => {
                send(Packet::marker(Kind::Idle, speech_end, number))?;
                continue;
            }
            Input::Cancel => {
                if held {
                    held = false;
                    tell(
                        &mut feedback,
                        TalkFeedback::TimedOut {
                            through: Instant::now(),
                        },
                    );
                    if let Some(said) = &talking {
                        tell(&mut feedback, TalkFeedback::ended("key_lost", said.frames));
                    }
                    send(Packet {
                        gap: true,
                        talk_timed_out: true,
                        ..Packet::marker(Kind::End, speech_end, number)
                    })?;
                    talking = None;
                    gate = Gate::open_ended();
                    history.clear();
                }
                continue;
            }
            Input::Open(on) => {
                if on == open {
                    continue;
                }
                open = on;
                if held {
                    continue;
                }
                // Turning the microphone off sends what was being said.
                if let Some(said) = talking.take() {
                    tell(&mut feedback, TalkFeedback::ended("mic_off", said.frames));
                    tell(&mut feedback, TalkFeedback::Push(false));
                    send(Packet {
                        gap: std::mem::take(&mut gap),
                        ..Packet::marker(Kind::End, due.unwrap_or_else(Instant::now), number)
                    })?;
                }
                gate = Gate::open_ended();
                meter = mic::Meter::default();
                history.clear();
                gap = false;
                continue;
            }
            Input::Key(down) => {
                if down == held {
                    continue;
                }
                held = down;
                meter = mic::Meter::default();
                if down || !discard_hold {
                    tell(&mut feedback, TalkFeedback::Push(down));
                }
                if down {
                    discard_hold = false;
                    // A sentence already under way with the microphone on becomes the held one.
                    if talking.is_none() {
                        gate = Gate::open_ended();
                        history.clear();
                        gap = false;
                        number += 1;
                    }
                    send(Packet::marker(Kind::Press, speech_end, number))?;
                } else {
                    if !discard_hold {
                        if let Some(said) = talking.take() {
                            tell(&mut feedback, TalkFeedback::ended("released", said.frames));
                        }
                        // Release ends the utterance now instead of after a pause.
                        send(Packet {
                            gap: std::mem::take(&mut gap),
                            ..Packet::marker(Kind::End, due.unwrap_or_else(Instant::now), number)
                        })?;
                    }
                    discard_hold = false;
                    gate = Gate::open_ended();
                    history.clear();
                }
                continue;
            }
        };
        if let Some(time) = &mut due {
            *time += Duration::from_secs_f64(FRAME_SIZE as f64 / 16000.);
            thread::sleep(time.saturating_duration_since(Instant::now()));
        }
        let listening = if held { !discard_hold } else { open };
        if !listening {
            continue;
        }
        if let Some(feedback) = &mut feedback {
            let percent = meter.update(&frame);
            if last_level.elapsed().as_millis() >= 65 {
                feedback(TalkFeedback::Level(percent));
                last_level = Instant::now();
            }
        }
        let event = gate.push(frame);
        let voiced = gate.remaining == gate.hang;
        if voiced {
            speech_end = due.unwrap_or_else(Instant::now);
        }
        history.push_back(frame);
        if history.len() > PRE_ROLL {
            history.pop_front();
        }
        if let Some(said) = &mut talking {
            if voiced {
                // What the decoder thought of the words before this pause no longer holds.
                if said.quiet > 4 {
                    said.longest_pause = said.longest_pause.max(said.quiet);
                    turns.hints.set(number, turn::Tail::Unknown, false);
                }
                said.quiet = 0;
                said.voiced += 1;
            } else {
                said.quiet += 1;
            }
            said.frames += 1;
            send(Packet {
                quiet: said.quiet,
                gap: std::mem::take(&mut gap),
                voiced,
                frame,
                ..Packet::marker(Kind::Audio, speech_end, number)
            })?;
            let capped = said.frames >= MAX_UTTERANCE_FRAMES;
            let paused = !held && {
                let (tail, ended) = turns.hints.get(number);
                let waited =
                    said.quiet >= turn::pause_frames(said.voiced, said.longest_pause, tail);
                if turns.engine_ends {
                    // An engine that hears no more words is right over a gate that hears noise.
                    said.ended = if ended { said.ended + 1 } else { 0 };
                    (ended && waited)
                        || said.ended >= turn::UNFINISHED
                        || said.quiet >= turn::ENGINE_SILENT
                } else {
                    waited
                }
            };
            if capped || paused {
                let why = match (capped, turns.engine_ends) {
                    (true, _) => "time_limit",
                    (false, true) => "engine",
                    (false, false) => "pause",
                };
                tell(&mut feedback, TalkFeedback::ended(why, said.frames));
                tell(&mut feedback, TalkFeedback::Push(false));
                send(Packet {
                    gap: std::mem::take(&mut gap),
                    ..Packet::marker(Kind::End, speech_end, number)
                })?;
                talking = None;
                gate = Gate::open_ended();
                // The rest of an overlong hold is not a new command.
                discard_hold = capped && held;
                if capped {
                    history.clear();
                }
            }
        } else if event == Some(Event::Onset) {
            if !held {
                number += 1;
                // Bind commands to the capture boundary even if decoding is backlogged.
                tell(&mut feedback, TalkFeedback::Push(true));
            }
            let onset = history.len() - 1;
            talking = Some(Turn {
                frames: history.len(),
                voiced: ATTACK_FRAMES,
                ..Turn::default()
            });
            for (index, frame) in history.drain(..).enumerate() {
                send(Packet {
                    gap: std::mem::take(&mut gap),
                    voiced: index + ATTACK_FRAMES > onset,
                    frame,
                    ..Packet::marker(Kind::Audio, speech_end, number)
                })?;
            }
        }
    }
    Ok(())
}

fn pipeline(
    inputs: impl Iterator<Item = Result<Input>>,
    mode: Mode<'_>,
    turns: Turns,
    decode: impl FnOnce(mpsc::Receiver<Option<Packet>>) -> Result<()> + Send,
) -> Result<()> {
    // None flushes EOF. Disconnect alone must never publish a truncated command.
    // Speech goes on while the keyring, the connection or the previous final is pending.
    let (tx, rx) = mpsc::sync_channel(BACKLOG);
    thread::scope(|scope| {
        let worker = scope.spawn(move || decode(rx).map_err(|e| e.to_string()));
        let overflowed = std::cell::Cell::new(false);
        let paced = !matches!(mode, Mode::Offline);
        let send = |item| deliver(&tx, paced, &overflowed, item);
        let inputs = inputs.take_while(|_| !worker.is_finished());
        let due = match mode {
            Mode::Paced(start) => Some(start),
            _ => None,
        };
        let feedback = match mode {
            Mode::Microphone(feedback) => Some(feedback),
            _ => None,
        };
        let input = produce(inputs, due, turns, feedback, |packet| send(Some(packet)))
            .and_then(|_| send(None));
        drop(tx);
        worker.join().map_err(|_| "voice decoder panicked")??;
        input
    })
}

/// A full queue loses frames: never block the microphone, tell the decoder instead. The end of an
/// utterance and EOF are never dropped (the decoder would run two utterances together), so they wait.
fn deliver(
    tx: &mpsc::SyncSender<Option<Packet>>,
    live: bool,
    overflowed: &std::cell::Cell<bool>,
    mut item: Option<Packet>,
) -> Result<()> {
    let marker = item.as_ref().is_none_or(|p| p.kind != Kind::Audio);
    if let Some(packet) = &mut item {
        packet.gap |= overflowed.replace(false);
    }
    if live && !marker {
        return match tx.try_send(item) {
            Err(TrySendError::Full(_)) => {
                overflowed.set(true);
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => Err("voice decoder stopped".into()),
            Ok(()) => Ok(()),
        };
    }
    tx.send(item).map_err(|_| "voice decoder stopped".into())
}

trait Engine: Send {
    /// Sends audio off this computer, so only a live microphone may feed it.
    fn cloud(&self) -> bool {
        false
    }
    /// Says itself when an open-microphone turn is over (`Utterance::ended`).
    fn ends_turns(&self) -> bool {
        false
    }
    /// Whether the utterances that begin from now are held on the talk key.
    fn hold(&mut self, _held: bool) {}
    /// Free what can be loaded again at the next utterance.
    fn release(&mut self) {}
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>>;
}

trait Utterance {
    fn feed(&mut self, audio: &[f32]) -> Result<()>;
    /// The text of what was fed so far, or nothing when there is none yet. A local engine decodes
    /// it all for this, so it is asked once, in the first pause of a short utterance.
    fn update(&mut self) -> Result<String>;
    fn finish(self: Box<Self>) -> Result<String>;
    /// The talk key went down during this utterance.
    fn hold(&mut self) {}
    /// The audio itself, from an engine that does not turn it into text. Asked once, at the end.
    fn recording(&mut self) -> Option<Recording> {
        None
    }
    /// The engine heard the turn end (`Engine::ends_turns`): how its words end. None again if
    /// the speaker went on.
    fn ended(&self) -> Option<turn::Tail> {
        None
    }
}

/// An engine that decodes a whole utterance at once.
trait Decode {
    fn decode(&mut self, samples: &[f32]) -> Result<String>;
}

struct Buffered<'a, D> {
    engine: &'a mut D,
    samples: Vec<f32>,
}

impl<'a, D> Buffered<'a, D> {
    fn new(engine: &'a mut D) -> Self {
        Self {
            engine,
            samples: Vec::new(),
        }
    }
}

impl<D: Decode> Utterance for Buffered<'_, D> {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        self.samples.extend_from_slice(audio);
        Ok(())
    }
    fn update(&mut self) -> Result<String> {
        self.engine.decode(&self.samples)
    }
    fn finish(self: Box<Self>) -> Result<String> {
        self.engine.decode(&self.samples)
    }
}

fn join(mut text: String, more: &str) -> String {
    if !text.is_empty() && !more.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
    text
}

/// Words spoken after an unfinished turn join it, except a control such as stop: that is its own.
fn follow(earlier: String, more: &str) -> String {
    if highdive_core::commands::reflex(more).is_some() {
        more.to_owned()
    } else {
        join(earlier, more)
    }
}

/// Keep what an engine returned; a failure is said once and marks the utterance lost.
fn lost<T>(result: Result<T>, error: &mut Option<SpeechError>) -> Option<T> {
    result
        .map_err(|e| {
            *error = Some(
                e.downcast_ref::<SpeechError>()
                    .copied()
                    .unwrap_or(SpeechError::Decoder),
            );
        })
        .ok()
}

fn feed(
    stream: &mut Option<Box<dyn Utterance + '_>>,
    frame: &Frame,
    error: &mut Option<SpeechError>,
) {
    if error.is_none()
        && let Some(s) = stream
    {
        lost(s.feed(frame), error);
    }
}

const FRAME_TIME: Duration = Duration::from_millis(16);

type Partial = Box<dyn FnMut(&str, Instant) + Send>;

pub struct Recognizer {
    engine: Box<dyn Engine>,
    partial: Option<Partial>,
    hints: turn::Hints,
}

impl Recognizer {
    /// The local model the settings name: `model` is `voice_model`.
    pub fn local(model: &str, whisper: &str, gguf: &str, language: &str) -> Result<Self> {
        match model {
            "whisper" => Self::whisper(whisper, language),
            "gguf" => Self::gguf(Path::new(gguf), language),
            "" => Err(
                "choose a speech model in Settings → Voice and microphone before starting the microphone".into(),
            ),
            _ => Err(RETIRED.into()),
        }
    }

    /// A `.gguf` model through transcribe.cpp, loaded now.
    pub fn gguf(model: &Path, language: &str) -> Result<Self> {
        Ok(Self::around(Box::new(transcribe::Gguf::load(
            model, language,
        )?)))
    }

    /// Whisper with the user's `whisper_model`: a size setup downloads or the path of their own file.
    pub fn whisper(model: &str, language: &str) -> Result<Self> {
        Ok(Self::around(Box::new(whisper::Whisper::load(
            model, language,
        )?)))
    }

    fn around(engine: Box<dyn Engine>) -> Self {
        Self {
            engine,
            partial: None,
            hints: Default::default(),
        }
    }

    /// Keeps each utterance as a recording for a model that hears: no words, so no partials.
    pub fn recording() -> Self {
        Self::around(Box::new(record::Recorder))
    }

    /// Hear the text of an utterance before it ends, with the time its last voiced frame was heard.
    /// For controls that must not wait for the final (stop). The text can be wrong or empty.
    pub fn on_partial(&mut self, f: impl FnMut(&str, Instant) + Send + 'static) {
        self.partial = Some(Box::new(f));
    }

    /// `open`: the microphone starts on. A live session starts off and follows its controls.
    fn run(
        &mut self,
        inputs: impl Iterator<Item = Result<Input>>,
        mode: Mode<'_>,
        open: bool,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        if self.engine.cloud() && !matches!(mode, Mode::Microphone(_)) {
            return Err("cloud speech requires a live microphone".into());
        }
        let turns = Turns {
            open,
            engine_ends: self.engine.ends_turns(),
            hints: self.hints.clone(),
        };
        pipeline(inputs, mode, turns, |rx| self.decode(rx, emit))
    }

    fn decode(
        &mut self,
        rx: mpsc::Receiver<Option<Packet>>,
        mut emit: impl FnMut(Final) -> Result<()>,
    ) -> Result<()> {
        let (cloud, ends_turns) = (self.engine.cloud(), self.engine.ends_turns());
        // A turn whose words ask for more, with its voiced time and when to send it anyway. A
        // decoder that gives no text before the turn is over cannot make the producer wait.
        let mut waiting: Option<(Final, Duration, Instant)> = None;
        loop {
            let next = match &waiting {
                Some((_, _, until)) => {
                    match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some((last, ..)) = waiting.take() {
                                emit(last)?;
                            }
                            continue;
                        }
                        next => next.ok(),
                    }
                }
                None => rx.recv().ok(),
            };
            let mut first = match next {
                Some(Some(first)) => first,
                // The end of the input, and nothing more is coming.
                Some(None) => {
                    if let Some((last, ..)) = waiting.take() {
                        emit(last)?;
                    }
                    break;
                }
                // A producer that failed publishes nothing.
                None => break,
            };
            if first.kind == Kind::Idle {
                self.engine.release();
                continue;
            }
            // Local engines have nothing to open early, and a hold without speech has no text.
            if first.kind == Kind::End || (first.kind == Kind::Press && !cloud) {
                continue;
            }
            let mut held = first.kind == Kind::Press;
            self.engine.hold(held);
            let mut error = None;
            // An engine that fails spoils this utterance only: it ends as lost audio and listening goes on.
            let mut stream = lost(self.engine.begin(), &mut error);
            if held {
                // Connected while the user draws breath; no audio leaves before local speech detection.
                let opened = Instant::now();
                first = match rx.recv() {
                    Ok(Some(p)) if p.kind == Kind::Audio => p,
                    Ok(Some(_)) => continue,
                    _ => return Ok(()),
                };
                // The server may hang up on a silent connection.
                if opened.elapsed() > Duration::from_secs(5) {
                    drop(stream);
                    error = None;
                    stream = lost(self.engine.begin(), &mut error);
                }
            }
            let mut speech_end = first.speech_end;
            let mut incomplete = first.gap;
            let mut timed_out = false;
            let mut voiced = FRAME_TIME * u32::from(first.voiced);
            feed(&mut stream, &first.frame, &mut error);
            let mut count = 1usize;
            // The text already decoded: the parts of a long utterance, and an unfinished turn.
            let mut earlier = String::new();
            let mut until = None;
            if let Some((last, spoken, deadline)) = waiting.take() {
                earlier = last.text;
                voiced += spoken;
                until = Some(deadline);
            }
            let carried = earlier.len();
            let mut eof = false;
            // A short utterance's text from its first pause, while no voice has followed.
            let mut early = None;
            loop {
                let packet = match rx.recv() {
                    Err(_) => return Ok(()),
                    Ok(None) if cloud => return Ok(()),
                    Ok(None) => {
                        eof = true;
                        break;
                    }
                    Ok(Some(packet)) => packet,
                };
                speech_end = packet.speech_end;
                voiced += FRAME_TIME * u32::from(packet.voiced);
                incomplete |= packet.gap;
                let quiet = packet.quiet;
                // A failed engine never says that the turn is over, and the user is still talking to it.
                if ends_turns && error.is_some() {
                    self.hints.set(packet.turn, turn::Tail::Unknown, true);
                }
                match packet.kind {
                    Kind::End => {
                        timed_out = packet.talk_timed_out;
                        break;
                    }
                    Kind::Press => {
                        held = true;
                        if let Some(stream) = &mut stream {
                            stream.hold();
                        }
                        continue;
                    }
                    Kind::Idle => continue,
                    Kind::Audio if incomplete || error.is_some() => continue,
                    Kind::Audio => {}
                }
                if packet.voiced && early.take().is_some() {
                    self.hints.set(packet.turn, turn::Tail::Unknown, false);
                }
                if !cloud && (count >= SEGMENT_MAX || (count >= SEGMENT && quiet >= 12)) {
                    if let Some(text) = stream.and_then(|s| lost(s.finish(), &mut error)) {
                        earlier = join(earlier, &text);
                    }
                    stream = lost(self.engine.begin(), &mut error);
                    count = 0;
                }
                feed(&mut stream, &packet.frame, &mut error);
                count += 1;
                if ends_turns && let Some(stream) = stream.as_ref().filter(|_| error.is_none()) {
                    let ended = stream.ended();
                    self.hints
                        .set(packet.turn, ended.unwrap_or_default(), ended.is_some());
                }
                // Flux updates only drain already-received text; a local model decodes for it.
                let due = if cloud {
                    count.is_multiple_of(16)
                } else {
                    quiet == EARLY && !held && voiced < SHORT && early.is_none()
                };
                if error.is_none() && due {
                    let heard = stream.as_mut().and_then(|s| lost(s.update(), &mut error));
                    if let Some(heard) = heard.filter(|t| !t.is_empty()) {
                        let text = if carried > 0 {
                            follow(earlier.clone(), &heard)
                        } else {
                            join(earlier.clone(), &heard)
                        };
                        if !ends_turns {
                            self.hints.set(packet.turn, turn::tail(&text), false);
                        }
                        if let Some(partial) = &mut self.partial {
                            partial(&text, speech_end);
                        }
                        if !cloud {
                            early = Some(heard);
                        }
                    }
                }
            }
            let start = Instant::now();
            let recording = stream
                .as_mut()
                .filter(|_| !incomplete && error.is_none() && (held || voiced >= MIN_RECORDED))
                .and_then(|s| s.recording());
            let mut text = if incomplete || error.is_some() {
                None
            } else if let Some(early) = early {
                Some(early)
            } else {
                stream.and_then(|s| lost(s.finish(), &mut error))
            };
            // Noise on an open microphone is nothing to report.
            if !held && error == Some(SpeechError::NoWords) {
                if earlier.is_empty() {
                    continue;
                }
                error = None;
                text = Some(String::new());
            }
            if incomplete || error.is_some() {
                // Nothing transcribed from a damaged utterance may leave this thread.
                emit(Final {
                    error,
                    speech_end,
                    text: String::new(),
                    recording: None,
                    incomplete: true,
                    talk_timed_out: timed_out,
                    confident: false,
                    latency: Duration::ZERO,
                })?;
                continue;
            }
            let added = text.as_deref().is_some_and(|t| !t.is_empty());
            let text = text
                .map(|t| {
                    if carried > 0 {
                        follow(earlier, &t)
                    } else {
                        join(earlier, &t)
                    }
                })
                .filter(|t| !t.is_empty());
            if text.is_some() || recording.is_some() {
                // There are no words to doubt in a recording.
                let confident = text
                    .as_deref()
                    .is_none_or(|t| confidence::plausible(t, voiced));
                let text = text.unwrap_or_default();
                let unfinished = !ends_turns
                    && !held
                    && !eof
                    && confident
                    && turn::tail(&text) == turn::Tail::Unfinished;
                // Noise that added no words does not move the deadline.
                let until = until
                    .filter(|_| !added)
                    .unwrap_or_else(|| speech_end + FRAME_TIME * turn::UNFINISHED as u32);
                let last = Final {
                    error: None,
                    speech_end,
                    confident,
                    text,
                    recording,
                    incomplete: false,
                    talk_timed_out: false,
                    latency: start.elapsed(),
                };
                if unfinished {
                    waiting = Some((last, voiced, until));
                } else {
                    emit(last)?;
                }
            }
        }
        Ok(())
    }

    /// Replay mono 16 kHz PCM16 through the live gate, flushing at EOF.
    pub fn transcribe(&mut self, path: &Path) -> Result<Vec<Final>> {
        let mut results = Vec::new();
        self.run(
            wav_frames(std::io::BufReader::new(std::fs::File::open(path)?))?,
            Mode::Offline,
            true,
            |result| {
                results.push(result);
                Ok(())
            },
        )?;
        Ok(results)
    }

    /// Pace WAV input on the microphone clock. Trailing silence keeps EOF
    /// from bypassing the gate on tightly trimmed clips.
    pub fn replay(
        &mut self,
        path: &Path,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        self.replay_from(std::io::BufReader::new(std::fs::File::open(path)?), emit)
    }

    pub fn replay_from(
        &mut self,
        wav: impl std::io::Read,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        let frames = wav_frames(wav)?;
        // Enough silence for the longest pause a turn waits out.
        self.run(
            frames.chain((0..=turn::UNFINISHED).map(|_| Ok(Input::Frame([0.; FRAME_SIZE])))),
            Mode::Paced(Instant::now()),
            true,
            emit,
        )
    }

    /// A short English sentence that comes with Highdive, through the loaded model: how long the
    /// answer takes. It runs twice, as the first run also reads the model from disk.
    pub fn try_clip(&mut self) -> Result<Duration> {
        let mut audio = Vec::new();
        for input in wav_frames(&include_bytes!("../tests/fixtures/en0.wav")[..])? {
            if let Input::Frame(frame) = input? {
                audio.extend(frame);
            }
        }
        let mut took = Duration::ZERO;
        for _ in 0..2 {
            let start = Instant::now();
            let mut stream = self.engine.begin()?;
            stream.feed(&audio)?;
            if stream.finish()?.is_empty() {
                return Err("this model heard nothing in a test sentence".into());
            }
            took = start.elapsed();
        }
        Ok(took)
    }
}

fn wav_frames(reader: impl std::io::Read) -> Result<impl Iterator<Item = Result<Input>>> {
    let wav = hound::WavReader::new(reader)?;
    validate_format(wav.spec())?;
    let mut samples = wav.into_samples::<i16>();
    Ok(std::iter::from_fn(move || {
        let mut frame = [0.; FRAME_SIZE];
        for (index, dst) in frame.iter_mut().enumerate() {
            match samples.next() {
                Some(Ok(sample)) => *dst = sample as f32 / 32768.,
                Some(Err(err)) => return Some(Err(err.into())),
                None if index == 0 => return None,
                None => break,
            }
        }
        Some(Ok(Input::Frame(frame)))
    }))
}

/// Run embedded fixtures through the production gate. Without a local decoder,
/// deliver the recorded final only when the gate actually emits an utterance.
pub fn replay_wav(
    wav: &[u8],
    engine: Option<&mut Recognizer>,
    recorded: &str,
    mut emit: impl FnMut(Final) + Send,
) -> Result<()> {
    let frames = wav_frames(wav)?;
    if let Some(engine) = engine {
        return engine.run(frames, Mode::Offline, true, |result| {
            emit(result);
            Ok(())
        });
    }
    let mut pending = None;
    let mut finish = |speech_end| {
        emit(Final {
            error: None,
            speech_end,
            text: recorded.into(),
            recording: None,
            incomplete: false,
            talk_timed_out: false,
            confident: true,
            latency: Duration::ZERO,
        })
    };
    let turns = Turns {
        open: true,
        ..Turns::default()
    };
    produce(frames, None, turns, None, |packet| {
        pending = Some(packet.speech_end);
        if packet.kind == Kind::End {
            finish(packet.speech_end);
            pending = None;
        }
        Ok(())
    })?;
    if let Some(end) = pending {
        finish(end);
    }
    Ok(())
}

fn validate_format(spec: hound::WavSpec) -> Result<()> {
    if spec.channels != 1
        || spec.sample_rate != 16000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err("expected mono 16 kHz PCM16 WAV".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Flaky {
        stage: &'static str,
        began: usize,
    }

    struct Heard {
        broken: bool,
        stage: &'static str,
    }

    impl Engine for Flaky {
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            self.began += 1;
            if self.stage == "begin" && self.began == 1 {
                return Err("begin failed".into());
            }
            Ok(Box::new(Heard {
                broken: self.began == 1,
                stage: self.stage,
            }))
        }
    }

    impl Utterance for Heard {
        fn feed(&mut self, _: &[f32]) -> Result<()> {
            if self.broken && self.stage == "feed" {
                return Err("feed failed".into());
            }
            Ok(())
        }
        fn update(&mut self) -> Result<String> {
            if self.broken && self.stage == "update" {
                return Err("update failed".into());
            }
            Ok(String::new())
        }
        fn finish(self: Box<Self>) -> Result<String> {
            if self.broken && self.stage == "finish" {
                return Err("finish failed".into());
            }
            Ok("scroll down".into())
        }
    }

    /// Counts its decodes, and says "stop" each time.
    struct Once(Arc<AtomicUsize>);

    impl Engine for Once {
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Ok(Box::new(Buffered::new(self)))
        }
    }

    impl Decode for Once {
        fn decode(&mut self, _: &[f32]) -> Result<String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok("stop".into())
        }
    }

    #[test]
    fn a_short_stop_is_decoded_once_and_ends_at_the_command_wait() {
        let decodes = Arc::new(AtomicUsize::new(0));
        let mut engine = Recognizer::around(Box::new(Once(decodes.clone())));
        let partials = Arc::new(AtomicUsize::new(0));
        let heard = partials.clone();
        engine.on_partial(move |text, _| {
            assert_eq!(text, "stop");
            heard.fetch_add(1, Ordering::SeqCst);
        });
        let silence = |_| Input::Frame([0.; FRAME_SIZE]);
        // Past the 400 ms of a command after the clip, but short of the 1.1 s of unknown words.
        let clip = &include_bytes!("../tests/fixtures/en0.wav")[..];
        let frames: Vec<_> = wav_frames(clip)
            .unwrap()
            .map(Result::unwrap)
            .chain((0..10).map(silence))
            .collect();
        let total = frames.len();
        let consumed = Arc::new(AtomicUsize::new(0));
        let count = consumed.clone();
        let mut ended_at = None;
        // Paced, so that the decoder's hint reaches the producer as it would from a microphone.
        engine
            .run(
                frames.into_iter().map(move |frame| {
                    count.fetch_add(1, Ordering::SeqCst);
                    Ok(frame)
                }),
                Mode::Paced(Instant::now()),
                true,
                |result| {
                    assert_eq!(result.text, "stop");
                    ended_at = Some(consumed.load(Ordering::SeqCst));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            decodes.load(Ordering::SeqCst),
            1,
            "the early text was not reused"
        );
        assert_eq!(partials.load(Ordering::SeqCst), 1);
        assert!(ended_at.unwrap() < total, "waited for the end of the input");
    }

    #[test]
    fn an_engine_error_loses_that_utterance_and_listening_goes_on() {
        let clip = &include_bytes!("../tests/fixtures/en0.wav")[..];
        for stage in ["begin", "feed", "update", "finish"] {
            let mut engine = Recognizer {
                engine: Box::new(Flaky { stage, began: 0 }),
                partial: None,
                hints: Default::default(),
            };
            let silence = (0..200).map(|_| Ok(Input::Frame([0.; FRAME_SIZE])));
            let frames = wav_frames(clip)
                .unwrap()
                .chain(silence)
                .chain(wav_frames(clip).unwrap());
            let mut heard = Vec::new();
            engine
                .run(frames, Mode::Offline, true, |result| {
                    heard.push((result.incomplete, result.text));
                    Ok(())
                })
                .unwrap_or_else(|e| panic!("{stage}: the error ended listening: {e}"));
            assert_eq!(
                heard,
                [(true, String::new()), (false, "scroll down".into())],
                "{stage}"
            );
        }
    }

    #[test]
    fn the_end_of_an_utterance_and_eof_survive_a_full_queue_but_frames_do_not() {
        let packet = |kind| Packet::marker(kind, Instant::now(), 1);
        let (tx, rx) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            rx.into_iter().collect::<Vec<_>>()
        });
        let overflowed = std::cell::Cell::new(false);
        let items = [Kind::Audio, Kind::Audio, Kind::End].map(|k| Some(packet(k)));
        for item in items.into_iter().chain([None]) {
            deliver(&tx, true, &overflowed, item).unwrap();
        }
        drop(tx);
        let got = reader.join().unwrap();
        // The second frame found the queue full and was lost; the marker that follows says so.
        assert_eq!(got.len(), 3);
        assert!(
            got[1]
                .as_ref()
                .is_some_and(|p| p.kind == Kind::End && p.gap)
        );
        assert!(got[2].is_none());
    }

    #[test]
    fn rejects_incompatible_audio() {
        let mono = hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        for bad in [
            hound::WavSpec {
                channels: 2,
                ..mono
            },
            hound::WavSpec {
                sample_rate: 44100,
                ..mono
            },
            hound::WavSpec {
                bits_per_sample: 8,
                ..mono
            },
            hound::WavSpec {
                sample_format: hound::SampleFormat::Float,
                ..mono
            },
        ] {
            assert!(validate_format(bad).is_err());
        }
    }

    #[test]
    fn short_pause_does_not_end_speech() {
        let mut gate = Gate::default();
        // An onset is confirmed by consecutive attack-level frames, not one.
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), Some(Event::Onset));
        for _ in 1..PAUSE {
            assert_eq!(gate.advance(false, false), None);
        }
        assert_eq!(gate.advance(false, true), None, "a raw voice frame holds");
        for _ in 1..PAUSE {
            assert_eq!(gate.advance(false, false), None);
        }
        assert_eq!(gate.advance(false, false), Some(Event::EndOfSpeech));
        assert_eq!(gate.advance(false, false), None);
    }

    #[test]
    fn isolated_noise_spikes_never_open_an_utterance() {
        // One loud frame is a click or a door, not speech: opening needs three consecutive
        // attack-level frames, and quiet resets the count. A spike alone is not attack-level.
        let mut gate = Gate::default();
        for _ in 0..5 {
            assert_eq!(gate.advance(false, true), None);
            assert_eq!(gate.advance(false, false), None);
        }
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), Some(Event::Onset));
    }
}
