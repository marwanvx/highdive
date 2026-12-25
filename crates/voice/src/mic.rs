#[cfg(windows)]
use super::SpeechError;
use super::{FRAME_SIZE, Final, Frame, Input, Mode, Recognizer, Result, TalkFeedback};
use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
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

        let open = move || open(tx.clone(), hiccup.clone());
        let mut stream = Some(open()?);
        // Open the feedback session only once input is ready, even before speech.
        feedback(TalkFeedback::Level(0));
        // `stream` outlives the inputs, so the audio thread never waits on a full queue nobody reads.
        let inputs = follow(rx, PATIENCE, || {
            // Its audio thread may be waiting to report a second error, so it is not joined here.
            if let Some(old) = stream.take() {
                thread::spawn(move || drop(old));
            }
            stream = Some(open()?);
            Ok(())
        });
        self.run(inputs, Mode::Microphone(&mut feedback), push_to_talk, emit)
    }
}

/// How long a stream may send nothing at all. WASAPI delivers silence too, so this only passes
/// when a stream is dead; ALSA keeps its own errors.
const PATIENCE: Duration = if cfg!(windows) {
    Duration::from_secs(5)
} else {
    Duration::MAX
};

/// The default microphone, started.
#[cfg(not(windows))]
fn open(tx: SyncSender<Item>, hiccup: Arc<AtomicBool>) -> Result<cpal::Stream> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("no default microphone")?;
    start(&device, tx, hiccup, None)
}

/// The default microphone, started. Each way it cannot be has its own `SpeechError`.
#[cfg(windows)]
fn open(tx: SyncSender<Item>, hiccup: Arc<AtomicBool>) -> Result<cpal::Stream> {
    use crate::windows::microphone_blocked;
    // Asked first: a blocked microphone opens on some versions and then records only silence.
    if microphone_blocked() {
        return Err(SpeechError::MicrophoneBlocked.into());
    }
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(SpeechError::NoMicrophone)?;
    start(&device, tx, hiccup, Some(Duration::from_secs(10))).map_err(|error| {
        use std::io::Write as _;
        let _ = writeln!(
            std::io::stderr(),
            "highdive: the microphone did not open: {error}"
        );
        match error.downcast_ref::<cpal::Error>().map(cpal::Error::kind) {
            _ if microphone_blocked() => SpeechError::MicrophoneBlocked,
            Some(ErrorKind::PermissionDenied) => SpeechError::MicrophoneBlocked,
            Some(ErrorKind::DeviceNotAvailable) => SpeechError::NoMicrophone,
            _ => SpeechError::Microphone,
        }
        .into()
    })
}

fn start(
    device: &cpal::Device,
    tx: SyncSender<Item>,
    hiccup: Arc<AtomicBool>,
    timeout: Option<Duration>,
) -> Result<cpal::Stream> {
    let config = device.default_input_config()?;
    let stream = match config.sample_format() {
        SampleFormat::F32 => capture::<f32>(device, config, tx, hiccup, timeout),
        SampleFormat::I16 => capture::<i16>(device, config, tx, hiccup, timeout),
        SampleFormat::I32 => capture::<i32>(device, config, tx, hiccup, timeout),
        SampleFormat::U16 => capture::<u16>(device, config, tx, hiccup, timeout),
        format => return Err(format!("unsupported microphone format {format}").into()),
    }?;
    stream.play()?;
    Ok(stream)
}

/// Windows never moves a stream to another device: it says the default changed or went away, and
/// the stream has to be opened again.
fn moved(kind: ErrorKind) -> bool {
    cfg!(windows)
        && matches!(
            kind,
            ErrorKind::StreamInvalidated | ErrorKind::DeviceNotAvailable
        )
}

/// What the stream and the talk key send. A moved device is reopened, with a gap where audio is
/// missing; a stream that goes silent ends listening instead of waiting forever.
fn follow(
    rx: Receiver<Item>,
    patience: Duration,
    mut reopen: impl FnMut() -> Result<()>,
) -> impl Iterator<Item = Result<Input>> {
    std::iter::from_fn(move || match rx.recv_timeout(patience) {
        Ok(Err(error)) if moved(error.kind()) => Some(reopen().map(|()| Input::Gap)),
        Ok(item) => Some(item.map_err(Into::into)),
        Err(RecvTimeoutError::Timeout) => Some(Err(super::SpeechError::Microphone.into())),
        Err(RecvTimeoutError::Disconnected) => None,
    })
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
    timeout: Option<Duration>,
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
        timeout,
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

#[test]
fn a_moved_device_is_reopened_on_windows_and_a_dead_stream_ends_listening() {
    let (tx, rx) = sync_channel(4);
    let mut reopened = 0;
    for kind in [ErrorKind::StreamInvalidated, ErrorKind::DeviceNotAvailable] {
        tx.send(Err(kind.into())).unwrap();
    }
    tx.send(Ok(Input::Key(true))).unwrap();
    let mut inputs = follow(rx, Duration::from_millis(20), || {
        reopened += 1;
        if reopened == 2 {
            return Err(super::SpeechError::NoMicrophone.into());
        }
        Ok(())
    });
    let first = inputs.next().unwrap();
    let second = inputs.next().unwrap();
    if cfg!(windows) {
        assert!(matches!(first, Ok(Input::Gap)));
        let error = second.err().unwrap();
        assert_eq!(
            error.downcast_ref(),
            Some(&super::SpeechError::NoMicrophone)
        );
    } else {
        // Elsewhere both errors end listening, as before.
        assert!(first.is_err() && second.is_err());
    }
    assert!(matches!(inputs.next(), Some(Ok(Input::Key(true)))));
    let error = inputs.next().unwrap().err().unwrap();
    assert_eq!(error.downcast_ref(), Some(&super::SpeechError::Microphone));
    drop(inputs);
    assert_eq!(reopened, if cfg!(windows) { 2 } else { 0 });
}

/// The error `open` gives here, which CI checks on a runner that has no microphone.
#[cfg(all(test, windows))]
fn refused() -> Option<super::SpeechError> {
    let started = std::time::Instant::now();
    let (tx, _rx) = sync_channel(64);
    let error = open(tx, Arc::default()).err().expect("a microphone opened");
    assert!(started.elapsed() < Duration::from_secs(15));
    eprintln!("{error} ({:?})", started.elapsed());
    error.downcast_ref().copied()
}

#[cfg(windows)]
#[test]
#[ignore = "needs a machine with no microphone that Windows allows to be used"]
fn no_microphone_is_named() {
    assert_eq!(refused(), Some(super::SpeechError::NoMicrophone));
}

#[cfg(windows)]
#[test]
#[ignore = "needs microphone access turned off in Windows' privacy settings"]
fn a_blocked_microphone_is_named() {
    assert_eq!(refused(), Some(super::SpeechError::MicrophoneBlocked));
}
