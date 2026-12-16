//! Moonshine reports no probabilities, so doubt comes from what a transcript cannot
//! plausibly be. These rules reject hallucinated text, not misheard but fluent words.
use std::{collections::HashMap, time::Duration};

/// A spoken command is never shorter than this.
const MIN_SPEECH: Duration = Duration::from_millis(250);
/// Letters per second of voiced audio. Fluent speech runs about 8 to 25.
const RATE: std::ops::RangeInclusive<f32> = 2.0..=40.0;

pub(crate) fn plausible(text: &str, voiced: Duration) -> bool {
    let letters = text.chars().filter(|c| !c.is_whitespace()).count();
    if voiced < MIN_SPEECH || !RATE.contains(&(letters as f32 / voiced.as_secs_f32())) {
        return false;
    }
    // Decoders loop on noise: "the the the the".
    let words: Vec<_> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    let mut counts = HashMap::new();
    for word in &words {
        *counts.entry(word).or_insert(0) += 1;
    }
    if words.len() >= 4 && counts.values().any(|&n| n * 2 > words.len()) {
        return false;
    }
    // Replacement characters and stray symbols mean the decoder lost the thread.
    let odd = text
        .chars()
        .filter(|c| {
            !(c.is_alphanumeric() || c.is_whitespace() || ".,!?'-\u{60c}\u{61f}".contains(*c))
        })
        .count();
    odd * 5 <= text.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str, secs: f32) -> bool {
        plausible(text, Duration::from_secs_f32(secs))
    }

    #[test]
    fn ordinary_commands_pass_in_both_languages() {
        assert!(ok("Scroll down.", 0.7));
        assert!(ok("Search for the weather in Cairo", 2.2));
        assert!(ok("افتح يوتيوب", 0.9));
        assert!(ok("انزل لتحت", 0.8));
    }

    #[test]
    fn text_a_clip_cannot_contain_is_refused() {
        // Fluent words, but far too slow for the audio that produced them.
        assert!(!ok("scroll down", 6.0));
        // A blip of noise decoded as a phrase.
        assert!(!ok("thank you", 0.1));
        // Far more text than anyone speaks in that time.
        assert!(!ok("open the settings and close every window now", 0.6));
        // Loops and symbols.
        assert!(!ok("the the the the the", 1.5));
        assert!(!ok("scr\u{fffd}\u{fffd}ll d#\u{fffd}wn", 1.0));
        assert!(!ok("", 1.0));
    }
}
