//! One authenticated stream per push-to-talk utterance. This runs on the decoder
//! thread, never the microphone callback or the agent's stop-watcher runtime.
use super::{Engine, Recognizer, Result, Utterance};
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

// Keep the server silence timeout beyond Highdive's 20 s maximum hold.
const URL: &str = concat!(
    "wss://api.deepgram.com/v2/listen?model=flux-general-en-v1.5",
    "&encoding=linear16&sample_rate=16000&eot_threshold=1.0&eot_timeout_ms=30000&mip_opt_out=true"
);
const CHUNK: usize = 16000 * 2 * 80 / 1000;
const WAIT: Duration = Duration::from_secs(5);
use super::SpeechError;
const FAILED: SpeechError = SpeechError::Network;

struct Flux {
    runtime: Runtime,
    key: Box<dyn Fn() -> Result<String> + Send>,
}

impl Recognizer {
    /// Resolve consent and the key afresh for each hold, before opening a socket.
    pub fn deepgram_flux(key: impl Fn() -> Result<String> + Send + 'static) -> Result<Self> {
        Ok(Self {
            engine: Box::new(Flux {
                runtime: Builder::new_current_thread().enable_all().build()?,
                key: Box::new(key),
            }),
            decode_cost: None,
            partial: None,
        })
    }
}

fn request(key: &str) -> Result<Request<()>> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(SpeechError::Key.into());
    }
    let mut request = URL.into_client_request()?;
    let mut token = HeaderValue::from_str(&format!("Token {key}"))?;
    token.set_sensitive(true);
    request.headers_mut().insert("Authorization", token);
    Ok(request)
}

impl Engine for Flux {
    fn requires_hold(&self) -> bool {
        true
    }

    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        let request = request(&(self.key)()?)?;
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
        Ok(Box::new(Turn::new(&self.runtime, socket)))
    }
}

struct Turn<'a, S> {
    runtime: &'a Runtime,
    socket: WebSocketStream<S>,
    pcm: Vec<u8>,
    partial: String,
}

// Never include remote error bodies, transcripts or handshake details in diagnostics.
fn receive(
    message: Option<tokio_tungstenite::tungstenite::Result<Message>>,
    partial: &mut String,
) -> Result<Option<String>> {
    let text = match message {
        Some(Ok(Message::Text(text))) => text,
        Some(Ok(Message::Ping(_) | Message::Pong(_))) => return Ok(None),
        _ => return Err(FAILED.into()),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| FAILED)?;
    match value["type"].as_str() {
        Some("Connected") => return Ok(None),
        // Noise passed the local gate, but Deepgram found no words in it.
        Some("Warning") if value["code"] == "FORCE_END_TURN_NO_ACTIVE_TURN" => {
            return Err(SpeechError::NoWords.into());
        }
        Some("TurnInfo") if value["turn_index"] == 0 => (),
        _ => return Err("Deepgram did not complete the turn".into()),
    }
    let transcript = value["transcript"].as_str().ok_or(FAILED)?.trim();
    match value["event"].as_str() {
        Some("StartOfTurn" | "Update") => {
            *partial = transcript.to_owned();
            Ok(None)
        }
        Some("EndOfTurn") if value["trigger"] == "manual" => {
            if transcript.is_empty() {
                return Err(SpeechError::NoWords.into());
            }
            Ok(Some(transcript.to_owned()))
        }
        _ => Err("unexpected Deepgram turn boundary".into()),
    }
}

impl<'a, S: AsyncRead + AsyncWrite + Unpin> Turn<'a, S> {
    fn new(runtime: &'a Runtime, socket: WebSocketStream<S>) -> Self {
        Self {
            runtime,
            socket,
            pcm: Vec::with_capacity(CHUNK),
            partial: String::new(),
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
                    if receive(message, &mut self.partial)?.is_some() {
                        return Err("Deepgram ended before release".into());
                    }
                }
                Ok(())
            })
            .await
            .map_err(|_| SpeechError::Timeout)?
        })
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Utterance for Turn<'_, S> {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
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
        Ok(std::mem::take(&mut self.partial))
    }

    fn finish(mut self: Box<Self>) -> Result<String> {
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
                loop {
                    if let Some(text) = receive(self.socket.next().await, &mut self.partial)? {
                        let _ = self.socket.close(None).await;
                        return Ok(text);
                    }
                }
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
        let req = request("dummy-credential").unwrap();
        assert_eq!(req.uri().host(), Some("api.deepgram.com"));
        assert_eq!(req.uri().scheme_str(), Some("wss"));
        assert_eq!(req.uri().path(), "/v2/listen");
        let query = req.uri().query().unwrap();
        assert!(query.contains("model=flux-general-en-v1.5"));
        assert!(query.contains("eot_threshold=1.0"));
        assert!(query.contains("eot_timeout_ms=30000"));
        assert!(query.split('&').any(|part| part == "mip_opt_out=true"));
        assert_eq!(req.headers()["authorization"], "Token dummy-credential");
        assert!(!format!("{req:?}").contains("dummy-credential"));
        assert!(request("invalid\r\nheader").is_err());
        assert!(request("").is_err());
    }

    #[test]
    fn replay_and_hands_free_never_open_a_cloud_stream() {
        let mut engine = Recognizer::deepgram_flux(|| panic!("unexpected key lookup")).unwrap();
        for (mode, held) in [
            (crate::Mode::Offline, true),
            (crate::Mode::Microphone(&mut |_| {}), false),
        ] {
            assert!(
                engine
                    .run(std::iter::empty(), mode, held, |_| Ok(()))
                    .is_err()
            );
        }
    }

    fn event(text: &str) -> Message {
        Message::Text(text.to_owned().into())
    }

    #[test]
    fn only_a_manual_final_is_accepted_and_errors_are_redacted() {
        for input in [
            r#"{"type":"Error","description":"private"}"#,
            r#"{"type":"Warning","code":"FORCE_END_TURN_NO_ACTIVE_TURN"}"#,
            r#"{"type":"TurnInfo","event":"EndOfTurn","turn_index":0,"trigger":"timeout","transcript":"private"}"#,
            r#"{"type":"TurnInfo","event":"EndOfTurn","turn_index":1,"trigger":"manual","transcript":"private"}"#,
            r#"{"type":"TurnInfo","event":"EndOfTurn","turn_index":0,"trigger":"manual","transcript":""}"#,
            "private",
        ] {
            let err = receive(Some(Ok(event(input))), &mut String::new()).unwrap_err();
            assert!(!err.to_string().contains("private"));
        }
        assert!(receive(None, &mut String::new()).is_err());
        for silent in [
            r#"{"type":"Warning","code":"FORCE_END_TURN_NO_ACTIVE_TURN"}"#,
            r#"{"type":"TurnInfo","event":"EndOfTurn","turn_index":0,"trigger":"manual","transcript":""}"#,
        ] {
            let err = receive(Some(Ok(event(silent))), &mut String::new()).unwrap_err();
            assert_eq!(err.downcast_ref(), Some(&SpeechError::NoWords));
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
        let mut turn = Turn::new(&rt, socket);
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
        let mut turn = Box::new(Turn::new(&rt, socket));
        turn.feed(&[-1., 0., 0.5, 1.]).unwrap();
        turn.feed(&[0.; CHUNK / 2 - 4]).unwrap();
        rt.block_on(tokio::task::yield_now());
        turn.feed(&[0.25]).unwrap();
        assert_eq!(turn.finish().unwrap(), "Open Café.");
        rt.block_on(peer).unwrap();
    }
}
