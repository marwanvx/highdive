//! Echo removal: what is being played is the reference, and it is taken out of what the
//! microphone hears, so a live model never takes its own voice for the user's.
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{EchoCanceller, HighPassFilter},
};

/// Both directions run at the microphone's rate, in the 10 ms blocks the canceller takes.
pub const RATE: u32 = 16000;
const BLOCK: usize = 160;

pub struct Echo {
    apm: AudioProcessing,
    played: Vec<f32>,
    heard: Vec<f32>,
}

impl Default for Echo {
    fn default() -> Self {
        let mono = StreamConfig::new(RATE, 1);
        let config = Config {
            echo_canceller: Some(EchoCanceller::default()),
            high_pass_filter: Some(HighPassFilter::default()),
            ..Config::default()
        };
        Self {
            apm: AudioProcessing::builder()
                .config(config)
                .capture_config(mono)
                .render_config(mono)
                .build(),
            played: Vec::new(),
            heard: Vec::new(),
        }
    }
}

impl Echo {
    /// What went to the speaker, in order.
    pub fn played(&mut self, audio: &[f32]) {
        self.played.extend_from_slice(audio);
        let mut out = [0.; BLOCK];
        let blocks = self.played.as_chunks::<BLOCK>().0;
        let whole = blocks.len() * BLOCK;
        for block in blocks {
            // Only a wrong length or rate fails, and both are fixed here.
            let _ = self.apm.process_render_f32(&[block], &mut [&mut out]);
        }
        self.played.drain(..whole);
    }

    /// What the microphone heard, with the echo taken out; whole blocks only.
    pub fn heard(&mut self, audio: &[f32]) -> Vec<f32> {
        self.heard.extend_from_slice(audio);
        let whole = self.heard.len() / BLOCK * BLOCK;
        let mut clean = vec![0.; whole];
        for (block, out) in self
            .heard
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .zip(clean.as_chunks_mut::<BLOCK>().0)
        {
            // Failing closed: a block that cannot be cleaned is silence, not an echo.
            let _ = self.apm.process_capture_f32(&[block], &mut [out]);
        }
        self.heard.drain(..whole);
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, FRAME_SIZE, Gate};

    fn speech(wav: &[u8]) -> Vec<f32> {
        let mut reader = hound::WavReader::new(wav).unwrap();
        assert_eq!(reader.spec().sample_rate, RATE);
        reader
            .samples::<i16>()
            .map(|s| f32::from(s.unwrap()) / 32768.)
            .collect()
    }

    fn looped(clip: &[f32], samples: usize) -> Vec<f32> {
        clip.iter().copied().cycle().take(samples).collect()
    }

    /// The speaker heard by the microphone: late, quieter, with a reflection and a little noise.
    fn room(played: &[f32]) -> Vec<f32> {
        let at = |n: usize, back: usize| n.checked_sub(back).map_or(0., |i| played[i]);
        let mut seed = 1u32;
        (0..played.len())
            .map(|n| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = f32::from((seed >> 16) as i16) / 32768. * 0.001;
                0.5 * at(n, 1280) + 0.15 * at(n, 2000) + noise
            })
            .collect()
    }

    fn run(played: &[f32], mic: &[f32]) -> Vec<f32> {
        let mut echo = Echo::default();
        let mut clean = Vec::new();
        for (p, m) in played.chunks(FRAME_SIZE).zip(mic.chunks(FRAME_SIZE)) {
            echo.played(p);
            clean.extend(echo.heard(m));
        }
        clean
    }

    fn power(x: &[f32]) -> f64 {
        x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len().max(1) as f64
    }

    fn onsets(audio: &[f32]) -> usize {
        let mut gate = Gate::default();
        audio
            .as_chunks::<FRAME_SIZE>()
            .0
            .iter()
            .filter(|f| gate.push(**f) == Some(Event::Onset))
            .count()
    }

    #[test]
    fn played_speech_does_not_come_back_as_the_users() {
        let played = looped(
            &speech(include_bytes!("../../tests/fixtures/en0.wav")),
            16000 * 12,
        );
        let mic = room(&played);
        assert!(onsets(&mic) > 0, "the echo alone sounds like speech");
        let clean = run(&played, &mic);
        // After the canceller has found the delay.
        let settled = 16000 * 3;
        let removed = 10. * (power(&mic[settled..]) / power(&clean[settled..])).log10();
        assert!(removed > 20., "only {removed:.1} dB of echo removed");
        assert_eq!(onsets(&clean[settled..]), 0);
    }

    #[test]
    fn speech_over_playback_survives() {
        let played = looped(
            &speech(include_bytes!("../../tests/fixtures/en0.wav")),
            16000 * 12,
        );
        let mut user = speech(include_bytes!("../../tests/fixtures/en0.wav"));
        // Another voice line than the one playing: backwards.
        user.reverse();
        user.truncate(16000 * 3);
        let start = 16000 * 6;
        let mut mic = room(&played);
        for (m, u) in mic[start..].iter_mut().zip(&user) {
            *m += u;
        }
        let clean = run(&played, &mic);
        let span = start..start + user.len();
        let kept = power(&clean[span]) / power(&user);
        assert!(kept > 0.25, "only {kept:.2} of the user's voice was kept");
        assert!(
            onsets(&clean[start..start + user.len()]) > 0,
            "no speech detected"
        );
    }
}
