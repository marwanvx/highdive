//! A microphone's or a voice's rate down to 16 kHz through a windowed-sinc low-pass, so that nothing above
//! 8 kHz folds into the speech band. Everything is built before the stream starts: `push` runs on
//! the audio thread and allocates nothing.
use std::f64::consts::PI;

const OUT: u32 = 16000;
/// Half the filter, in output samples. With a Hamming window the response falls from flat at
/// 7 kHz to more than 50 dB down at 9 kHz.
const HALF: f64 = 26.;

pub(crate) struct Resampler {
    rate: u32,
    /// One set of weights per position of an output between two input samples.
    weights: Vec<f32>,
    /// Input samples per output.
    taps: usize,
    step: u32,
    /// The last `taps` inputs, stored twice so that they are always one slice.
    history: Vec<f32>,
    next: usize,
    phase: u32,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Resampler {
    /// `rate` is at least 16 kHz.
    pub(crate) fn new(rate: u32) -> Self {
        let step = gcd(rate, OUT);
        // Half the filter in input samples.
        let half = (HALF * f64::from(rate) / f64::from(OUT)).ceil();
        let taps = 2 * half as usize + 2;
        let cutoff = 0.5 * f64::from(OUT) / f64::from(rate);
        let phases = (OUT / step) as usize;
        let mut weights = Vec::with_capacity(phases * taps);
        for phase in 0..phases {
            let late = (phase as u32 * step) as f64 / f64::from(OUT);
            // Oldest input first. The output lies `half + late` inputs before the newest.
            let row: Vec<f64> = (0..taps)
                .rev()
                .map(|age| {
                    let x = half + late - age as f64;
                    if x.abs() > half {
                        return 0.;
                    }
                    let sinc = if x == 0. {
                        1.
                    } else {
                        (2. * PI * cutoff * x).sin() / (2. * PI * cutoff * x)
                    };
                    2. * cutoff * sinc * (0.54 + 0.46 * (PI * x / half).cos())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            weights.extend(row.iter().map(|w| (w / sum) as f32));
        }
        Self {
            rate,
            weights,
            taps,
            step,
            history: vec![0.; 2 * taps],
            next: 0,
            phase: 0,
        }
    }

    /// Takes one input sample; an output when one is due.
    pub(crate) fn push(&mut self, sample: f32) -> Option<f32> {
        if self.rate == OUT {
            return Some(sample);
        }
        self.history[self.next] = sample;
        self.history[self.next + self.taps] = sample;
        self.next = (self.next + 1) % self.taps;
        self.phase += OUT;
        if self.phase < self.rate {
            return None;
        }
        self.phase -= self.rate;
        let row = (self.phase / self.step) as usize * self.taps;
        let inputs = &self.history[self.next..self.next + self.taps];
        Some(
            self.weights[row..row + self.taps]
                .iter()
                .zip(inputs)
                .map(|(w, x)| w * x)
                .sum(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The level of a tone after resampling, in dB relative to what went in.
    fn gain(rate: u32, hz: f64) -> f64 {
        let mut resampler = Resampler::new(rate);
        let out: Vec<f32> = (0..rate)
            .filter_map(|n| {
                let t = f64::from(n) / f64::from(rate);
                resampler.push((2. * PI * hz * t).sin() as f32)
            })
            .collect();
        assert_eq!(out.len(), OUT as usize, "one second in, one second out");
        let steady = &out[1000..];
        let power = steady.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / steady.len() as f64;
        10. * (power / 0.5).log10()
    }

    #[test]
    fn speech_passes_flat_and_nothing_above_it_folds_in() {
        for rate in [24000, 44100, 48000, 96000] {
            for hz in [1000., 2000., 3000., 4000., 5000., 6000., 6500., 7000.] {
                let db = gain(rate, hz);
                assert!(db.abs() < 1., "{rate} Hz: {hz} Hz at {db:.2} dB");
            }
            let mut hz = 9000.;
            while hz < f64::from(rate) / 2. {
                let db = gain(rate, hz);
                assert!(db < -40., "{rate} Hz: {hz} Hz at {db:.1} dB");
                hz += 370.;
            }
        }
    }

    #[test]
    fn sixteen_khz_is_passed_through() {
        let mut resampler = Resampler::new(OUT);
        assert_eq!(resampler.push(0.25), Some(0.25));
    }
}
