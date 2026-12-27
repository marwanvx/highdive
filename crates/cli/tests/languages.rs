//! The language catalog (highdive-core) and the pinned model manifests (highdive-voice) describe the same
//! world: what the catalog promises, setup can download, and nothing is pinned for an unlisted language.
use highdive_core::{commands, language};
use highdive_voice::models;

#[test]
fn the_catalog_matches_what_is_pinned() {
    let catalog: Vec<_> = language::languages().iter().map(|l| l.code).collect();
    // The languages NVIDIA lists for Parakeet TDT 0.6B v3, which is offered for them.
    let parakeet = "en es fr de bg hr cs da nl et fi el hu it lv lt mt pl pt ro sk sl sv ru uk";
    for l in language::languages() {
        assert_eq!(
            l.parakeet,
            parakeet.split(' ').any(|code| code == l.code),
            "{}",
            l.name
        );
    }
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
