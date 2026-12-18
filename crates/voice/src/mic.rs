use super::{FRAME_SIZE, Final, Frame, Input, Mode, Recognizer, Result};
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
struct Meter(f32);

impl Meter {
    fn update(&mut self, samples: &Frame) -> u8 {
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
        keys: Option<Receiver<bool>>,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        self.listen_with_feedback(keys, emit, |_, _| {})
    }

    pub fn listen_with_feedback(
        &mut self,
        keys: Option<Receiver<bool>>,
        emit: impl FnMut(Final) -> Result<()> + Send,
        mut feedback: impl FnMut(bool, Option<u8>) + Send,
    ) -> Result<()> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("no default microphone")?;
        let config = device.default_input_config()?;
        let (tx, rx) = sync_channel(64);
        let push_to_talk = keys.is_some();
        if let Some(keys) = keys {
            let tx = tx.clone();
            thread::spawn(move || {
                for down in keys {
                    if tx.send(Ok(Input::Key(down))).is_err() {
                        break;
                    }
                }
            });
        }
        let hiccup = Arc::new(AtomicBool::new(false));
        let stream = match config.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, config, tx, hiccup),
            SampleFormat::I16 => capture::<i16>(&device, config, tx, hiccup),
            SampleFormat::I32 => capture::<i32>(&device, config, tx, hiccup),
            SampleFormat::U16 => capture::<u16>(&device, config, tx, hiccup),
            format => return Err(format!("unsupported microphone format {format}").into()),
        }?;
        stream.play()?;
        // Open the feedback session only once input is ready, even before speech.
        feedback(false, Some(0));
        let mut meter = Meter::default();
        let mut held = false;
        let mut last = std::time::Instant::now();
        self.run(
            rx.into_iter()
                .inspect(move |item| match item {
                    Ok(Input::Key(down)) => {
                        meter = Meter::default();
                        held = *down;
                        feedback(held, None);
                    }
                    Ok(Input::Gap) => meter = Meter::default(),
                    Ok(Input::Frame(samples)) if held => {
                        let percent = meter.update(samples);
                        if last.elapsed().as_millis() >= 65 {
                            feedback(true, Some(percent));
                            last = std::time::Instant::now();
                        }
                    }
                    _ => {}
                })
                .map(|item| item.map_err(Into::into)),
            Mode::Live,
            push_to_talk,
            emit,
        )
    }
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
fn deliver(tx: &SyncSender<Item>, lost: &mut bool, frame: Frame) {
    if *lost {
        if tx.try_send(Ok(Input::Gap)).is_err() {
            return;
        }
        *lost = false;
    }
    *lost = tx.try_send(Ok(Input::Frame(frame))).is_err();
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
    let mut lost = false;
    Ok(device.build_input_stream(
        config.into(),
        move |data: &[T], _| {
            lost |= hiccup.swap(false, Ordering::Relaxed);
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
                        deliver(&tx, &mut lost, frame);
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
fn dropped_frame_leaves_a_marker_where_audio_is_missing() {
    let (tx, rx) = sync_channel(2);
    let mut lost = false;
    for n in 1..=3 {
        deliver(&tx, &mut lost, [n as f32; FRAME_SIZE]);
    }
    assert!(lost);
    let mut seen = Vec::new();
    seen.extend(rx.try_iter());
    deliver(&tx, &mut lost, [4.; FRAME_SIZE]);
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
