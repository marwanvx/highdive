//! First-run model recommendation from paced microphone-speed measurements.
use crate::{ENGLISH, budgets::MODEL_TAIL_P90_MS, machine, percentiles};
use highdive_voice::{Final, Recognizer, Result};
use std::time::Duration;

pub struct Measured {
    pub model: &'static str,
    pub correct: usize,
    pub total: usize,
    /// Speech end to final text: silence gate, backlog and final decode.
    pub p90_ms: f64,
    /// Every measured tail in clip order, for the report.
    pub tails_ms: Vec<u32>,
}

/// The most accurate model whose tail fits the budget; the larger one on a tie.
/// If none fits, the fastest measured model. Without any measured tail, no recommendation.
/// `results` runs from smallest to largest model.
/// This only advises: any supported model stays selectable in the config.
pub fn recommend(results: &[Measured]) -> Option<&Measured> {
    let measured = results.iter().filter(|m| m.p90_ms.is_finite());
    measured
        .clone()
        .filter(|m| m.p90_ms <= MODEL_TAIL_P90_MS)
        .max_by_key(|m| m.correct)
        .or_else(|| measured.min_by(|a, b| a.p90_ms.total_cmp(&b.p90_ms)))
}

fn single_complete_final(heard: &[(Final, Duration)]) -> Option<(&str, Duration)> {
    let [(result, tail)] = heard else {
        return None;
    };
    (!result.incomplete && !result.text.trim().is_empty()).then_some((&result.text, *tail))
}

fn measure(model: &'static str) -> Result<Measured> {
    let mut engine = Recognizer::with_model(model, "en")?;
    let mut correct = 0;
    let mut tails = Vec::new();
    // The first decode after loading is cold and says nothing about steady state.
    for (i, clip) in std::iter::once(&ENGLISH[0])
        .chain(ENGLISH.iter())
        .enumerate()
    {
        let mut heard = Vec::new();
        engine.replay_from(clip.wav, |result| {
            let tail = result.speech_end.elapsed();
            heard.push((result, tail));
            Ok(())
        })?;
        if i == 0 {
            continue;
        }
        if let Some((text, tail)) = single_complete_final(&heard) {
            let text = text
                .to_lowercase()
                .replace(|c: char| c.is_ascii_punctuation(), "");
            correct += usize::from(text.trim() == clip.expected);
            tails.push(tail);
        }
    }
    let tails_ms = tails.iter().map(|t| t.as_millis() as u32).collect();
    let p90_ms = if tails.is_empty() {
        f64::INFINITY
    } else {
        percentiles(&mut tails).1
    };
    Ok(Measured {
        model,
        correct,
        total: ENGLISH.len(),
        p90_ms,
        tails_ms,
    })
}

/// `highdive setup voice`: benchmark every installed English model, then recommend one. The clips
/// are English, so the figures are a guide to the speed of the same size in another language.
pub fn run() -> Result<()> {
    machine();
    // Other work slows decoding and would unfairly demote the larger models.
    if let Ok(load) = std::fs::read_to_string("/proc/loadavg") {
        let load: Vec<_> = load.split_whitespace().take(3).collect();
        println!(
            "load average (1/5/15 min): {}. Run this on an idle machine.",
            load.join(" ")
        );
    }
    let mut results = Vec::new();
    for model in ["tiny", "small", "medium"] {
        if !Recognizer::has_model(model, "en")? {
            continue;
        }
        println!("measuring {model} at microphone speed...");
        let result = measure(model)?;
        if result.tails_ms.is_empty() {
            println!(
                "{model:<7} 0/{} clips  no measurable final transcript",
                result.total
            );
        } else {
            println!(
                "{:<7} {}/{} clips  p90 speech end to final {:.0} ms  (all: {:?})",
                result.model, result.correct, result.total, result.p90_ms, result.tails_ms
            );
        }
        results.push(result);
    }
    if results.is_empty() {
        return Err("no English model installed; run: highdive setup voice download medium".into());
    }
    let best = recommend(&results).ok_or("no recommendation: none of the installed English models produced a measurable final transcript")?;
    println!(
        "Recommended: {} (tail budget {MODEL_TAIL_P90_MS:.0} ms). Set voice_model in the config to use it. Any installed model, or whisper, can be chosen instead.",
        best.model
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(model: &'static str, correct: usize, p90_ms: f64) -> Measured {
        Measured {
            model,
            correct,
            total: 6,
            p90_ms,
            tails_ms: vec![],
        }
    }

    #[test]
    fn most_accurate_fit_wins_and_ties_go_to_the_larger_model() {
        let all = [
            m("tiny", 5, 500.),
            m("small", 6, 700.),
            m("medium", 6, 900.),
        ];
        assert_eq!(recommend(&all).unwrap().model, "medium");
    }

    #[test]
    fn a_model_over_the_tail_budget_is_never_recommended() {
        let all = [
            m("tiny", 4, 500.),
            m("small", 5, 800.),
            m("medium", 6, 1400.),
        ];
        assert_eq!(recommend(&all).unwrap().model, "small");
    }

    #[test]
    fn nothing_fits_picks_the_fastest() {
        let all = [m("tiny", 6, 2500.), m("medium", 6, 1800.)];
        assert_eq!(recommend(&all).unwrap().model, "medium");
        assert!(recommend(&[]).is_none());
    }

    #[test]
    fn never_recommend_a_model_without_a_measured_final() {
        let missing = m("medium", 0, f64::INFINITY);
        assert!(recommend(std::slice::from_ref(&missing)).is_none());

        let all = [m("tiny", 0, 1400.), missing];
        assert_eq!(recommend(&all).unwrap().model, "tiny");
    }

    fn final_result(text: &str, incomplete: bool) -> Final {
        Final {
            speech_end: std::time::Instant::now(),
            text: text.into(),
            incomplete,
            talk_timed_out: false,
            error: None,
            confident: !incomplete,
            latency: Duration::ZERO,
        }
    }

    #[test]
    fn a_tail_requires_one_complete_nonempty_final() {
        let tail = Duration::from_millis(400);
        assert!(single_complete_final(&[(final_result("", true), tail)]).is_none());
        assert!(single_complete_final(&[(final_result("", false), tail)]).is_none());
        assert!(single_complete_final(&[(final_result("  ", false), tail)]).is_none());
        assert!(single_complete_final(&[(final_result("scroll down", true), tail)]).is_none());
        assert_eq!(
            single_complete_final(&[(final_result("scroll down", false), tail)]),
            Some(("scroll down", tail))
        );
    }

    #[test]
    fn a_complete_final_plus_a_failed_one_is_not_a_single_final() {
        let tail = Duration::from_millis(400);
        assert!(
            single_complete_final(&[
                (final_result("", true), tail),
                (final_result("scroll down", false), tail),
            ])
            .is_none()
        );
    }
}
