//! The session loop against a scripted model and a real daemon whose worker is a stand-in.
use super::{
    Call, Command, Event, Failure,
    session::{Link, Session, Speaker},
    wire_tests::{KEY, Saw, Say, talk},
};
use highdive_core::{
    commands::Phrases,
    run_in,
    task::{EndKind, Ended, JobKind, Jobs, TaskEvent},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

#[derive(Default)]
pub(super) struct Heard {
    pub queued: usize,
    pub held: bool,
    pub cuts: u32,
    pub lost: bool,
}

#[derive(Clone, Default)]
pub(super) struct Fake(pub Arc<Mutex<Heard>>);

impl Speaker for Fake {
    fn play(&mut self, pcm: &[i16], _: u32) {
        self.0.lock().unwrap().queued += pcm.len();
    }
    fn hold(&mut self, on: bool) {
        self.0.lock().unwrap().held = on;
    }
    fn cut(&mut self) {
        let mut heard = self.0.lock().unwrap();
        heard.queued = 0;
        heard.cuts += 1;
    }
    fn playing(&self) -> bool {
        self.0.lock().unwrap().queued > 0
    }
    fn lost(&self) -> bool {
        self.0.lock().unwrap().lost
    }
}

/// Every state the bar was told: its name, the words with it and whether the model sees.
type Statuses = Arc<Mutex<Vec<(String, String, bool)>>>;

struct Rig {
    mic: mpsc::Sender<Result<Vec<f32>, String>>,
    events: mpsc::Sender<Event>,
    audio: mpsc::Receiver<Vec<i16>>,
    commands: mpsc::UnboundedReceiver<Command>,
    speaker: Fake,
    status: Statuses,
    spent: Arc<Mutex<u64>>,
    loud: Arc<Mutex<Vec<u8>>>,
    session: JoinHandle<String>,
}

struct Opts {
    daemon: PathBuf,
    takes_news: bool,
    pictures: bool,
    stills: bool,
    screen: bool,
    model: &'static str,
    budget: u64,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            daemon: "/nonexistent/control.sock".into(),
            takes_news: true,
            pictures: true,
            stills: false,
            screen: false,
            model: "gemini-live-1",
            budget: u64::MAX,
        }
    }
}

fn start(opts: Opts) -> Rig {
    let (mic, heard) = mpsc::channel(64);
    let (audio, audio_out) = mpsc::channel(500);
    let (commands, commands_out) = mpsc::unbounded_channel();
    let (events, events_in) = mpsc::channel(64);
    let speaker = Fake::default();
    let loud = Arc::new(Mutex::new(Vec::new()));
    let levels = loud.clone();
    let status = Statuses::default();
    let said = status.clone();
    let spent = Arc::new(Mutex::new(0));
    let total = spent.clone();
    let budget = opts.budget;
    let session = Session {
        model: highdive_core::live::model(opts.model).unwrap(),
        screen: opts.screen,
        daemon: opts.daemon,
        mic: heard,
        speaker: Box::new(speaker.clone()),
        level: Box::new(move |percent| levels.lock().unwrap().push(percent)),
        charge: Box::new(move |nano| {
            let mut total = total.lock().unwrap();
            *total += nano;
            if *total >= budget {
                return Err("The daily limit is reached.".into());
            }
            Ok(())
        }),
        status: Box::new(move |state, text, sees| {
            said.lock().unwrap().push((state.into(), text.into(), sees));
        }),
        phrases: Phrases::english(),
    };
    let link = Link {
        maker: "Google",
        output_rate: 24000,
        calls_tools: true,
        takes_news: opts.takes_news,
        pictures: opts.pictures,
        stills: opts.stills,
        unbroken: false,
        audio,
        commands,
        events: events_in,
        // The script decides when the connection ends: by dropping `events`.
        done: tokio::spawn(async { Err(Failure::Network.into()) }),
        line: Default::default(),
    };
    Rig {
        mic,
        events,
        audio: audio_out,
        commands: commands_out,
        speaker,
        status,
        spent,
        loud,
        session: tokio::spawn(session.run(link)),
    }
}

impl Rig {
    async fn send(&self, event: Event) {
        self.events.send(event).await.unwrap();
    }

    async fn call(&self, name: &str, args: Value) {
        let call = Call {
            id: "1".into(),
            name: name.into(),
            args,
        };
        self.send(Event::Call(call)).await;
    }

    async fn told(&mut self) -> Command {
        timeout(Duration::from_secs(20), self.commands.recv())
            .await
            .expect("the model is told something")
            .unwrap()
    }

    async fn result(&mut self) -> (bool, String) {
        match self.told().await {
            Command::Result { ok, text, .. } => (ok, text),
            other => panic!("{other:?}"),
        }
    }

    /// News that is spoken; silent progress is passed over.
    async fn news(&mut self) -> String {
        loop {
            match self.told().await {
                Command::News {
                    text, speak: true, ..
                } => return text,
                Command::News { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }

    /// The user hangs up; the script closes when told to, as a server does.
    async fn end(self) -> String {
        drop(self.mic);
        closed(self.commands, self.events).await;
        self.session.await.unwrap()
    }
}

async fn closed(mut commands: mpsc::UnboundedReceiver<Command>, events: mpsc::Sender<Event>) {
    while !matches!(commands.recv().await, Some(Command::End) | None) {}
    drop(events);
}

/// A daemon whose worker does as the words say.
pub(super) fn daemon() -> (tempfile::TempDir, PathBuf, Arc<Mutex<Vec<String>>>) {
    daemon_showing(b"jpeg".to_vec())
}

/// And whose screen is `screen`.
fn daemon_showing(screen: Vec<u8>) -> (tempfile::TempDir, PathBuf, Arc<Mutex<Vec<String>>>) {
    fn worker(mut jobs: Jobs, seen: Arc<Mutex<Vec<String>>>, screen: Vec<u8>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let supervisor = jobs.supervisor();
        runtime.block_on(async move {
            while let Some(mut job) = jobs.next().await {
                if job.kind == JobKind::View {
                    supervisor.viewed(screen.clone());
                    let _ = job.events.send(TaskEvent::End(Ended {
                        kind: EndKind::Done,
                        text: String::new(),
                        success: true,
                    }));
                    continue;
                }
                let words = match &job.kind {
                    JobKind::Steps(args) => args.clone(),
                    _ => job.request.clone(),
                };
                seen.lock().unwrap().push(words.clone());
                supervisor.reset();
                let mut ok = true;
                if words.contains("Send") {
                    let _ = job.events.send(TaskEvent::Approve {
                        text: "Click Send".into(),
                        id: 7,
                    });
                    // Nobody in the session can answer; the user never does here.
                    tokio::select! {
                        answer = job.answers.recv() => ok = answer.is_some_and(|a| a.yes),
                        () = supervisor.stopped() => ok = false,
                        () = sleep(Duration::from_millis(400)) => ok = false,
                    }
                }
                if words.contains("forever") {
                    supervisor.stopped().await;
                    ok = false;
                }
                let _ = job.events.send(TaskEvent::Result {
                    ok,
                    text: if ok {
                        "1 key: pressed"
                    } else {
                        "1 click: not approved"
                    }
                    .into(),
                });
                let mut ended = Ended {
                    kind: if ok { EndKind::Done } else { EndKind::Failed },
                    text: if ok { "All done." } else { "Stopped." }.into(),
                    success: ok,
                };
                if words == "chat" {
                    ended.kind = EndKind::Said;
                    ended.text = "I saved it.".into();
                }
                let _ = job.events.send(TaskEvent::End(ended));
            }
        });
    }
    let dir = tempfile::tempdir().unwrap();
    let (root, path) = (dir.path().to_owned(), dir.path().join("control.sock"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let theirs = seen.clone();
    // A socket path exists on Unix, while Windows only has a named pipe with no file.
    let (ready, listening) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        run_in(&root, move |jobs| {
            let _ = ready.send(());
            worker(jobs, theirs, screen)
        })
        .unwrap()
    });
    listening
        .recv_timeout(Duration::from_secs(10))
        .expect("no daemon");
    (dir, path, seen)
}

fn speech() -> Vec<f32> {
    let wav = include_bytes!("../../tests/fixtures/en0.wav");
    (wav[44..].as_chunks::<2>().0.iter())
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_cannot_be_shown_is_said_and_is_not_paid_for() {
    let opts = Opts {
        model: "gpt-live-1.2",
        screen: true,
        ..Opts::default()
    };
    let mut rig = start(opts);
    rig.send(Event::Ready).await;
    // Under the two quiet minutes that end a session.
    sleep(Duration::from_secs(48)).await;
    let seeing = *rig.spent.lock().unwrap();
    assert!(
        (54_000_000..58_000_000).contains(&seeing),
        "$0.07 a minute: {seeing}"
    );

    rig.send(Event::Blind("No video.".into())).await;
    let told = loop {
        match rig.told().await {
            Command::News { text, speak, .. } if speak => break text,
            _ => {}
        }
    };
    assert!(
        told.contains("No video.") && told.contains("cannot see"),
        "{told}"
    );
    sleep(Duration::from_millis(200)).await;
    let last = rig.status.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        last,
        (
            "listening".into(),
            "No video. It cannot see your screen.".into(),
            false
        )
    );
    while rig.commands.try_recv().is_ok() {}
    let before = *rig.spent.lock().unwrap();
    sleep(Duration::from_secs(48)).await;
    let after = *rig.spent.lock().unwrap() - before;
    assert!(
        (39_000_000..41_000_000).contains(&after),
        "$0.05 without: {after}"
    );
    // And no more pictures are taken for it.
    let extra = rig.commands.try_recv();
    assert!(extra.is_err(), "{extra:?}");
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn the_first_words_go_out_before_the_session_is_ready_and_ungated() {
    let mut rig = start(Opts::default());
    let began = Instant::now();
    rig.mic.send(Ok(vec![0.001; 320])).await.unwrap();
    let chunk = rig.audio.recv().await.unwrap();
    assert_eq!(chunk.len(), 320);
    assert_eq!(began.elapsed(), Duration::ZERO);
    assert_eq!(rig.end().await, "Live conversation ended.");
}

#[tokio::test(start_paused = true)]
async fn speech_over_the_voice_holds_it_at_once_and_takes_the_floor_if_it_goes_on() {
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    rig.send(Event::Audio(vec![9000; 240_000])).await;
    sleep(Duration::from_millis(10)).await;
    let speech = speech();
    // Where the words begin in the recording.
    let onset = speech.iter().position(|s| s.abs() > 0.05).unwrap();
    let mut held_after = None;
    for (i, block) in speech[onset..].chunks(160).enumerate() {
        rig.mic.send(Ok(block.to_vec())).await.unwrap();
        sleep(Duration::from_millis(10)).await;
        let heard = rig.speaker.0.lock().unwrap();
        if heard.held && held_after.is_none() {
            held_after = Some((i + 1) * 10);
        }
        if heard.cuts > 0 {
            break;
        }
    }
    let held_after = held_after.expect("the voice is held");
    println!("speech to silence: {held_after} ms of audio");
    assert!(held_after < 200, "{held_after}");
    assert_eq!(rig.speaker.0.lock().unwrap().cuts, 1);
    // The rest of the old reply is dropped, a later one is played.
    rig.send(Event::Audio(vec![9000; 100])).await;
    sleep(Duration::from_millis(700)).await;
    rig.send(Event::Audio(vec![9000; 50])).await;
    sleep(Duration::from_millis(10)).await;
    assert_eq!(rig.speaker.0.lock().unwrap().queued, 50);
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_short_sound_holds_the_voice_and_it_goes_on() {
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    rig.send(Event::Audio(vec![9000; 240_000])).await;
    sleep(Duration::from_millis(10)).await;
    let speech = speech();
    let onset = speech.iter().position(|s| s.abs() > 0.05).unwrap();
    let burst = speech[onset..onset + 4800].to_vec();
    rig.mic.send(Ok(burst)).await.unwrap();
    rig.mic.send(Ok(vec![0.; 16000])).await.unwrap();
    sleep(Duration::from_millis(10)).await;
    {
        let heard = rig.speaker.0.lock().unwrap();
        assert_eq!((heard.cuts, heard.held), (0, false));
        assert_eq!(heard.queued, 240_000);
    }
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn the_bar_is_told_how_loud_the_microphone_is_and_when_it_gives_nothing() {
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    for chunk in speech().chunks(1600).take(20) {
        rig.mic.send(Ok(chunk.to_vec())).await.unwrap();
        sleep(Duration::from_millis(100)).await;
    }
    {
        let loud = rig.loud.lock().unwrap();
        // About fifteen a second, and speech moves it.
        assert!((25..=35).contains(&loud.len()), "{}", loud.len());
        assert!(loud.iter().any(|&percent| percent > 30), "{loud:?}");
    }
    let notes = |rig: &Rig| {
        let status = rig.status.lock().unwrap();
        status.iter().filter(|s| s.1.contains("no sound")).count()
    };
    // A quiet room is not a dead microphone.
    for _ in 0..80 {
        rig.mic.send(Ok(vec![0.001; 1600])).await.unwrap();
    }
    sleep(Duration::from_millis(100)).await;
    assert_eq!(notes(&rig), 0);
    for _ in 0..59 {
        rig.mic.send(Ok(vec![0.; 1600])).await.unwrap();
    }
    sleep(Duration::from_millis(100)).await;
    assert_eq!(notes(&rig), 0, "not before six seconds");
    for _ in 0..30 {
        rig.mic.send(Ok(vec![0.; 1600])).await.unwrap();
    }
    sleep(Duration::from_millis(100)).await;
    assert_eq!(notes(&rig), 1, "said once");
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn half_an_hour_is_billed_once_a_second_and_queues_do_not_grow() {
    let mut rig = start(Opts::default());
    rig.send(Event::Ready).await;
    for second in 0..1800 {
        rig.send(Event::Heard("hello ".into())).await;
        rig.send(Event::Said("hi".into())).await;
        rig.mic.send(Ok(vec![0.; 1600])).await.unwrap();
        sleep(Duration::from_secs(1)).await;
        let mut chunks = 0;
        while rig.audio.try_recv().is_ok() {
            chunks += 1;
        }
        assert!(chunks <= 5, "second {second}: {chunks}");
        assert!(rig.commands.try_recv().is_err());
    }
    let minute = highdive_core::live::model("gemini-live-1").unwrap().minute;
    let spent = *rig.spent.lock().unwrap();
    assert!(spent.abs_diff(30 * minute) <= minute / 30, "{spent}");
    assert!(!rig.session.is_finished());
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_limit_is_charged_once_even_when_reported_usage_is_higher() {
    let rig = start(Opts {
        budget: 1_000_000,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.send(Event::Cost(2_000_000)).await;
    let why = rig.session.await.unwrap();
    assert_eq!(why, "The daily limit is reached.");
    assert_eq!(*rig.spent.lock().unwrap(), 2_000_000);
}

#[tokio::test]
async fn look_needs_a_socket_that_takes_pictures() {
    let mut rig = start(Opts {
        pictures: false,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.call("look", json!({})).await;
    assert_eq!(
        rig.result().await,
        (false, "There is no picture of the screen right now.".into())
    );
    assert!(rig.commands.try_recv().is_err());
    rig.end().await;

    let mut rig = start(Opts::default());
    rig.send(Event::Ready).await;
    rig.call("look", json!({})).await;
    assert!(!rig.result().await.0);
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn every_way_it_cannot_go_on_is_one_sentence() {
    // The limit.
    let mut rig = start(Opts {
        budget: 1,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    assert_eq!(
        (&mut rig.session).await.unwrap(),
        "The daily limit is reached."
    );
    assert!(matches!(rig.commands.recv().await, Some(Command::End)));

    // Spent before it starts: nothing is sent.
    let rig = start(Opts {
        budget: 0,
        ..Opts::default()
    });
    assert_eq!(rig.session.await.unwrap(), "The daily limit is reached.");

    // The connection fails.
    let rig = start(Opts::default());
    drop(rig.events);
    assert_eq!(
        rig.session.await.unwrap(),
        "No connection to Google. Check your network."
    );

    // Nobody says anything.
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    let began = Instant::now();
    assert!(rig.session.await.unwrap().contains("quiet"));
    assert!(
        began.elapsed() < Duration::from_secs(126),
        "{:?}",
        began.elapsed()
    );

    // The user speaks and nothing ever comes back.
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    sleep(Duration::from_millis(10)).await;
    rig.mic.send(Ok(speech())).await.unwrap();
    let began = Instant::now();
    assert_eq!(rig.session.await.unwrap(), "Google stopped answering.");
    assert!(began.elapsed() < Duration::from_secs(36));

    // The speaker goes, and the microphone's own words.
    let rig = start(Opts::default());
    rig.speaker.0.lock().unwrap().lost = true;
    assert!(
        rig.session
            .await
            .unwrap()
            .starts_with("The speaker is gone")
    );
    let rig = start(Opts::default());
    rig.mic.send(Err("No microphone.".into())).await.unwrap();
    assert_eq!(rig.session.await.unwrap(), "No microphone.");
}

#[tokio::test]
async fn act_is_done_and_answered_and_a_risky_step_waits_for_a_click() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    let began = std::time::Instant::now();
    rig.call("act", json!({"steps":[{"op":"key","keys":["Down"]}]}))
        .await;
    assert_eq!(rig.result().await, (true, "1 key: pressed".into()));
    println!("act to result through the door: {:?}", began.elapsed());
    rig.call("act", json!({"steps":[{"op":"click","element":"Send"}]}))
        .await;
    let (ok, text) = rig.result().await;
    assert!(
        ok && text.starts_with("Waiting for the user's click"),
        "{text}"
    );
    // Nothing the model or the session says answers it: it ends unapproved.
    assert!(rig.news().await.starts_with("Not done"));
    // What the door refuses reaches no worker.
    let before = seen.lock().unwrap().len();
    rig.call("act", json!({"steps":[{"op":"click","x":1,"y":2}]}))
        .await;
    assert!(!rig.result().await.0);
    rig.call("approve", json!({})).await;
    assert_eq!(rig.result().await, (false, "There is no such tool.".into()));
    assert_eq!(seen.lock().unwrap().len(), before);
    rig.end().await;
}

impl Rig {
    /// The next thing told that is not a frame of video.
    async fn past_video(&mut self) -> Command {
        loop {
            match self.told().await {
                Command::Picture(_) => {}
                other => return other,
            }
        }
    }
}

#[tokio::test]
async fn with_the_screen_a_full_picture_goes_at_a_requests_start_after_a_step_and_for_a_look() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        screen: true,
        stills: true,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    // The video.
    assert_eq!(rig.told().await, Command::Picture(b"jpeg".to_vec()));
    rig.mic.send(Ok(speech())).await.unwrap();
    let silent = Command::Show {
        jpeg: Some(b"jpeg".to_vec()),
        text: String::new(),
        silent: true,
    };
    assert_eq!(rig.past_video().await, silent);
    rig.call("act", json!({"steps":[{"op":"click","x":500,"y":250}]}))
        .await;
    match rig.past_video().await {
        Command::Result {
            ok: true,
            shows: true,
            text,
            ..
        } => assert_eq!(text, "1 key: pressed"),
        other => panic!("first the plain result: {other:?}"),
    }
    // Before the screen after it has arrived, the same click is not made again.
    rig.call("act", json!({"steps":[{"op":"click","x":500,"y":250}]}))
        .await;
    match rig.past_video().await {
        Command::Result { ok, text, .. } => assert!(!ok && text.contains("already made"), "{text}"),
        other => panic!("{other:?}"),
    }
    match rig.past_video().await {
        Command::Show {
            jpeg: Some(_),
            text,
            silent: false,
        } => assert!(text.starts_with("The screen after that step."), "{text}"),
        other => panic!("then the screen: {other:?}"),
    }
    let steps = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        steps.contains(r#""view":"#) && !steps.contains(r#""view":null"#),
        "{steps}"
    );
    rig.call("look", json!({})).await;
    assert!(matches!(
        rig.past_video().await,
        Command::Result {
            ok: true,
            shows: true,
            ..
        }
    ));
    assert!(matches!(
        rig.past_video().await,
        Command::Show {
            jpeg: Some(_),
            silent: false,
            ..
        }
    ));
    rig.end().await;
}

#[tokio::test]
async fn a_click_is_not_made_twice_on_one_picture() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    let click = json!({"steps":[{"op":"click","x":500,"y":250}]});
    // Without a picture there is nothing the position could be on.
    rig.call("act", click.clone()).await;
    assert!(!rig.result().await.0);
    rig.call("look", json!({})).await;
    assert!(matches!(rig.told().await, Command::Picture(_)));
    assert!(rig.result().await.0);
    rig.call("act", click.clone()).await;
    assert!(rig.result().await.0);
    rig.call("act", click.clone()).await;
    let (ok, text) = rig.result().await;
    assert!(!ok && text.contains("already made"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    sleep(Duration::from_millis(1100)).await;
    rig.call("look", json!({})).await;
    assert!(matches!(rig.told().await, Command::Picture(_)));
    assert!(rig.result().await.0);
    rig.call("act", click).await;
    assert!(rig.result().await.0);
    assert_eq!(seen.lock().unwrap().len(), 2);
    rig.end().await;
}

#[tokio::test]
async fn a_video_only_model_gets_one_frame_a_second_and_one_step_at_a_time() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        model: "gemini-live-duplex-1",
        takes_news: false,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.call("look", json!({})).await;
    assert!(matches!(rig.told().await, Command::Picture(_)));
    assert!(rig.result().await.0);
    rig.call("look", json!({})).await;
    let (ok, text) = rig.result().await;
    assert!(ok && text.contains("less than a second ago"), "{text}");
    let key = json!({"op":"key","keys":["Down"]});
    rig.call("act", json!({"steps":[key, key]})).await;
    let (ok, text) = rig.result().await;
    assert!(!ok && text.starts_with("One step per act"), "{text}");
    assert!(seen.lock().unwrap().is_empty());
    // What a task only said is not passed on as done.
    rig.call("task", json!({"request":"chat"})).await;
    let (_, text) = rig.result().await;
    assert!(
        text.starts_with("Answered, nothing confirms that anything was done: I saved it."),
        "{text}"
    );
    rig.end().await;
}

#[tokio::test]
async fn a_lost_answer_is_asked_again_twice_and_never_after_an_action() {
    let (_dir, path, _) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        model: "gemini-4-live",
        stills: true,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    let again = |command| match command {
        Command::Show { text, silent, .. } => {
            assert!(!silent && text.contains("got lost"), "{text}");
        }
        other => panic!("{other:?}"),
    };
    for _ in 0..3 {
        rig.send(Event::Lost).await;
    }
    again(rig.told().await);
    again(rig.told().await);
    // A new request: two more, unless something ran for it.
    rig.mic.send(Ok(speech())).await.unwrap();
    sleep(Duration::from_millis(100)).await;
    assert!(rig.commands.try_recv().is_err(), "no third time");
    rig.call("act", json!({"steps":[{"op":"key","keys":["Down"]}]}))
        .await;
    assert!(rig.result().await.0);
    rig.send(Event::Lost).await;
    sleep(Duration::from_millis(100)).await;
    assert!(rig.commands.try_recv().is_err(), "it could run twice");
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn sound_that_never_stops_does_not_keep_the_session_speaking() {
    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    for _ in 0..50 {
        // 100 ms of silence each.
        rig.send(Event::Audio(vec![0; 2400])).await;
    }
    sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.speaker.0.lock().unwrap().queued, 24000);
    rig.send(Event::Audio(vec![1000; 2400])).await;
    sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.speaker.0.lock().unwrap().queued, 26400);
    rig.end().await;
}

#[tokio::test]
async fn a_task_is_answered_at_once_and_stop_ends_it_but_not_the_session() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path.clone(),
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    sleep(Duration::from_millis(400)).await;
    rig.call("task", json!({"request":"count forever"})).await;
    let (ok, text) = rig.result().await;
    assert!(ok && text.starts_with("Started, not done yet"), "{text}");
    sleep(Duration::from_millis(200)).await;
    // Said over the task, the word is enough.
    rig.send(Event::Heard("stop".into())).await;
    assert!(rig.news().await.starts_with("Not done"));
    sleep(Duration::from_millis(600)).await;
    assert!(!rig.session.is_finished(), "our own stop is not the user's");
    // The Stop button is.
    highdive_core::halt_at(&path, false).await.unwrap();
    let why = timeout(Duration::from_secs(5), async {
        closed(rig.commands, rig.events).await;
        rig.session.await.unwrap()
    });
    assert_eq!(why.await.unwrap(), "Stopped.");
    assert_eq!(seen.lock().unwrap().as_slice(), ["count forever"]);
}

#[tokio::test]
async fn delegated_work_is_what_the_user_said_and_a_model_without_news_gets_a_result() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path.clone(),
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.send(Event::Delegated("d1".into())).await;
    rig.send(Event::Heard("open the ".into())).await;
    rig.send(Event::Heard("calculator".into())).await;
    match rig.told().await {
        Command::News {
            text,
            delegation: Some(id),
            ..
        } => assert_eq!((id.as_str(), text.as_str()), ("d1", "Finished: All done.")),
        other => panic!("{other:?}"),
    }
    assert_eq!(seen.lock().unwrap().as_slice(), ["open the calculator"]);
    rig.end().await;

    let mut rig = start(Opts {
        daemon: path,
        takes_news: false,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.call("task", json!({"request":"tidy up"})).await;
    assert_eq!(rig.result().await, (true, "All done.".into()));
    rig.end().await;
}

/// A line to `server` that takes `rate` bytes a second from us, and nothing while `stalled`. What
/// it cannot take yet waits in the buffers on the way, as on a slow line.
async fn slow_line(server: std::net::SocketAddr, rate: u64, stalled: Arc<AtomicBool>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (client, _) = listener.accept().await.unwrap();
        let server = tokio::net::TcpStream::connect(server).await.unwrap();
        let (mut from, mut back) = client.into_split();
        let (mut answers, mut to) = server.into_split();
        tokio::spawn(async move { tokio::io::copy(&mut answers, &mut back).await });
        let mut part = [0; 4096];
        // By the clock, so that late timers do not slow the line further.
        let mut free = Instant::now();
        loop {
            while stalled.load(Ordering::Relaxed) {
                sleep(Duration::from_millis(20)).await;
            }
            let Ok(n @ 1..) = from.read(&mut part).await else {
                return;
            };
            free = free.max(Instant::now()) + Duration::from_micros(n as u64 * 1_000_000 / rate);
            tokio::time::sleep_until(free).await;
            if to.write_all(&part[..n]).await.is_err() {
                return;
            }
        }
    });
    base
}

/// A screen with enough on it to make a JPEG as large as a real one.
fn busy_screen() -> Vec<u8> {
    let (width, height) = (1600, 900);
    let mut seed = 1u32;
    let bgr: Vec<u8> = (0..width * height * 3)
        .map(|n| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if n / (width * 3) % 12 == 0 {
                (seed >> 24) as u8
            } else {
                200
            }
        })
        .collect();
    highdive_desktop::capture::bgr_to_jpeg(width, height, &bgr).unwrap()
}

/// A connection to an imitation of Gemini 4 Live over such a line, past the setup message.
async fn gemini_4_over_a_line(
    rate: u64,
) -> (
    Link,
    mpsc::UnboundedReceiver<Saw>,
    mpsc::UnboundedSender<Say>,
    Arc<AtomicBool>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (saw, mut seen) = mpsc::unbounded_channel();
    let (say, mut told) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        talk(stream, &saw, &mut told).await;
    });
    let stalled = Arc::new(AtomicBool::new(false));
    let base = slow_line(address, rate, stalled.clone()).await;
    let model = highdive_core::live::model("gemini-4-live").unwrap();
    let setup = super::prompt::setup(model);
    let link = super::socket::open(super::protocol(model, KEY.into(), setup, Some(&base)));
    while !matches!(seen.recv().await.unwrap(), Saw::Message(_)) {}
    (link, seen, say, stalled)
}

#[tokio::test]
async fn one_picture_waits_the_newest_and_an_answer_stays_behind_its_own() {
    let (mut link, mut seen, say, _) = gemini_4_over_a_line(200_000).await;
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();
    assert_eq!(link.events.recv().await, Some(Event::Ready));
    // Each is told apart by its size.
    let picture = |kb: usize| Command::Picture(vec![0; kb * 1000]);
    let call = Call {
        id: "1".into(),
        name: "look".into(),
        args: json!({}),
    };
    for command in [picture(90), picture(60), picture(30)] {
        link.commands.send(command).unwrap();
    }
    let mut got = Vec::new();
    while got.len() < 4 {
        let next = timeout(Duration::from_secs(10), seen.recv()).await;
        let Saw::Message(message) = next.expect("a message").unwrap() else {
            panic!("the connection was lost");
        };
        match message["realtimeInput"]["video"]["data"].as_str() {
            Some(video) => got.push(video.len() * 3 / 4 / 1000),
            None => got.push(0),
        }
        if got.len() == 2 {
            // The first of the two is on its way, the second waits and the answer is about it.
            link.commands.send(picture(15)).unwrap();
            link.commands.send(picture(12)).unwrap();
            let result = Command::Result {
                call: call.clone(),
                ok: true,
                text: "sent".into(),
                shows: false,
            };
            link.commands.send(result).unwrap();
        }
    }
    assert_eq!(got, [90, 30, 12, 0]);
}

#[tokio::test]
async fn a_line_that_takes_nothing_for_a_while_is_slow_not_lost() {
    let (mut link, mut seen, say, stalled) = gemini_4_over_a_line(50_000_000).await;
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();
    assert_eq!(link.events.recv().await, Some(Event::Ready));
    stalled.store(true, Ordering::Relaxed);
    // More than the buffers on the way hold, so that the send itself has to wait.
    let jpeg = Some(vec![0; 12_000_000]);
    let show = Command::Show {
        jpeg,
        text: "Now.".into(),
        silent: false,
    };
    link.commands.send(show).unwrap();
    // Longer than one send was ever given.
    sleep(Duration::from_secs(7)).await;
    stalled.store(false, Ordering::Relaxed);
    let next = timeout(Duration::from_secs(20), seen.recv()).await;
    let Saw::Message(message) = next.expect("the picture").unwrap() else {
        panic!("the connection was given up");
    };
    assert_eq!(
        message["clientContent"]["turns"][0]["parts"][1]["text"],
        "Now."
    );
}

#[tokio::test]
async fn on_a_slow_line_the_voice_still_arrives_in_time_while_the_screen_is_shared() {
    let screen = busy_screen();
    assert!(
        (350_000..700_000).contains(&screen.len()),
        "{}",
        screen.len()
    );
    // About what the line of the report sends.
    let (link, mut seen, say, _) = gemini_4_over_a_line(100_000).await;
    let model = highdive_core::live::model("gemini-4-live").unwrap();
    let (_dir, daemon, _) = daemon_showing(screen);
    let (mic, heard) = mpsc::channel(64);
    let session = Session {
        model,
        screen: true,
        daemon,
        mic: heard,
        speaker: Box::new(Fake::default()),
        level: Box::new(|_| {}),
        charge: Box::new(|_| Ok(())),
        status: Box::new(|_, _, _| {}),
        phrases: Phrases::english(),
    };
    let session = tokio::spawn(session.run(link));
    say.send(Say::Text(r#"{"setupComplete":{}}"#.into()))
        .unwrap();

    // 20 ms of sound every 20 ms, each chunk numbered in its first sample.
    let began = Instant::now();
    let speaking = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        let mut sent = Vec::new();
        for n in 0..500 {
            tick.tick().await;
            let mut chunk = vec![0.; 320];
            chunk[0] = (n as f32 + 1.5) / 32767.;
            sent.push(Instant::now());
            mic.send(Ok(chunk)).await.unwrap();
        }
        (mic, sent)
    });
    let mut arrived = Vec::new();
    let mut pictures = Vec::new();
    while arrived.len() < 500 {
        let next = timeout(Duration::from_secs(30), seen.recv()).await;
        let Saw::Message(message) = next.expect("the sound arrives").unwrap() else {
            panic!("the connection was lost");
        };
        let input = &message["realtimeInput"];
        if let Some(audio) = input["audio"]["data"].as_str() {
            let first = super::pcm_from(audio)[0];
            arrived.push((first as usize - 1, Instant::now()));
        } else if let Some(video) = input["video"]["data"].as_str() {
            pictures.push(video.len());
        }
    }
    let (mic, sent) = speaking.await.unwrap();
    let late: Vec<Duration> = arrived.iter().map(|&(n, at)| at - sent[n]).collect();
    let worst = late.iter().max().unwrap();
    println!(
        "worst {worst:?} after {:?}, pictures {pictures:?}",
        began.elapsed()
    );
    assert!(
        *worst < Duration::from_millis(2000),
        "the voice was held up {worst:?}; pictures {pictures:?}"
    );
    // Once the line is measured, the sound waits for a small picture at most.
    assert!(
        late[250..].iter().max().unwrap() < &Duration::from_millis(1300),
        "{:?}",
        late[250..].iter().max()
    );
    assert!(pictures.len() >= 3, "{pictures:?}");
    assert!(pictures.iter().all(|&len| len < 150_000), "{pictures:?}");
    drop(mic);
    session.abort();
}
