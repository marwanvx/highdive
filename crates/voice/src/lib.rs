mod mic;
mod moonshine;
use earshot::{Detector, FRAME_SIZE};
pub use moonshine::English;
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
    pub text: String,
    /// Wall time from the last frame delivered to the recognizer through final decode.
    pub latency: Duration,
}

enum Mode {
    Live,
    Offline,
}

struct Packet {
    frame: Frame,
    quiet: usize,
}

fn produce(
    frames: impl Iterator<Item = Result<Frame>>,
    mut send: impl FnMut(Packet) -> Result<()>,
) -> Result<()> {
    let mut gate = Gate::default();
    let mut history = VecDeque::new();
    for frame in frames {
        let frame = frame?;
        let active = gate.remaining > 0;
        let event = gate.push(frame);
        if active {
            send(Packet {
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
                    send(Packet { frame, quiet: 0 })?;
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
                Mode::Live => tx.try_send(item).map_err(|err| match err {
                    TrySendError::Full(_) => "voice decoder overloaded",
                    TrySendError::Disconnected(_) => "voice decoder stopped",
                })?,
                Mode::Offline => tx.send(item).map_err(|_| "voice decoder stopped")?,
            }
            Ok(())
        };
        let frames = frames.take_while(|_| !worker.is_finished());
        let input = produce(frames, |packet| send(Some(packet))).and_then(|_| send(None));
        drop(tx);
        worker.join().map_err(|_| "voice decoder panicked")??;
        input
    })
}

impl English {
    fn run(
        &mut self,
        frames: impl Iterator<Item = Result<Frame>>,
        mode: Mode,
        emit: impl FnMut(Final) + Send,
    ) -> Result<()> {
        pipeline(frames, mode, |rx| self.decode(rx, emit))
    }

    fn decode(
        &mut self,
        rx: mpsc::Receiver<Option<Packet>>,
        mut emit: impl FnMut(Final),
    ) -> Result<()> {
        let mut packets = rx.into_iter();
        while let Some(Some(first)) = packets.next() {
            let mut stream = self.start()?;
            stream.feed(&first.frame)?;
            let mut count = 1usize;
            loop {
                match packets.next() {
                    None => return Ok(()),
                    Some(None) => break,
                    Some(Some(Packet { frame, quiet })) => {
                        stream.feed(&frame)?;
                        if quiet == PAUSE {
                            break;
                        }
                        count += 1;
                        // Start decoding after 64 ms of quiet, then retry at the
                        // model's 120 ms interval without committing a final.
                        if (quiet == 0 && count.is_multiple_of(64)) || matches!(quiet, 4 | 12 | 20)
                        {
                            stream.update()?;
                        }
                    }
                }
            }
            let start = Instant::now();
            let text = stream.finish()?;
            if !text.is_empty() {
                emit(Final {
                    text,
                    latency: start.elapsed(),
                });
            }
        }
        Ok(())
    }

    /// Replay mono 16 kHz PCM16 through the live gate, flushing at EOF.
    pub fn transcribe(&mut self, path: &Path) -> Result<Vec<Final>> {
        let mut wav = hound::WavReader::open(path)?;
        validate_format(wav.spec())?;
        let audio = wav
            .samples::<i16>()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut results = Vec::new();
        self.run(
            audio.chunks(FRAME_SIZE).map(|samples| {
                let mut frame = [0.; FRAME_SIZE];
                for (dst, src) in frame.iter_mut().zip(samples) {
                    *dst = *src as f32 / 32768.;
                }
                Ok(frame)
            }),
            Mode::Offline,
            |result| results.push(result),
        )?;
        Ok(results)
    }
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
