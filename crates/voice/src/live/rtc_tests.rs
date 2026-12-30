//! The WebRTC connection against a peer on this computer that takes the offer as OpenAI's server
//! does: sound both ways, video that is decoded again, events both ways, and the connections that
//! are refused or lost. OpenH264 is built from source here; the program loads Cisco's binary.
use super::{
    Command, Event, Failure,
    openai::GptLive,
    prompt, rtc,
    session::Link,
    wire_tests::{KEY, Saw, Say, read_request, reply, talk},
};
use openh264::{OpenH264API, decoder::Decoder, formats::YUVSource};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use str0m::{
    Candidate, Event as Happened, Input, Output, Rtc,
    change::SdpOffer,
    format::Codec,
    media::{Frequency, KeyframeRequestKind, MediaKind, MediaTime, Mid},
    net::{Protocol, Receive},
};
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::mpsc,
    time::{Instant, sleep, sleep_until, timeout},
};

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../tests/fixtures/live/openai/", $name))
    };
}

/// How the server answers the next request for a session.
#[derive(Clone, Copy)]
enum Answer {
    Takes,
    /// Takes sound and events, but no video codec.
    NoVideo,
    Refuses(u16, &'static str),
}

/// What reached the server over WebRTC.
enum Got {
    /// Sound, decoded.
    Sound(Vec<i16>),
    /// One encoded video frame.
    Frame(Vec<u8>),
    Event(Value),
}

enum Do {
    Event(&'static str),
    /// A tenth of a second of a tone.
    Tone,
    /// Ask for a whole frame.
    Whole,
    Close,
}

struct Cloud {
    base: String,
    answer: Arc<Mutex<Answer>>,
    posts: mpsc::UnboundedReceiver<Value>,
    got: mpsc::UnboundedReceiver<Got>,
    /// For the peer of the latest session.
    act: Arc<Mutex<Option<mpsc::UnboundedSender<Do>>>>,
    socket: mpsc::UnboundedReceiver<Saw>,
    say: mpsc::UnboundedSender<Say>,
}

impl Cloud {
    async fn start(answer: Answer) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("ws://{}", listener.local_addr().unwrap());
        let answer = Arc::new(Mutex::new(answer));
        let (post, posts) = mpsc::unbounded_channel();
        let (got, gets) = mpsc::unbounded_channel();
        let (saw, socket) = mpsc::unbounded_channel();
        let (say, mut told) = mpsc::unbounded_channel();
        let act = Arc::new(Mutex::new(None));
        let (how, acts) = (answer.clone(), act.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut start = [0; 4];
                while stream.peek(&mut start).await.unwrap_or(4) < 4 {}
                if &start != b"POST" {
                    talk(stream, &saw, &mut told).await;
                    continue;
                }
                let (head, body) = read_request(&mut stream).await;
                assert!(head.starts_with("POST /v1/live/sessions "), "{head}");
                assert!(head.contains(&format!("Bearer {KEY}")));
                let body: Value = serde_json::from_slice(&body).unwrap();
                let answer = *how.lock().unwrap();
                let _ = post.send(body.clone());
                if let Answer::Refuses(status, code) = answer {
                    let body = json!({"error": {"code": code, "message": "no"}});
                    reply(&mut stream, status, &body.to_string()).await;
                    continue;
                }
                let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                let mut rtc = Rtc::builder()
                    .set_ice_lite(true)
                    .clear_codecs()
                    .enable_opus(true, false)
                    .enable_h264(matches!(answer, Answer::Takes))
                    .build(std::time::Instant::now());
                let address = udp.local_addr().unwrap();
                rtc.add_local_candidate(Candidate::host(address, "udp").unwrap());
                let offer = body["transport"]["sdp"].as_str().unwrap();
                let offer = SdpOffer::from_sdp_string(offer).unwrap();
                let sdp = rtc.sdp_api().accept_offer(offer).unwrap().to_sdp_string();
                let (to, from) = mpsc::unbounded_channel();
                *acts.lock().unwrap() = Some(to);
                tokio::spawn(peer(rtc, udp, got.clone(), from));
                let made = json!({
                    "session": {"id": "live_123"},
                    "transport": {"type": "webrtc", "sdp": sdp},
                });
                reply(&mut stream, 201, &made.to_string()).await;
            }
        });
        Self {
            base,
            answer,
            posts,
            got: gets,
            act,
            socket,
            say,
        }
    }

    fn client(&self, screen: Result<OpenH264API, String>) -> Link {
        let model = highdive_core::live::model("gpt-live-1.2").unwrap();
        let gpt = GptLive::new(
            model.id,
            KEY.into(),
            prompt::setup(model, "", Vec::new()),
            Some(&self.base),
        );
        rtc::open(gpt, move || screen)
    }

    fn act(&self, what: Do) {
        let act = self.act.lock().unwrap();
        act.as_ref().expect("a session").send(what).ok().unwrap();
    }

    async fn got(&mut self) -> Got {
        timeout(Duration::from_secs(15), self.got.recv())
            .await
            .expect("something reaches the server")
            .unwrap()
    }

    async fn event(&mut self) -> Value {
        loop {
            if let Got::Event(event) = self.got().await {
                return event;
            }
        }
    }

    async fn frame(&mut self) -> Vec<u8> {
        loop {
            if let Got::Frame(frame) = self.got().await {
                return frame;
            }
        }
    }

    /// Answer the socket that sound goes on over, and give the model's side of it.
    async fn over_the_socket(&mut self, link: &mut Link) -> Value {
        let next = async |socket: &mut mpsc::UnboundedReceiver<Saw>| {
            let saw = timeout(Duration::from_secs(15), socket.recv()).await;
            saw.expect("the socket").unwrap()
        };
        assert!(matches!(next(&mut self.socket).await, Saw::Socket { .. }));
        let Saw::Message(start) = next(&mut self.socket).await else {
            panic!("session.start");
        };
        assert_eq!(start["type"], "session.start");
        let started = fixture!("server.session.started.json");
        self.say.send(Say::Text(started.into())).ok().unwrap();
        assert_eq!(event(link).await, Event::Ready);
        start
    }
}

/// The server's end of one session.
async fn peer(
    mut rtc: Rtc,
    socket: UdpSocket,
    got: mpsc::UnboundedSender<Got>,
    mut act: mpsc::UnboundedReceiver<Do>,
) {
    let local = socket.local_addr().unwrap();
    let mut encoder =
        opus::Encoder::new(16000, opus::Channels::Mono, opus::Application::Voip).unwrap();
    let mut decoder = opus::Decoder::new(16000, opus::Channels::Mono).unwrap();
    let (mut audio, mut video, mut channel) = (None::<Mid>, None::<Mid>, None);
    let mut spoken = 0;
    let mut buf = vec![0; 2048];
    let mut tones = 0;
    let mut queue = std::collections::VecDeque::new();
    loop {
        let until = loop {
            match rtc.poll_output().unwrap() {
                Output::Timeout(until) => break Instant::from_std(until),
                Output::Transmit(t) => {
                    let _ = socket.send_to(&t.contents, t.destination).await;
                }
                Output::Event(Happened::MediaAdded(m)) => match m.kind {
                    MediaKind::Audio => audio = Some(m.mid),
                    MediaKind::Video => video = Some(m.mid),
                },
                Output::Event(Happened::ChannelOpen(id, label)) => {
                    assert_eq!(label, "oai-events");
                    channel = Some(id);
                    queue.push_back(fixture!("server.session.started.json"));
                }
                Output::Event(Happened::ChannelData(data)) => {
                    let _ = got.send(Got::Event(serde_json::from_slice(&data.data).unwrap()));
                }
                Output::Event(Happened::MediaData(data)) => {
                    let _ = got.send(if data.params.spec().codec == Codec::Opus {
                        let mut pcm = vec![0; 1920];
                        let n = decoder.decode(&data.data, &mut pcm, false).unwrap();
                        pcm.truncate(n);
                        Got::Sound(pcm)
                    } else {
                        Got::Frame(data.data.to_vec())
                    });
                }
                Output::Event(_) => {}
            }
        };
        if let (Some(id), Some(text)) = (channel, queue.front())
            && rtc
                .channel(id)
                .unwrap()
                .write(false, text.as_bytes())
                .unwrap()
        {
            queue.pop_front();
            continue;
        }
        if tones > 0 {
            tones -= 1;
            let pcm: Vec<i16> = tone(320);
            let packet = encoder.encode_vec(&pcm, 1500).unwrap();
            spoken += 960;
            let writer = rtc.writer(audio.unwrap()).unwrap();
            let pt = writer.payload_params().next().unwrap().pt();
            let time = MediaTime::new(spoken, Frequency::FORTY_EIGHT_KHZ);
            writer
                .write(pt, std::time::Instant::now(), time, packet)
                .unwrap();
            continue;
        }
        tokio::select! {
            received = socket.recv_from(&mut buf) => {
                let (n, source) = received.unwrap();
                if let Ok(packet) = Receive::new(Protocol::Udp, source, local, &buf[..n]) {
                    rtc.handle_input(Input::Receive(std::time::Instant::now(), packet)).unwrap();
                }
            }
            () = sleep_until(until) => {
                rtc.handle_input(Input::Timeout(std::time::Instant::now())).unwrap();
            }
            what = act.recv() => match what {
                Some(Do::Event(text)) => queue.push_back(text),
                Some(Do::Tone) => tones = 5,
                Some(Do::Whole) => {
                    let mut writer = rtc.writer(video.unwrap()).unwrap();
                    writer.request_keyframe(None, KeyframeRequestKind::Pli).unwrap();
                }
                Some(Do::Close) | None => break,
            },
        }
    }
    rtc.close().unwrap();
    while let Ok(Output::Transmit(t)) = rtc.poll_output() {
        let _ = socket.send_to(&t.contents, t.destination).await;
    }
}

fn tone(samples: usize) -> Vec<i16> {
    (0..samples)
        .map(|n| ((n as f32 * 0.17).sin() * 9000.) as i16)
        .collect()
}

fn loud(pcm: &[i16]) -> bool {
    pcm.iter().any(|s| s.unsigned_abs() > 3000)
}

/// Black on the left, white on the right.
fn picture() -> Vec<u8> {
    let bgr: Vec<u8> = (0..640 * 360)
        .flat_map(|n| if n % 640 < 320 { [0; 3] } else { [255; 3] })
        .collect();
    highdive_desktop::capture::bgr_to_jpeg(640, 360, &bgr).unwrap()
}

/// Whether the frame decodes to [`picture`], in the levels of video.
fn is_the_picture(decoder: &mut Decoder, frame: &[u8]) -> bool {
    let Some(decoded) = decoder.decode(frame).unwrap() else {
        return false;
    };
    assert_eq!(decoded.dimensions(), (640, 360));
    let stride = decoded.strides().0;
    let at = |x: usize| i32::from(decoded.y()[180 * stride + x]);
    (at(100) - 16).abs() < 8 && (at(500) - 235).abs() < 8
}

/// The NAL unit types in a frame.
fn units(frame: &[u8]) -> Vec<u8> {
    frame
        .windows(4)
        .filter(|w| w[..3] == [0, 0, 1])
        .map(|w| w[3] & 0x1f)
        .collect()
}

async fn event(link: &mut Link) -> Event {
    timeout(Duration::from_secs(20), link.events.recv())
        .await
        .expect("an event")
        .expect("the session goes on")
}

/// The next event that is not the model's silence or a usage count.
async fn news(link: &mut Link) -> Event {
    loop {
        match event(link).await {
            Event::Audio(_) | Event::Cost(_) => {}
            other => return other,
        }
    }
}

fn source() -> Result<OpenH264API, String> {
    Ok(OpenH264API::from_source())
}

#[tokio::test]
async fn sound_the_screen_and_events_go_over_webrtc_until_it_is_closed() {
    let mut cloud = Cloud::start(Answer::Takes).await;
    let mut link = cloud.client(source());
    assert!(link.pictures && link.unbroken);
    // Making the session is billed 15 seconds.
    assert_eq!(event(&mut link).await, Event::Cost(12_500_000));
    assert_eq!(event(&mut link).await, Event::Ready);

    let body = cloud.posts.recv().await.unwrap();
    let session = &body["session"];
    assert_eq!(session["model"], "gpt-live-1.2");
    assert_eq!(session["delegation"]["type"], "client");
    assert_eq!(session["store"], false);
    assert_eq!(session["audio"], Value::Null, "WebRTC agrees on it itself");
    assert_eq!(body["transport"]["type"], "webrtc");
    let sdp = body["transport"]["sdp"].as_str().unwrap();
    for line in [
        "m=audio",
        "m=video",
        "H264/90000",
        "a=sendonly",
        "m=application",
    ] {
        assert!(sdp.contains(line), "{line} in {sdp}");
    }

    // What the microphone hears arrives as sound.
    for _ in 0..25 {
        link.audio.send(tone(320)).await.unwrap();
        sleep(Duration::from_millis(20)).await;
    }
    while !matches!(cloud.got().await, Got::Sound(pcm) if loud(&pcm)) {}

    // And the model's voice comes back.
    cloud.act(Do::Tone);
    while !matches!(event(&mut link).await, Event::Audio(pcm) if loud(&pcm)) {}

    // The screen arrives as video that decodes to it.
    let mut decoder = Decoder::new().unwrap();
    link.commands.send(Command::Picture(picture())).unwrap();
    let first = cloud.frame().await;
    assert!(units(&first).contains(&5), "a whole frame first");
    assert!(is_the_picture(&mut decoder, &first));
    // A still screen costs a few bytes.
    link.commands.send(Command::Picture(picture())).unwrap();
    let still = cloud.frame().await;
    assert!(
        still.len() * 4 < first.len(),
        "{} of {}",
        still.len(),
        first.len()
    );
    // A whole frame again when the server lost one, without waiting for a picture.
    cloud.act(Do::Whole);
    let whole = cloud.frame().await;
    assert!(units(&whole).contains(&5), "{:?}", units(&whole));
    assert!(is_the_picture(&mut Decoder::new().unwrap(), &whole));

    cloud.act(Do::Event(fixture!(
        "server.session.input_transcript.delta.json"
    )));
    assert!(matches!(news(&mut link).await, Event::Heard(_)));
    cloud.act(Do::Event(fixture!(
        "server.session.delegation.created.json"
    )));
    assert_eq!(news(&mut link).await, Event::Delegated("del_abc123".into()));
    let done = Command::News {
        text: "Done.".into(),
        speak: true,
        delegation: Some("del_abc123".into()),
    };
    link.commands.send(done).unwrap();
    let said = cloud.event().await;
    assert_eq!(said["type"], "session.commentary.append");
    assert_eq!(said["delegation_id"], "del_abc123");

    link.commands.send(Command::End).unwrap();
    assert_eq!(cloud.event().await["type"], "session.close");
    let closed = r#"{"type":"session.closed","reason":"close_requested",
        "usage":{"seconds":45,"video_seconds":30}}"#;
    cloud.act(Do::Event(closed));
    // 45 s at $0.05 a minute and 30 s of video at $0.02.
    while event(&mut link).await != Event::Cost(47_500_000) {}
    let ended = timeout(Duration::from_secs(10), link.done).await.unwrap();
    assert_eq!(ended.unwrap(), Ok(()));
}

#[tokio::test]
async fn without_video_it_says_so_and_goes_on_with_sound() {
    // Refused: the socket takes over.
    let mut cloud = Cloud::start(Answer::Refuses(400, "invalid_request")).await;
    let mut link = cloud.client(source());
    let why = "The video connection to OpenAI could not be made.";
    assert_eq!(event(&mut link).await, Event::Blind(why.into()));
    cloud.over_the_socket(&mut link).await;

    // No library: nothing is even offered.
    let mut cloud = Cloud::start(Answer::Takes).await;
    let mut link = cloud.client(Err("No library.".into()));
    assert_eq!(event(&mut link).await, Event::Blind("No library.".into()));
    cloud.over_the_socket(&mut link).await;
    assert!(cloud.posts.try_recv().is_err());

    // A server that takes no video keeps the sound and the events.
    let cloud = Cloud::start(Answer::NoVideo).await;
    let mut link = cloud.client(source());
    assert!(matches!(event(&mut link).await, Event::Cost(_)));
    assert!(matches!(event(&mut link).await, Event::Blind(_)));
    assert_eq!(event(&mut link).await, Event::Ready);

    // What no connection would mend ends it.
    let mut cloud = Cloud::start(Answer::Refuses(401, "invalid_api_key")).await;
    let link = cloud.client(source());
    let ended = timeout(Duration::from_secs(20), link.done).await.unwrap();
    assert_eq!(ended.unwrap().map_err(|f| f.why), Err(Failure::Key));
    assert!(cloud.socket.try_recv().is_err());
}

#[tokio::test]
async fn a_lost_connection_is_made_again_with_the_talk_and_else_sound_goes_on() {
    let mut cloud = Cloud::start(Answer::Takes).await;
    let mut link = cloud.client(source());
    assert_eq!(news(&mut link).await, Event::Ready);
    cloud.posts.recv().await.unwrap();
    link.commands.send(Command::Picture(picture())).unwrap();
    cloud.frame().await;
    cloud.act(Do::Event(fixture!(
        "server.session.input_transcript.delta.json"
    )));
    assert!(matches!(news(&mut link).await, Event::Heard(_)));

    cloud.act(Do::Close);
    let body = timeout(Duration::from_secs(20), cloud.posts.recv())
        .await
        .expect("a second session")
        .unwrap();
    assert!(body["session"]["input"].to_string().contains("A table"));
    // Both sessions' first 15 seconds count.
    while event(&mut link).await != Event::Cost(25_000_000) {}
    assert_eq!(news(&mut link).await, Event::Ready);
    // The new connection's video starts with a whole frame, though the screen did not change.
    link.commands.send(Command::Picture(picture())).unwrap();
    assert!(units(&cloud.frame().await).contains(&5));

    // Lost again, and no new one can be made.
    *cloud.answer.lock().unwrap() = Answer::Refuses(500, "server_error");
    cloud.act(Do::Close);
    assert!(matches!(news(&mut link).await, Event::Blind(_)));
    let start = cloud.over_the_socket(&mut link).await;
    assert!(start["session"]["input"].to_string().contains("A table"));
}

#[tokio::test(start_paused = true)]
async fn a_slow_download_of_the_library_does_not_hold_up_the_talk() {
    let cloud = Cloud::start(Answer::Takes).await;
    let model = highdive_core::live::model("gpt-live-1.2").unwrap();
    let gpt = GptLive::new(
        model.id,
        KEY.into(),
        prompt::setup(model, "", Vec::new()),
        Some(&cloud.base),
    );
    let (arrived, download) = std::sync::mpsc::channel::<()>();
    let mut link = rtc::open(gpt, move || {
        let _ = download.recv();
        Err("too late".into())
    });
    let why = "The video library is still downloading.";
    assert_eq!(link.events.recv().await, Some(Event::Blind(why.into())));
    drop(arrived);
}
