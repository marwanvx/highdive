//! The default microphone and speaker for a session, with the echo taken out between them.
use super::{echo, session::Speaker};
use crate::{Input, mic, resample::Resampler};
use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    thread,
    time::Duration,
};
use tokio::sync::mpsc;

/// A stream that sends nothing for this long is dead.
const DEAD: Duration = Duration::from_secs(5);
/// 10 s of 16 ms frames: what is said while connecting.
const MIC_FRAMES: usize = 625;
/// What is queued before a reply starts, and how far a jittery line may raise it.
const START_MS: usize = 40;
const GROWN_MS: usize = 240;
const MOST_SECONDS: usize = 120;

/// Stops the microphone when dropped.
pub struct Mic(SyncSender<mic::Item>);

impl Drop for Mic {
    fn drop(&mut self) {
        let _ = self.0.try_send(Ok(Input::Open(false)));
    }
}

/// Microphone and speaker. The receiver gives echo-free 16 kHz audio, or the sentence that says
/// why there is none any more.
#[allow(clippy::type_complexity)]
pub fn open() -> Result<
    (
        Mic,
        mpsc::Receiver<std::result::Result<Vec<f32>, String>>,
        Box<dyn Speaker>,
    ),
    String,
> {
    let (reference, played) = sync_channel(64);
    let speaker = Output::open(reference)?;
    let (items, heard) = sync_channel(64);
    let (out, clean) = mpsc::channel(MIC_FRAMES);
    let tx = items.clone();
    thread::spawn(move || listen(tx, heard, played, out));
    Ok((Mic(items), clean, Box::new(speaker)))
}

fn listen(
    tx: SyncSender<mic::Item>,
    heard: Receiver<mic::Item>,
    played: Receiver<Vec<f32>>,
    out: mpsc::Sender<std::result::Result<Vec<f32>, String>>,
) {
    let mut echo = echo::Echo::default();
    let hiccup = Arc::new(AtomicBool::new(false));
    if tx.send(Ok(Input::Open(true))).is_err() {
        return;
    }
    let open = move || mic::open(tx.clone(), hiccup.clone());
    let close = |stream: cpal::Stream| drop(thread::spawn(move || drop(stream)));
    for input in mic::follow(heard, DEAD, DEAD, open, close, || {}) {
        let audio = match input {
            Ok(Input::Frame(frame)) => {
                for block in played.try_iter() {
                    echo.played(&block);
                }
                Ok(clean(&mut echo, &frame))
            }
            Ok(Input::Open(false)) => return,
            Ok(_) => continue,
            Err(error) => Err(format!("The microphone failed: {error}.")),
        };
        let failed = audio.is_err();
        // Full only when nothing reads: then old sound is dropped.
        if matches!(
            out.try_send(audio),
            Err(mpsc::error::TrySendError::Closed(_))
        ) || failed
        {
            return;
        }
    }
}

/// The microphone's frame without the echo. A device that gives only zeros stays at zero: the
/// canceller would add a faint noise of its own, and a muted microphone would look alive.
fn clean(echo: &mut echo::Echo, frame: &[f32]) -> Vec<f32> {
    let mut clean = echo.heard(frame);
    if frame.iter().all(|sample| sample.abs() * 32767. < 1.) {
        clean.fill(0.);
    }
    clean
}

/// What waits for the speaker, at the device's rate.
struct Jitter {
    queue: VecDeque<f32>,
    per_ms: usize,
    target: usize,
    playing: bool,
    held: bool,
    waited: usize,
    /// Samples since the queue ran empty in the middle of playing.
    starved: Option<usize>,
}

impl Jitter {
    fn new(rate: u32) -> Self {
        let per_ms = rate as usize / 1000;
        Self {
            queue: VecDeque::new(),
            per_ms,
            target: START_MS * per_ms,
            playing: false,
            held: false,
            waited: 0,
            starved: None,
        }
    }

    fn push(&mut self, audio: impl Iterator<Item = f32>) {
        // More of the same reply right after running dry: the line is uneven.
        if self
            .starved
            .take()
            .is_some_and(|gap| gap < 500 * self.per_ms)
        {
            self.target = (self.target + 40 * self.per_ms).min(GROWN_MS * self.per_ms);
        }
        let room = (MOST_SECONDS * 1000 * self.per_ms).saturating_sub(self.queue.len());
        self.queue.extend(audio.take(room));
    }

    fn pull(&mut self) -> f32 {
        if let Some(gap) = &mut self.starved {
            *gap = gap.saturating_add(1);
        }
        if self.held {
            return 0.;
        }
        if !self.playing {
            if self.queue.is_empty() {
                return 0.;
            }
            // A reply shorter than the target must still be heard.
            self.waited += 1;
            if self.queue.len() < self.target && self.waited < self.target {
                return 0.;
            }
            self.playing = true;
        }
        match self.queue.pop_front() {
            Some(sample) => sample,
            None => {
                self.playing = false;
                self.waited = 0;
                self.starved = Some(0);
                0.
            }
        }
    }

    fn cut(&mut self) {
        self.queue.clear();
        self.playing = false;
        self.waited = 0;
        self.starved = None;
    }
}

struct Output {
    _stream: cpal::Stream,
    jitter: Arc<Mutex<Jitter>>,
    lost: Arc<AtomicBool>,
    rate: u32,
    /// For a speaker that plays less than the voice holds.
    low: Option<Resampler>,
}

impl Output {
    fn open(reference: SyncSender<Vec<f32>>) -> Result<Self, String> {
        let none = || "No speaker was found.".to_owned();
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(none)?;
        let config = device.default_output_config().map_err(|_| none())?;
        let rate = config.sample_rate();
        if rate < echo::RATE {
            return Err("The speaker needs at least 16 kHz.".into());
        }
        let jitter = Arc::new(Mutex::new(Jitter::new(rate)));
        let lost = Arc::new(AtomicBool::new(false));
        let (queue, gone) = (jitter.clone(), lost.clone());
        let stream = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, config, queue, gone, reference),
            SampleFormat::I16 => stream::<i16>(&device, config, queue, gone, reference),
            SampleFormat::I32 => stream::<i32>(&device, config, queue, gone, reference),
            SampleFormat::U16 => stream::<u16>(&device, config, queue, gone, reference),
            format => return Err(format!("Unsupported speaker format {format}.")),
        };
        let stream = stream.map_err(|error| format!("The speaker did not open: {error}."))?;
        stream
            .play()
            .map_err(|error| format!("The speaker did not open: {error}."))?;
        Ok(Self {
            _stream: stream,
            jitter,
            lost,
            rate,
            low: None,
        })
    }
}

fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
    jitter: Arc<Mutex<Jitter>>,
    lost: Arc<AtomicBool>,
    reference: SyncSender<Vec<f32>>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = config.channels() as usize;
    let mut resampler = Resampler::new(config.sample_rate());
    let mut block = Vec::with_capacity(160);
    device.build_output_stream(
        config.into(),
        move |data: &mut [T], _| {
            let mut jitter = jitter.lock().unwrap_or_else(|e| e.into_inner());
            for frame in data.chunks_mut(channels) {
                let sample = jitter.pull();
                frame.fill(T::from_sample(sample));
                // What is really played, silence too, is what may come back to the microphone.
                if let Some(sample) = resampler.push(sample) {
                    block.push(sample);
                    if block.len() == 160 {
                        let full = std::mem::replace(&mut block, Vec::with_capacity(160));
                        if let Err(TrySendError::Full(_)) = reference.try_send(full) {
                            // The microphone is behind; the canceller finds the delay again.
                        }
                    }
                }
            }
        },
        move |error| {
            if matches!(
                error.kind(),
                ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
            ) {
                lost.store(true, Ordering::SeqCst);
            }
        },
        None,
    )
}

/// Linear between samples: speech from 16 or 24 kHz up to the device's rate.
fn resample(pcm: &[i16], from: u32, to: u32) -> impl Iterator<Item = f32> + '_ {
    let at = |i: usize| f32::from(pcm[i.min(pcm.len() - 1)]) / 32768.;
    let count = pcm.len() * to as usize / from as usize;
    (0..count).map(move |n| {
        let position = n as f64 * f64::from(from) / f64::from(to);
        let i = position as usize;
        let part = (position - i as f64) as f32;
        at(i) * (1. - part) + at(i + 1) * part
    })
}

impl Speaker for Output {
    fn play(&mut self, pcm: &[i16], rate: u32) {
        let mut jitter = self.jitter.lock().unwrap_or_else(|e| e.into_inner());
        // A headset in a call plays 16 kHz: what is above its reach must not fold into the speech.
        if self.rate == echo::RATE && rate > self.rate {
            let low = self.low.get_or_insert_with(|| Resampler::new(rate));
            jitter.push((pcm.iter()).filter_map(|s| low.push(f32::from(*s) / 32768.)));
        } else {
            jitter.push(resample(pcm, rate, self.rate));
        }
    }

    fn hold(&mut self, on: bool) {
        self.jitter.lock().unwrap_or_else(|e| e.into_inner()).held = on;
    }

    fn cut(&mut self) {
        self.jitter.lock().unwrap_or_else(|e| e.into_inner()).cut();
    }

    fn playing(&self) -> bool {
        !self
            .jitter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .queue
            .is_empty()
    }

    fn lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples pulled until the first one that is heard.
    fn silent(jitter: &mut Jitter) -> usize {
        (0..100_000).position(|_| jitter.pull() != 0.).unwrap()
    }

    #[test]
    fn a_dead_microphone_stays_at_zero_under_the_speaker() {
        let mut echo = echo::Echo::default();
        let wav = include_bytes!("../../tests/fixtures/en0.wav");
        let played: Vec<f32> = (wav[44..].as_chunks::<2>().0.iter())
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.)
            .cycle()
            .take(16000 * 8)
            .collect();
        let mut late = 0f32;
        for (n, block) in played.chunks(256).enumerate() {
            echo.played(block);
            // Its own echo for four seconds, then muted.
            let mic: Vec<f32> = if n < 250 {
                block.iter().map(|s| s * 0.5).collect()
            } else {
                vec![0.; block.len()]
            };
            let out = clean(&mut echo, &mic);
            if n > 300 {
                late = out.iter().fold(late, |a, s| a.max(s.abs()));
            }
        }
        assert_eq!(late, 0.);
    }

    #[test]
    fn playback_starts_after_little_and_grows_only_when_it_starves() {
        let mut jitter = Jitter::new(48_000);
        // Enough at once: it starts at once.
        jitter.push([0.5; 4800].into_iter());
        assert_eq!(silent(&mut jitter), 0);
        while jitter.pull() != 0. {}
        // More right after it ran dry: 40 ms more is held back, never above the top.
        for target in [80, 120, 160, 200, 240, 240] {
            jitter.push([0.5; 100].into_iter());
            assert_eq!(silent(&mut jitter), target * 48 - 1);
            while jitter.pull() != 0. {}
        }
        let mut jitter = Jitter::new(48_000);
        jitter.push([0.5; 10].into_iter());
        assert_eq!(silent(&mut jitter), 40 * 48 - 1, "a short reply is heard");
        jitter.push([0.5; 4800].into_iter());
        jitter.held = true;
        assert_eq!(jitter.pull(), 0.);
        jitter.cut();
        jitter.held = false;
        assert_eq!(jitter.pull(), 0.);
        assert_eq!(resample(&[0, 16384], 24_000, 48_000).count(), 4);
    }
}
