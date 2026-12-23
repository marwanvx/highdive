//! The reflexes: a short fixed list matched against the whole utterance, offline, with no model.
//! Anything else is a request for the agent. Adding a phrase needs a measured reason
//! (openspec/specs/voice/spec.md).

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
    VolumeUp,
    VolumeDown,
    /// Mute and unmute are one toggle, as the agent's `volume` step has it.
    ToggleMute,
    PlayPause,
}

impl Reflex {
    /// Stop and cancel end the task; pause keeps it for "continue".
    pub fn is_halt(self) -> bool {
        matches!(self, Self::Stop | Self::Cancel | Self::Pause)
    }

    /// The agent-loop control a volume or media reflex runs, through the same executor as the tool.
    pub fn control(self) -> Option<crate::action::Control> {
        use crate::action::Control;
        Some(match self {
            Self::VolumeUp => Control::VolumeUp,
            Self::VolumeDown => Control::VolumeDown,
            Self::ToggleMute => Control::ToggleMute,
            Self::PlayPause => Control::PlayPause,
            _ => return None,
        })
    }
}

/// Normalize only for command matching. The original transcript is forwarded unchanged.
/// Arabic diacritics and alef or yeh variants are folded: speech recognizers spell them inconsistently.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            c => c,
        })
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// One `reflexes/<code>.txt` per language: `kind: phrase` lines, each phrase a whole utterance.
const TABLES: &[(&str, &str)] = &[
    ("en", include_str!("reflexes/en.txt")),
    ("ar", include_str!("reflexes/ar.txt")),
    ("de", include_str!("reflexes/de.txt")),
    ("es", include_str!("reflexes/es.txt")),
    ("fr", include_str!("reflexes/fr.txt")),
    ("hi", include_str!("reflexes/hi.txt")),
    ("it", include_str!("reflexes/it.txt")),
    ("ja", include_str!("reflexes/ja.txt")),
    ("ko", include_str!("reflexes/ko.txt")),
    ("nl", include_str!("reflexes/nl.txt")),
    ("pt", include_str!("reflexes/pt.txt")),
    ("ru", include_str!("reflexes/ru.txt")),
    ("tl", include_str!("reflexes/tl.txt")),
    ("tr", include_str!("reflexes/tr.txt")),
    ("uk", include_str!("reflexes/uk.txt")),
    ("vi", include_str!("reflexes/vi.txt")),
    ("zh", include_str!("reflexes/zh.txt")),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Reflex(Reflex),
    Yes,
    No,
}

/// The phrases that are reflexes and answers: English always, plus one language's own.
#[derive(Clone, Debug)]
pub struct Phrases(Vec<(Kind, String)>);

impl Phrases {
    pub fn english() -> Self {
        Self::for_language("en")
    }

    /// English and `code`'s table. A language without a table is English only.
    pub fn for_language(code: &str) -> Self {
        let mut all = Vec::new();
        for (_, text) in TABLES.iter().filter(|(c, _)| *c == "en" || *c == code) {
            for line in text.lines().filter(|l| !l.starts_with('#')) {
                let Some((key, phrase)) = line.split_once(": ") else {
                    continue;
                };
                let kind = match key {
                    "stop" => Kind::Reflex(Reflex::Stop),
                    "cancel" => Kind::Reflex(Reflex::Cancel),
                    "pause" => Kind::Reflex(Reflex::Pause),
                    "scroll_down" => Kind::Reflex(Reflex::Scroll(Scroll::Down)),
                    "scroll_up" => Kind::Reflex(Reflex::Scroll(Scroll::Up)),
                    "volume_up" => Kind::Reflex(Reflex::VolumeUp),
                    "volume_down" => Kind::Reflex(Reflex::VolumeDown),
                    "mute" => Kind::Reflex(Reflex::ToggleMute),
                    "play_pause" => Kind::Reflex(Reflex::PlayPause),
                    "yes" => Kind::Yes,
                    "no" => Kind::No,
                    _ => continue,
                };
                all.push((kind, phrase.to_owned()));
            }
        }
        Self(all)
    }

    fn matching(&self, text: &str) -> Option<Kind> {
        let text = normalize(text);
        // No phrase has two kinds (a test), so the first match is the only one.
        self.0.iter().find(|(_, p)| *p == text).map(|(k, _)| *k)
    }

    /// The reflex a complete transcript is, if any. "she said stop" and "don't stop" are not.
    pub fn reflex(&self, text: &str) -> Option<Reflex> {
        match self.matching(text)? {
            Kind::Reflex(r) => Some(r),
            _ => None,
        }
    }

    /// The user's answer to an open prompt: Some(true) for yes, Some(false) for no. Whole utterance only,
    /// so "yes, send it to everyone" is not a yes.
    pub fn answer(&self, text: &str) -> Option<bool> {
        match self.matching(text)? {
            Kind::Yes => Some(true),
            Kind::No => Some(false),
            Kind::Reflex(_) => None,
        }
    }

    pub fn scroll(&self, text: &str) -> Option<Scroll> {
        match self.reflex(text) {
            Some(Reflex::Scroll(direction)) => Some(direction),
            _ => None,
        }
    }
}

/// Whether `code` has a reflex table of its own beside the English one.
pub fn has_reflexes(code: &str) -> bool {
    code != "en" && TABLES.iter().any(|(c, _)| *c == code)
}

fn english() -> &'static Phrases {
    static ENGLISH: std::sync::LazyLock<Phrases> = std::sync::LazyLock::new(Phrases::english);
    &ENGLISH
}

/// The English reflexes. A caller that knows the user's language uses `Phrases` instead.
pub fn reflex(text: &str) -> Option<Reflex> {
    english().reflex(text)
}

/// The English yes or no answer; see `Phrases::answer`.
pub fn answer(text: &str) -> Option<bool> {
    english().answer(text)
}

pub fn scroll(text: &str) -> Option<Scroll> {
    english().scroll(text)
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
    fn stop_cancel_and_pause() {
        for (text, want) in [
            ("Stop.", Reflex::Stop),
            ("  STOP it! ", Reflex::Stop),
            ("“stop”", Reflex::Stop),
            ("Cancel that", Reflex::Cancel),
            ("Pause", Reflex::Pause),
            ("wait", Reflex::Pause),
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
            "stop après",
            "",
            "   ",
        ] {
            assert_eq!(reflex(text), None, "{text}");
        }
    }

    #[test]
    fn yes_and_no_and_nothing_else() {
        for text in ["Yes.", "yeah", "Go ahead!"] {
            assert_eq!(answer(text), Some(true), "{text}");
        }
        for text in ["No", "nope.", "Don't"] {
            assert_eq!(answer(text), Some(false), "{text}");
        }
        for text in [
            "yes send it to everyone",
            "no wait",
            "not yes",
            "maybe",
            "yes 東京",
            "ok",
            "",
        ] {
            assert_eq!(answer(text), None, "{text}");
        }
        // Neither list is a stop word, and the other way round: stopping is not an answer.
        for (kind, p) in &Phrases::english().0 {
            if matches!(kind, Kind::Yes | Kind::No) {
                assert_eq!(reflex(p), None, "{p}");
            }
        }
        assert_eq!(answer("stop"), None);
    }

    #[test]
    fn every_table_phrase_is_already_normal_and_has_one_meaning() {
        for (code, text) in TABLES {
            let mut seen = std::collections::HashMap::new();
            for line in text
                .lines()
                .filter(|l| !l.starts_with('#') && !l.is_empty())
            {
                let (key, p) = line
                    .split_once(": ")
                    .unwrap_or_else(|| panic!("{code}: {line}"));
                assert_eq!(normalize(p), p, "{code}: {p} is not normalized");
                assert!(!p.is_empty());
                // A phrase in two lists would make the order of the lists matter.
                assert!(seen.insert(p, key).is_none(), "{code}: {p} is listed twice");
            }
            assert!(seen.len() >= 25, "{code} is nearly empty");
        }
        // English is always active beside the language, so the two may not disagree.
        let english = Phrases::english().0;
        for (code, _) in TABLES {
            let all = Phrases::for_language(code).0;
            for (kind, p) in &all {
                for (other, q) in &english {
                    assert!(p != q || kind == other, "{code}: {p} means two things");
                }
            }
        }
    }

    #[test]
    fn a_language_adds_its_phrases_and_keeps_english() {
        let es = Phrases::for_language("es");
        assert_eq!(es.reflex("¡Detente!"), Some(Reflex::Stop));
        assert_eq!(
            es.reflex("stop"),
            Some(Reflex::Stop),
            "English stays active"
        );
        assert_eq!(es.answer("Sí."), Some(true));
        assert_eq!(es.scroll("desplázate hacia abajo"), Some(Scroll::Down));
        assert_eq!(es.reflex("para el vídeo"), None);
        // Another language's words are not reflexes.
        assert_eq!(Phrases::english().reflex("detente"), None);
        assert_eq!(Phrases::for_language("xx").reflex("detente"), None);
        for (code, text, want) in [
            ("de", "Stopp!", Reflex::Stop),
            ("ja", "止めて。", Reflex::Stop),
            ("zh", "停止", Reflex::Stop),
            ("ar", "توقَّف", Reflex::Stop),
            ("ar", "أوقف", Reflex::Stop),
            ("ar", "اوقف", Reflex::Stop),
            ("ru", "Хватит!", Reflex::Stop),
            ("fr", "Arrête", Reflex::Stop),
            ("hi", "रुको", Reflex::Stop),
        ] {
            assert_eq!(
                Phrases::for_language(code).reflex(text),
                Some(want),
                "{code} {text}"
            );
        }
        assert_eq!(Phrases::for_language("ar").answer("نعم"), Some(true));
        assert_eq!(Phrases::for_language("ja").answer("いいえ"), Some(false));
    }

    #[test]
    fn scroll_volume_mute_and_play_pause() {
        for (text, want) in [
            ("Scroll down.", Reflex::Scroll(Scroll::Down)),
            ("Turn the volume up", Reflex::VolumeUp),
            ("louder!", Reflex::VolumeUp),
            ("turn the volume down.", Reflex::VolumeDown),
            ("Mute", Reflex::ToggleMute),
            ("play the music", Reflex::PlayPause),
            ("Pause the music", Reflex::PlayPause),
        ] {
            assert_eq!(reflex(text), Some(want), "{text}");
            assert_eq!(
                want.control().is_some(),
                !matches!(want, Reflex::Scroll(_)),
                "{text}"
            );
            assert!(!want.is_halt());
        }
        // A bare "pause" stays the agent's.
        assert_eq!(reflex("pause"), Some(Reflex::Pause));
        for text in [
            "open youtube",
            "click send",
            "turn the volume up to fifty",
            "turn up the heat",
            "mute the microphone",
            "play the next song",
            "volume",
        ] {
            assert_eq!(reflex(text), None, "{text}");
        }
    }
}
