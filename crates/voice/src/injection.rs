//! Fault injection through the production gate and queue with a fake decoder.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

const SPEECH: &[u8] = include_bytes!("../tests/fixtures/en0.wav");
/// Silence longer than any pause an open turn waits out.
const TURN_END: usize = turn::UNFINISHED + 2;

struct Fake(Arc<AtomicUsize>);
struct FakeStream(Arc<AtomicUsize>);

impl Engine for Fake {
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        Ok(Box::new(FakeStream(self.0.clone())))
    }
}

impl Utterance for FakeStream {
    fn feed(&mut self, _: &[f32]) -> Result<()> {
        Ok(())
    }
    fn update(&mut self) -> Result<String> {
        Ok(String::new())
    }
    fn finish(self: Box<Self>) -> Result<String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok("scroll down".into())
    }
}

fn fake() -> (Recognizer, Arc<AtomicUsize>) {
    let finished = Arc::new(AtomicUsize::new(0));
    let engine = Recognizer {
        engine: Box::new(Fake(finished.clone())),
        partial: None,
        hints: Default::default(),
    };
    (engine, finished)
}

fn speech() -> Vec<Input> {
    wav_frames(SPEECH).unwrap().map(Result::unwrap).collect()
}

fn quiet(frames: usize) -> Vec<Input> {
    (0..frames)
        .map(|_| Input::Frame([0.; FRAME_SIZE]))
        .collect()
}

fn onset(inputs: &[Input]) -> usize {
    let mut gate = Gate::default();
    inputs
        .iter()
        .position(|input| match input {
            Input::Frame(frame) => gate.push(*frame) == Some(Event::Onset),
            _ => false,
        })
        .expect("fixture has speech")
}

fn utterance(push_to_talk: bool, gap: bool) -> Vec<Input> {
    let mut audio = speech();
    if gap {
        audio.insert(onset(&audio) + 8, Input::Gap);
    }
    if push_to_talk {
        [vec![Input::Key(true)], audio, vec![Input::Key(false)]].concat()
    } else {
        [audio, quiet(TURN_END)].concat()
    }
}

fn finals(engine: &mut Recognizer, inputs: Vec<Input>, push_to_talk: bool) -> Vec<Final> {
    let mut out = Vec::new();
    engine
        .run(
            inputs.into_iter().map(Ok),
            Mode::Offline,
            !push_to_talk,
            |f| {
                out.push(f);
                Ok(())
            },
        )
        .unwrap();
    out
}

#[test]
fn clean_utterance_is_one_final_in_both_modes() {
    for push_to_talk in [false, true] {
        let (mut engine, finished) = fake();
        let out = finals(&mut engine, utterance(push_to_talk, false), push_to_talk);
        assert_eq!(out.len(), 1, "push_to_talk={push_to_talk}");
        assert!(!out[0].incomplete && out[0].text == "scroll down");
        assert_eq!(finished.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn lost_audio_mid_command_is_incomplete_then_recovers() {
    for push_to_talk in [false, true] {
        let (mut engine, finished) = fake();
        let inputs = [
            utterance(push_to_talk, true),
            quiet(5),
            utterance(push_to_talk, false),
        ]
        .concat();
        let out = finals(&mut engine, inputs, push_to_talk);
        assert_eq!(out.len(), 2, "push_to_talk={push_to_talk}");
        // Zero actions: the damaged one carries no text and was never decoded.
        assert!(out[0].incomplete && out[0].text.is_empty());
        assert!(!out[1].incomplete && out[1].text == "scroll down");
        assert_eq!(finished.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_model_that_hears_gets_one_whole_recording_per_turn_and_no_words() {
    for push_to_talk in [false, true] {
        let mut engine = Recognizer::recording();
        let mut out = Vec::new();
        engine
            .run(
                utterance(push_to_talk, false).into_iter().map(Ok),
                Mode::Microphone(&mut |_| {}),
                !push_to_talk,
                |f| {
                    out.push(f);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(out.len(), 1, "push_to_talk={push_to_talk}");
        assert!(out[0].text.is_empty() && out[0].confident && !out[0].incomplete);
        let wav = out[0].recording.as_ref().expect("a recording").wav();
        // At least the second of speech in the fixture, as 16 kHz PCM16.
        assert!(wav.len() > 32_000, "{} bytes", wav.len());
    }
    // A file is not a microphone: nothing of it may go to the model.
    let refused = Recognizer::recording().run(std::iter::empty(), Mode::Offline, false, |_| Ok(()));
    assert!(refused.is_err());
}

#[test]
fn gap_between_utterances_costs_nothing() {
    let (mut engine, _) = fake();
    let inputs = [
        quiet(4),
        vec![Input::Gap],
        quiet(4),
        utterance(false, false),
    ]
    .concat();
    let out = finals(&mut engine, inputs, false);
    assert!(out.len() == 1 && !out[0].incomplete);
}

#[test]
fn speech_without_the_talk_key_is_ignored() {
    // Playback and background voices never open a push-to-talk utterance.
    let (mut engine, finished) = fake();
    let out = finals(&mut engine, [speech(), quiet(TURN_END)].concat(), true);
    assert!(out.is_empty());
    let late = [speech(), vec![Input::Key(true), Input::Key(false)]].concat();
    assert!(finals(&mut engine, late, true).is_empty());
    assert_eq!(finished.load(Ordering::SeqCst), 0);
}

#[test]
fn held_key_ignores_a_pause_inside_the_command() {
    let (mut engine, _) = fake();
    let mut audio = speech();
    let at = onset(&audio) + 20;
    audio.splice(at..at, quiet(PAUSE * 3));
    let out = finals(
        &mut engine,
        [vec![Input::Key(true)], audio, vec![Input::Key(false)]].concat(),
        true,
    );
    assert_eq!(out.len(), 1, "one hold is one utterance");
}

/// One unbroken utterance of `frames` voiced frames, longer than the decoder queue.
fn long_utterance(frames: usize) -> Vec<Input> {
    let audio = speech();
    let start = onset(&audio);
    let mut gate = Gate::default();
    let end = audio
        .iter()
        .position(
            |input| matches!(input, Input::Frame(f) if gate.push(*f) == Some(Event::EndOfSpeech)),
        )
        .unwrap()
        - PAUSE;
    audio[start..=end]
        .iter()
        .cycle()
        .take(frames)
        .cloned()
        .collect()
}

/// Withhold the decoder until the producer has filled the queue, then keep producing.
fn stalled(
    first: Vec<Input>,
    rest: Vec<Input>,
    produced: &AtomicBool,
) -> impl Iterator<Item = Result<Input>> {
    first.into_iter().map(Ok).chain(
        std::iter::once_with(|| {
            produced.store(true, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(200));
        })
        .flat_map(move |_| rest.clone().into_iter().map(Ok)),
    )
}

fn open() -> Turns {
    Turns {
        open: true,
        ..Turns::default()
    }
}

fn wait_for(produced: &AtomicBool) {
    while !produced.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn an_utterance_longer_than_the_cap_is_split_and_listening_goes_on() {
    // Background noise holds the gate open indefinitely; at the cap the utterance ends, is
    // decoded, and what follows starts a new one.
    let (mut engine, _) = fake();
    let inputs = [long_utterance(MAX_UTTERANCE_FRAMES + 200), quiet(TURN_END)].concat();
    let out = finals(&mut engine, inputs, false);
    assert_eq!(
        out.len(),
        2,
        "the cap must split a never-ending utterance: {}",
        out.len()
    );
    // The first is decoded in parts, whose text is joined.
    assert!(
        out.iter()
            .all(|f| !f.incomplete && f.text.starts_with("scroll down"))
    );
    assert_eq!(out[1].text, "scroll down");
}

#[test]
fn a_hold_that_reaches_the_cap_sends_what_was_heard_once() {
    let (mut engine, finished) = fake();
    let inputs = [
        vec![Input::Key(true)],
        long_utterance(MAX_UTTERANCE_FRAMES * 2),
        vec![Input::Key(false)],
        utterance(true, false),
    ]
    .concat();
    let out = finals(&mut engine, inputs, true);
    assert_eq!(out.len(), 2, "the rest of the hold is not another command");
    assert!(out.iter().all(|f| !f.incomplete && !f.talk_timed_out));
    // Each part of the long one is one decode: 5 minutes in parts of at most 55 s.
    assert_eq!(finished.load(Ordering::SeqCst), 6 + 1);
    assert_eq!(out[0].text, ["scroll down"; 6].join(" "));
    assert_eq!(out[1].text, "scroll down");
}

#[test]
fn the_cap_ends_the_hold_on_the_bar_even_with_a_backlogged_decoder() {
    use std::cell::RefCell;

    let inputs = [
        vec![Input::Key(true)],
        long_utterance(MAX_UTTERANCE_FRAMES + 200),
        vec![Input::Key(true), Input::Key(false)],
        utterance(true, false),
    ]
    .concat();
    let sequence = RefCell::new(Vec::new());
    // No decoder consumes the packets. Capture feedback cannot wait for a finalized result.
    produce(
        inputs.into_iter().map(Ok),
        None,
        Turns::default(),
        Some(&mut |event| match event {
            TalkFeedback::Push(true) => sequence.borrow_mut().push("press"),
            TalkFeedback::Push(false) => sequence.borrow_mut().push("release"),
            TalkFeedback::TimedOut { .. } => sequence.borrow_mut().push("time limit"),
            TalkFeedback::Level(_) | TalkFeedback::Ended { .. } => {}
        }),
        |packet| {
            if packet.kind == Kind::End {
                assert!(!packet.gap);
                sequence.borrow_mut().push("finish decode");
            }
            Ok(())
        },
    )
    .unwrap();
    // The release of the capped hold says nothing more.
    assert_eq!(
        sequence.into_inner(),
        [
            "press",
            "release",
            "finish decode",
            "press",
            "release",
            "finish decode"
        ]
    );
}

#[test]
fn push_to_talk_keeps_the_onset_during_a_slow_connection() {
    let produced = AtomicBool::new(false);
    let mut first = vec![Input::Key(true)];
    first.extend(long_utterance(900));
    let inputs = stalled(first, vec![Input::Key(false)], &produced);
    let (mut engine, finished) = fake();
    let mut out = Vec::new();
    pipeline(inputs, Mode::Live, Turns::default(), |rx| {
        wait_for(&produced);
        engine.decode(rx, |f| {
            out.push(f);
            Ok(())
        })
    })
    .unwrap();
    assert_eq!(out.len(), 1);
    assert!(!out[0].incomplete);
    assert_eq!(finished.load(Ordering::SeqCst), 1);
}

#[test]
fn queue_overflow_tells_the_decoder_frames_were_lost() {
    let produced = AtomicBool::new(false);
    let inputs = stalled(long_utterance(BACKLOG + 200), quiet(TURN_END), &produced);
    let mut gaps = Vec::new();
    pipeline(inputs, Mode::Live, open(), |rx| {
        wait_for(&produced);
        gaps.extend(rx.into_iter().flatten().map(|p| p.gap));
        Ok(())
    })
    .unwrap();
    assert!(
        gaps.contains(&true),
        "decoder must learn that frames were lost"
    );
}

#[test]
fn overflow_spoils_one_command_and_listening_goes_on() {
    // A slow decoder costs only the overrun command, not the session.
    let produced = AtomicBool::new(false);
    let rest = [quiet(TURN_END), utterance(false, false)].concat();
    let inputs = stalled(long_utterance(BACKLOG + 200), rest, &produced);
    let (mut engine, finished) = fake();
    let mut out = Vec::new();
    pipeline(inputs, Mode::Live, open(), |rx| {
        wait_for(&produced);
        engine.decode(rx, |f| {
            out.push(f);
            Ok(())
        })
    })
    .unwrap();
    assert_eq!(out.len(), 2);
    assert!(out[0].incomplete && out[0].text.is_empty());
    assert!(!out[1].incomplete && out[1].text == "scroll down");
    // The long one's first part was decoded before the loss; its text goes nowhere.
    assert_eq!(finished.load(Ordering::SeqCst), 2);
}

const CLIPS: [&[u8]; 2] = [
    include_bytes!("../tests/fixtures/en0.wav"),
    include_bytes!("../tests/fixtures/en1.wav"),
];

#[test]
fn each_recorded_clip_ends_as_one_utterance() {
    for (i, wav) in CLIPS.iter().enumerate() {
        for push_to_talk in [false, true] {
            let (mut engine, _) = fake();
            let mut inputs: Vec<_> = wav_frames(*wav).unwrap().map(Result::unwrap).collect();
            if push_to_talk {
                inputs.insert(0, Input::Key(true));
                inputs.push(Input::Key(false));
            } else {
                inputs.extend(quiet(TURN_END));
            }
            let out = finals(&mut engine, inputs, push_to_talk);
            assert_eq!(out.len(), 1, "clip {i} push_to_talk={push_to_talk}");
        }
    }
}

#[test]
fn a_minute_of_silence_makes_no_request() {
    // 60 s is 3750 frames. A quiet room (white noise near -48 dBFS) must not wake the gate.
    // Louder broadband noise can: Earshot has no noise guarantee, so that is a stated limit.
    let mut seed = 12345u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.008
    };
    for push_to_talk in [false, true] {
        for loud in [false, true] {
            let mut inputs: Vec<_> = (0..3750)
                .map(|_| Input::Frame(std::array::from_fn(|_| if loud { noise() } else { 0. })))
                .collect();
            if push_to_talk {
                inputs.insert(0, Input::Key(true));
                inputs.push(Input::Key(false));
            }
            let (mut engine, finished) = fake();
            assert!(finals(&mut engine, inputs, push_to_talk).is_empty());
            assert_eq!(finished.load(Ordering::SeqCst), 0);
        }
    }
}

#[test]
fn paced_tail_includes_the_silence_gate() {
    // Without partial text an open turn waits 70 quiet frames of 16 ms; a final cannot land sooner.
    let (mut engine, _) = fake();
    let mut tails = Vec::new();
    engine
        .replay_from(SPEECH, |result| {
            tails.push(result.speech_end.elapsed());
            Ok(())
        })
        .unwrap();
    assert_eq!(tails.len(), 1);
    assert!(tails[0] >= Duration::from_millis(1120), "{:?}", tails[0]);
}

#[test]
fn text_too_slow_for_its_audio_is_not_confident_but_is_kept_for_display() {
    let (mut engine, _) = fake();
    let slow = [long_utterance(400), quiet(TURN_END)].concat();
    let out = finals(&mut engine, slow, false);
    // "scroll down" over six seconds of speech: shown as heard, never acted on.
    assert!(out.len() == 1 && !out[0].confident && out[0].text == "scroll down");
    let (mut engine, _) = fake();
    let out = finals(&mut engine, utterance(false, false), false);
    assert!(out[0].confident, "a normal command must pass");
}

#[test]
fn a_disconnected_hold_never_finalizes_and_the_next_press_is_clean() {
    for audio in [quiet(5), speech()] {
        let (mut engine, finished) = fake();
        let inputs = [
            vec![Input::Key(true)],
            audio,
            vec![Input::Cancel],
            speech(),
            utterance(true, false),
        ]
        .concat();
        let out = finals(&mut engine, inputs, true);
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        assert_eq!(out.iter().filter(|f| !f.incomplete).count(), 1);
        assert!(out.last().is_some_and(|f| f.text == "scroll down"));
    }
}

#[test]
fn cloud_partials_are_independent_of_previous_turn_latency() {
    struct Cloud;
    struct Stream;
    impl Engine for Cloud {
        fn cloud(&self) -> bool {
            true
        }
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Ok(Box::new(Stream))
        }
    }
    impl Utterance for Stream {
        fn feed(&mut self, _: &[f32]) -> Result<()> {
            Ok(())
        }
        fn update(&mut self) -> Result<String> {
            Ok("partial".into())
        }
        fn finish(self: Box<Self>) -> Result<String> {
            Ok("final".into())
        }
    }
    let (mut engine, _) = fake();
    engine.engine = Box::new(Cloud);
    let updates = Arc::new(AtomicUsize::new(0));
    let count = updates.clone();
    engine.on_partial(move |_, _| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    engine
        .run(
            utterance(true, false).into_iter().map(Ok),
            Mode::Microphone(&mut |_| {}),
            false,
            |_| Ok(()),
        )
        .unwrap();
    assert!(updates.load(Ordering::SeqCst) > 0);
}

#[test]
fn speech_errors_preserve_the_category_without_remote_content() {
    for reason in [
        SpeechError::Consent,
        SpeechError::Keyring,
        SpeechError::MissingKey,
        SpeechError::Key,
        SpeechError::Timeout,
        SpeechError::Network,
    ] {
        let mut failure = None;
        assert!(lost::<()>(Err(reason.into()), &mut failure).is_none());
        assert_eq!(failure, Some(reason));
    }
    let mut failure = None;
    lost::<()>(Err("private".into()), &mut failure);
    assert_eq!(failure, Some(SpeechError::Decoder));
}

#[test]
fn a_cloud_stream_opens_on_the_press_and_a_silent_hold_says_nothing() {
    struct Cloud(Arc<AtomicUsize>, Arc<AtomicUsize>);
    impl Engine for Cloud {
        fn cloud(&self) -> bool {
            true
        }
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(FakeStream(self.1.clone())))
        }
    }
    let (opened, finished) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (mut engine, _) = fake();
    engine.engine = Box::new(Cloud(opened.clone(), finished.clone()));
    let silent = [vec![Input::Key(true)], quiet(5), vec![Input::Key(false)]].concat();
    let mut spoken = utterance(true, false).into_iter();
    let press = spoken.next().unwrap();
    assert!(matches!(press, Input::Key(true)));
    // Nothing follows the press until the stream is open.
    let wait = std::iter::once_with(|| {
        let start = Instant::now();
        while opened.load(Ordering::SeqCst) < 2 {
            assert!(start.elapsed() < Duration::from_secs(5), "not opened");
            thread::sleep(Duration::from_millis(1));
        }
        Input::Frame([0.; FRAME_SIZE])
    });
    let inputs = silent.into_iter().chain([press]).chain(wait).chain(spoken);
    let mut out = Vec::new();
    engine
        .run(inputs.map(Ok), Mode::Microphone(&mut |_| {}), false, |f| {
            out.push(f.text);
            Ok(())
        })
        .unwrap();
    assert_eq!(out, ["scroll down"]);
    assert_eq!(opened.load(Ordering::SeqCst), 2);
    assert_eq!(finished.load(Ordering::SeqCst), 1);
}

/// en0 with silence inserted in the middle of its speech, then the turn's end.
fn paused(ms: usize) -> Vec<Input> {
    let mut audio = speech();
    let at = onset(&audio) + 20;
    audio.splice(at..at, quiet(ms / 16));
    [audio, quiet(TURN_END)].concat()
}

/// Turns the producer makes of `inputs` with the microphone on, under one decoder opinion.
fn split(inputs: Vec<Input>, tail: turn::Tail) -> usize {
    let turns = open();
    let hints = turns.hints.clone();
    let mut ended = 0;
    produce(inputs.into_iter().map(Ok), None, turns, None, |packet| {
        // As the decoder would after each partial.
        if packet.kind == Kind::Audio && packet.quiet >= 4 {
            hints.set(packet.turn, tail, false);
        }
        ended += usize::from(packet.kind == Kind::End);
        Ok(())
    })
    .unwrap();
    ended
}

#[test]
fn the_frames_that_open_a_turn_count_as_speech() {
    let taken = std::cell::Cell::new(0);
    let inputs = speech().into_iter().inspect(|_| taken.set(taken.get() + 1));
    let mut voiced = Vec::new();
    produce(inputs.map(Ok), None, open(), None, |packet| {
        voiced.extend(packet.voiced.then(|| taken.get()));
        Ok(())
    })
    .unwrap();
    // All sent at once, when the last of them opened the turn.
    let opening = voiced.iter().filter(|at| **at == voiced[0]).count();
    assert_eq!(opening, ATTACK_FRAMES);
}

#[test]
fn thinking_pauses_do_not_split_a_sentence() {
    use turn::Tail;
    for (ms, tail, turns) in [
        (400, Tail::Unknown, 1),
        (800, Tail::Unknown, 1),
        (900, Tail::Finished, 1),
        (1500, Tail::Unknown, 2),
        (1500, Tail::Unfinished, 1),
        (400, Tail::Command, 2),
    ] {
        assert_eq!(split(paused(ms), tail), turns, "{ms} ms {tail:?}");
    }
}

#[test]
fn the_microphone_stays_on_for_the_next_request_until_turned_off() {
    let (mut engine, _) = fake();
    let inputs = [
        vec![Input::Open(true)],
        speech(),
        quiet(TURN_END),
        speech(),
        // Turning it off sends what was being said.
        vec![Input::Open(false)],
        speech(),
        quiet(TURN_END),
    ]
    .concat();
    assert_eq!(finals(&mut engine, inputs, true).len(), 2);
}

#[test]
fn a_hold_with_the_microphone_on_is_one_utterance_and_listening_goes_on() {
    let (mut engine, _) = fake();
    // The key goes down mid-sentence, and a long pause inside the hold does not end it.
    let mut audio = speech();
    let at = onset(&audio) + 20;
    audio.insert(at, Input::Key(true));
    let inputs = [
        audio,
        quiet(TURN_END),
        speech(),
        vec![Input::Key(false)],
        utterance(false, false),
    ]
    .concat();
    assert_eq!(finals(&mut engine, inputs, false).len(), 2);
}

#[test]
fn an_engine_that_ends_turns_still_waits_out_a_short_pause() {
    use turn::Tail;
    for (ms, said, turns_made) in [
        // With no word from the engine the fallback is longer than all the silence here.
        (1500, None, 0),
        // The server heard an end at 640 ms; the words say how much longer to give the speaker.
        (900, Some(Tail::Finished), 1),
        (1500, Some(Tail::Finished), 2),
        (1500, Some(Tail::Unfinished), 1),
    ] {
        let turns = Turns {
            engine_ends: true,
            ..open()
        };
        let hints = turns.hints.clone();
        let mut ended = 0;
        produce(
            paused(ms).into_iter().map(Ok),
            None,
            turns,
            None,
            |packet| {
                if packet.kind == Kind::Audio
                    && packet.quiet >= 40
                    && let Some(tail) = said
                {
                    hints.set(packet.turn, tail, true);
                }
                ended += usize::from(packet.kind == Kind::End);
                Ok(())
            },
        )
        .unwrap();
        // The turn under way when the input ends is closed by no packet.
        assert_eq!(ended, turns_made, "{ms} ms {said:?}");
    }
}

#[test]
fn noise_after_the_engine_ended_a_turn_does_not_keep_it_open() {
    let turns = Turns {
        engine_ends: true,
        ..open()
    };
    let hints = turns.hints.clone();
    let mut ended = 0;
    // Sound that the gate takes for voice, without a quiet frame long enough to count.
    let audio = speech();
    let at = onset(&audio);
    let inputs = audio[..at + 30]
        .iter()
        .cloned()
        .chain((0..20).flat_map(|_| audio[at..at + 30].to_vec()));
    produce(inputs.map(Ok), None, turns, None, |packet| {
        hints.set(packet.turn, turn::Tail::Finished, true);
        ended += usize::from(packet.kind == Kind::End);
        Ok(())
    })
    .unwrap();
    assert!(ended >= 1);
}

#[test]
fn every_way_a_turn_ends_says_why() {
    let why = |inputs: Vec<Input>, turns: Turns| {
        let mut whys = Vec::new();
        let mut hear = |event| {
            if let TalkFeedback::Ended { why, ms } = event {
                assert!(ms > 100, "{why}: {ms}");
                whys.push(why);
            }
        };
        produce(
            inputs.into_iter().map(Ok),
            None,
            turns,
            Some(&mut hear),
            |_| Ok(()),
        )
        .unwrap();
        whys
    };
    let pause = [speech(), quiet(TURN_END)].concat();
    assert_eq!(why(pause, open()), ["pause"]);
    let mic_off = [speech(), vec![Input::Open(false)]].concat();
    assert_eq!(why(mic_off, open()), ["mic_off"]);
    let released = [vec![Input::Key(true)], speech(), vec![Input::Key(false)]].concat();
    assert_eq!(why(released, Turns::default()), ["released"]);
}

#[test]
fn an_engine_that_ends_turns_but_fails_says_so_at_the_first_pause() {
    struct Failing;
    impl Engine for Failing {
        fn cloud(&self) -> bool {
            true
        }
        fn ends_turns(&self) -> bool {
            true
        }
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Err(SpeechError::Keyring.into())
        }
    }
    let (mut engine, _) = fake();
    engine.engine = Box::new(Failing);
    let mut out = Vec::new();
    // Long enough for a pause, far too short for the wait that covers a silent engine. As fast as
    // a microphone, so that the decoder's word arrives in time.
    let inputs = [speech(), quiet(TURN_END)].concat().into_iter().map(|i| {
        std::thread::sleep(Duration::from_millis(2));
        Ok(i)
    });
    engine
        .run(inputs, Mode::Microphone(&mut |_| {}), true, |r| {
            out.push(r.error);
            Ok(())
        })
        .unwrap();
    assert_eq!(out.first(), Some(&Some(SpeechError::Keyring)));
}

#[test]
fn noise_on_an_open_microphone_reports_nothing() {
    struct Wordless;
    impl Engine for Wordless {
        fn cloud(&self) -> bool {
            true
        }
        fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
            Ok(Box::new(Wordless))
        }
    }
    impl Utterance for Wordless {
        fn feed(&mut self, _: &[f32]) -> Result<()> {
            Ok(())
        }
        fn update(&mut self) -> Result<String> {
            Ok(String::new())
        }
        fn finish(self: Box<Self>) -> Result<String> {
            Err(SpeechError::NoWords.into())
        }
    }
    for (open, reported) in [(true, 0), (false, 1)] {
        let (mut engine, _) = fake();
        engine.engine = Box::new(Wordless);
        let mut out = Vec::new();
        engine
            .run(
                utterance(!open, false).into_iter().map(Ok),
                Mode::Microphone(&mut |_| {}),
                open,
                |f| {
                    out.push(f.error);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(out.len(), reported, "open={open}");
    }
}
