//! When an open-microphone turn is over: how long to wait out a pause, judged from how the person
//! is speaking and, where the engine gives partial text, from how the words so far end.
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// All in frames of 16 ms. A spoken control such as stop.
const COMMAND: usize = 25; // 400 ms
/// The text so far ends a sentence.
const FINISHED: usize = 60; // 960 ms
/// No text, or text that says nothing either way: longer than a thinking pause of 900 ms.
const UNKNOWN: usize = 70; // 1.1 s
/// The text so far asks for more. Also the longest wait.
pub const UNFINISHED: usize = 156; // 2.5 s
/// Fallback for an engine that ends turns itself and has not; above its own silence timeout.
/// Such an engine's end counts only once the quiet is also long enough for its words.
pub const ENGINE_SILENT: usize = 600; // 9.6 s
/// Someone who has spoken this long is composing as they go.
const LONG_SPEECH: usize = 500; // 8 s

/// How the words heard so far end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tail {
    #[default]
    Unknown,
    Finished,
    Unfinished,
    Command,
}

/// Quiet frames that end a turn of `voiced` frames of speech whose longest pause so far, one the
/// person went on after, was `longest_pause`.
pub fn pause_frames(voiced: usize, longest_pause: usize, tail: Tail) -> usize {
    let wait = match tail {
        Tail::Command => return COMMAND,
        Tail::Finished => FINISHED,
        Tail::Unknown => UNKNOWN,
        Tail::Unfinished => UNFINISHED,
    };
    let composing = if voiced > LONG_SPEECH { 16 } else { 0 };
    // Half as long again as this person has already paused mid-sentence.
    (wait + composing)
        .max(longest_pause * 3 / 2)
        .min(UNFINISHED)
}

/// Words that cannot end a request, whatever punctuation a decoder put after them.
const CANNOT_END: &[&str] = &["a", "an", "and", "because", "but", "or", "the", "uh", "um"];
/// Words that can end one ("turn it on."), so only without closing punctuation.
const RARELY_END: &[&str] = &[
    "at", "for", "from", "if", "in", "my", "of", "on", "so", "to", "with",
];

/// Punctuation first, which works in any language; the short word lists are English.
pub fn tail(text: &str) -> Tail {
    let text = text
        .trim()
        .trim_end_matches(['"', '\'', ')', '”', '’', '」']);
    if text.ends_with([',', ':', ';', '-', '—', '…', '、', '，', '،']) || text.ends_with("..")
    {
        return Tail::Unfinished;
    }
    if highdive_core::commands::reflex(text).is_some() {
        return Tail::Command;
    }
    let stops = ['.', '!', '?', '。', '！', '？', '؟', '।'];
    let finished = text.ends_with(stops);
    let word = text
        .trim_end_matches(stops)
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or("")
        .to_lowercase();
    if CANNOT_END.contains(&word.as_str()) || (!finished && RARELY_END.contains(&word.as_str())) {
        Tail::Unfinished
    } else if finished {
        Tail::Finished
    } else {
        Tail::Unknown
    }
}

/// The decoder's view of the current turn, read by the producer. Tagged with the turn's number, so
/// a backlogged decoder's opinion of an earlier turn cannot end this one.
#[derive(Clone, Default)]
pub struct Hints(Arc<AtomicU64>);

impl Hints {
    /// `ended`: an engine that ends turns itself says this one is over.
    pub fn set(&self, turn: u64, tail: Tail, ended: bool) {
        let value = turn << 3 | u64::from(ended) << 2 | tail as u64;
        self.0.store(value, Ordering::Relaxed);
    }

    pub fn get(&self, turn: u64) -> (Tail, bool) {
        let value = self.0.load(Ordering::Relaxed);
        if value >> 3 != turn {
            return (Tail::Unknown, false);
        }
        let tail = [
            Tail::Unknown,
            Tail::Finished,
            Tail::Unfinished,
            Tail::Command,
        ][(value & 3) as usize];
        (tail, value & 4 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_say_whether_more_is_coming() {
        for (text, want) in [
            ("Open the report.", Tail::Finished),
            ("Is it there?", Tail::Finished),
            ("打开报告。", Tail::Finished),
            ("\"Send it.\"", Tail::Finished),
            ("Turn it on.", Tail::Finished),
            ("Open the report", Tail::Unknown),
            ("打开报告", Tail::Unknown),
            ("Open the report and", Tail::Unfinished),
            ("Open the report and.", Tail::Unfinished),
            ("Send it to", Tail::Unfinished),
            ("Find the, um", Tail::Unfinished),
            ("First,", Tail::Unfinished),
            ("Well...", Tail::Unfinished),
            ("Stop.", Tail::Command),
            ("cancel", Tail::Command),
        ] {
            assert_eq!(tail(text), want, "{text}");
        }
    }

    #[test]
    fn the_wait_follows_the_evidence() {
        for (voiced, pause, tail, want) in [
            (40, 0, Tail::Command, COMMAND),
            (100, 0, Tail::Finished, FINISHED),
            (100, 0, Tail::Unknown, UNKNOWN),
            (100, 0, Tail::Unfinished, UNFINISHED),
            (600, 0, Tail::Finished, FINISHED + 16),
            (100, 60, Tail::Finished, 90),
            (100, 140, Tail::Unknown, UNFINISHED),
        ] {
            assert_eq!(
                pause_frames(voiced, pause, tail),
                want,
                "{voiced} {pause} {tail:?}"
            );
        }
    }

    #[test]
    fn a_hint_about_another_turn_is_ignored() {
        let hints = Hints::default();
        hints.set(2, Tail::Command, true);
        assert_eq!(hints.get(2), (Tail::Command, true));
        assert_eq!(hints.get(3), (Tail::Unknown, false));
    }
}
