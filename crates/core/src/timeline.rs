use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    EndOfSpeech,
    TranscriptFinal,
    RouteDecision,
    Capture,
    FirstModelToken,
    FirstAction,
    Verification,
    FirstReplyText,
    RiskyAction,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Self::EndOfSpeech => "end_of_speech",
            Self::TranscriptFinal => "transcript_final",
            Self::RouteDecision => "route_decision",
            Self::Capture => "capture",
            Self::FirstModelToken => "first_model_token",
            Self::FirstAction => "first_action",
            Self::Verification => "verification",
            Self::RiskyAction => "risky_action",
            Self::FirstReplyText => "first_reply_text",
        }
    }
}

/// Nanoseconds relative to speech end. No process-local clock crosses the socket.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Timeline(Vec<(Stage, u64)>);

impl Timeline {
    pub fn stages(&self) -> impl Iterator<Item = (Stage, Duration, Duration)> + '_ {
        let mut previous = 0;
        self.0.iter().map(move |&(stage, elapsed)| {
            let duration = elapsed.saturating_sub(previous);
            previous = elapsed;
            (
                stage,
                Duration::from_nanos(duration),
                Duration::from_nanos(elapsed),
            )
        })
    }

    pub fn valid(&self) -> bool {
        self.0.first() == Some(&(Stage::EndOfSpeech, 0))
            && self
                .0
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 <= pair[1].1)
    }
}

#[derive(Clone)]
pub struct RequestTimer {
    start: Instant,
    timeline: Timeline,
}

impl RequestTimer {
    pub fn new(speech_end: Instant) -> Self {
        Self {
            start: speech_end,
            timeline: Timeline(vec![(Stage::EndOfSpeech, 0)]),
        }
    }

    pub fn mark(&mut self, stage: Stage) {
        assert!(stage > self.timeline.0.last().unwrap().0);
        self.timeline
            .0
            .push((stage, self.start.elapsed().as_nanos() as u64));
    }

    pub fn finish(self) -> Timeline {
        self.timeline
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Stage::*;

    #[test]
    fn replay_records_every_stage_in_order() {
        let mut timer = RequestTimer::new(Instant::now());
        let stages = [
            EndOfSpeech,
            TranscriptFinal,
            RouteDecision,
            Capture,
            FirstModelToken,
            FirstAction,
            Verification,
            FirstReplyText,
        ];
        for &stage in &stages[1..] {
            timer.mark(stage);
        }
        let timeline = timer.finish();
        assert!(timeline.valid());
        assert!(timeline.stages().map(|s| s.0).eq(stages));
    }

    #[test]
    fn rejects_missing_origin_repeats_and_regressions() {
        assert!(!Timeline(vec![]).valid());
        assert!(!Timeline(vec![(TranscriptFinal, 0)]).valid());
        for last in [(TranscriptFinal, 3), (EndOfSpeech, 4), (RouteDecision, 1)] {
            assert!(!Timeline(vec![(EndOfSpeech, 0), (TranscriptFinal, 2), last]).valid());
        }
    }
}
