mod mic;
mod moonshine;
use earshot::{Detector, FRAME_SIZE};
pub use moonshine::English;
#[cfg(test)]
mod replay;
use std::{
    collections::VecDeque,
    path::Path,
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

impl English {
    fn run(
        &mut self,
        frames: impl Iterator<Item = Result<Frame>>,
        mut emit: impl FnMut(Final),
    ) -> Result<()> {
        let mut frames = frames;
        let mut gate = Gate::default();
        let mut history = VecDeque::new();
        while let Some(frame) = frames.next() {
            let frame = frame?;
            // Retain the consonants preceding a confident onset.
            history.push_back(frame);
            if history.len() > 16 {
                history.pop_front();
            }
            if gate.push(frame) != Some(Event::Onset) {
                continue;
            }
            let mut stream = self.start()?;
            let mut count = history.len();
            for frame in history.drain(..) {
                stream.feed(&frame)?;
            }
            for frame in frames.by_ref() {
                let frame = frame?;
                let end = gate.push(frame) == Some(Event::EndOfSpeech);
                stream.feed(&frame)?;
                if end {
                    break;
                }
                count += 1;
                // Allow Moonshine to close its line before Earshot ends the utterance.
                let quiet = PAUSE - gate.remaining;
                if (quiet == 0 && count.is_multiple_of(64)) || matches!(quiet, 9 | 17) {
                    stream.update()?;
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
