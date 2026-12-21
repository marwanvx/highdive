use super::{FRAME_SIZE, Final, Frame, Input, Mode, Recognizer, Result, TalkFeedback};
use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
};

type Item = std::result::Result<Input, cpal::Error>;

/// Feedback only. Reject DC bias and smooth energy before sampling the meter for the UI.
#[derive(Default)]
pub(super) struct Meter(f32);

impl Meter {
    pub(super) fn update(&mut self, samples: &Frame) -> u8 {
        let mean = samples.iter().sum::<f32>() / FRAME_SIZE as f32;
        let power = samples.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / FRAME_SIZE as f32;
        let rms = if power.is_finite() { power.sqrt() } else { 0.0 };
        let level = ((rms - 0.003).max(0.0) * 5.0).sqrt().min(1.0);
        let rate = if level > self.0 { 0.55 } else { 0.14 };
        self.0 += rate * (level - self.0);
        (self.0 * 100.0).round() as u8
    }
}

impl Recognizer {
    /// Push-to-talk when `keys` is given (true = key down), hands-free otherwise.
    pub fn listen(
        &mut self,
        keys: Option<Receiver<Option<bool>>>,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        self.listen_with_feedback(keys, emit, |_| {})
    }

    pub fn listen_with_feedback(
        &mut self,
        keys: Option<Receiver<Option<bool>>>,
        emit: impl FnMut(Final) -> Result<()> + Send,
        mut feedback: impl FnMut(TalkFeedback),
    ) -> Result<()> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("no default microphone")?;
        let config = device.default_input_config()?;
        let (tx, rx) = sync_channel(64);
        let push_to_talk = keys.is_some();
        let hiccup = Arc::new(AtomicBool::new(false));
        if let Some(keys) = keys {
            let lost = hiccup.clone();
            let tx = tx.clone();
            thread::spawn(move || {
                for down in keys {
                    if !queue_key(&tx, &lost, down) {
                        return;
                    }
                }
                let _ = queue_key(&tx, &lost, None);
            });
        }

        let stream = match config.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, config, tx, hiccup),
            SampleFormat::I16 => capture::<i16>(&device, config, tx, hiccup),
            SampleFormat::I32 => capture::<i32>(&device, config, tx, hiccup),
            SampleFormat::U16 => capture::<u16>(&device, config, tx, hiccup),
            format => return Err(format!("unsupported microphone format {format}").into()),
        }?;
        stream.play()?;
        // Open the feedback session only once input is ready, even before speech.
        feedback(TalkFeedback::Level(0));
        self.run(
            rx.into_iter().map(|item| item.map_err(Into::into)),
            Mode::Microphone(&mut feedback),
            push_to_talk,
            emit,
        )
    }
}

fn queue_key(tx: &SyncSender<Item>, lost: &AtomicBool, edge: Option<bool>) -> bool {
    if edge == Some(false) && lost.swap(false, Ordering::SeqCst) && tx.send(Ok(Input::Gap)).is_err()
    {
        return false;
    }
    tx.send(Ok(edge.map_or(Input::Cancel, Input::Key))).is_ok()
}

/// Errors the stream survives.
fn recoverable(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    )
}

/// Errors after which samples are missing: the utterance in flight is spoiled.
fn loses_audio(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::Xrun | ErrorKind::DeviceChanged)
}

/// Queue a frame behind a Gap marker when an earlier one was lost, so the
/// marker sits exactly where the audio is missing. Never blocks the audio thread.
fn deliver(tx: &SyncSender<Item>, lost: &AtomicBool, frame: Frame) {
    if lost.load(Ordering::SeqCst) {
        if tx.try_send(Ok(Input::Gap)).is_err() {
            return;
        }
        lost.store(false, Ordering::SeqCst);
    }
    if tx.try_send(Ok(Input::Frame(frame))).is_err() {
        lost.store(true, Ordering::SeqCst);
    }
}

fn capture<T: cpal::SizedSample>(
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
    tx: SyncSender<Item>,
    hiccup: Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    f32: cpal::FromSample<T>,
{
    let channels = config.channels() as usize;
    let rate = config.sample_rate();
    if rate < 16000 {
        return Err("microphone needs at least 16 kHz".into());
    }
    let errors = tx.clone();
    let signal = hiccup.clone();
    let mut frame = [0.; FRAME_SIZE];
    let mut index = 0;
    let mut phase = 0;
    let mut sum = 0.;
    let mut count = 0;
    Ok(device.build_input_stream(
        config.into(),
        move |data: &[T], _| {
            // Average interleaved channels and samples over each 16 kHz interval.
            // Keep fractional phase across callbacks for rates such as 44.1 kHz.
            for samples in data.chunks_exact(channels) {
                for sample in samples {
                    sum += sample.to_sample::<f32>();
                }
                count += channels;
                phase += 16000;
                if phase >= rate {
                    phase -= rate;
                    frame[index] = sum / count as f32;
                    sum = 0.;
                    count = 0;
                    index += 1;
                    if index == FRAME_SIZE {
                        deliver(&tx, &hiccup, frame);
                        index = 0;
                    }
                }
            }
        },
        move |err| {
            if loses_audio(err.kind()) {
                signal.store(true, Ordering::Relaxed);
            }
            if !recoverable(err.kind()) {
                let _ = errors.send(Err(err));
            }
        },
        None,
    )?)
}

#[test]
fn xrun_and_route_change_are_nonfatal_but_spoil_the_utterance() {
    for kind in [ErrorKind::Xrun, ErrorKind::DeviceChanged] {
        assert!(recoverable(kind) && loses_audio(kind));
    }
    assert!(recoverable(ErrorKind::RealtimeDenied) && !loses_audio(ErrorKind::RealtimeDenied));
    assert!(!recoverable(ErrorKind::DeviceNotAvailable));
}

#[test]
fn release_reports_overflow_without_another_callback() {
    let (tx, rx) = sync_channel(2);
    let lost = AtomicBool::new(false);
    for _ in 0..3 {
        deliver(&tx, &lost, [0.; FRAME_SIZE]);
    }
    rx.try_iter().for_each(drop);
    assert!(queue_key(&tx, &lost, Some(false)));
    assert!(matches!(rx.recv(), Ok(Ok(Input::Gap))));
    assert!(matches!(rx.recv(), Ok(Ok(Input::Key(false)))));
}

#[test]
fn dropped_frame_leaves_a_marker_where_audio_is_missing() {
    let (tx, rx) = sync_channel(2);
    let lost = AtomicBool::new(false);
    for n in 1..=3 {
        deliver(&tx, &lost, [n as f32; FRAME_SIZE]);
    }
    assert!(lost.load(Ordering::SeqCst));
    let mut seen = Vec::new();
    seen.extend(rx.try_iter());
    deliver(&tx, &lost, [4.; FRAME_SIZE]);
    seen.extend(rx.try_iter());
    let shape: Vec<_> = seen
        .iter()
        .map(|i| match i {
            Ok(Input::Frame(f)) => f[0] as i32,
            Ok(Input::Gap) => 0,
            _ => -1,
        })
        .collect();
    assert_eq!(shape, [1, 2, 0, 4]);
}

#[test]
fn meter_rejects_bias_and_spikes_then_releases_smoothly() {
    let mut meter = Meter::default();
    assert_eq!(meter.update(&[0.5; FRAME_SIZE]), 0);
    assert_eq!(meter.update(&[f32::NAN; FRAME_SIZE]), 0);
    let mut click = [0.; FRAME_SIZE];
    click[0] = 1.;
    assert!(meter.update(&click) < 40);
    let tone = std::array::from_fn(|i| if i % 2 == 0 { 0.2 } else { -0.2 });
    for _ in 0..6 {
        meter.update(&tone);
    }
    assert!(meter.update(&tone) > 90);
    assert!((60..95).contains(&meter.update(&[0.; FRAME_SIZE])));
    for _ in 0..50 {
        meter.update(&[0.; FRAME_SIZE]);
    }
    assert_eq!(meter.update(&[0.; FRAME_SIZE]), 0);
}
