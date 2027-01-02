//! The session loop against a scripted model and a real daemon whose worker is a stand-in.
use super::{
    Call, Command, Event, Failure,
    session::{Link, Session, Speaker},
};
use highdive_core::{
    commands::Phrases,
    run_in,
    task::{EndKind, Ended, JobKind, Jobs, TaskEvent},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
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
    typed: mpsc::UnboundedSender<String>,
    talk: Arc<Mutex<String>>,
    events: mpsc::Sender<Event>,
    audio: mpsc::Receiver<Vec<i16>>,
    commands: mpsc::UnboundedReceiver<Command>,
    speaker: Fake,
    status: Statuses,
    spent: Arc<Mutex<u64>>,
    loud: Arc<Mutex<Vec<u8>>>,
    /// What went to the saved chat: whether the model's, and the words.
    words: Arc<Mutex<Vec<(bool, String)>>>,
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
    aloud: bool,
    hears: bool,
    talk: &'static str,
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
            aloud: true,
            hears: true,
            talk: "",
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
    let words = Arc::new(Mutex::new(Vec::new()));
    let saved = words.clone();
    let status = Statuses::default();
    let said = status.clone();
    let spent = Arc::new(Mutex::new(0));
    let total = spent.clone();
    let budget = opts.budget;
    let (typed, texts) = mpsc::unbounded_channel();
    let talk = Arc::new(Mutex::new(opts.talk.to_owned()));
    let session = Session {
        model: highdive_core::live::model(opts.model).unwrap(),
        screen: opts.screen,
        daemon: opts.daemon,
        mic: heard,
        hears: opts.hears,
        typed: texts,
        talk: talk.clone(),
        speaker: Box::new(speaker.clone()),
        aloud: opts.aloud,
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
        words: Box::new(move |ai, text| saved.lock().unwrap().push((ai, text.into()))),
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
        typed,
        talk,
        events,
        audio: audio_out,
        commands: commands_out,
        speaker,
        status,
        spent,
        loud,
        words,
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
pub(super) fn daemon_showing(
    screen: Vec<u8>,
) -> (tempfile::TempDir, PathBuf, Arc<Mutex<Vec<String>>>) {
    fn worker(mut jobs: Jobs, seen: Arc<Mutex<Vec<String>>>, screen: Vec<u8>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let supervisor = jobs.supervisor();
        runtime.block_on(async move {
            while let Some(mut job) = jobs.next().await {
                if job.kind == JobKind::View {
                    supervisor.name_apps("\nApps open now: Discord.".into());
                    supervisor.viewed(screen.clone());
                    supervisor.name_controls((Some(7), vec!["button \"Export\"".into()]));
                    let _ = job.events.send(TaskEvent::End(Ended {
                        kind: EndKind::Done,
                        text: String::new(),
                        success: true,
                    }));
                    continue;
                }
                let words = match &job.kind {
                    JobKind::Tool(call) => {
                        serde_json::json!({"name": call.name, "args": call.args, "view": call.view})
                            .to_string()
                    }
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
                if words.contains("slow") {
                    sleep(Duration::from_secs(11)).await;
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

#[tokio::test]
async fn a_model_with_a_fixed_frame_gets_every_picture_at_that_size() {
    // MiniCPM-o 5.5's video is one fixed resolution for the whole session: whatever the screen
    // is, the frame is 640x360, however small the capture already is.
    let (_dir, daemon, _) = daemon_showing(super::wire_tests::busy_screen());
    let opts = Opts {
        daemon,
        model: "minicpm-o-5.5",
        screen: true,
        ..Opts::default()
    };
    let mut rig = start(opts);
    rig.send(Event::Ready).await;
    let command = rig.told().await;
    let Command::Picture(jpeg) = command else {
        panic!("{command:?}");
    };
    let (_, width, height) =
        highdive_desktop::capture::jpeg_to_i420(&jpeg, u32::MAX, u32::MAX).unwrap();
    assert_eq!((width, height), (640, 360));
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
    assert_eq!(rig.end().await, "The talk ended.");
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
    async fn zeros(rig: &Rig, tenths: usize) {
        for _ in 0..tenths {
            rig.mic.send(Ok(vec![0.; 1600])).await.unwrap();
        }
        sleep(Duration::from_millis(100)).await;
    }
    // Some microphones give nothing in a quiet room: this one was heard.
    zeros(&rig, 300).await;
    assert_eq!(notes(&rig), 0);
    rig.end().await;

    let rig = start(Opts::default());
    rig.send(Event::Ready).await;
    zeros(&rig, 140).await;
    assert_eq!(notes(&rig), 0, "not before 15 seconds");
    zeros(&rig, 100).await;
    assert_eq!(notes(&rig), 1, "said once");
    rig.end().await;
}

#[tokio::test(start_paused = true)]
async fn what_the_model_says_is_on_the_screen_and_played_only_if_wanted() {
    for aloud in [true, false] {
        let rig = start(Opts {
            aloud,
            ..Opts::default()
        });
        rig.send(Event::Ready).await;
        rig.send(Event::Audio(vec![9000; 24_000])).await;
        rig.send(Event::Said("It is ".into())).await;
        sleep(Duration::from_millis(800)).await;
        rig.send(Event::Said("done.".into())).await;
        sleep(Duration::from_millis(800)).await;
        assert_eq!(rig.speaker.0.lock().unwrap().queued > 0, aloud);
        rig.send(Event::Heard("And now?".into())).await;
        rig.send(Event::Said("Now this.".into())).await;
        sleep(Duration::from_millis(800)).await;
        rig.send(Event::Interrupted).await;
        rig.send(Event::Said("Another.".into())).await;
        sleep(Duration::from_millis(800)).await;
        let said: Vec<String> = (rig.status.lock().unwrap().iter())
            .filter(|s| s.0 == "said")
            .map(|s| s.1.clone())
            .collect();
        assert_eq!(said, ["It is", "It is done.", "Now this.", "Another."]);
        // The saved chat gets both sides as they came, spoken aloud or not.
        let words: Vec<_> = (rig.words.lock().unwrap().iter())
            .map(|(ai, text)| format!("{}{text}", if *ai { "AI " } else { "you " }))
            .collect();
        let both = [
            "AI It is ",
            "AI done.",
            "you And now?",
            "AI Now this.",
            "AI Another.",
        ];
        assert_eq!(words, both);
        rig.end().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_is_told_and_is_not_an_unanswered_question() {
    let mut rig = start(Opts::default());
    let last = |rig: &Rig| rig.status.lock().unwrap().last().unwrap().clone();
    rig.send(Event::Ready).await;
    rig.send(Event::Away(Failure::Slow)).await;
    sleep(Duration::from_millis(100)).await;
    let (state, text, _) = last(&rig);
    assert_eq!(state, "connecting");
    assert!(text.contains("too slow"), "{text}");
    // Words said now reach nobody, so nobody left them unanswered.
    for chunk in speech().chunks(1600).take(20) {
        rig.mic.send(Ok(chunk.to_vec())).await.unwrap();
    }
    sleep(Duration::from_secs(40)).await;
    assert!(!rig.session.is_finished());
    rig.send(Event::Heard("Open ".into())).await;
    rig.send(Event::Heard("Discord.".into())).await;
    rig.send(Event::Said("It is open.".into())).await;
    rig.send(Event::Anew).await;
    match rig.told().await {
        Command::Show {
            jpeg: None,
            text,
            silent: true,
        } => assert!(
            text.ends_with("User: Open Discord.\nYou: It is open."),
            "{text}"
        ),
        other => panic!("the talk so far: {other:?}"),
    }
    rig.send(Event::Ready).await;
    sleep(Duration::from_millis(100)).await;
    let (state, text, _) = last(&rig);
    assert_eq!(state, "listening");
    assert!(text.contains("Connected again"), "{text}");
    rig.end().await;
}

#[tokio::test]
async fn work_cut_off_by_a_lost_connection_goes_on_in_the_new_one() {
    let (_dir, path, _seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.call("script", json!({"code": "first"})).await;
    assert!(rig.result().await.0);
    rig.send(Event::Away(Failure::Closed)).await;
    rig.send(Event::Anew).await;
    rig.send(Event::Ready).await;
    loop {
        if let Command::Show {
            text,
            silent: false,
            ..
        } = rig.told().await
        {
            break assert!(text.contains("finish it"), "{text}");
        }
    }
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
    rig.call("do", json!({"steps":[{"op":"key","keys":["Down"]}]}))
        .await;
    assert_eq!(rig.result().await, (true, "1 key: pressed".into()));
    println!("act to result through the door: {:?}", began.elapsed());
    rig.call("do", json!({"steps":[{"op":"click","element":"Send"}]}))
        .await;
    let (ok, text) = rig.result().await;
    assert!(
        ok && text.starts_with("Waiting for the user's click"),
        "{text}"
    );
    // Nothing the model or the session says answers it: it ends unapproved.
    assert!(rig.news().await.starts_with("Not done"));
    let before = seen.lock().unwrap().len();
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
        text: "Apps open now: Discord.".into(),
        silent: true,
    };
    assert_eq!(rig.past_video().await, silent);
    rig.call(
        "do",
        json!({"steps":[{"op":"click","at":{"x":500,"y":250}}]}),
    )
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
    rig.call(
        "do",
        json!({"steps":[{"op":"click","at":{"x":500,"y":250}}]}),
    )
    .await;
    match rig.past_video().await {
        Command::Result { ok, text, .. } => assert!(!ok && text.starts_with("Not sent."), "{text}"),
        other => panic!("{other:?}"),
    }
    match rig.past_video().await {
        Command::Show {
            jpeg: Some(_),
            text,
            silent: false,
        } => {
            assert!(text.starts_with("The screen after that step."), "{text}");
            let named =
                "Apps open now: Discord.\nControls (the app's own names): button \"Export\".";
            assert!(text.ends_with(named), "{text}");
        }
        other => panic!("then the screen: {other:?}"),
    }
    // The same controls after the next step are no news.
    rig.call(
        "do",
        json!({"steps":[{"op":"click","at":{"x":100,"y":100}}]}),
    )
    .await;
    assert!(matches!(
        rig.past_video().await,
        Command::Result { shows: true, .. }
    ));
    match rig.past_video().await {
        Command::Show { text, .. } => assert!(text.ends_with("Discord."), "{text}"),
        other => panic!("then the screen: {other:?}"),
    }
    // To a new session they are.
    rig.send(Event::Anew).await;
    rig.send(Event::Ready).await;
    rig.call(
        "do",
        json!({"steps":[{"op":"click","at":{"x":100,"y":100}}]}),
    )
    .await;
    loop {
        match rig.past_video().await {
            Command::Show { text, .. } if text.starts_with("The screen after") => {
                assert!(text.ends_with("button \"Export\"."), "{text}");
                break;
            }
            _ => {}
        }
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
async fn words_before_the_next_step_are_dropped_and_the_last_ones_are_not() {
    let (_dir, path, _seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        ..Opts::default()
    });
    let step = json!({"steps":[{"op":"key","keys":["enter"]}]});
    rig.send(Event::Ready).await;
    rig.call("do", step.clone()).await;
    assert!(rig.result().await.0);
    rig.send(Event::Audio(vec![9000; 2400])).await;
    rig.send(Event::Said("Now I will press Enter.".into()))
        .await;
    sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.status.lock().unwrap().last().unwrap().0, "working");
    rig.call("do", step).await;
    assert!(rig.result().await.0);
    sleep(Duration::from_millis(800)).await;
    assert_eq!(rig.speaker.0.lock().unwrap().queued, 0);
    rig.send(Event::Audio(vec![9000; 2400])).await;
    rig.send(Event::Said("It is sent.".into())).await;
    sleep(Duration::from_millis(1200)).await;
    assert_eq!(rig.speaker.0.lock().unwrap().queued, 2400);
    let said: Vec<String> = (rig.status.lock().unwrap().iter())
        .filter(|s| s.0 == "said")
        .map(|s| s.1.clone())
        .collect();
    assert_eq!(said, ["It is sent."]);
    rig.end().await;
}

#[tokio::test]
async fn a_long_step_is_waited_for_and_a_second_one_needs_the_new_picture() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        screen: true,
        stills: true,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    rig.call("do", json!({"steps":[{"op":"type","text":"slow"}]}))
        .await;
    rig.call("do", json!({"steps":[{"op":"key","keys":["Down"]}]}))
        .await;
    let result = async |rig: &mut Rig| match rig.past_video().await {
        Command::Result {
            ok,
            text,
            shows: true,
            ..
        } => (ok, text),
        other => panic!("{other:?}"),
    };
    assert_eq!(result(&mut rig).await, (true, "1 key: pressed".into()));
    let (ok, text) = result(&mut rig).await;
    assert!(!ok && text.starts_with("Not sent."), "{text}");
    assert!(matches!(
        rig.past_video().await,
        Command::Show { jpeg: Some(_), .. }
    ));
    assert_eq!(seen.lock().unwrap().len(), 1);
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
    let click = json!({"steps":[{"op":"click","at":{"x":500,"y":250}}]});
    rig.call("look", json!({})).await;
    assert!(matches!(rig.told().await, Command::Picture(_)));
    assert!(rig.result().await.0);
    rig.call("do", click.clone()).await;
    assert!(rig.result().await.0);
    rig.call("do", click.clone()).await;
    let (ok, text) = rig.result().await;
    assert!(!ok && text.contains("already made"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    sleep(Duration::from_millis(1100)).await;
    rig.call("look", json!({})).await;
    assert!(matches!(rig.told().await, Command::Picture(_)));
    assert!(rig.result().await.0);
    rig.call("do", click).await;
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
    rig.call("do", json!({"steps":[key, key]})).await;
    let (ok, text) = rig.result().await;
    assert!(!ok && text.starts_with("One step per do"), "{text}");
    assert!(seen.lock().unwrap().is_empty());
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
    rig.call("do", json!({"steps":[{"op":"key","keys":["Down"]}]}))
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
async fn calls_made_at_once_run_in_order_and_stop_drops_what_waits() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    for code in ["first", "second"] {
        rig.call("script", json!({"code": code})).await;
    }
    assert!(rig.result().await.0);
    assert!(rig.result().await.0);
    {
        let seen = seen.lock().unwrap();
        assert!(
            seen[0].contains("first") && seen[1].contains("second"),
            "{seen:?}"
        );
    }
    for code in ["count forever", "never"] {
        rig.call("script", json!({"code": code})).await;
    }
    sleep(Duration::from_millis(200)).await;
    rig.send(Event::Heard("stop".into())).await;
    assert_eq!(rig.result().await.1, "Stopped before it ran.");
    // Why it failed, not only what its steps did.
    assert_eq!(rig.result().await.1, "Stopped.");
    assert_eq!(seen.lock().unwrap().len(), 3, "what waited still ran");
    rig.end().await;
}

#[tokio::test]
async fn a_spoken_stop_ends_a_long_script_but_not_the_session() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path.clone(),
        ..Opts::default()
    });
    rig.send(Event::Ready).await;
    sleep(Duration::from_millis(400)).await;
    rig.call("script", json!({"code":"count forever"})).await;
    sleep(Duration::from_millis(200)).await;
    // Said over it, the word is enough.
    rig.send(Event::Heard("stop".into())).await;
    assert!(!rig.result().await.0);
    sleep(Duration::from_millis(600)).await;
    assert!(!rig.session.is_finished(), "our own stop is not the user's");
    // The Stop button is.
    highdive_core::halt_at(&path, false).await.unwrap();
    let why = timeout(Duration::from_secs(5), async {
        closed(rig.commands, rig.events).await;
        rig.session.await.unwrap()
    });
    assert_eq!(why.await.unwrap(), "Stopped.");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn delegated_work_is_what_the_user_said() {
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
    // What it only said is not passed on as done.
    rig.send(Event::Delegated("d2".into())).await;
    rig.send(Event::Heard("chat".into())).await;
    let text = rig.news().await;
    assert!(
        text.starts_with("Answered, nothing confirms that anything was done: I saved it."),
        "{text}"
    );
    rig.end().await;
}

#[tokio::test]
async fn a_typed_request_goes_with_the_screen_after_the_talk_before_and_shows_it_is_worked_on() {
    let (_dir, path, seen) = daemon();
    let mut rig = start(Opts {
        daemon: path,
        screen: true,
        stills: true,
        hears: false,
        talk: "\nUser: Open Paint.\nYou: Opened Paint.",
        ..Opts::default()
    });
    // Before the model is ready.
    rig.typed.send("Now draw a cat".into()).unwrap();
    sleep(Duration::from_millis(100)).await;
    rig.send(Event::Ready).await;
    match rig.told().await {
        Command::Show {
            jpeg: None,
            text,
            silent: true,
        } => assert!(text.contains("You: Opened Paint."), "{text}"),
        other => panic!("{other:?}"),
    }
    let asked = Command::Show {
        jpeg: Some(b"jpeg".to_vec()),
        text: "Now draw a cat\n\n[Added by Highdive, not the user's words]\nApps open now: Discord.\nControls (the app's own names): button \"Export\".".into(),
        silent: false,
    };
    // No video comes between: the microphone is closed.
    assert_eq!(rig.told().await, asked);
    // The model goes on before the picture of its step is taken: it gets only the last one, and
    // for the first word that none comes.
    for key in ["a", "b"] {
        rig.call("do", json!({"steps":[{"op":"key","keys":[key]}]}))
            .await;
        assert!(rig.result().await.0);
    }
    match rig.told().await {
        Command::Show {
            jpeg: None, text, ..
        } => assert!(text.is_empty(), "{text}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        rig.told().await,
        Command::Show { jpeg: Some(_), .. }
    ));
    rig.call("script", json!({"code":"1"})).await;
    assert!(rig.result().await.0);
    rig.call("elements", json!({})).await;
    assert!(rig.result().await.0);
    rig.send(Event::Said("Done.".into())).await;
    // Longer than a last word is kept back.
    sleep(Duration::from_millis(1000)).await;
    assert!(
        rig.commands.try_recv().is_err(),
        "neither changes the screen"
    );
    assert_eq!(seen.lock().unwrap().len(), 4);
    let states: Vec<_> = (rig.status.lock().unwrap().iter())
        .map(|(state, ..)| state.clone())
        .filter(|state| state != "said")
        .collect();
    assert_eq!(states, ["connecting", "working", "ready"]);
    assert!(
        rig.talk
            .lock()
            .unwrap()
            .ends_with("User: Now draw a cat\nYou: Done.")
    );
    rig.end().await;
}
