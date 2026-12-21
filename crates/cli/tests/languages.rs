//! The language catalog (highdive-core) and the pinned model manifests (highdive-voice) describe the same
//! world: what the catalog promises, setup can download, and nothing is pinned for an unlisted language.
use highdive_core::{commands, language};
use highdive_voice::models;

#[test]
fn the_catalog_matches_what_is_pinned() {
    let catalog: Vec<_> = language::languages().iter().map(|l| l.code).collect();
    let mut moonshine: Vec<_> = language::languages()
        .iter()
        .filter(|l| l.moonshine)
        .map(|l| l.code)
        .collect();
    moonshine.sort_unstable();
    assert_eq!(
        moonshine,
        models::moonshine_languages(),
        "Moonshine languages"
    );
    for code in models::tts_languages() {
        assert!(
            catalog.contains(&code),
            "a voice is pinned for {code}, which the catalog lacks"
        );
    }
    for l in language::languages() {
        assert!(
            models::ocr_pinned().contains(&l.tesseract),
            "no Tesseract data is pinned for {} ({})",
            l.name,
            l.tesseract
        );
        assert!(
            commands::has_reflexes(l.code) || l.code == "en",
            "{} has no reflex table",
            l.name
        );
    }
    assert!(models::ocr_pinned().contains(&"eng"));
}

#[test]
fn a_language_without_a_local_model_is_never_chosen_automatically_for_a_local_model() {
    for l in language::languages().iter().filter(|l| !l.moonshine) {
        assert_eq!(
            language::resolve_from("", "tiny", Some(l.code)).code,
            "en",
            "{}",
            l.name
        );
        assert_eq!(
            language::resolve_from("", "whisper", Some(l.code)).code,
            l.code,
            "{}",
            l.name
        );
    }
}
