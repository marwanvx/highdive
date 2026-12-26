//! A spoken request as the model gets it: the user's voice itself, with no transcript. It is held in
//! memory only, never written to disk or logged.
use crate::engine::Image;
use std::{fmt, sync::Arc};

/// What the bar shows where it would show the words.
pub const VOICE_REQUEST: &str = "Voice request";
/// The text that goes to the model beside the recording.
pub const IN_RECORDING: &str = "The user's words are in the attached recording.";

const HEADER: usize = 44;
/// Five minutes of 16 kHz mono 16-bit samples.
const MAX_PCM: usize = 5 * 60 * 16_000 * 2;
pub(crate) const MAX_WAV: usize = HEADER + MAX_PCM;

/// The one WAV header accepted: 16 kHz, mono, 16-bit PCM.
fn header(pcm: usize) -> [u8; HEADER] {
    let mut h = [0; HEADER];
    let fields: [(usize, &[u8]); 13] = [
        (0, b"RIFF"),
        (4, &(36 + pcm as u32).to_le_bytes()),
        (8, b"WAVE"),
        (12, b"fmt "),
        (16, &16u32.to_le_bytes()),
        (20, &1u16.to_le_bytes()),
        (22, &1u16.to_le_bytes()),
        (24, &16_000u32.to_le_bytes()),
        (28, &32_000u32.to_le_bytes()),
        (32, &2u16.to_le_bytes()),
        (34, &16u16.to_le_bytes()),
        (36, b"data"),
        (40, &(pcm as u32).to_le_bytes()),
    ];
    for (at, bytes) in fields {
        h[at..at + bytes.len()].copy_from_slice(bytes);
    }
    h
}

#[derive(Clone, PartialEq, Eq)]
pub struct Recording(Arc<[u8]>);

impl Recording {
    /// None unless these bytes are a whole WAV of that format, no longer than five minutes.
    pub fn new(wav: Vec<u8>) -> Option<Self> {
        let pcm = wav.len().checked_sub(HEADER)?;
        (pcm > 0 && pcm <= MAX_PCM && pcm.is_multiple_of(2) && wav[..HEADER] == header(pcm))
            .then(|| Self(wav.into()))
    }

    /// 16 kHz mono samples; None when empty or too long.
    pub fn from_pcm(samples: &[i16]) -> Option<Self> {
        let mut wav = header(samples.len() * 2).to_vec();
        wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        Self::new(wav)
    }

    pub fn wav(&self) -> &[u8] {
        &self.0
    }

    pub fn data_url(&self) -> String {
        Image {
            mime: "audio/wav",
            bytes: self.0.to_vec(),
        }
        .data_url()
    }
}

/// The length only: what was said stays out of logs.
impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Recording({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_short_16_khz_mono_wav_is_a_recording() {
        let good = Recording::from_pcm(&[1, -1]).unwrap();
        assert_eq!(good.wav().len(), 48);
        assert_eq!(Recording::new(good.wav().to_vec()), Some(good.clone()));
        assert!(good.data_url().starts_with("data:audio/wav;base64,UklGR"));
        let mut stereo = good.wav().to_vec();
        stereo[22] = 2;
        let mut cut = good.wav().to_vec();
        cut.pop();
        for bad in [stereo, cut, b"not a wav".to_vec(), header(0).to_vec()] {
            assert_eq!(Recording::new(bad), None);
        }
        assert!(Recording::from_pcm(&vec![0; MAX_PCM / 2]).is_some());
        assert!(Recording::from_pcm(&vec![0; MAX_PCM / 2 + 1]).is_none());
    }
}
