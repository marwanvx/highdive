//! GPT-Live with the screen: it takes live video only over WebRTC. Opus sound both ways, the screen
//! as H.264 and the events on a data channel; what they say is openai.rs's, as on the socket. str0m
//! does no I/O of its own, so the loop here carries its packets. When the video connection cannot be
//! made, the session says so and goes on over the socket with sound only.
use super::{
    Command, Decoded, Event, Failed, Failure, Protocol,
    openai::GptLive,
    record,
    session::Link,
    socket::{self, CLOSE, CONNECT, LASTED, READY, RECONNECTS, Wire},
    video::Screen,
};
use openh264::OpenH264API;
use std::{collections::VecDeque, net::SocketAddr, time::Duration};
use str0m::{
    Candidate, Event as Happened, IceConnectionState, Input, Output, Rtc,
    change::SdpAnswer,
    format::Codec,
    media::{Direction, Frequency, MediaKind, MediaTime, Mid, Pt},
    net::{Protocol as Transport, Receive},
};
use tokio::{
    net::{UdpSocket, lookup_host},
    sync::{mpsc, oneshot},
    time::{Instant, sleep, sleep_until, timeout},
};

/// First words wait no longer than this for the video library, as long as they are kept.
const LIBRARY_WAIT: Duration = Duration::from_secs(10);
/// The server is never this long without a packet unless the connection is gone.
const DEAF: Duration = Duration::from_secs(20);
/// What the microphone gives, and the model's voice is asked in.
const RATE: u32 = 16000;

enum Left {
    Done,
    /// The server ended the session, or the account cannot have one.
    Ended(Failed),
    /// The connection could not be made, or went.
    Lost(Failed),
}

/// `screen` gives the video library, or why there is none; it may have to download it first.
pub fn open(
    model: GptLive,
    screen: impl FnOnce() -> Result<OpenH264API, String> + Send + 'static,
) -> Link {
    let (audio, heard) = mpsc::channel(500);
    let (commands, told) = mpsc::unbounded_channel();
    let (events, said) = mpsc::channel(256);
    let wire = Wire {
        audio: heard,
        commands: told,
        events,
        line: Default::default(),
        last: "",
        joined: false,
        early: Vec::new(),
    };
    Link {
        // Its video goes as it is encoded, over UDP: nothing queues behind it.
        line: wire.line.clone(),
        maker: model.maker(),
        output_rate: RATE,
        calls_tools: false,
        takes_news: true,
        pictures: true,
        stills: false,
        unbroken: true,
        audio,
        commands,
        events: said,
        done: tokio::spawn(run(model, screen, wire)),
    }
}

async fn run(
    mut model: GptLive,
    screen: impl FnOnce() -> Result<OpenH264API, String> + Send + 'static,
    mut wire: Wire,
) -> Result<(), Failed> {
    // As in socket::run.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    // A thread of its own: a download goes on when the talk stops waiting for it, or ends.
    let (got, library) = oneshot::channel();
    std::thread::spawn(move || drop(got.send(screen())));
    let library = match timeout(LIBRARY_WAIT, library).await {
        Ok(Ok(library)) => library,
        _ => Err("The video library is still downloading.".into()),
    };
    let mut screen = match library.and_then(Screen::start) {
        Ok(screen) => Some(screen),
        Err(why) => return sound_only(model, wire, why).await,
    };
    let (mut reconnects, mut started) = (0, false);
    loop {
        let began = Instant::now();
        match connection(&mut model, &mut screen, &mut wire, &mut started).await {
            Left::Done => return Ok(()),
            Left::Ended(why) => {
                record("failed", Some(why));
                return Err(why);
            }
            Left::Lost(why) if why.why.fatal() => {
                record("failed", Some(why));
                return Err(why);
            }
            Left::Lost(why) => {
                record("lost", Some(why));
                if began.elapsed() >= LASTED {
                    reconnects = 0;
                }
                // Also carries what was billed over to the next connection.
                if !model.resume() {
                    return Ok(());
                }
                // One that never worked will not work at once.
                if !started || reconnects == RECONNECTS {
                    let why = "The video connection to OpenAI could not be made.";
                    return sound_only(model, wire, why.into()).await;
                }
                reconnects += 1;
                record("reconnect", None);
                sleep(Duration::from_millis(300) * reconnects).await;
                // What was said meanwhile is gone.
                while wire.audio.try_recv().is_ok() {}
            }
        }
    }
}

/// Say that it cannot see, and go on over the socket.
async fn sound_only(model: GptLive, wire: Wire, why: String) -> Result<(), Failed> {
    record("no_video", None);
    let _ = wire.events.send(Event::Blind(why)).await;
    socket::run(Box::new(model), wire).await
}

/// The address our packets to the server leave from. Connecting a UDP socket sends nothing.
async fn local(server: &str) -> std::io::Result<UdpSocket> {
    let mut found: Vec<SocketAddr> = lookup_host(server).await?.collect();
    found.sort_by_key(SocketAddr::is_ipv6);
    let remote = found.first().ok_or(std::io::ErrorKind::NotFound)?;
    let any = if remote.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let probe = UdpSocket::bind(any).await?;
    probe.connect(remote).await?;
    let mut address = probe.local_addr()?;
    address.set_port(0);
    UdpSocket::bind(address).await
}

struct Peer {
    rtc: Rtc,
    socket: UdpSocket,
    address: SocketAddr,
    audio: Mid,
    /// The sound's and, where the server takes video, the screen's payload type.
    opus: Pt,
    h264: Option<(Mid, Pt)>,
}

/// Offer sound, the screen and the events, and take the server's answer.
async fn offer(model: &mut GptLive, events: &mpsc::Sender<Event>) -> Result<Peer, Failed> {
    let socket = local(&model.authority())
        .await
        .map_err(|_| Failure::Network)?;
    let address = socket.local_addr().map_err(|_| Failure::Network)?;
    let mut config = Rtc::builder().clear_codecs().enable_opus(true, false);
    // Constrained baseline in whole NAL units or fragments: what OpenH264 makes.
    config
        .codec_config()
        .add_h264(108.into(), Some(109.into()), true, 0x42e01f);
    let mut rtc = config.build(std::time::Instant::now());
    let candidate = Candidate::host(address, "udp").map_err(|_| Failure::Network)?;
    rtc.add_local_candidate(candidate);
    let mut change = rtc.sdp_api();
    let audio = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let video = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
    change.add_channel("oai-events".into());
    let (sdp, pending) = change.apply().ok_or(Failure::Rejected)?;
    let (url, headers, body) = model.offer(&sdp.to_sdp_string());
    let made = tokio::task::spawn_blocking(move || socket::post(&url, &headers, &body)).await;
    let made = made.unwrap_or(Err(Failure::Network.into()))?;
    // Billed from here on, whether or not we get through.
    let _ = events.send(model.created()).await;
    let answer = made["transport"]["sdp"].as_str().unwrap_or_default();
    let answer = SdpAnswer::from_sdp_string(answer).map_err(|_| Failure::Rejected)?;
    rtc.sdp_api()
        .accept_answer(pending, answer)
        .map_err(|_| Failure::Rejected)?;
    let pt = |rtc: &mut Rtc, mid, codec| {
        let writer = rtc.writer(mid)?;
        let pt = writer.payload_params().find(|p| p.spec().codec == codec);
        pt.map(|p| p.pt())
    };
    let opus = pt(&mut rtc, audio, Codec::Opus).ok_or(Failure::Rejected)?;
    let sends = rtc.media(video).is_some_and(|m| m.direction().is_sending());
    let h264 = sends
        .then(|| pt(&mut rtc, video, Codec::H264))
        .flatten()
        .map(|pt| (video, pt));
    Ok(Peer {
        rtc,
        socket,
        address,
        audio,
        opus,
        h264,
    })
}

async fn connection(
    model: &mut GptLive,
    screen: &mut Option<Screen>,
    wire: &mut Wire,
    started: &mut bool,
) -> Left {
    let codecs = opus::Encoder::new(RATE, opus::Channels::Mono, opus::Application::Voip)
        .and_then(|e| Ok((e, opus::Decoder::new(RATE, opus::Channels::Mono)?)));
    let Ok((mut encoder, mut decoder)) = codecs else {
        return Left::Lost(Failure::Network.into());
    };
    let mut peer = match offer(model, &wire.events).await {
        Ok(peer) => peer,
        Err(why) => return Left::Lost(why),
    };
    if peer.h264.is_none() && screen.take().is_some() {
        record("no_video", None);
        let why = "OpenAI did not take the video.".into();
        let _ = wire.events.send(Event::Blind(why)).await;
    }
    let opened = Instant::now();
    let mut heard = opened;
    let mut buf = vec![0; 2048];
    let mut happened = VecDeque::new();
    // Events to send: the channel takes them once it is open and the server has started.
    let mut early = Vec::new();
    let mut outbox = VecDeque::new();
    let mut channel = None;
    let mut ready = false;
    let mut trouble: Option<Failed> = None;
    let mut closing: Option<Instant> = None;
    // The RTP clock of the sound.
    let mut spoken = 0u64;
    // A new connection's video must start with a whole frame, not one left from the last.
    let mut begun = false;
    if let Some(screen) = screen {
        screen.repeat();
    }
    loop {
        // str0m's one rule: after every change, take all it has to give.
        let until = loop {
            match peer.rtc.poll_output() {
                Ok(Output::Timeout(until)) => break Instant::from_std(until),
                Ok(Output::Transmit(t)) => {
                    let _ = peer.socket.send_to(&t.contents, t.destination).await;
                }
                Ok(Output::Event(event)) => happened.push_back(event),
                Err(_) => return Left::Lost(Failure::Network.into()),
            }
        };
        if let Some(event) = happened.pop_front() {
            match event {
                Happened::ChannelOpen(id, _) => channel = Some(id),
                Happened::Closed
                | Happened::ChannelClose(_)
                | Happened::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                    return match closing {
                        Some(_) => Left::Done,
                        None => Left::Lost(trouble.unwrap_or(Failure::Network.into())),
                    };
                }
                Happened::MediaData(data) if data.mid == peer.audio => {
                    let mut pcm = vec![0; RATE as usize * 120 / 1000];
                    if let Ok(samples) = decoder.decode(&data.data, &mut pcm, false) {
                        pcm.truncate(samples);
                        if wire.events.send(Event::Audio(pcm)).await.is_err() {
                            wire.commands.close();
                        }
                    }
                }
                Happened::KeyframeRequest(_) => {
                    if let Some(screen) = screen {
                        screen.repeat();
                    }
                }
                Happened::ChannelData(data) => {
                    for item in model.decode(&String::from_utf8_lossy(&data.data)) {
                        let event = match item {
                            Decoded::Event(Event::Ready) if ready => continue,
                            Decoded::Event(event) => event,
                            Decoded::Reconnect => return Left::Lost(Failure::Closed.into()),
                            Decoded::Closed if closing.is_some() => return Left::Done,
                            Decoded::Closed => {
                                record("server_closed", None);
                                return Left::Ended(trouble.unwrap_or(Failure::Closed.into()));
                            }
                            Decoded::Trouble(why) => {
                                record("server_error", Some(why));
                                if why.why.fatal() {
                                    return Left::Ended(why);
                                }
                                if !ready {
                                    return Left::Lost(why);
                                }
                                trouble = Some(why);
                                continue;
                            }
                        };
                        // Any sign of life from a server that accepted us is a start.
                        if !ready {
                            ready = true;
                            *started = true;
                            record("ready", None);
                            outbox.extend(early.drain(..).flat_map(|c| model.encode(&c)));
                            if wire.events.send(Event::Ready).await.is_err() {
                                wire.commands.close();
                            }
                        }
                        if event != Event::Ready && wire.events.send(event).await.is_err() {
                            wire.commands.close();
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if let (Some(id), Some(text)) = (channel, outbox.front())
            && let Some(mut channel) = peer.rtc.channel(id)
        {
            match channel.write(false, String::as_bytes(text)) {
                Ok(true) => {
                    outbox.pop_front();
                    continue;
                }
                Ok(false) => {}
                Err(_) => return Left::Lost(Failure::Network.into()),
            }
        }
        let now = Instant::now();
        if closing.is_some_and(|by| now >= by) {
            break;
        }
        if closing.is_none() {
            if !ready && now - opened >= READY {
                return Left::Lost(trouble.unwrap_or(Failure::Silent.into()));
            }
            if ready && now - heard >= DEAF {
                return Left::Lost(Failure::Silent.into());
            }
        }
        let fed = tokio::select! {
            received = peer.socket.recv_from(&mut buf) => {
                // An unreachable port answers with an error here; time tells if it stays so.
                let Ok((n, source)) = received else {
                    sleep(Duration::from_millis(20)).await;
                    continue;
                };
                heard = Instant::now();
                let now = std::time::Instant::now();
                match Receive::new(Transport::Udp, source, peer.address, &buf[..n]) {
                    Ok(packet) => peer.rtc.handle_input(Input::Receive(now, packet)),
                    Err(_) => continue,
                }
            }
            () = sleep_until(until.min(closing.unwrap_or(now + CONNECT))) => {
                peer.rtc.handle_input(Input::Timeout(std::time::Instant::now()))
            }
            command = wire.commands.recv(), if closing.is_none() => {
                match command {
                    None | Some(Command::End) => {
                        closing = Some(Instant::now() + CLOSE);
                        outbox.extend(model.closing());
                    }
                    Some(Command::Picture(jpeg)) => {
                        if let Some(screen) = screen.as_ref().filter(|_| ready) {
                            screen.show(jpeg);
                        }
                    }
                    Some(command) if !ready => early.push(command),
                    Some(command) => outbox.extend(model.encode(&command)),
                }
                continue;
            }
            audio = wire.audio.recv(), if ready && closing.is_none() => {
                // The sender is gone with the session.
                let Some(pcm) = audio else {
                    wire.commands.close();
                    continue;
                };
                // Opus's clock runs at 48 kHz whatever the sound was taken at.
                spoken += pcm.len() as u64 * u64::from(48000 / RATE);
                let Ok(packet) = encoder.encode_vec(&pcm, 1500) else {
                    continue;
                };
                let time = MediaTime::new(spoken, Frequency::FORTY_EIGHT_KHZ);
                match peer.rtc.writer(peer.audio) {
                    Some(writer) => {
                        writer.write(peer.opus, std::time::Instant::now(), time, packet)
                    }
                    None => continue,
                }
            }
            Some((frame, alone)) = async { screen.as_mut()?.frames.recv().await }, if ready && closing.is_none() => {
                begun |= alone;
                let Some((mid, pt)) = peer.h264.filter(|_| begun) else { continue };
                // The 90 kHz clock of video.
                let ticks = (opened.elapsed().as_micros() * 9 / 100) as u64;
                let time = MediaTime::new(ticks, Frequency::NINETY_KHZ);
                match peer.rtc.writer(mid) {
                    Some(writer) => writer.write(pt, std::time::Instant::now(), time, frame),
                    None => continue,
                }
            }
        };
        if fed.is_err() {
            return Left::Lost(Failure::Network.into());
        }
    }
    // Say goodbye on the wire too, so that the server does not wait for us.
    let _ = peer.rtc.close();
    while let Ok(Output::Transmit(t)) = peer.rtc.poll_output() {
        let _ = peer.socket.send_to(&t.contents, t.destination).await;
    }
    record("closed_by_us", None);
    Left::Done
}
