//! Spoken replies, synthesized on this computer by each system's own speech.
#[cfg(target_os = "linux")]
#[path = "linux/speech.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/speech.rs"]
mod system;

pub use system::*;

/// The writing system a voice reads and a text is in: a Latin voice reading Arabic letters, or the
/// reverse, produces silence or noise, which is worse than staying quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Arabic,
    Devanagari,
    Cjk,
    Hangul,
}

fn script_of(c: char) -> Option<Script> {
    match c {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' => {
            Some(Script::Latin)
        }
        '\u{400}'..='\u{52f}' => Some(Script::Cyrillic),
        '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' => Some(Script::Arabic),
        '\u{900}'..='\u{97f}' => Some(Script::Devanagari),
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' => Some(Script::Cjk),
        '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' => Some(Script::Hangul),
        _ => None,
    }
}

/// The script most of the letters of `text` are in.
fn dominant(text: &str) -> Option<Script> {
    let mut count = [0usize; 6];
    for s in text.chars().filter_map(script_of) {
        count[s as usize] += 1;
    }
    let all = [
        Script::Latin,
        Script::Cyrillic,
        Script::Arabic,
        Script::Devanagari,
        Script::Cjk,
        Script::Hangul,
    ];
    all.into_iter()
        .zip(count)
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map(|(s, _)| s)
}

fn script_for(language: &str) -> Script {
    match language {
        "ru" | "uk" => Script::Cyrillic,
        "ar" => Script::Arabic,
        "hi" => Script::Devanagari,
        "ja" | "zh" => Script::Cjk,
        "ko" => Script::Hangul,
        _ => Script::Latin,
    }
}

/// The voice that can read `text`: the language's own when the text is in its script, English for
/// Latin text under a voice of another script, else none.
fn voice_language<'a>(text: &str, language: &'a str) -> Option<&'a str> {
    match dominant(text) {
        None => Some(language),
        Some(s) if s == script_for(language) => Some(language),
        Some(Script::Latin) => Some("en"),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_voice_only_reads_its_own_script() {
        for (text, language, want) in [
            ("Yes, I hear you.", "en", Some("en")),
            ("Sí, te escucho.", "es", Some("es")),
            ("Ja, ich höre dich.", "de", Some("de")),
            ("نعم، أسمعك", "ar", Some("ar")),
            ("はい、聞こえます", "ja", Some("ja")),
            ("12345", "ar", Some("ar")),
            // Latin text under a voice of another script is read by the English voice.
            ("Done. Opened the file.", "ar", Some("en")),
            ("Done.", "ja", Some("en")),
            // Text a voice cannot read stays silent rather than being read as noise.
            ("نعم، أسمعك", "en", None),
            ("はい", "es", None),
            ("Готово", "ar", None),
        ] {
            assert_eq!(
                voice_language(text, language),
                want,
                "{text} under {language}"
            );
        }
    }
}
