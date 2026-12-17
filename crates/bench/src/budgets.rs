use highdive_core::timeline::Stage;

/// From a stop reaching the daemon (spoken, button, double Escape or shortcut) to the task's end.
/// The spoken stop adds the recognizer's time on top (docs/ARCHITECTURE.md, "Stop controls").
pub const STOP_MS: u64 = 200;

pub fn replay_ms(stage: Stage) -> u64 {
    match stage {
        Stage::EndOfSpeech => 0,
        Stage::TranscriptFinal => 20,
        Stage::RouteDecision => 1,
        Stage::FirstAction => 1,
        Stage::Verification => 1,
        Stage::Capture | Stage::FirstModelToken => panic!("no replay budget for {}", stage.name()),
    }
}
