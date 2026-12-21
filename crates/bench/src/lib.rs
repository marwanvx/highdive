use highdive_core::action::{Effect, Target, instant_scroll};
use highdive_core::commands::{Scroll, scroll};
use highdive_core::timeline::{RequestTimer, Stage, Timeline};
use highdive_voice::{Final, Recognizer, Result, replay_wav};
use std::{collections::BTreeMap, time::Duration};

struct Clip {
    wav: &'static [u8],
    recorded: &'static str,
    expected: &'static str,
    actions: &'static [Scroll],
}

const ENGLISH: &[Clip] = &[
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en0.wav"),
        recorded: "Scroll down",
        expected: "scroll down",
        actions: &[Scroll::Down],
    },
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en1.wav"),
        recorded: "Open youtube",
        expected: "open youtube",
        actions: &[],
    },
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en2.wav"),
        recorded: "Close this tab",
        expected: "close this tab",
        actions: &[],
    },
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en3.wav"),
        recorded: "Turn the volume up",
        expected: "turn the volume up",
        actions: &[],
    },
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en4.wav"),
        recorded: "Search for the weather in Cairo",
        expected: "search for the weather in cairo",
        actions: &[],
    },
    Clip {
        wav: include_bytes!("../../voice/tests/fixtures/en5.wav"),
        recorded: "Click the send button",
        expected: "click the send button",
        actions: &[],
    },
];

#[derive(Default)]
struct FakeDesktop {
    scrolls: Vec<Scroll>,
}

struct Trial {
    timeline: Timeline,
    transcript_ok: bool,
    actions_ok: bool,
}

fn request(input: Final, clip: &Clip) -> Trial {
    let mut timer = RequestTimer::new(input.speech_end);
    timer.mark(Stage::TranscriptFinal);
    let text = input
        .text
        .to_lowercase()
        .replace(|c: char| c.is_ascii_punctuation(), "");
    let direction = scroll(&input.text);
    timer.mark(Stage::RouteDecision);
    let mut desktop = FakeDesktop::default();
    let dispatched = direction.is_none_or(|direction| {
        instant_scroll(Target::Focused, direction, |authorized| {
            let action = authorized.into_action();
            if let (Target::Focused, Effect::Scroll(scroll)) = (action.target, action.effect) {
                desktop.scrolls.push(scroll);
                timer.mark(Stage::FirstAction);
            }
        })
        .is_ok()
    });
    let actions_ok = dispatched && desktop.scrolls == clip.actions;
    timer.mark(Stage::Verification);
    Trial {
        timeline: timer.finish(),
        transcript_ok: text.trim() == clip.expected,
        actions_ok,
    }
}

fn replay(clip: &Clip, engine: Option<&mut Recognizer>) -> Result<Vec<Trial>> {
    let mut trials = Vec::new();
    replay_wav(clip.wav, engine, clip.recorded, |input| {
        trials.push(request(input, clip))
    })?;
    Ok(trials)
}

fn percentiles(values: &mut [Duration]) -> (f64, f64) {
    values.sort_unstable();
    let n = values.len();
    let ms = |i: usize| values[i].as_secs_f64() * 1000.;
    (
        (ms((n - 1) / 2) + ms(n / 2)) / 2.,
        ms((9 * n).div_ceil(10) - 1),
    )
}

fn machine() {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = cpu
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.trim() == "model name")
        .map(|(_, value)| value.trim())
        .unwrap_or(std::env::consts::ARCH);
    let physical = cpu
        .split("\n\n")
        .filter_map(|block| {
            let field = |key| {
                block
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(name, _)| name.trim() == key)
                    .map(|(_, value)| value.trim())
            };
            Some((field("physical id")?, field("core id")?))
        })
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let physical = if physical == 0 {
        "unknown".into()
    } else {
        physical.to_string()
    };
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    let avx2 = std::is_x86_feature_detected!("avx2");
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    let avx2 = false;
    println!(
        "CPU: {model} | physical cores: {physical} | available logical cores: {cores} | AVX2: {}",
        if avx2 { "yes" } else { "no" }
    );
}

pub fn run() -> Result<()> {
    machine();
    let mut engine = Recognizer::installed()?
        .then(Recognizer::load)
        .transpose()?;
    println!(
        "English replay (unpaced WAVs, fake desktop, {})",
        if engine.is_some() {
            "Moonshine"
        } else {
            "recorded transcripts"
        }
    );
    let mut samples = BTreeMap::<Stage, (Vec<Duration>, Vec<Duration>)>::new();
    let mut transcripts = 0;
    let mut actions = 0;
    #[cfg(target_os = "linux")]
    let mut publish = std::env::var_os("XDG_RUNTIME_DIR").is_some();
    for clip in ENGLISH {
        let trials = replay(clip, engine.as_mut())?;
        if let [trial] = trials.as_slice() {
            transcripts += usize::from(trial.transcript_ok);
            actions += usize::from(trial.actions_ok);
        }
        for trial in trials {
            for (stage, delta, elapsed) in trial.timeline.stages() {
                let (durations, offsets) = samples.entry(stage).or_default();
                durations.push(delta);
                offsets.push(elapsed);
            }
            #[cfg(target_os = "linux")]
            if publish && let Err(err) = highdive_core::publish(trial.timeline) {
                if !matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) {
                    eprintln!("could not publish timeline: {err}");
                }
                publish = false;
            }
        }
    }
    let total = ENGLISH.len();
    if engine.is_some() {
        println!("English transcription accuracy: {transcripts}/{total}");
    } else {
        println!("English transcription accuracy: unavailable (Moonshine missing)");
    }
    println!(
        "English gate + action accuracy: {actions}/{total} (one final, expected scroll or no action)"
    );
    println!(
        "stage                 median ms      p90 ms   elapsed median ms   elapsed p90 ms    n"
    );
    for (stage, (mut values, mut offsets)) in samples {
        let (elapsed, elapsed_p90) = percentiles(&mut offsets);
        let (median, p90) = percentiles(&mut values);
        println!(
            "{:<20} {:>10.6}  {:>10.6}  {elapsed:>18.6}  {elapsed_p90:>15.6}  {:>3}",
            stage.name(),
            median,
            p90,
            values.len()
        );
    }
    Ok(())
}

pub mod budgets;
pub mod recommend;

#[cfg(test)]
mod tests {
    use super::*;
    use Stage::*;

    #[test]
    fn replay_records_only_applicable_stages() {
        for (i, clip) in ENGLISH.iter().enumerate() {
            let trials = replay(clip, None).unwrap();
            assert_eq!(trials.len(), 1);
            let trial = &trials[0];
            assert!(trial.transcript_ok && trial.actions_ok && trial.timeline.valid());
            let mut expected = vec![EndOfSpeech, TranscriptFinal, RouteDecision];
            if i == 0 {
                expected.push(FirstAction);
            }
            expected.push(Verification);
            assert!(trial.timeline.stages().map(|s| s.0).eq(expected));
        }
    }

    #[test]
    fn wrong_direction_fails_both_scores() {
        let trial = request(
            Final {
                text: "Scroll up.".into(),
                speech_end: std::time::Instant::now(),
                incomplete: false,
                talk_timed_out: false,
                error: None,
                confident: true,
                latency: Duration::ZERO,
            },
            &ENGLISH[0],
        );
        assert!(!trial.actions_ok && !trial.transcript_ok);
    }

    #[test]
    fn median_and_nearest_rank_p90() {
        let mut values = [10, 1, 3, 7, 9, 2, 8, 4, 5, 6].map(Duration::from_millis);
        assert_eq!(percentiles(&mut values), (5.5, 9.));
        assert_eq!(percentiles(&mut values[..1]), (1., 1.));
    }

    fn check_median(clip: usize, stage: Stage, budget: u64, samples: &mut [Duration]) {
        let (median, _) = percentiles(samples);
        let limit = budget as f64 * 1.2;
        println!(
            "en{clip} {} median {median:.6} ms (budget {budget} ms)",
            stage.name()
        );
        assert!(
            median <= limit,
            "en{clip} {} median {median:.6} ms exceeds {limit:.1} ms (budget {budget} ms + 20%)",
            stage.name()
        );
    }

    #[test]
    #[should_panic(expected = "route_decision median 1.200001 ms exceeds")]
    fn regression_names_stage_above_inclusive_limit() {
        let mut samples = [Duration::from_micros(1200); 20];
        check_median(0, RouteDecision, 1, &mut samples);
        samples.fill(Duration::from_nanos(1_200_001));
        check_median(0, RouteDecision, 1, &mut samples);
    }

    #[test]
    #[ignore = "run separately from parallel tests to reduce timing noise"]
    fn replay_latency_budget() {
        const RUNS: usize = 20;
        for (i, clip) in ENGLISH.iter().enumerate() {
            let mut samples = BTreeMap::<Stage, Vec<Duration>>::new();
            for _ in 0..RUNS {
                let trials = replay(clip, None).unwrap();
                assert_eq!(trials.len(), 1, "en{i}");
                let trial = &trials[0];
                assert!(trial.actions_ok && trial.transcript_ok, "en{i}");
                for (stage, delta, _) in trial.timeline.stages() {
                    samples.entry(stage).or_default().push(delta);
                }
            }
            for (stage, mut values) in samples {
                assert_eq!(values.len(), RUNS, "en{i} {}", stage.name());
                check_median(i, stage, budgets::replay_ms(stage), &mut values);
            }
        }
    }
}
