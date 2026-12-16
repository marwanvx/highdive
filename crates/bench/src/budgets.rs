use highdive_core::timeline::Stage;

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
