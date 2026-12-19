mod confidence;
mod keyterms;
mod mic;
pub mod models;
mod moonshine;
#[cfg(target_os = "linux")]
pub mod speech;
mod whisper;
use earshot::{Detector, FRAME_SIZE};
use moonshine::Moonshine;
#[cfg(test)]
mod injection;
#[cfg(test)]
mod replay;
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
/// Smoothed probability at which speech starts. Earshot's own segmenter attacks at 0.6, but
/// real speech under noise sits near 0.5, so the attack threshold is the 0.5 the raw gate
/// always used, sustained over three frames: a single noisy spike (measured up to 0.95 on
/// white noise) no longer opens an utterance.
const ATTACK: f32 = 0.5;
/// The raw probability that holds an utterance open: exactly the old gate, because the
/// 336 ms pause is tuned to it and the smoothing lag must not split a mid-sentence pause.
const HOLD: f32 = 0.5;
/// Consecutive attack-level frames that confirm an onset.
const ATTACK_FRAMES: usize = 3;
/// Bound the effect of sustained noise or a lost push-to-talk release. Hands-free may finalize
/// at the cap; push-to-talk must not send a command without a release.
const MAX_UTTERANCE_FRAMES: usize = 1250; // 20 s of 16 ms frames

#[derive(Debug, PartialEq)]
pub enum Event {
    Onset,
    EndOfSpeech,
}

#[derive(Default)]
pub struct Gate {
    detector: Detector,
    remaining: usize,
    smooth: f32,
    attack: usize,
}

impl Gate {
    pub fn push(&mut self, frame: Frame) -> Option<Event> {
        let score = self.detector.predict(frame).as_f32();
        self.smooth = SMOOTHING * score + (1. - SMOOTHING) * self.smooth;
        // Opening an utterance needs sustained smoothed confidence, so a burst of noise that
        // does not sound like speech never starts one. Holding and ending stay on the raw
        // frame, exactly as before: the 336 ms pause is tuned to it.
        self.advance(self.smooth >= ATTACK, score >= HOLD)
    }

    fn advance(&mut self, attack: bool, voice: bool) -> Option<Event> {
        if self.remaining > 0 {
            if voice {
                self.remaining = PAUSE;
                return None;
            }
            self.remaining -= 1;
            return (self.remaining == 0).then_some(Event::EndOfSpeech);
        }
        // Idle: an onset is confirmed by consecutive attack-level frames.
        if attack {
            self.attack += 1;
            if self.attack >= ATTACK_FRAMES {
                self.attack = 0;
                self.remaining = PAUSE;
                return Some(Event::Onset);
            }
        } else {
            self.attack = 0;
        }
        None
    }
}

/// Immediate capture feedback, ordered with physical talk-key edges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalkFeedback {
    Push(bool),
    Level(u8),
    TimedOut { through: Instant },
}

pub struct Final {
    /// Producer clock at the last voiced frame, before the pause and decoder backlog.
    pub speech_end: Instant,
    /// Empty when `incomplete`: partials are discarded, never shown or routed.
    pub text: String,
    /// Audio was lost or a push-to-talk hold reached the cap before release.
    /// The caller asks for a repeat rather than acting on a possibly truncated command.
    pub incomplete: bool,
    /// The talk key was still held when the capture limit was reached.
    pub talk_timed_out: bool,
    /// False when the transcript cannot be trusted to act on (see `confidence`).
    /// The caller shows what was heard and waits for the user to repeat it.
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

struct Packet {
    speech_end: Instant,
    frame: Frame,
    quiet: usize,
    /// Audio was lost, or this is the cancellation marker for an overlong hold.
    gap: bool,
    talk_timed_out: bool,
    /// The gate heard speech in this frame.
    voiced: bool,
}

/// What the microphone, the talk key or a fixture delivers, in order.
#[derive(Clone)]
// Frames dominate the stream; boxing them would allocate on the audio thread.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Input {
    Frame(Frame),
    /// Audio was lost right here.
    Gap,
    /// Talk key down (true) or up. Hands-free ignores it.
    Key(bool),
}

fn produce(
    inputs: impl Iterator<Item = Result<Input>>,
    mut due: Option<Instant>,
    push_to_talk: bool,
    mut feedback: Option<&mut dyn FnMut(TalkFeedback)>,
    mut send: impl FnMut(Packet) -> Result<()>,
) -> Result<()> {
    let mut gate = Gate::default();
    let mut history = VecDeque::new();
    let mut speech_end = Instant::now();
    // Hands-free always listens. Push-to-talk hears only while the key is down,
    // so playback and background speech outside it never start anything.
    let mut held = !push_to_talk;
    let mut discard_hold = false;
    let mut talking = false;
    let mut gap = false;
    let mut spoken = 0usize;
    let mut meter = mic::Meter::default();
    let mut last_level = Instant::now();
    for input in inputs {
        let frame = match input? {
            Input::Frame(frame) => frame,
            Input::Gap => {
                meter = mic::Meter::default();
                let active = if push_to_talk {
                    talking
                } else {
                    gate.remaining > 0
                };
                // Idle gaps only cost onset history; a spoiled utterance is marked.
                if active {
                    gap = true;
                } else {
                    history.clear();
                }
                continue;
            }
            Input::Key(down) => {
                if push_to_talk && down != held {
                    held = down;
                    meter = mic::Meter::default();
                    if (down || !discard_hold)
                        && let Some(feedback) = &mut feedback
                    {
                        feedback(TalkFeedback::Push(down));
                    }
                    if down {
                        gate = Gate::default();
                        history.clear();
                        gap = false;
                        discard_hold = false;
                    } else if talking {
                        talking = false;
                        // Release ends the utterance now instead of after the pause.
                        send(Packet {
                            speech_end: due.unwrap_or_else(Instant::now),
                            frame: [0.; FRAME_SIZE],
                            quiet: PAUSE,
                            gap: std::mem::take(&mut gap),
                            talk_timed_out: false,
                            voiced: false,
                        })?;
                    }
                }
                continue;
            }
        };
        if let Some(time) = &mut due {
            *time += Duration::from_secs_f64(FRAME_SIZE as f64 / 16000.);
            thread::sleep(time.saturating_duration_since(Instant::now()));
        }
        if !held || discard_hold {
            continue;
        }
        let active = if push_to_talk {
            talking
        } else {
            gate.remaining > 0
        };
        if push_to_talk && let Some(feedback) = &mut feedback {
            let percent = meter.update(&frame);
            if last_level.elapsed().as_millis() >= 65 {
                feedback(TalkFeedback::Level(percent));
                last_level = Instant::now();
            }
        }
        let event = gate.push(frame);
        let voiced = gate.remaining == PAUSE;
        if voiced {
            speech_end = due.unwrap_or_else(Instant::now);
        }
        if active {
            send(Packet {
                speech_end,
                frame,
                quiet: if push_to_talk {
                    0
                } else {
                    PAUSE - gate.remaining
                },
                gap: std::mem::take(&mut gap),
                talk_timed_out: false,
                voiced,
            })?;
            spoken += 1;
            if spoken >= MAX_UTTERANCE_FRAMES {
                // A timeout is not a key release. Cancel the whole hold instead of treating the
                // prefix or its remaining speech as a command.
                if push_to_talk && let Some(feedback) = &mut feedback {
                    feedback(TalkFeedback::TimedOut {
                        through: due.unwrap_or_else(Instant::now),
                    });
                }
                send(Packet {
                    speech_end,
                    frame: [0.; FRAME_SIZE],
                    quiet: PAUSE,
                    gap: std::mem::take(&mut gap) || push_to_talk,
                    talk_timed_out: push_to_talk,
                    voiced: false,
                })?;
                discard_hold = push_to_talk;
                gate = Gate::default();
                history.clear();
                spoken = 0;
                talking = false;
            }
        } else {
            // Retain the consonants preceding a confident onset.
            history.push_back(frame);
            if history.len() > 16 {
                history.pop_front();
            }
            if event == Some(Event::Onset) {
                talking = true;
                spoken = 0;
                let onset = history.len() - 1;
                for (index, frame) in history.drain(..).enumerate() {
                    send(Packet {
                        speech_end,
                        frame,
                        quiet: 0,
                        gap: false,
                        talk_timed_out: false,
                        voiced: index == onset,
                    })?;
                }
            }
        }
    }
    Ok(())
}

fn pipeline(
    inputs: impl Iterator<Item = Result<Input>>,
    mode: Mode<'_>,
    push_to_talk: bool,
    decode: impl FnOnce(mpsc::Receiver<Option<Packet>>) -> Result<()> + Send,
) -> Result<()> {
    // None flushes EOF. Disconnect alone must never publish a truncated command.
    let (tx, rx) = mpsc::sync_channel(128);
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
        let input = produce(inputs, due, push_to_talk, feedback, |packet| {
            send(Some(packet))
        })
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
    let marker = item.as_ref().is_none_or(|p| p.quiet == PAUSE);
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
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>>;
}

trait Utterance {
    fn feed(&mut self, audio: &[f32]) -> Result<()>;
    /// What the decoder has so far: only lines it has already closed, often nothing.
    fn update(&mut self) -> Result<String>;
    fn finish(self: Box<Self>) -> Result<String>;
}

/// Keep what an engine returned; a failure is said once and marks the utterance lost.
fn lost<T>(result: Result<T>, incomplete: &mut bool) -> Option<T> {
    result
        .map_err(|e| {
            eprintln!("speech engine failed, utterance dropped: {e}");
            *incomplete = true;
        })
        .ok()
}

fn feed(streams: &mut [Box<dyn Utterance + '_>], frame: &Frame, incomplete: &mut bool) {
    for s in streams {
        lost(s.feed(frame), incomplete);
    }
}

const FRAME_TIME: Duration = Duration::from_millis(16);

fn update_due(count: usize, quiet: usize, lag: Duration, cost: Duration) -> bool {
    let candidate = (quiet == 0 && count.is_multiple_of(64)) || matches!(quiet, 4 | 12 | 20);
    candidate && lag < FRAME_TIME && cost * 2 + lag < FRAME_TIME * (PAUSE - quiet) as u32
}

type Partial = Box<dyn FnMut(&str, Instant) + Send>;

pub struct Recognizer {
    primary: Box<dyn Engine>,
    vad: Option<Box<dyn FnMut(Event) + Send>>,
    alternate: Option<Moonshine>,
    prefer_arabic: bool,
    decode_cost: Option<Duration>,
    partial: Option<Partial>,
}

fn normalize(text: &str) -> String {
    text.to_lowercase().replace(
        |c: char| c.is_ascii_punctuation() || ('\u{64b}'..='\u{652}').contains(&c),
        "",
    )
}

/// Whether the Arabic transcript is the one to use, and whether that rests on the last utterance alone.
fn select_arabic(en: &str, ar: &str, previous: bool, voiced: Duration) -> (bool, bool) {
    let first = |text: &str| {
        normalize(text)
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let english = matches!(
        first(en).as_str(),
        "open"
            | "close"
            | "scroll"
            | "go"
            | "click"
            | "search"
            | "turn"
            | "stop"
            | "send"
            | "type"
            | "show"
            | "play"
            | "switch"
    );
    let arabic = matches!(
        first(ar).as_str(),
        "افتح"
            | "اقفل"
            | "أغلق"
            | "انزل"
            | "اطلع"
            | "اضغط"
            | "ابحث"
            | "علي"
            | "ارفع"
            | "اكتب"
            | "شغل"
            | "أرسل"
            | "مرر"
    );
    if en.is_empty() || ar.is_empty() {
        return (en.is_empty(), false);
    }
    if arabic != english {
        return (arabic, false);
    }
    if arabic {
        // A verb in both (English heard as Arabic letters): the language of the last utterance holds.
        return (previous, false);
    }
    // No verb in either: the transcript this audio could really have produced wins.
    match (
        confidence::plausible(en, voiced),
        confidence::plausible(ar, voiced),
    ) {
        (true, false) => (false, false),
        (false, true) => (true, false),
        _ => (previous, true),
    }
}

impl Recognizer {
    /// Report speech onset and end for every utterance on the decoding thread, in order.
    /// Push-to-talk ends an utterance at key release. Silence never fires.
    pub fn on_vad(&mut self, hook: impl FnMut(Event) + Send + 'static) {
        self.vad = Some(Box::new(hook));
    }

    pub fn load(language: &str) -> Result<Self> {
        Self::configured(language, "medium")
    }

    pub fn configured(language: &str, model: &str) -> Result<Self> {
        let name = std::env::var_os("HIGHDIVE_MOONSHINE_EN");
        let name = name
            .as_deref()
            .map(|n| n.to_str().ok_or("invalid English model name"))
            .transpose()?
            .unwrap_or(model);
        Self::with_model(language, if model == "whisper" { "whisper" } else { name })
    }

    /// Load exactly `name` ("tiny", "small", "medium" or "whisper"), ignoring the
    /// `HIGHDIVE_MOONSHINE_EN` override. Benchmarks must not measure a different model.
    pub fn with_model(language: &str, name: &str) -> Result<Self> {
        if !matches!(language, "ar" | "en" | "auto") {
            return Err("language must be en, ar or auto".into());
        }
        if name == "whisper" {
            return Ok(Self {
                primary: Box::new(whisper::Whisper::load(language)?),
                vad: None,
                alternate: None,
                prefer_arabic: false,
                decode_cost: None,
                partial: None,
            });
        }
        let arabic = language == "ar" || (language == "auto" && !Self::available(false, name)?);
        let primary = Box::new(Moonshine::load(arabic, name)?);
        let alternate = if language == "auto" && !arabic && Self::available(true, name)? {
            Some(Moonshine::load(true, name)?)
        } else {
            None
        };
        Ok(Self {
            primary,
            vad: None,
            alternate,
            prefer_arabic: arabic,
            decode_cost: None,
            partial: None,
        })
    }

    /// Hear the text of an utterance before it ends, with the time its last voiced frame was heard.
    /// For controls that must not wait for the final (stop). The text can be wrong or empty.
    pub fn on_partial(&mut self, f: impl FnMut(&str, Instant) + Send + 'static) {
        self.partial = Some(Box::new(f));
    }

    fn run(
        &mut self,
        inputs: impl Iterator<Item = Result<Input>>,
        mode: Mode<'_>,
        push_to_talk: bool,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        let paced = !matches!(mode, Mode::Offline);
        pipeline(inputs, mode, push_to_talk, |rx| {
            self.decode(rx, paced, emit)
        })
    }

    fn decode(
        &mut self,
        rx: mpsc::Receiver<Option<Packet>>,
        paced: bool,
        mut emit: impl FnMut(Final) -> Result<()>,
    ) -> Result<()> {
        let mut packets = rx.into_iter();

        while let Some(Some(first)) = packets.next() {
            // A cold model has no safe estimate for a non-interruptible partial.
            let mut cost = if paced {
                self.decode_cost.unwrap_or(FRAME_TIME * PAUSE as u32)
            } else {
                Duration::ZERO
            };
            let mut peak = Duration::ZERO;
            if let Some(hook) = &mut self.vad {
                hook(Event::Onset);
            }
            let mut speech_end = first.speech_end;
            let mut incomplete = first.gap;
            let mut timed_out = false;
            let mut voiced = FRAME_TIME * u32::from(first.voiced);
            // An engine that fails spoils this utterance only: it ends as lost audio and listening goes on.
            let mut streams = Vec::new();
            streams.extend(lost(self.primary.begin(), &mut incomplete));
            if let Some(alternate) = self.alternate.as_mut() {
                streams.extend(lost(Engine::begin(alternate), &mut incomplete));
            }
            feed(&mut streams, &first.frame, &mut incomplete);
            let mut count = 1usize;
            loop {
                match packets.next() {
                    None => return Ok(()),
                    Some(None) => break,
                    Some(Some(Packet {
                        frame,
                        quiet,
                        speech_end: end,
                        gap,
                        talk_timed_out,
                        voiced: heard,
                    })) => {
                        speech_end = end;
                        voiced += FRAME_TIME * u32::from(heard);
                        incomplete |= gap;
                        if quiet == PAUSE {
                            timed_out = talk_timed_out;
                            if !incomplete {
                                feed(&mut streams, &frame, &mut incomplete);
                            }
                            break;
                        }
                        if incomplete {
                            continue;
                        }
                        feed(&mut streams, &frame, &mut incomplete);
                        count += 1;
                        // Compare against this frame's deadline, not the last voiced frame.
                        let lag = if paced {
                            (end + FRAME_TIME * quiet as u32).elapsed()
                        } else {
                            Duration::ZERO
                        };
                        if !incomplete && update_due(count, quiet, lag, cost) {
                            let started = Instant::now();
                            let mut heard = Vec::new();
                            for s in &mut streams {
                                heard.extend(lost(s.update(), &mut incomplete));
                            }
                            if let Some(partial) = &mut self.partial {
                                for text in heard.iter().filter(|t| !t.is_empty()) {
                                    partial(text, speech_end);
                                }
                            }
                            if paced {
                                peak = peak.max(started.elapsed());
                                cost = cost.max(peak);
                            }
                        }
                    }
                }
            }
            if let Some(hook) = &mut self.vad {
                hook(Event::EndOfSpeech);
            }
            let start = Instant::now();
            let mut texts = Vec::new();
            if !incomplete {
                for s in streams {
                    texts.extend(lost(s.finish(), &mut incomplete));
                }
            }
            if incomplete {
                // Nothing transcribed from a damaged utterance may leave this thread.
                emit(Final {
                    speech_end,
                    text: String::new(),
                    incomplete: true,
                    talk_timed_out: timed_out,
                    confident: false,
                    latency: Duration::ZERO,
                })?;
                continue;
            }
            let mut texts = texts.into_iter();
            let mut text = texts.next().unwrap_or_default();
            let mut confident = true;
            if let Some(ar) = texts.next() {
                let (arabic, by_previous) = select_arabic(&text, &ar, self.prefer_arabic, voiced);
                self.prefer_arabic = arabic;
                // A pick that rests on the last utterance alone is a guess: show it, do not act on it.
                confident = !by_previous;
                if arabic {
                    text = ar;
                }
            }
            if paced {
                self.decode_cost = Some(peak.max(start.elapsed()));
            }
            if !text.is_empty() {
                emit(Final {
                    speech_end,
                    confident: confident && confidence::plausible(&text, voiced),
                    text,
                    incomplete: false,
                    talk_timed_out: false,
                    latency: start.elapsed(),
                })?;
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
            false,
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

    /// `replay` for WAV bytes that are already in memory.
    pub fn replay_from(
        &mut self,
        wav: impl std::io::Read,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        let frames = wav_frames(wav)?;
        self.run(
            frames.chain((0..PAUSE).map(|_| Ok(Input::Frame([0.; FRAME_SIZE])))),
            Mode::Paced(Instant::now()),
            false,
            emit,
        )
    }

    pub fn installed(language: &str) -> Result<bool> {
        let name = std::env::var("HIGHDIVE_MOONSHINE_EN").unwrap_or_else(|_| "medium".into());
        Self::available(language == "ar", &name)
    }

    /// Whether the library and files of English model `name` (or Arabic) are installed.
    pub fn has_model(arabic: bool, name: &str) -> Result<bool> {
        Self::available(arabic, name)
    }

    fn available(arabic: bool, name: &str) -> Result<bool> {
        let (library, model, _) = moonshine::paths(arabic, name)?;
        Ok(models::file_size(&library)? > 0 && models::moonshine_ready(&model, arabic, name)?)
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
        return engine.run(frames, Mode::Offline, false, |result| {
            emit(result);
            Ok(())
        });
    }
    let mut pending = None;
    let mut finish = |speech_end| {
        emit(Final {
            speech_end,
            text: recorded.into(),
            incomplete: false,
            talk_timed_out: false,
            confident: true,
            latency: Duration::ZERO,
        })
    };
    produce(frames, None, false, None, |packet| {
        pending = Some(packet.speech_end);
        if packet.quiet == PAUSE {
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

    /// An engine that fails one stage of its first utterance and then works.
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

    #[test]
    fn an_engine_error_loses_that_utterance_and_listening_goes_on() {
        let clip = &include_bytes!("../tests/fixtures/en0.wav")[..];
        for stage in ["begin", "feed", "update", "finish"] {
            let mut engine = Recognizer {
                primary: Box::new(Flaky { stage, began: 0 }),
                vad: None,
                alternate: None,
                prefer_arabic: false,
                decode_cost: None,
                partial: None,
            };
            let silence = (0..40).map(|_| Ok(Input::Frame([0.; FRAME_SIZE])));
            let frames = wav_frames(clip)
                .unwrap()
                .chain(silence)
                .chain(wav_frames(clip).unwrap());
            let mut heard = Vec::new();
            engine
                .run(frames, Mode::Offline, false, |result| {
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
        let packet = |quiet| Packet {
            speech_end: Instant::now(),
            frame: [0.; FRAME_SIZE],
            quiet,
            gap: false,
            talk_timed_out: false,
            voiced: true,
        };
        let (tx, rx) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            rx.into_iter().collect::<Vec<_>>()
        });
        let overflowed = std::cell::Cell::new(false);
        for item in [Some(packet(0)), Some(packet(1)), Some(packet(PAUSE)), None] {
            deliver(&tx, true, &overflowed, item).unwrap();
        }
        drop(tx);
        let got = reader.join().unwrap();
        // The second frame found the queue full and was lost; the marker that follows says so.
        assert_eq!(got.len(), 3);
        assert!(got[1].as_ref().is_some_and(|p| p.quiet == PAUSE && p.gap));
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
        // Sustained attack-level frames are speech and do open one.
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), None);
        assert_eq!(gate.advance(true, true), Some(Event::Onset));
    }
}
