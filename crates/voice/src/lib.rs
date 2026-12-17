mod keyterms;
mod mic;
mod moonshine;
mod whisper;
use earshot::{Detector, FRAME_SIZE};
use moonshine::Moonshine;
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

#[derive(Debug, PartialEq)]
pub enum Event {
    Onset,
    EndOfSpeech,
}

#[derive(Default)]
pub struct Gate {
    detector: Detector,
    remaining: usize,
}

impl Gate {
    pub fn push(&mut self, frame: Frame) -> Option<Event> {
        let voice = self.detector.predict(frame).is_voice();
        self.advance(voice)
    }

    fn advance(&mut self, voice: bool) -> Option<Event> {
        let active = self.remaining > 0;
        if voice {
            self.remaining = PAUSE;
            return (!active).then_some(Event::Onset);
        }
        if active {
            self.remaining -= 1;
            return (self.remaining == 0).then_some(Event::EndOfSpeech);
        }
        None
    }
}

pub struct Final {
    /// Producer clock at the last voiced frame, before the pause and decoder backlog.
    pub speech_end: Instant,
    pub text: String,
    /// Wall time from the last frame delivered to the recognizer through final decode.
    pub latency: Duration,
}

enum Mode {
    Live,
    Offline,
    Paced(Instant),
}

struct Packet {
    speech_end: Instant,
    frame: Frame,
    quiet: usize,
}

fn produce(
    frames: impl Iterator<Item = Result<Frame>>,
    mut due: Option<Instant>,
    mut send: impl FnMut(Packet) -> Result<()>,
) -> Result<()> {
    let mut gate = Gate::default();
    let mut history = VecDeque::new();
    let mut speech_end = Instant::now();
    for frame in frames {
        let frame = frame?;
        if let Some(time) = &mut due {
            *time += Duration::from_secs_f64(FRAME_SIZE as f64 / 16000.);
            thread::sleep(time.saturating_duration_since(Instant::now()));
        }
        let active = gate.remaining > 0;
        let event = gate.push(frame);
        if gate.remaining == PAUSE {
            speech_end = due.unwrap_or_else(Instant::now);
        }
        if active {
            send(Packet {
                speech_end,
                frame,
                quiet: PAUSE - gate.remaining,
            })?;
        } else {
            // Retain the consonants preceding a confident onset.
            history.push_back(frame);
            if history.len() > 16 {
                history.pop_front();
            }
            if event == Some(Event::Onset) {
                for frame in history.drain(..) {
                    send(Packet {
                        speech_end,
                        frame,
                        quiet: 0,
                    })?;
                }
            }
        }
    }
    Ok(())
}

fn pipeline(
    frames: impl Iterator<Item = Result<Frame>>,
    mode: Mode,
    decode: impl FnOnce(mpsc::Receiver<Option<Packet>>) -> Result<()> + Send,
) -> Result<()> {
    // None flushes EOF. Disconnect alone must never publish a truncated command.
    let (tx, rx) = mpsc::sync_channel(128);
    thread::scope(|scope| {
        let worker = scope.spawn(move || decode(rx).map_err(|e| e.to_string()));
        let send = |item| -> Result<()> {
            match mode {
                Mode::Live | Mode::Paced(_) => tx.try_send(item).map_err(|err| match err {
                    TrySendError::Full(_) => "voice decoder overloaded",
                    TrySendError::Disconnected(_) => "voice decoder stopped",
                })?,
                Mode::Offline => tx.send(item).map_err(|_| "voice decoder stopped")?,
            }
            Ok(())
        };
        let frames = frames.take_while(|_| !worker.is_finished());
        let due = match mode {
            Mode::Paced(start) => Some(start),
            _ => None,
        };
        let input = produce(frames, due, |packet| send(Some(packet))).and_then(|_| send(None));
        drop(tx);
        worker.join().map_err(|_| "voice decoder panicked")??;
        input
    })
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

const FRAME_TIME: Duration = Duration::from_millis(16);

fn update_due(count: usize, quiet: usize, lag: Duration, cost: Duration) -> bool {
    let candidate = (quiet == 0 && count.is_multiple_of(64)) || matches!(quiet, 4 | 12 | 20);
    candidate && lag < FRAME_TIME && cost * 2 + lag < FRAME_TIME * (PAUSE - quiet) as u32
}

type Partial = Box<dyn FnMut(&str, Instant) + Send>;

pub struct Recognizer {
    primary: Box<dyn Engine>,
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

fn select_arabic(en: &str, ar: &str, previous: bool) -> bool {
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
        return en.is_empty();
    }
    if arabic == english { previous } else { arabic }
}

impl Recognizer {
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

    fn with_model(language: &str, name: &str) -> Result<Self> {
        if !matches!(language, "ar" | "en" | "auto") {
            return Err("language must be en, ar or auto".into());
        }
        if name == "whisper" {
            return Ok(Self {
                primary: Box::new(whisper::Whisper::load(language)?),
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
        frames: impl Iterator<Item = Result<Frame>>,
        mode: Mode,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        let paced = !matches!(mode, Mode::Offline);
        pipeline(frames, mode, |rx| self.decode(rx, paced, emit))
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
            let mut speech_end = first.speech_end;
            let mut stream = self.primary.begin()?;
            let mut other = self.alternate.as_mut().map(Engine::begin).transpose()?;
            if let Some(s) = &mut other {
                s.feed(&first.frame)?;
            }
            stream.feed(&first.frame)?;
            let mut count = 1usize;
            loop {
                match packets.next() {
                    None => return Ok(()),
                    Some(None) => break,
                    Some(Some(Packet {
                        frame,
                        quiet,
                        speech_end: end,
                    })) => {
                        speech_end = end;
                        stream.feed(&frame)?;
                        if let Some(s) = &mut other {
                            s.feed(&frame)?;
                        }
                        if quiet == PAUSE {
                            break;
                        }
                        count += 1;
                        // Compare against this frame's deadline, not the last voiced frame.
                        let lag = if paced {
                            (end + FRAME_TIME * quiet as u32).elapsed()
                        } else {
                            Duration::ZERO
                        };
                        if update_due(count, quiet, lag, cost) {
                            let started = Instant::now();
                            let mut heard = vec![stream.update()?];
                            if let Some(s) = &mut other {
                                heard.push(s.update()?);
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
            let start = Instant::now();
            let mut text = stream.finish()?;
            if let Some(s) = other {
                let ar = s.finish()?;
                self.prefer_arabic = select_arabic(&text, &ar, self.prefer_arabic);
                if self.prefer_arabic {
                    text = ar;
                }
            }
            if paced {
                self.decode_cost = Some(peak.max(start.elapsed()));
            }
            if !text.is_empty() {
                emit(Final {
                    speech_end,
                    text,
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
        let frames = wav_frames(std::io::BufReader::new(std::fs::File::open(path)?))?;
        self.run(
            frames.chain((0..PAUSE).map(|_| Ok([0.; FRAME_SIZE]))),
            Mode::Paced(Instant::now()),
            emit,
        )
    }

    pub fn installed(language: &str) -> Result<bool> {
        let name = std::env::var("HIGHDIVE_MOONSHINE_EN").unwrap_or_else(|_| "medium".into());
        Self::available(language == "ar", &name)
    }

    fn available(arabic: bool, name: &str) -> Result<bool> {
        let (library, model, _) = moonshine::paths(arabic, name)?;
        Ok(library.try_exists()? && model.try_exists()?)
    }
}

fn wav_frames(reader: impl std::io::Read) -> Result<impl Iterator<Item = Result<Frame>>> {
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
        Some(Ok(frame))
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
        return engine.run(frames, Mode::Offline, |result| {
            emit(result);
            Ok(())
        });
    }
    let mut pending = None;
    let mut finish = |speech_end| {
        emit(Final {
            speech_end,
            text: recorded.into(),
            latency: Duration::ZERO,
        })
    };
    produce(frames, None, |packet| {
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
        assert_eq!(gate.advance(true), Some(Event::Onset));
        for _ in 1..PAUSE {
            assert_eq!(gate.advance(false), None);
        }
        assert_eq!(gate.advance(true), None);
        for _ in 1..PAUSE {
            assert_eq!(gate.advance(false), None);
        }
        assert_eq!(gate.advance(false), Some(Event::EndOfSpeech));
        assert_eq!(gate.advance(false), None);
    }
}
