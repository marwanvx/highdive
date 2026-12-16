use super::{FRAME_SIZE, Final, Frame, Recognizer, Result};
use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::sync::mpsc::{SyncSender, sync_channel};

impl Recognizer {
    pub fn listen(&mut self, emit: impl FnMut(Final) -> Result<()> + Send) -> Result<()> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("no default microphone")?;
        let config = device.default_input_config()?;
        let (tx, rx) = sync_channel(64);
        let stream = match config.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, config, tx),
            SampleFormat::I16 => capture::<i16>(&device, config, tx),
            SampleFormat::I32 => capture::<i32>(&device, config, tx),
            SampleFormat::U16 => capture::<u16>(&device, config, tx),
            format => return Err(format!("unsupported microphone format {format}").into()),
        }?;
        stream.play()?;
        self.run(
            rx.into_iter().map(|item| item.map_err(Into::into)),
            super::Mode::Live,
            emit,
        )
    }
}

fn recoverable(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::Xrun | ErrorKind::RealtimeDenied)
}

fn capture<T: cpal::SizedSample>(
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
    tx: SyncSender<std::result::Result<Frame, cpal::Error>>,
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
                        // Drop on overload instead of blocking the audio thread on inference.
                        let _ = tx.try_send(Ok(frame));
                        index = 0;
                    }
                }
            }
        },
        move |err| {
            if !recoverable(err.kind()) {
                let _ = errors.send(Err(err));
            }
        },
        None,
    )?)
}

#[test]
fn xrun_is_nonfatal() {
    assert!(recoverable(ErrorKind::Xrun));
    assert!(!recoverable(ErrorKind::DeviceNotAvailable));
}
