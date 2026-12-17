//! The reflexes: a short fixed list matched against the whole utterance, offline, with no model.
//! Anything else is a request for the agent. Adding a phrase needs a measured reason
//! (openspec/changes/reflexes).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reflex {
    Stop,
    Cancel,
    Pause,
    Scroll(Scroll),
}

impl Reflex {
    /// Stop and cancel end the task; pause keeps it for "continue".
    pub fn is_halt(self) -> bool {
        matches!(self, Self::Stop | Self::Cancel | Self::Pause)
    }
}

/// Lower case, no punctuation, no Arabic vowel marks or tatweel, one alef and one ya.
pub fn normalize(text: &str) -> String {
    let folded: String = text
        .chars()
        .filter_map(|c| match c {
            '\u{64b}'..='\u{652}' | '\u{640}' | '\u{670}' => None,
            'أ' | 'إ' | 'آ' => Some('ا'),
            'ى' => Some('ي'),
            c if c.is_alphanumeric() || c.is_whitespace() => Some(c),
            _ => None,
        })
        .collect();
    folded
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const STOP: &[&str] = &[
    "stop",
    "stop it",
    "stop that",
    "stop now",
    "stop please",
    "please stop",
    "halt",
    "enough",
    "that is enough",
    "وقف",
    "وقف كده",
    "قف",
    "توقف",
    "اوقف",
    "كفايه",
    "كفاية",
    "كفى",
    "خلاص",
    "خلاص كده",
    "بس",
    "بس كده",
];
const CANCEL: &[&str] = &[
    "cancel",
    "cancel that",
    "cancel it",
    "never mind",
    "nevermind",
    "forget it",
    "الغي",
    "الغيها",
    "الغي ده",
    "الغاء",
];
const PAUSE: &[&str] = &[
    "pause",
    "pause it",
    "wait",
    "hold on",
    "wait a second",
    "wait a minute",
    "استني",
    "استنا",
    "استني شويه",
    "استني شوية",
    "لحظه",
    "لحظة",
    "انتظر",
    "ايقاف مؤقت",
];
/// An approval is bound to one action, so only an unmistakable whole-utterance yes allows it. "ok",
/// "تمام" and "اه" are too easy to say to something else.
const YES: &[&str] = &[
    "yes",
    "yeah",
    "yep",
    "yes please",
    "allow",
    "allow it",
    "approve",
    "confirm",
    "go ahead",
    "do it",
    "ايوه",
    "ايوة",
    "نعم",
    "موافق",
    "اسمح",
];
const NO: &[&str] = &[
    "no",
    "nope",
    "no thanks",
    "deny",
    "dont",
    "do not",
    "not now",
    "لا",
    "لاء",
    "لا شكرا",
    "ارفض",
    "مش موافق",
];
const SCROLL_DOWN: &[&str] = &["scroll", "scroll down", "go down"];
const SCROLL_UP: &[&str] = &["scroll up", "go up"];

/// The reflex a complete transcript is, if any. "she said stop" and "don't stop" are not.
pub fn reflex(text: &str) -> Option<Reflex> {
    let text = normalize(text);
    let has = |list: &[&str]| list.iter().any(|p| normalize(p) == text);
    [
        (STOP, Reflex::Stop),
        (CANCEL, Reflex::Cancel),
        (PAUSE, Reflex::Pause),
        (SCROLL_DOWN, Reflex::Scroll(Scroll::Down)),
        (SCROLL_UP, Reflex::Scroll(Scroll::Up)),
    ]
    .into_iter()
    .find_map(|(list, reflex)| has(list).then_some(reflex))
}

/// The user's answer to an open prompt: Some(true) for yes, Some(false) for no. Whole utterance only,
/// so "yes, send it to everyone" is not a yes.
pub fn answer(text: &str) -> Option<bool> {
    let text = normalize(text);
    let has = |list: &[&str]| list.iter().any(|p| normalize(p) == text);
    match (has(YES), has(NO)) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    }
}

pub fn scroll(text: &str) -> Option<Scroll> {
    match reflex(text) {
        Some(Reflex::Scroll(direction)) => Some(direction),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_scroll_commands_scroll() {
        for text in ["Scroll down.", " SCROLL! ", "Go  down"] {
            assert_eq!(scroll(text), Some(Scroll::Down));
        }
        for text in ["scroll up", "Go up."] {
            assert_eq!(scroll(text), Some(Scroll::Up));
        }
        for text in [
            "",
            "go",
            "don't scroll",
            "scroll down twice",
            "go upstairs",
            "scroll-up",
            "turn the volume up",
        ] {
            assert_eq!(scroll(text), None);
        }
    }

    #[test]
    fn stop_cancel_and_pause_in_both_languages() {
        for (text, want) in [
            ("Stop.", Reflex::Stop),
            ("  STOP it! ", Reflex::Stop),
            ("“stop”", Reflex::Stop),
            ("وَقِّف", Reflex::Stop),
            ("وقف!", Reflex::Stop),
            ("خلاص.", Reflex::Stop),
            ("بس", Reflex::Stop),
            ("كفاية", Reflex::Stop),
            ("Cancel that", Reflex::Cancel),
            ("الغي", Reflex::Cancel),
            ("إلغاء", Reflex::Cancel),
            ("Pause", Reflex::Pause),
            ("wait", Reflex::Pause),
            ("استنى", Reflex::Pause),
            ("اِستنّى", Reflex::Pause),
            ("أنتظر", Reflex::Pause),
        ] {
            assert_eq!(reflex(text), Some(want), "{text}");
            assert!(want.is_halt());
        }
    }

    #[test]
    fn quotes_negations_and_longer_sentences_go_to_the_agent() {
        for text in [
            "she said stop",
            "“she said stop”",
            "don't stop",
            "do not cancel the order",
            "stop the music",
            "stop sending the email",
            "please wait for the page to load",
            "cancel my subscription",
            "pause the video",
            "open youtube",
            "click send",
            "بس كمل",
            "خلاص ابعت الايميل",
            "استنى لما الصفحة تفتح",
            "مش بس",
            "",
            "   ",
        ] {
            assert_eq!(reflex(text), None, "{text}");
        }
    }

    #[test]
    fn yes_and_no_in_both_languages_and_nothing_else() {
        for text in ["Yes.", "yeah", "Go ahead!", "أيوه", "ايوة", "نعم", "موافق."] {
            assert_eq!(answer(text), Some(true), "{text}");
        }
        for text in ["No", "nope.", "Don't", "لا", "لأ", "لاء", "ارفض"] {
            assert_eq!(answer(text), Some(false), "{text}");
        }
        for text in [
            "yes send it to everyone",
            "no wait",
            "not yes",
            "maybe",
            "ok",
            "تمام",
            "لا تبعت",
            "ايوه ابعت لكل الناس",
            "",
        ] {
            assert_eq!(answer(text), None, "{text}");
        }
        // Neither list is a stop word, and the other way round: stopping is not an answer.
        for p in YES.iter().chain(NO) {
            assert_eq!(reflex(p), None, "{p}");
        }
        assert_eq!(answer("stop"), None);
    }

    #[test]
    fn every_listed_phrase_is_already_normal_and_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for p in STOP.iter().chain(CANCEL).chain(PAUSE).chain(YES).chain(NO) {
            // A phrase in two lists would make the order of the lists matter.
            assert!(seen.insert(normalize(p)), "{p} is listed twice");
        }
        for p in SCROLL_DOWN.iter().chain(SCROLL_UP) {
            assert_eq!(normalize(p), *p);
        }
    }
}
