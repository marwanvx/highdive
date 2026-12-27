//! The local engines give Highdive no probabilities, so doubt comes from what a transcript cannot
//! plausibly be. These rules reject hallucinated text, not misheard but fluent words.
use std::{collections::HashMap, time::Duration};

/// A spoken command is never shorter than this.
const MIN_SPEECH: Duration = Duration::from_millis(250);
/// Letters per second of voiced audio. Fluent speech runs about 8 to 25.
const RATE: std::ops::RangeInclusive<f32> = 2.0..=40.0;
/// Characters per second for Chinese and Japanese, where one character is a syllable or a word:
/// fluent speech runs about 4 to 10.
const CJK_RATE: std::ops::RangeInclusive<f32> = 1.0..=16.0;
/// Punctuation a transcript may carry besides the ASCII marks: it is not a lost decoder thread.
const PUNCTUATION: &str = ".,!?'-“”‘’…、。！，？：；「」『』،؛؟¿¡";

fn cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

pub(crate) fn plausible(text: &str, voiced: Duration) -> bool {
    let letters = text.chars().filter(|c| !c.is_whitespace()).count();
    let mostly_cjk = text.chars().filter(|c| cjk(*c)).count() * 2 > letters;
    let rate = if mostly_cjk { CJK_RATE } else { RATE };
    if voiced < MIN_SPEECH || !rate.contains(&(letters as f32 / voiced.as_secs_f32())) {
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
        .filter(|c| !(c.is_alphanumeric() || c.is_whitespace() || PUNCTUATION.contains(*c)))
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
    fn ordinary_commands_and_unicode_names_pass() {
        assert!(ok("Scroll down.", 0.7));
        assert!(ok("Open the folder and show me the report", 2.2));
        assert!(ok("Open Café Studio", 0.9));
    }

    #[test]
    fn other_scripts_and_their_punctuation_pass() {
        assert!(ok("停止。", 0.7));
        assert!(ok("音楽を再生して。", 1.4));
        assert!(ok("请打开设置，然后向下滚动。", 3.0));
        assert!(ok("¿Puedes abrir el navegador?", 1.8));
        assert!(ok("افتح الإعدادات من فضلك.", 2.0));
        assert!(ok("Откройте настройки.", 1.5));
        assert!(
            !ok(
                "音楽を再生して。音楽を再生して。音楽を再生して。音楽を再生して。",
                0.8
            ),
            "far too fast"
        );
        assert!(!ok("停止", 6.0), "far too slow");
    }

    #[test]
    fn slow_speech_with_pauses_passes_because_pauses_are_not_counted() {
        // 30 s of hesitating, of which the gate counted only the 2.5 s of voice.
        assert!(ok("open the, um, the report from last week", 2.5));
        // Drawn-out words: 3 letters a second is still above the floor.
        assert!(ok("scroll down", 3.3));
    }

    #[test]
    fn text_a_clip_cannot_contain_is_refused() {
        // Fluent words, but far too slow for the audio that produced them.
        assert!(!ok("scroll down", 6.0));
        // A blip of noise decoded as a phrase.
        assert!(!ok("thank you", 0.1));
        // Far more text than anyone speaks in that time.
        assert!(!ok("open the settings and close every window now", 0.6));
        assert!(!ok("the the the the the", 1.5));
        assert!(!ok("scr\u{fffd}\u{fffd}ll d#\u{fffd}wn", 1.0));
        assert!(!ok("", 1.0));
    }
}
