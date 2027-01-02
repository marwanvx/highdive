//! Carries one [`Protocol`] over its WebSocket: opening, audio, keep-alive, reconnecting, closing.
//! Every wait has a limit, nothing but audio is ever sent twice or queued without bound, and pictures
//! never stand in the voice's way: one waits at most, and the next goes when the last has arrived.
use super::{
    Command, Decoded, Event, Failed, Failure, Protocol, record,
    session::{Line, Link},
};
use futures_util::{SinkExt, StreamExt};
use highdive_core::debuglog::{self, Entry};
use serde_json::Value;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{Instant, interval, sleep, sleep_until, timeout},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Error, Message, client::IntoClientRequest, http::HeaderValue},
};

pub(super) const CONNECT: Duration = Duration::from_secs(10);
/// For the server's first word.
pub(crate) const READY: Duration = Duration::from_secs(10);
const SEND: Duration = Duration::from_secs(5);
const PING: Duration = Duration::from_secs(5);
/// With pings answered, this much quiet means the connection is gone.
const DEAF: Duration = Duration::from_secs(20);
pub(super) const CLOSE: Duration = Duration::from_secs(3);
pub(super) const RECONNECTS: u32 = 3;
/// Before each new try over this socket. A session takes one connection, and Google goes on counting a
/// lost one for a second or more.
const WAITS: [Duration; 5] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(4),
];
/// A session that was refused this often is given up for a new one, which is told of the talk: where
/// the line took the old connection's end away too, Google still refused after ten seconds.
const REFUSALS: u32 = 2;
const AT_ONCE: Duration = Duration::from_millis(100);
/// A connection that lasted this long was not failing: makers end them on a schedule.
pub(super) const LASTED: Duration = Duration::from_secs(60);
/// A line slower than this cannot carry a talk; a message gets this long for each of its bytes, and
/// for those still ahead of it, so that a slow line is not taken for a lost one.
const SLOWEST: usize = 20_000;
/// A video frame should arrive within this: the voice behind it waits that long.
const THROUGH: Duration = Duration::from_millis(600);
/// The bytes of a video frame: before the line is measured, at the least and, as no limit, at most.
const FIRST_FRAME: usize = 60_000;
const SMALLEST_FRAME: usize = 30_000;
const ANY_FRAME: usize = 600_000;
/// No longer pause after a slow picture.
const PAUSE: Duration = Duration::from_secs(10);

fn time_for(bytes: usize) -> Duration {
    Duration::from_millis((bytes * 1000 / SLOWEST) as u64)
}

/// Pictures on their way. A send returns once the bytes are in a buffer of this computer, so only
/// the pong to a ping sent behind them says that they have left it.
struct Sending {
    ping: u64,
    at: Instant,
    bytes: usize,
}

/// A picture that needs no answer, so it can wait, and give way to a newer one.
fn can_wait(command: &Command) -> bool {
    matches!(
        command,
        Command::Picture(_)
            | Command::Show {
                jpeg: Some(_),
                silent: true,
                ..
            }
    )
}

enum Left {
    Done,
    /// The connection went; try again if the maker allows.
    Lost(Failed),
    Failed(Failed),
}

/// What kind of message a command is, for the debug log.
fn kind(command: &Command) -> &'static str {
    match command {
        Command::Picture(_) | Command::Show { silent: true, .. } => "video",
        Command::Show { .. } => "turn",
        Command::Result { .. } => "tool_result",
        Command::News { .. } => "news",
        Command::End => "end",
    }
}

pub struct Wire {
    /// Audio is dropped when this is full: old sound is worth nothing.
    pub audio: mpsc::Receiver<Vec<i16>>,
    pub commands: mpsc::UnboundedReceiver<Command>,
    pub events: mpsc::Sender<Event>,
    pub line: Arc<Line>,
    /// The kind of message that went last.
    pub last: &'static str,
    /// The server accepted the last connection.
    pub joined: bool,
    /// Told while there was no connection: it goes once the server is ready.
    pub early: Vec<Command>,
}

/// Connect in the background. Audio sent before the model is ready waits, ten seconds at most,
/// so the first words are not lost.
pub fn open(protocol: Box<dyn Protocol>) -> Link {
    let (audio, heard) = mpsc::channel(500);
    let (commands, told) = mpsc::unbounded_channel();
    let (events, said) = mpsc::channel(256);
    let line = Arc::new(Line::default());
    line.room.store(FIRST_FRAME, Ordering::Relaxed);
    Link {
        line: line.clone(),
        maker: protocol.maker(),
        output_rate: protocol.output_rate(),
        calls_tools: protocol.calls_tools(),
        takes_news: protocol.takes_news(),
        pictures: protocol.pictures(),
        stills: protocol.stills(),
        unbroken: false,
        audio,
        commands,
        events: said,
        done: tokio::spawn(run(
            protocol,
            Wire {
                audio: heard,
                commands: told,
                events,
                line,
                last: "",
                joined: false,
                early: Vec::new(),
            },
        )),
    }
}

/// Open a session, wait for its start, and end it at once: the check before first use. Gives what
/// the maker says that cost.
pub async fn check(protocol: Box<dyn Protocol>) -> Result<u64, Failed> {
    let mut link = open(protocol);
    let mut cost = 0;
    let mut ready = false;
    let ended = timeout(CONNECT + READY, async {
        while let Some(event) = link.events.recv().await {
            match event {
                Event::Ready => {
                    ready = true;
                    let _ = link.commands.send(Command::End);
                }
                Event::Cost(total) => cost = cost.max(total),
                _ => {}
            }
        }
    })
    .await;
    if ended.is_err() {
        link.done.abort();
    }
    match (ready, link.done.await) {
        (true, _) => Ok(cost),
        (false, Ok(Err(why))) => Err(why),
        (false, _) => Err(Failure::Silent.into()),
    }
}

/// Runs the session until [`Command::End`] (or a dropped sender) or a failure.
pub async fn run(mut protocol: Box<dyn Protocol>, mut wire: Wire) -> Result<(), Failed> {
    // ring, as for downloads: no C++ build. An Err means a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut started = false;
    let (mut tries, mut refusals) = (0, 0);
    loop {
        let began = Instant::now();
        let (mut why, failed) = match connection(&mut *protocol, &mut wire, &mut started).await {
            Left::Done => return Ok(()),
            Left::Failed(why) => (why, true),
            Left::Lost(why) => (why, false),
        };
        why.last = Some(wire.last).filter(|last| !last.is_empty());
        if wire.joined && began.elapsed() >= LASTED {
            (tries, refusals) = (0, 0);
        }
        // Turned away on the way back to a session: the server may still count the lost connection,
        // or no longer know the session, which it calls "not found".
        let gone = why.why == Failure::Model;
        let refused = tries > 0
            && !wire.joined
            && (gone || !why.why.fatal())
            && !matches!(why.why, Failure::Network | Failure::Slow | Failure::Busy);
        record(
            if failed && !refused { "failed" } else { "lost" },
            Some(why),
        );
        // A first connection that never worked is not a lost one.
        if failed && !refused || !started || tries == WAITS.len() {
            return Err(why);
        }
        refusals += u32::from(refused);
        let anew = gone || refusals >= REFUSALS || !protocol.resume();
        if anew {
            // What it would not take from us it would refuse again.
            let ours = why.why == Failure::Rejected && !refused;
            if ours || !protocol.restart() {
                return Err(why);
            }
            refusals = 0;
            // Only news is for the new session. Answers to calls, pictures and what goes with them are
            // about steps it never took: it would answer them over the user.
            wire.early.retain(|c| matches!(c, Command::News { .. }));
        }
        let news = [Some(Event::Away(why.why)), anew.then_some(Event::Anew)];
        for event in news.into_iter().flatten() {
            if wire.events.send(event).await.is_err() {
                return Ok(());
            }
        }
        record(if anew { "restart" } else { "reconnect" }, None);
        let wait = sleep(if anew && refused {
            AT_ONCE
        } else {
            WAITS[tries]
        });
        tries += 1;
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => break,
                command = wire.commands.recv() => match command {
                    None | Some(Command::End) => return Ok(()),
                    Some(command) if can_wait(&command) => {}
                    Some(Command::Result { .. } | Command::Show { silent: false, .. }) if anew => {}
                    Some(command) => wire.early.push(command),
                },
            }
        }
        // What was said meanwhile is gone.
        while wire.audio.try_recv().is_ok() {}
    }
}

pub(super) fn post(url: &str, headers: &[(&str, String)], body: &Value) -> Result<Value, Failed> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(crate::models::trusted())
        .timeout_global(Some(CONNECT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut request = agent.post(url).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let mut response = request
        .send(body.to_string())
        .map_err(|_| Failure::Network)?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or_default();
    if status >= 300 {
        let error = &body["error"];
        return Err(Failed::from_error(error, Some(status), Failure::Rejected));
    }
    Ok(body)
}

fn refused(error: Error) -> Failed {
    match error {
        Error::Http(response) => {
            let body = response.body().as_deref().unwrap_or_default();
            let body: Value = serde_json::from_slice(body).unwrap_or_default();
            let status = Some(response.status().as_u16());
            Failed::from_error(&body["error"], status, Failure::Rejected)
        }
        _ => Failure::Network.into(),
    }
}

/// What a close frame says, read only for these words: the word of ours that stands for them, and
/// the failure they mean, if any.
fn closed_because(reason: &str) -> Option<(&'static str, Option<Failure>)> {
    let reason = reason.to_ascii_lowercase();
    [
        ("api key", "api_key", Some(Failure::Key)),
        ("quota", "quota", Some(Failure::Limit)),
        ("rate limit", "rate_limit", Some(Failure::Limit)),
        (
            "too many requests",
            "too_many_requests",
            Some(Failure::Limit),
        ),
        (
            "too_many_requests",
            "too_many_requests",
            Some(Failure::Limit),
        ),
        (
            "resource has been exhausted",
            "resource_exhausted",
            Some(Failure::Limit),
        ),
        (
            "resource_exhausted",
            "resource_exhausted",
            Some(Failure::Limit),
        ),
        ("billing", "billing", Some(Failure::Credit)),
        ("credit", "credit", Some(Failure::Credit)),
        ("not found", "not_found", Some(Failure::Model)),
        // Seen when a session is resumed before the server has let the old connection go.
        ("already connected", "already_connected", None),
    ]
    .into_iter()
    .find_map(|(words, word, why)| reason.contains(words).then_some((word, why)))
}

async fn connection(protocol: &mut dyn Protocol, wire: &mut Wire, started: &mut bool) -> Left {
    wire.last = "";
    wire.joined = false;
    let (url, headers) = protocol.socket();
    if let Some((address, body)) = protocol.create() {
        let headers = headers.clone();
        let made = tokio::task::spawn_blocking(move || post(&address, &headers, &body)).await;
        match made.unwrap_or(Err(Failure::Network.into())) {
            Ok(response) => {
                if let Err(why) = protocol.created(&response) {
                    return Left::Failed(why.into());
                }
            }
            Err(why) => return Left::Lost(why),
        }
    }
    let Ok(mut request) = url.into_client_request() else {
        return Left::Failed(Failure::Network.into());
    };
    for (name, value) in headers {
        let Ok(mut value) = HeaderValue::from_str(&value) else {
            return Left::Failed(Failure::Key.into());
        };
        value.set_sensitive(true);
        request.headers_mut().insert(name, value);
    }
    let (mut socket, response) =
        match timeout(CONNECT, connect_async_with_config(request, None, true)).await {
            Ok(Ok((socket, response))) => (socket, response),
            Ok(Err(error)) => {
                let why = refused(error);
                return if matches!(why.why, Failure::Network | Failure::Busy) {
                    Left::Lost(why)
                } else {
                    Left::Failed(why)
                };
            }
            Err(_) => return Left::Lost(Failure::Network.into()),
        };
    // The platform's request id of this connection (ModelBest sends one): checked, and kept for
    // the debug log to report a problem with, never shown to the user.
    let asked = response
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(debuglog::Id::new);
    debuglog::record(Entry::Live {
        what: "connected",
        why: None,
        error: None,
        code: None,
        last: None,
        request: asked,
    });
    // The newest picture that has not gone yet, those on their way, and when the next may go.
    let mut waiting: Option<Command> = None;
    let mut sending: Option<Sending> = None;
    let mut free_at = Instant::now();
    let mut pings = 0u64;
    macro_rules! send {
        ($message:expr) => {{
            let message: Message = $message;
            let ahead = sending.as_ref().map_or(0, |s| s.bytes);
            match timeout(SEND + time_for(message.len() + ahead), socket.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Left::Lost(Failure::Network.into()),
                Err(_) => return Left::Lost(Failure::Slow.into()),
            }
        }};
    }
    // One thing to tell, and behind a picture the ping whose pong says it has arrived.
    macro_rules! tell {
        ($command:expr) => {{
            let command: Command = $command;
            let picture = matches!(
                command,
                Command::Picture(_) | Command::Show { jpeg: Some(_), .. }
            );
            if picture {
                wire.line.busy.store(true, Ordering::Relaxed);
            }
            let at = Instant::now();
            let mut bytes = 0;
            let kind = kind(&command);
            for text in protocol.encode(&command) {
                wire.last = kind;
                // Base64 in the message is a third longer than the picture.
                bytes += text.len() / 4 * 3;
                send!(Message::Text(text.into()));
            }
            if picture && bytes > 0 {
                pings += 1;
                send!(Message::Ping(pings.to_be_bytes().to_vec().into()));
                let before = sending.take();
                sending = Some(Sending {
                    ping: pings,
                    at: before.as_ref().map_or(at, |s| s.at),
                    bytes: bytes + before.map_or(0, |s| s.bytes),
                });
            }
        }};
    }
    for text in protocol.opening() {
        wire.last = "setup";
        send!(Message::Text(text.into()));
    }
    record("setup_sent", None);
    let mut ready = false;
    let mut trouble: Option<Failed> = None;
    let mut heard = Instant::now();
    let opened = Instant::now();
    let mut ping = interval(PING);
    loop {
        // The voice first: a picture goes only when none of it waits.
        if ready
            && sending.is_none()
            && Instant::now() >= free_at
            && wire.audio.is_empty()
            && let Some(picture) = waiting.take()
        {
            tell!(picture);
        }
        let held = waiting.is_some() || sending.is_some() || Instant::now() < free_at;
        wire.line.busy.store(held, Ordering::Relaxed);
        let decoded = tokio::select! {
            message = socket.next() => {
                heard = Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) => protocol.decode(&text),
                    Some(Ok(Message::Binary(bytes))) => {
                        protocol.decode(&String::from_utf8_lossy(&bytes))
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let code = frame.as_ref().map(|f| u16::from(f.code));
                        let said = frame.and_then(|f| closed_because(&f.reason));
                        let why = said.and_then(|(_, why)| why).or(trouble.map(|t| t.why));
                        let failed = Failed {
                            code: said.map(|(word, _)| word).or(trouble.and_then(|t| t.code)),
                            number: trouble.and_then(|t| t.number).or(code),
                            ..why.unwrap_or(Failure::Closed).into()
                        };
                        record("closed", Some(Failed { number: code, ..failed }));
                        return match why {
                            Some(why) if why.fatal() => Left::Failed(failed),
                            _ if !ready => Left::Failed(failed),
                            _ => Left::Lost(failed),
                        };
                    }
                    Some(Ok(Message::Pong(data))) => {
                        if let Some(sent) = sending.take_if(|s| data[..] == s.ping.to_be_bytes()) {
                            let took = sent.at.elapsed().max(Duration::from_millis(1));
                            let fits = (sent.bytes as u128 * THROUGH.as_millis() / took.as_millis()) as usize;
                            // A quick one says nothing against the size it could have had.
                            let room = if took <= THROUGH {
                                fits.max(wire.line.room.load(Ordering::Relaxed))
                            } else {
                                fits
                            };
                            wire.line.room.store(room.clamp(SMALLEST_FRAME, ANY_FRAME), Ordering::Relaxed);
                            // As long again for the voice alone.
                            free_at = Instant::now() + took.min(PAUSE);
                        }
                        continue;
                    }
                    Some(Ok(_)) => continue,
                    _ => return Left::Lost(trouble.unwrap_or(Failure::Network.into())),
                }
            }
            command = wire.commands.recv() => match command {
                None | Some(Command::End) => break,
                Some(command) if can_wait(&command) => {
                    waiting = Some(command);
                    continue;
                }
                Some(command) => {
                    match command {
                        // The picture that follows is newer than the one that waits.
                        Command::Show { jpeg: Some(_), .. }
                        | Command::Result { shows: true, .. } => waiting = None,
                        // The answer may be about the one that waits, so that goes first.
                        Command::Result { .. } => {
                            if let Some(picture) = waiting.take() {
                                if ready {
                                    tell!(picture);
                                } else {
                                    wire.early.push(picture);
                                }
                            }
                        }
                        _ => {}
                    }
                    if ready {
                        tell!(command);
                    } else {
                        wire.early.push(command);
                    }
                    continue;
                }
            },
            audio = wire.audio.recv(), if ready => {
                // The sender is gone with the session.
                let Some(audio) = audio else { break };
                // None: the adapter holds the chunk, as MiniCPM does until a whole Unit is there.
                if let Some(text) = protocol.audio(&audio) {
                    wire.last = "audio";
                    send!(Message::Text(text.into()));
                }
                continue;
            }
            _ = ping.tick() => {
                if !ready && opened.elapsed() >= READY {
                    return Left::Failed(trouble.unwrap_or(Failure::Silent.into()));
                }
                // A pong waits behind the pictures.
                let ahead = sending.as_ref().map_or(Duration::ZERO, |s| time_for(s.bytes));
                if heard.elapsed() >= DEAF + ahead {
                    return Left::Lost(Failure::Silent.into());
                }
                // No pong at all must not end the pictures.
                if sending.as_ref().is_some_and(|s| s.at.elapsed() >= SEND * 2 + ahead) {
                    sending = None;
                    wire.line.room.store(SMALLEST_FRAME, Ordering::Relaxed);
                }
                send!(Message::Ping(Default::default()));
                continue;
            }
            () = sleep_until(free_at), if free_at > Instant::now() => continue,
            () = sleep(READY.saturating_sub(opened.elapsed())), if !ready => {
                return Left::Failed(trouble.unwrap_or(Failure::Silent.into()));
            }
        };
        for item in decoded {
            let event = match item {
                Decoded::Event(Event::Ready) if ready => continue,
                Decoded::Event(event) => event,
                Decoded::Reconnect => {
                    record("server_reconnect", None);
                    let _ = timeout(SEND, socket.close(None)).await;
                    return Left::Lost(Failure::Closed.into());
                }
                Decoded::Closed => {
                    record("server_closed", None);
                    return Left::Failed(trouble.unwrap_or(Failure::Closed.into()));
                }
                Decoded::Trouble(why) => {
                    record("server_error", Some(why));
                    if !ready || why.why.fatal() {
                        return Left::Failed(why);
                    }
                    trouble = Some(why);
                    continue;
                }
            };
            // Any sign of life from a server that accepted us is a start.
            if !ready {
                ready = true;
                wire.joined = true;
                *started = true;
                record("ready", None);
                for command in std::mem::take(&mut wire.early) {
                    tell!(command);
                }
                if wire.events.send(Event::Ready).await.is_err() {
                    return Left::Done;
                }
            }
            if event != Event::Ready && wire.events.send(event).await.is_err() {
                // The session is gone: close properly, so nothing goes on billing.
                wire.commands.close();
            }
        }
    }
    // Ask the maker to end the session, and take its last usage counts. One with nothing to ask
    // ends with the socket.
    let asked = protocol.closing();
    let wait = if asked.is_empty() {
        Duration::ZERO
    } else {
        CLOSE
    };
    for text in asked {
        wire.last = "end";
        send!(Message::Text(text.into()));
    }
    let _ = timeout(wait, async {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            for item in protocol.decode(&text) {
                match item {
                    Decoded::Event(cost @ Event::Cost(_)) => {
                        let _ = wire.events.try_send(cost);
                    }
                    Decoded::Closed => return,
                    _ => {}
                }
            }
        }
    })
    .await;
    let _ = timeout(Duration::from_millis(500), socket.close(None)).await;
    record("closed_by_us", None);
    Left::Done
}
