//! The voice language: one setting that drives speech recognition, OCR, reflex phrases and the
//! reply voice. Empty means automatic: the system locale, or English when nothing local serves it.
use std::sync::LazyLock;

const CATALOG: &str = include_str!("languages.tsv");

#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// ISO 639-1 code, the key of every per-language data file.
    pub code: &'static str,
    pub name: &'static str,
    pub native: &'static str,
    /// Tesseract's identifier for the same language.
    pub tesseract: &'static str,
    /// Moonshine publishes a streaming speech model for it.
    pub moonshine: bool,
}

pub fn languages() -> &'static [Language] {
    static ALL: LazyLock<Vec<Language>> = LazyLock::new(|| {
        CATALOG
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|line| {
                let f: Vec<&str> = line.split('\t').collect();
                Language {
                    code: f[0],
                    name: f[1],
                    native: f[2],
                    tesseract: f[3],
                    moonshine: f[4] == "y",
                }
            })
            .collect()
    });
    &ALL
}

pub fn find(code: &str) -> Option<&'static Language> {
    languages().iter().find(|l| l.code == code)
}

/// The language of a POSIX locale value such as `pt_BR.UTF-8` or `de:en`: its first language tag.
fn primary(locale: &str) -> Option<String> {
    let tag = locale.split(':').next()?;
    let tag = tag.split(['.', '@', '_', '-']).next()?.to_lowercase();
    match tag.as_str() {
        "" | "c" | "posix" => None,
        // Filipino locales are fil_PH; the catalog and Moonshine call the language Tagalog.
        "fil" => Some("tl".into()),
        _ => Some(tag),
    }
}

/// The language the user's session is in, from the usual locale variables in their order of precedence.
#[cfg(not(windows))]
pub fn system_language() -> Option<String> {
    system_language_in(|name| std::env::var(name).ok())
}

/// The language Windows shows the user.
#[cfg(windows)]
pub fn system_language() -> Option<String> {
    windows_languages().into_iter().next()
}

/// The display languages Windows shows the user, the preferred one first, then the language of
/// their formats (dates and numbers), which can be another.
#[cfg(windows)]
pub(crate) fn windows_languages() -> Vec<String> {
    use ::windows::{
        Win32::Globalization::{
            GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
        },
        core::PWSTR,
    };
    let (mut count, mut length) = (0, 0);
    let mut display = Vec::new();
    // SAFETY: the first call only says how long the list is; the second writes no more than that.
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length).is_ok() {
            display = vec![0u16; length as usize];
            let buffer = Some(PWSTR(display.as_mut_ptr()));
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer, &mut length)
                .is_err()
            {
                display.clear();
            }
        }
    }
    // LOCALE_NAME_MAX_LENGTH
    let mut format = [0u16; 85];
    // SAFETY: the call writes no more than the slice it is given.
    let length = unsafe { GetUserDefaultLocaleName(&mut format) };
    let format = &format[..usize::try_from(length).unwrap_or(0).saturating_sub(1)];
    display
        .split(|&unit| unit == 0)
        .chain([format])
        .filter_map(|name| primary(&String::from_utf16_lossy(name)))
        .collect()
}

#[cfg(any(not(windows), test))]
fn system_language_in(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    // LANGUAGE only counts when the locale is not C or POSIX, as in gettext.
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| var(name))
        .find(|v| !v.is_empty())?;
    primary(&locale)?;
    var("LANGUAGE")
        .filter(|v| !v.is_empty())
        .and_then(|v| v.split(':').find_map(primary))
        .or_else(|| primary(&locale))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The language in effect: always one of the catalog.
    pub code: String,
    /// True when it was not chosen: it comes from the locale or is the English fallback.
    pub auto: bool,
    /// The system language when it is not the one in effect, so Settings can say why.
    pub unserved: Option<String>,
}

/// The language in effect for a `voice_language` setting and a `voice_model`.
pub fn resolve(setting: &str, model: &str) -> Resolved {
    resolve_from(setting, model, system_language().as_deref())
}

pub fn resolve_from(setting: &str, model: &str, system: Option<&str>) -> Resolved {
    if find(setting).is_some() {
        return Resolved {
            code: setting.into(),
            auto: false,
            unserved: None,
        };
    }
    let served = |l: &Language| match model {
        // Only a model that is installed by choice can serve a language Moonshine lacks.
        "whisper" | "" => true,
        "deepgram-flux" => l.code == "en",
        _ => l.moonshine,
    };
    match system.and_then(find) {
        Some(l) if served(l) => Resolved {
            code: l.code.into(),
            auto: true,
            unserved: None,
        },
        _ => Resolved {
            code: "en".into(),
            auto: true,
            unserved: system.filter(|s| *s != "en").map(str::to_owned),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn the_catalog_is_well_formed() {
        assert!(languages().len() >= 10);
        for l in languages() {
            assert!(l.code.len() == 2 && l.code.chars().all(|c| c.is_ascii_lowercase()));
            assert!(!l.name.is_empty() && !l.native.is_empty() && !l.tesseract.is_empty());
        }
        let mut codes: Vec<_> = languages().iter().map(|l| l.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), languages().len());
    }

    #[test]
    fn locale_variables_give_a_language() {
        for (vars, want) in [
            (&[("LANG", "en_US.UTF-8")][..], Some("en")),
            (&[("LANG", "pt_BR.UTF-8")], Some("pt")),
            (&[("LANG", "de_DE@euro")], Some("de")),
            (&[("LANG", "fil_PH")], Some("tl")),
            (
                &[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "ar_EG.UTF-8")],
                Some("ar"),
            ),
            (
                &[("LC_ALL", "es_ES.UTF-8"), ("LANG", "fr_FR.UTF-8")],
                Some("es"),
            ),
            (
                &[("LANG", "en_US.UTF-8"), ("LANGUAGE", "ja:en")],
                Some("ja"),
            ),
            (&[("LANG", "zh_CN"), ("LANGUAGE", "")], Some("zh")),
            (&[("LANG", "C"), ("LANGUAGE", "de")], None),
            (&[("LANG", "POSIX")], None),
            (&[], None),
        ] {
            assert_eq!(system_language_in(env(vars)).as_deref(), want, "{vars:?}");
        }
    }

    /// The runners' Windows is set to American English.
    #[cfg(windows)]
    #[test]
    fn the_language_is_the_users_windows_locale() {
        assert_eq!(system_language().as_deref(), Some("en"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs German date and number formats on an English Windows, as windows.yml sets"]
    fn german_formats_do_not_make_the_desktop_german() {
        assert_eq!(system_language().as_deref(), Some("en"));
        let all = windows_languages();
        assert!(all.iter().any(|l| l == "de"), "{all:?}");
    }

    #[test]
    fn automatic_follows_the_locale_only_where_something_local_serves_it() {
        let code = |setting, model, system| resolve_from(setting, model, system).code;
        assert_eq!(code("", "tiny", Some("es")), "es");
        assert_eq!(
            code("", "tiny", Some("ko")),
            "en",
            "no Moonshine model for Korean"
        );
        assert_eq!(
            code("", "whisper", Some("ko")),
            "ko",
            "Whisper is multilingual"
        );
        assert_eq!(
            code("", "", Some("ko")),
            "ko",
            "recognition is off: reflexes and OCR still follow"
        );
        assert_eq!(
            code("", "deepgram-flux", Some("es")),
            "en",
            "Flux is English only"
        );
        assert_eq!(code("", "tiny", Some("xx")), "en", "unknown language");
        assert_eq!(code("", "tiny", None), "en");
        // A choice is never overridden.
        assert_eq!(code("ko", "tiny", Some("es")), "ko");
        let r = resolve_from("", "tiny", Some("ko"));
        assert!(r.auto && r.unserved.as_deref() == Some("ko"));
        assert!(!resolve_from("de", "tiny", None).auto);
    }
}
