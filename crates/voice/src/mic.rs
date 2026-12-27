#[cfg(windows)]
use super::SpeechError;
use super::{
    Control, Engine, FRAME_SIZE, Final, Frame, Input, Mode, Recognizer, Result, TalkFeedback,
    Utterance,
};
use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel},
    },
    thread,
    time::Duration,
};

pub(crate) type Item = std::result::Result<Input, cpal::Error>;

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
    /// The microphone is open only while the talk key is held or the mic button is on.
    pub fn listen(
        &mut self,
        controls: Receiver<Control>,
        emit: impl FnMut(Final) -> Result<()> + Send,
    ) -> Result<()> {
        self.listen_with_feedback(controls, emit, |_| {})
    }

    pub fn listen_with_feedback(
        &mut self,
        controls: Receiver<Control>,
        emit: impl FnMut(Final) -> Result<()> + Send,
        feedback: impl FnMut(TalkFeedback),
    ) -> Result<()> {
        let (tx, rx) = sync_channel(64);
        let hiccup = Arc::new(AtomicBool::new(false));
        forward(controls, tx.clone(), hiccup.clone());
        let open = move || open(tx.clone(), hiccup.clone());
        let feedback = RefCell::new(feedback);
        // A level says the device is open, even before speech.
        let ready = || (feedback.borrow_mut())(TalkFeedback::Level(0));
        // Its audio thread may be waiting to report a second error, so it is not joined here.
        let close = |stream: cpal::Stream| drop(thread::spawn(move || drop(stream)));
        let inputs = follow(rx, PATIENCE, IDLE, open, close, ready);
        let mut hook = |event| (feedback.borrow_mut())(event);
        self.run(inputs, Mode::Microphone(&mut hook), false, emit)
    }

    /// A recognizer whose model is loaded when first needed, so that an idle listener is cheap.
    /// The returned call starts loading early; audio heard meanwhile waits in the queue.
    pub fn deferred(
        load: impl FnOnce() -> Result<Self> + Send + 'static,
    ) -> (Self, impl Fn() + Send + Sync + 'static) {
        let (go, wanted) = channel::<()>();
        let (loaded, model) = channel();
        thread::spawn(move || {
            if wanted.recv().is_ok() {
                let _ = loaded.send(load().map(|r| r.engine).map_err(|e| e.to_string()));
            }
        });
        let engine = Self::around(Box::new(Deferred {
            go: go.clone(),
            model,
            engine: None,
        }));
        (engine, move || {
            let _ = go.send(());
        })
    }
}

struct Deferred {
    go: Sender<()>,
    model: Receiver<std::result::Result<Box<dyn Engine>, String>>,
    engine: Option<Box<dyn Engine>>,
}

impl Engine for Deferred {
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        if self.engine.is_none() {
            let _ = self.go.send(());
            self.engine = Some(self.model.recv()??);
        }
        self.engine.as_mut().ok_or("no speech model")?.begin()
    }

    fn release(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.release();
        }
    }
}

fn forward(controls: Receiver<Control>, tx: SyncSender<Item>, lost: Arc<AtomicBool>) {
    thread::spawn(move || {
        for control in controls {
            if !queue_control(&tx, &lost, control) {
                return;
            }
        }
        let _ = queue_control(&tx, &lost, Control::Lost);
    });
}

/// A loaded model is freed after this long with the microphone closed.
const IDLE: Duration = Duration::from_secs(600);

/// How long a stream may send nothing at all. WASAPI delivers silence too, so this only passes
/// when a stream is dead; ALSA keeps its own errors.
const PATIENCE: Duration = if cfg!(windows) {
    Duration::from_secs(5)
} else {
    Duration::MAX
};

#[cfg(not(windows))]
pub(crate) fn open(tx: SyncSender<Item>, hiccup: Arc<AtomicBool>) -> Result<cpal::Stream> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("no default microphone")?;
    start(&device, tx, hiccup, None)
}

#[cfg(windows)]
pub(crate) fn open(tx: SyncSender<Item>, hiccup: Arc<AtomicBool>) -> Result<cpal::Stream> {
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

/// What the stream, the talk key and the mic button send. The device is opened before the input
/// that needs it is passed on, and closed once neither does. A moved device is reopened, with a gap
/// where audio is missing; a stream that goes silent ends listening instead of waiting forever.
pub(crate) fn follow<S>(
    rx: Receiver<Item>,
    patience: Duration,
    idle: Duration,
    mut open: impl FnMut() -> Result<S>,
    mut close: impl FnMut(S),
    mut ready: impl FnMut(),
) -> impl Iterator<Item = Result<Input>> {
    let (mut key, mut mic) = (false, false);
    let mut stream = None;
    // The device was open since the last time it was said to be long closed.
    let mut used = false;
    std::iter::from_fn(move || {
        let patience = match &stream {
            Some(_) => patience,
            None if used => idle,
            None => Duration::MAX,
        };
        let item = match rx.recv_timeout(patience) {
            Err(RecvTimeoutError::Timeout) if stream.is_none() => {
                used = false;
                return Some(Ok(Input::Idle));
            }
            Ok(Err(error)) if moved(error.kind()) => {
                if let Some(old) = stream.take() {
                    close(old);
                }
                Ok(Input::Gap)
            }
            Ok(item) => item.map_err(Into::into),
            Err(RecvTimeoutError::Timeout) => Err(super::SpeechError::Microphone.into()),
            Err(RecvTimeoutError::Disconnected) => return None,
        };
        match &item {
            Ok(Input::Key(down)) => key = *down,
            Ok(Input::Open(on)) => mic = *on,
            Ok(Input::Cancel) => key = false,
            Ok(Input::Frame(_) | Input::Gap | Input::Idle) => {}
            Err(_) => return Some(item),
        }
        if !(key || mic) {
            if let Some(old) = stream.take() {
                close(old);
            }
        } else if stream.is_none() {
            match open() {
                Ok(new) => {
                    stream = Some(new);
                    used = true;
                }
                Err(error) => return Some(Err(error)),
            }
            ready();
        }
        Some(item)
    })
}

fn queue_control(tx: &SyncSender<Item>, lost: &AtomicBool, control: Control) -> bool {
    let (input, ends) = match control {
        Control::Key(down) => (Input::Key(down), !down),
        Control::Open(on) => (Input::Open(on), !on),
        Control::Lost => (Input::Cancel, false),
    };
    if ends && lost.swap(false, Ordering::SeqCst) && tx.send(Ok(Input::Gap)).is_err() {
        return false;
    }
    tx.send(Ok(input)).is_ok()
}

fn recoverable(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    )
}

/// After these the utterance in flight is spoiled.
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
    let mut resampler = crate::resample::Resampler::new(rate);
    Ok(device.build_input_stream(
        config.into(),
        move |data: &[T], _| {
            // Mix the interleaved channels, then filter down to 16 kHz.
            for samples in data.chunks_exact(channels) {
                let sum: f32 = samples.iter().map(|s| s.to_sample::<f32>()).sum();
                if let Some(sample) = resampler.push(sum / channels as f32) {
                    frame[index] = sample;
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
    assert!(queue_control(&tx, &lost, Control::Key(false)));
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
    tx.send(Ok(Input::Open(true))).unwrap();
    tx.send(Err(ErrorKind::StreamInvalidated.into())).unwrap();
    let opened = std::cell::Cell::new(0);
    let mut inputs = follow(
        rx,
        Duration::from_millis(20),
        Duration::MAX,
        || {
            opened.set(opened.get() + 1);
            Ok(())
        },
        drop,
        || {},
    );
    assert!(matches!(inputs.next(), Some(Ok(Input::Open(true)))));
    let moved = inputs.next().unwrap();
    if cfg!(windows) {
        assert!(matches!(moved, Ok(Input::Gap)));
        assert_eq!(opened.get(), 2);
    } else {
        // Elsewhere the error ends listening.
        assert!(moved.is_err());
    }
    let error = inputs.next().unwrap().err().unwrap();
    assert_eq!(error.downcast_ref(), Some(&super::SpeechError::Microphone));
}

#[cfg(test)]
mod lifecycle {
    use super::*;
    use std::{cell::Cell, sync::Mutex};

    /// Runs the controls through `follow` and says after each one whether the device is open.
    fn device(controls: &[Control]) -> (Vec<bool>, usize) {
        let (tx, rx) = sync_channel(64);
        let lost = AtomicBool::new(false);
        for &control in controls {
            assert!(queue_control(&tx, &lost, control));
        }
        drop(tx);
        let (open, opened) = (Cell::new(false), Cell::new(0));
        let inputs = follow(
            rx,
            Duration::MAX,
            Duration::MAX,
            || {
                open.set(true);
                opened.set(opened.get() + 1);
                Ok(())
            },
            |()| open.set(false),
            || {},
        );
        let seen = inputs.map(|_| open.get()).collect();
        (seen, opened.get())
    }

    #[test]
    fn the_microphone_is_open_only_while_the_key_is_held_or_the_mic_is_on() {
        use Control::{Key, Lost, Open};
        assert_eq!(device(&[]), (vec![], 0));
        assert_eq!(device(&[Key(true), Key(false)]), (vec![true, false], 1));
        assert_eq!(device(&[Open(true), Open(false)]), (vec![true, false], 1));
        assert_eq!(device(&[Key(true), Lost]), (vec![true, false], 1));
        // A hold while the mic is on, and the mic turned off during a hold: one device.
        assert_eq!(
            device(&[Open(true), Key(true), Key(false), Open(false)]),
            (vec![true, true, true, false], 1)
        );
        assert_eq!(
            device(&[Key(true), Open(true), Open(false), Key(false)]),
            (vec![true, true, true, false], 1)
        );
    }

    struct Fake;
    impl Engine for Fake {
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Ok(Box::new(Fake))
        }
    }
    impl Utterance for Fake {
        fn feed(&mut self, _: &[f32]) -> Result<()> {
            Ok(())
        }
        fn update(&mut self) -> Result<String> {
            Ok(String::new())
        }
        fn finish(self: Box<Self>) -> Result<String> {
            Ok("scroll down".into())
        }
    }

    enum Step {
        Do(Control),
        Say,
    }

    /// Finals from a session on a fake device, which hears nothing while it is closed.
    fn session(engine: &mut Recognizer, steps: &[Step]) -> usize {
        let speech: Vec<_> = crate::wav_frames(&include_bytes!("../tests/fixtures/en0.wav")[..])
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let (tx, rx) = sync_channel(4096);
        let lost = AtomicBool::new(false);
        let open = &Mutex::new(false);
        let mut steps = steps.iter();
        let mut inputs = follow(
            rx,
            Duration::MAX,
            Duration::MAX,
            || {
                *open.lock().unwrap() = true;
                Ok(())
            },
            |()| *open.lock().unwrap() = false,
            || {},
        );
        let mut queued = 0usize;
        // One step at a time, so the device's state at each step is the one a user would meet.
        let paced = std::iter::from_fn(move || {
            while queued == 0 {
                let step = steps.next()?;
                match step {
                    Step::Do(control) => {
                        assert!(queue_control(&tx, &lost, *control));
                        queued = 1;
                    }
                    Step::Say => {
                        assert!(*open.lock().unwrap(), "spoke to a closed microphone");
                        let silence =
                            (0..crate::turn::ENGINE_SILENT).map(|_| Input::Frame([0.; FRAME_SIZE]));
                        for input in speech.iter().cloned().chain(silence) {
                            tx.send(Ok(input)).unwrap();
                            queued += 1;
                        }
                    }
                }
            }
            queued -= 1;
            inputs.next()
        });
        let mut finals = 0;
        engine
            .run(paced, Mode::Microphone(&mut |_| {}), false, |result| {
                assert!(!result.incomplete);
                finals += 1;
                Ok(())
            })
            .unwrap();
        finals
    }

    use Step::{Do, Say};
    const MIC_ON: Step = Do(Control::Open(true));
    const MIC_OFF: Step = Do(Control::Open(false));
    const PRESS: Step = Do(Control::Key(true));
    const RELEASE: Step = Do(Control::Key(false));

    fn fake() -> Recognizer {
        Recognizer::around(Box::new(Fake))
    }

    #[test]
    fn the_button_alone_hears_every_request_without_a_key() {
        assert_eq!(session(&mut fake(), &[MIC_ON, Say, Say, MIC_OFF]), 2);
    }

    #[test]
    fn the_key_alone_works_from_idle() {
        let steps = [PRESS, Say, RELEASE, PRESS, Say, RELEASE];
        assert_eq!(session(&mut fake(), &steps), 2);
    }

    #[test]
    fn the_key_and_the_button_interleave() {
        let steps = [
            MIC_ON, Say, PRESS, Say, RELEASE, Say, MIC_OFF, PRESS, Say, RELEASE,
        ];
        assert_eq!(session(&mut fake(), &steps), 4);
    }

    /// Counts how often it was freed.
    struct Held(Arc<std::sync::atomic::AtomicUsize>);
    impl Engine for Held {
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Ok(Box::new(Fake))
        }
        fn release(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_model_is_freed_once_the_microphone_has_long_been_closed() {
        let freed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = freed.clone();
        let (mut engine, _warm) =
            Recognizer::deferred(move || Ok(Recognizer::around(Box::new(Held(count)))));
        // Loaded, as after a first request.
        drop(engine.engine.begin().unwrap());
        let (tx, rx) = sync_channel(64);
        let mut inputs = follow(
            rx,
            Duration::MAX,
            Duration::from_millis(50),
            || Ok(()),
            |()| {},
            || {},
        );
        let user = thread::spawn(move || {
            for input in [Input::Key(true), Input::Key(false)] {
                tx.send(Ok(input)).unwrap();
            }
            thread::sleep(Duration::from_millis(300));
        });
        let mut said = 0;
        let paced = std::iter::from_fn(|| {
            let item = inputs.next()?;
            said += usize::from(matches!(item, Ok(Input::Idle)));
            Some(item)
        });
        engine
            .run(paced, Mode::Microphone(&mut |_| {}), false, |_| Ok(()))
            .unwrap();
        user.join().unwrap();
        assert_eq!((said, freed.load(Ordering::SeqCst)), (1, 1));
    }

    #[test]
    fn a_model_is_loaded_once_when_first_needed_and_nothing_said_meanwhile_is_lost() {
        let loads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = loads.clone();
        let (mut engine, _warm) = Recognizer::deferred(move || {
            count.fetch_add(1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(200));
            Ok(fake())
        });
        assert_eq!(loads.load(Ordering::SeqCst), 0);
        assert_eq!(session(&mut engine, &[MIC_ON, Say, Say, MIC_OFF]), 2);
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }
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
