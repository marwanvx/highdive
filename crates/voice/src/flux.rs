//! One authenticated stream per utterance. This runs on the decoder
//! thread, never the microphone callback or the agent's stop-watcher runtime.
use super::{Engine, Recognizer, Result, Utterance, turn, turn::Tail};
use futures_util::{FutureExt, SinkExt, StreamExt};
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    runtime::{Builder, Runtime},
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream, connect_async_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderValue, Request},
    },
};

const URL: &str =
    "wss://api.deepgram.com/v2/listen?encoding=linear16&sample_rate=16000&mip_opt_out=true";
/// A held turn ends on release: the model never ends it, and the silence timeout is the largest
/// allowed. With the microphone on, Flux's own turn detection decides.
const HELD: &str = "&eot_threshold=1.0&eot_timeout_ms=60000";
const OPEN: &str = "&eot_threshold=0.8&eot_timeout_ms=7000";
const CHUNK: usize = 16000 * 2 * 80 / 1000;
const WAIT: Duration = Duration::from_secs(5);
use super::SpeechError;
const FAILED: SpeechError = SpeechError::Network;

struct Flux {
    runtime: Runtime,
    key: Box<dyn Fn() -> Result<String> + Send>,
    language: String,
    held: bool,
}

impl Recognizer {
    /// Resolve consent and the key afresh for each utterance, before opening a socket.
    pub fn deepgram_flux(
        key: impl Fn() -> Result<String> + Send + 'static,
        language: &str,
    ) -> Result<Self> {
        Ok(Self::around(Box::new(Flux {
            runtime: Builder::new_current_thread().enable_all().build()?,
            key: Box::new(key),
            language: language.to_owned(),
            held: false,
        })))
    }
}

fn url(language: &str, held: bool, terms: &[String]) -> String {
    let mut url = URL.to_owned();
    url += if held { HELD } else { OPEN };
    if language == "en" {
        url += "&model=flux-general-en-v1.5";
    } else {
        url += "&model=flux-general-multi-v1.5&language_hint=";
        url += if language == "zh" { "zh-CN" } else { language };
    }
    for term in terms {
        url += "&keyterm=";
        for byte in term.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                url.push(byte as char);
            } else {
                url += &format!("%{byte:02X}");
            }
        }
    }
    url
}

fn request(url: String, key: &str) -> Result<Request<()>> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(SpeechError::Key.into());
    }
    let mut request = url.into_client_request()?;
    let mut token = HeaderValue::from_str(&format!("Token {key}"))?;
    token.set_sensitive(true);
    request.headers_mut().insert("Authorization", token);
    Ok(request)
}

impl Engine for Flux {
    fn cloud(&self) -> bool {
        true
    }

    fn ends_turns(&self) -> bool {
        true
    }

    fn hold(&mut self, held: bool) {
        self.held = held;
    }

    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        let terms = crate::keyterms::cloud(&self.language);
        let url = url(&self.language, self.held, &terms);
        let request = request(url, &(self.key)()?)?;
        let (socket, _) = self
            .runtime
            .block_on(async {
                // No delay for small packets: the end of the turn must not wait for an acknowledgement.
                let connect = connect_async_with_config(request, None, true);
                timeout(Duration::from_secs(8), connect).await
            })
            .map_err(|_| SpeechError::Timeout)?
            .map_err(|e| match e {
                tokio_tungstenite::tungstenite::Error::Http(r)
                    if matches!(r.status().as_u16(), 401 | 403) =>
                {
                    SpeechError::Key
                }
                _ => SpeechError::Network,
            })?;
        Ok(Box::new(Turn::new(&self.runtime, socket, self.held)))
    }
}

struct Turn<'a, S> {
    runtime: &'a Runtime,
    socket: WebSocketStream<S>,
    pcm: Vec<u8>,
    held: bool,
    words: Words,
}

/// What the server has said so far. A held utterance may span several of its turns.
#[derive(Default)]
struct Words {
    done: String,
    current: String,
    /// The last turn is over and no new one has started.
    ended: bool,
    /// The microphone is on: a control such as stop stands alone, whatever came before it.
    open: bool,
    fresh: bool,
}

impl Words {
    fn then(&self, done: String, more: &str) -> String {
        if self.open {
            crate::follow(done, more)
        } else {
            crate::join(done, more)
        }
    }

    fn text(&self) -> String {
        self.then(self.done.clone(), &self.current)
    }

    fn finished(&self) -> Result<String> {
        match self.text() {
            text if text.is_empty() => Err(SpeechError::NoWords.into()),
            text => Ok(text),
        }
    }
}

// Never include remote error bodies, transcripts or handshake details in diagnostics.
/// True when the server has answered ForceEndTurn.
fn receive(
    message: Option<tokio_tungstenite::tungstenite::Result<Message>>,
    words: &mut Words,
) -> Result<bool> {
    let text = match message {
        Some(Ok(Message::Text(text))) => text,
        Some(Ok(Message::Ping(_) | Message::Pong(_))) => return Ok(false),
        _ => return Err(FAILED.into()),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| FAILED)?;
    match value["type"].as_str() {
        Some("Connected") => return Ok(false),
        // No turn to end: the server ended it first, or found no words in the noise.
        Some("Warning") if value["code"] == "FORCE_END_TURN_NO_ACTIVE_TURN" => return Ok(true),
        Some("TurnInfo") => (),
        _ => return Err("Deepgram did not complete the turn".into()),
    }
    let transcript = value["transcript"].as_str().ok_or(FAILED)?.trim();
    words.fresh = true;
    match value["event"].as_str() {
        Some("StartOfTurn" | "Update") => {
            words.current = transcript.to_owned();
            words.ended = false;
            Ok(false)
        }
        Some("EndOfTurn") => {
            words.current.clear();
            let done = std::mem::take(&mut words.done);
            words.done = words.then(done, transcript);
            words.ended = true;
            Ok(value["trigger"] == "manual")
        }
        _ => Err("unexpected Deepgram turn boundary".into()),
    }
}

impl<'a, S: AsyncRead + AsyncWrite + Unpin> Turn<'a, S> {
    fn new(runtime: &'a Runtime, socket: WebSocketStream<S>, held: bool) -> Self {
        Self {
            runtime,
            socket,
            pcm: Vec::with_capacity(CHUNK),
            held,
            words: Words {
                open: !held,
                ..Words::default()
            },
        }
    }

    fn flush_audio(&mut self) -> Result<()> {
        if self.pcm.is_empty() {
            return Ok(());
        }
        let bytes = std::mem::take(&mut self.pcm);
        self.runtime.block_on(async {
            timeout(WAIT, async {
                self.socket
                    .send(Message::Binary(bytes.into()))
                    .await
                    .map_err(|_| FAILED)?;
                // Lets the runtime look at the network: without it no live words arrive until release.
                tokio::task::yield_now().await;
                while let Some(message) = self.socket.next().now_or_never() {
                    receive(message, &mut self.words)?;
                }
                Ok(())
            })
            .await
            .map_err(|_| SpeechError::Timeout)?
        })
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Utterance for Turn<'_, S> {
    fn hold(&mut self) {
        self.held = true;
        self.words.open = false;
    }

    fn ended(&self) -> Option<Tail> {
        (!self.held && self.words.ended).then(|| turn::tail(&self.words.text()))
    }

    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        // Audio goes on after the server ends a turn: the speaker may only have paused, and what
        // they add starts another turn on this stream.
        for sample in audio {
            self.pcm
                .extend_from_slice(&((*sample * 32768.) as i16).to_le_bytes());
            if self.pcm.len() == CHUNK {
                self.flush_audio()?;
            }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<String> {
        Ok(if std::mem::take(&mut self.words.fresh) {
            self.words.text()
        } else {
            String::new()
        })
    }

    fn finish(mut self: Box<Self>) -> Result<String> {
        if self.ended().is_some() {
            self.runtime.block_on(async {
                let _ = timeout(WAIT, self.socket.close(None)).await;
            });
            return self.words.finished();
        }
        // Pad the last chunk and allow one decode window after the final consonant.
        if !self.pcm.is_empty() {
            self.pcm.resize(CHUNK, 0);
            self.flush_audio()?;
        }
        self.pcm.resize(CHUNK, 0);
        self.flush_audio()?;
        self.runtime.block_on(async {
            timeout(WAIT, async {
                self.socket
                    .send(Message::Text(r#"{"type":"ForceEndTurn"}"#.into()))
                    .await
                    .map_err(|_| FAILED)?;
                while !receive(self.socket.next().await, &mut self.words)? {}
                let _ = self.socket.close(None).await;
                self.words.finished()
            })
            .await
            .map_err(|_| SpeechError::Timeout)?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[test]
    fn credentials_are_sensitive_and_never_part_of_the_url() {
        let held = || url("en", true, &[]);
        let req = request(held(), "dummy-credential").unwrap();
        assert_eq!(req.uri().host(), Some("api.deepgram.com"));
        assert_eq!(req.uri().scheme_str(), Some("wss"));
        assert_eq!(req.uri().path(), "/v2/listen");
        let query = req.uri().query().unwrap();
        assert!(query.contains("model=flux-general-en-v1.5"));
        assert!(query.contains("eot_threshold=1.0"));
        assert!(query.contains("eot_timeout_ms=60000"));
        assert!(query.split('&').any(|part| part == "mip_opt_out=true"));
        assert_eq!(req.headers()["authorization"], "Token dummy-credential");
        assert!(!format!("{req:?}").contains("dummy-credential"));
        assert!(request(held(), "invalid\r\nheader").is_err());
        assert!(request(held(), "").is_err());
    }

    #[test]
    fn the_url_carries_the_mode_the_language_and_the_terms() {
        let terms = ["Highdive".to_owned(), "R&D café".to_owned()];
        let open = url("zh", false, &terms);
        assert!(open.contains("eot_threshold=0.8&eot_timeout_ms=7000"));
        assert!(open.contains("model=flux-general-multi-v1.5&language_hint=zh-CN"));
        assert!(open.ends_with("&keyterm=Highdive&keyterm=R%26D%20caf%C3%A9"));
        assert!(request(open, "k").is_ok());
        let english = url("en", true, &[]);
        assert!(english.contains("eot_threshold=1.0") && !english.contains("language_hint"));
    }

    #[test]
    fn replay_never_opens_a_cloud_stream() {
        let mut engine =
            Recognizer::deepgram_flux(|| panic!("unexpected key lookup"), "en").unwrap();
        for mode in [crate::Mode::Offline, crate::Mode::Live] {
            assert!(
                engine
                    .run(std::iter::empty(), mode, true, |_| Ok(()))
                    .is_err()
            );
        }
    }

    fn event(text: &str) -> Message {
        Message::Text(text.to_owned().into())
    }

    fn turn(index: u8, kind: &str, trigger: &str, text: &str) -> String {
        format!(
            r#"{{"type":"TurnInfo","event":"{kind}","turn_index":{index},"trigger":"{trigger}","transcript":"{text}"}}"#
        )
    }

    const NO_TURN: &str = r#"{"type":"Warning","code":"FORCE_END_TURN_NO_ACTIVE_TURN"}"#;

    #[test]
    fn errors_are_redacted_and_server_ended_turns_are_joined() {
        let mut words = Words::default();
        for input in [r#"{"type":"Error","description":"private"}"#, "private"] {
            let err = receive(Some(Ok(event(input))), &mut words).unwrap_err();
            assert!(!err.to_string().contains("private"));
        }
        assert!(receive(None, &mut words).is_err());
        assert!(receive(Some(Ok(event(NO_TURN))), &mut words).unwrap());
        let err = words.finished().unwrap_err();
        assert_eq!(err.downcast_ref(), Some(&SpeechError::NoWords));
        let mut say = |json: String| receive(Some(Ok(event(&json))), &mut words).unwrap();
        assert!(!say(turn(0, "EndOfTurn", "timeout", "open it")));
        assert!(!say(turn(1, "Update", "", "and send")));
        assert!(say(turn(1, "EndOfTurn", "manual", "and send it")));
        assert_eq!(words.finished().unwrap(), "open it and send it");
    }

    /// A client turn and the server end of its socket.
    fn pair(
        rt: &Runtime,
    ) -> (
        WebSocketStream<tokio::io::DuplexStream>,
        WebSocketStream<tokio::io::DuplexStream>,
    ) {
        let (client, server) = tokio::io::duplex(32 * 1024);
        rt.block_on(async {
            (
                WebSocketStream::from_raw_socket(client, Role::Client, None).await,
                WebSocketStream::from_raw_socket(server, Role::Server, None).await,
            )
        })
    }

    #[test]
    fn an_open_turn_goes_on_when_the_speaker_does_after_the_server_ended_it() {
        let rt = Builder::new_current_thread().enable_all().build().unwrap();
        let (client, mut server) = pair(&rt);
        let mut stream = Box::new(Turn::new(&rt, client, false));
        let mut say = |stream: &mut Turn<_>, json: String| {
            rt.block_on(server.send(event(&json))).unwrap();
            stream.feed(&[0.; CHUNK / 2]).unwrap();
        };
        say(&mut stream, turn(0, "EndOfTurn", "model", "Open it and"));
        assert_eq!(stream.ended(), Some(Tail::Unfinished));
        say(&mut stream, turn(1, "StartOfTurn", "", "send"));
        assert_eq!(stream.ended(), None);
        say(&mut stream, turn(1, "EndOfTurn", "model", "send it."));
        assert_eq!(stream.ended(), Some(Tail::Finished));
        say(&mut stream, turn(2, "EndOfTurn", "model", "Stop."));
        assert_eq!(stream.ended(), Some(Tail::Command));
        assert_eq!(stream.finish().unwrap(), "Stop.");
        rt.block_on(async {
            // All the audio went, and nothing had to be forced.
            for _ in 0..4 {
                assert!(matches!(server.next().await, Some(Ok(Message::Binary(_)))));
            }
            assert!(matches!(server.next().await, Some(Ok(Message::Close(_)))));
        });
    }

    #[test]
    fn a_held_turn_survives_a_server_timeout_and_joins_what_follows() {
        let rt = Builder::new_current_thread().enable_all().build().unwrap();
        for (next, want) in [
            (
                Some(turn(1, "EndOfTurn", "manual", "Send it.")),
                "Open it. Send it.",
            ),
            (None, "Open it."),
        ] {
            let (client, mut server) = pair(&rt);
            let mut stream = Box::new(Turn::new(&rt, client, true));
            rt.block_on(server.send(event(&turn(0, "EndOfTurn", "timeout", "Open it."))))
                .unwrap();
            stream.feed(&[0.; CHUNK / 2]).unwrap();
            assert!(stream.ended().is_none());
            let peer = rt.spawn(async move {
                while server.next().await.unwrap().unwrap() != event(r#"{"type":"ForceEndTurn"}"#) {
                }
                let reply = next.unwrap_or_else(|| NO_TURN.to_owned());
                server.send(event(&reply)).await.unwrap();
                server
            });
            assert_eq!(stream.finish().unwrap(), want);
            rt.block_on(peer).unwrap();
        }
    }

    #[test]
    fn live_words_arrive_over_a_real_socket_before_release() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (sent, ready) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let rt = Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let stream = listener.accept().unwrap().0;
                stream.set_nonblocking(true).unwrap();
                let stream = tokio::net::TcpStream::from_std(stream).unwrap();
                let mut socket = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
                socket.next().await.unwrap().unwrap();
                socket.send(event(r#"{"type":"TurnInfo","turn_index":0,"event":"Update","transcript":"open"}"#)).await.unwrap();
                sent.send(()).unwrap();
                while let Some(Ok(_)) = socket.next().await {}
            });
        });
        let rt = Builder::new_current_thread().enable_all().build().unwrap();
        let socket = rt.block_on(async {
            let stream = tokio::net::TcpStream::connect(address).await.unwrap();
            WebSocketStream::from_raw_socket(stream, Role::Client, None).await
        });
        let mut turn = Turn::new(&rt, socket, true);
        turn.feed(&[0.; CHUNK / 2]).unwrap();
        ready.recv().unwrap();
        turn.feed(&[0.; CHUNK / 2]).unwrap();
        assert_eq!(turn.update().unwrap(), "open");
        drop(turn);
        server.join().unwrap();
    }

    #[test]
    fn websocket_streams_linear16_then_waits_for_release_and_a_complete_turn() {
        let rt = Builder::new_current_thread().enable_all().build().unwrap();
        let (client, server) = tokio::io::duplex(32 * 1024);
        let socket = rt.block_on(WebSocketStream::from_raw_socket(client, Role::Client, None));
        let peer = rt.spawn(async move {
            let mut socket = WebSocketStream::from_raw_socket(server, Role::Server, None).await;
            let first = socket.next().await.unwrap().unwrap().into_data();
            assert_eq!(first.len(), CHUNK);
            assert_eq!(&first[..8], &[0, 128, 0, 0, 0, 64, 255, 127]);
            socket.send(event(r#"{"type":"TurnInfo","turn_index":0,"event":"Update","transcript":"open"}"#)).await.unwrap();
            let last = socket.next().await.unwrap().unwrap().into_data();
            assert_eq!(last.len(), CHUNK);
            assert_eq!(&last[..4], &[0, 32, 0, 0]);
            let pad = socket.next().await.unwrap().unwrap().into_data();
            assert_eq!(pad.as_ref(), &[0u8; CHUNK]);
            assert_eq!(socket.next().await.unwrap().unwrap(), event(r#"{"type":"ForceEndTurn"}"#));
            socket.send(event(r#"{"type":"TurnInfo","turn_index":0,"event":"EndOfTurn","trigger":"manual","transcript":"Open Café."}"#)).await.unwrap();
            assert!(matches!(socket.next().await, Some(Ok(Message::Close(_)))));
        });
        let mut turn = Box::new(Turn::new(&rt, socket, true));
        turn.feed(&[-1., 0., 0.5, 1.]).unwrap();
        turn.feed(&[0.; CHUNK / 2 - 4]).unwrap();
        rt.block_on(tokio::task::yield_now());
        turn.feed(&[0.25]).unwrap();
        assert_eq!(turn.finish().unwrap(), "Open Café.");
        rt.block_on(peer).unwrap();
    }
}
