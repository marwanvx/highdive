//! What the tests of both plan engines share: a recorded conversation and a tool host.
use super::{Image, ToolHost, ToolOutput};
use crate::action::{Action, Control, Effect, Executor, Target};
use serde_json::Value;
#[cfg(unix)]
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex},
    task::JoinHandle,
};

pub fn subset(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => w
            .iter()
            // A wanted null means the key must not be sent.
            .all(|(k, v)| g.get(k).map_or(v.is_null(), |x| subset(v, x))),
        (Value::Array(w), Value::Array(g)) => {
            w.len() == g.len() && w.iter().zip(g).all(|(a, b)| subset(a, b))
        }
        _ => want == got,
    }
}

/// Replays a recorded transcript: `in` lines must match what the client sends, in order,
/// `out` lines are what the program sends. The client sending anything else fails the test.
pub fn replay(transcript: String) -> (DuplexStream, DuplexStream, JoinHandle<()>) {
    let (client_tx, server_rx) = duplex(1 << 20);
    let (server_tx, client_rx) = duplex(1 << 20);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_rx).lines();
        let mut tx = server_tx;
        for (n, step) in transcript.lines().filter(|l| !l.is_empty()).enumerate() {
            let step: Value = serde_json::from_str(step).unwrap();
            if let Some(want) = step.get("in") {
                let got = lines
                    .next_line()
                    .await
                    .unwrap()
                    .unwrap_or_else(|| panic!("step {n}: client closed, wanted {want}"));
                let got: Value = serde_json::from_str(&got).unwrap();
                assert!(
                    subset(want, &got),
                    "step {n}: wanted {want}, client sent {got}"
                );
            } else {
                tx.write_all(format!("{}\n", step["out"]).as_bytes())
                    .await
                    .unwrap();
            }
        }
        assert_eq!(
            lines.next_line().await.unwrap(),
            None,
            "client sent a line after the transcript"
        );
    });
    (client_rx, client_tx, server)
}

/// Stands in for the registry: the one scroll the task allows passes, anything else is denied.
pub struct Host {
    pub executor: Executor,
    pub calls: Vec<String>,
    pub phases: Vec<crate::task::Phase>,
}

impl Host {
    pub fn new() -> Self {
        Self {
            executor: Executor::new(Target::Focused, Effect::Control(Control::VolumeDown)),
            calls: Vec::new(),
            phases: Vec::new(),
        }
    }
}

impl ToolHost for Host {
    fn progress(&mut self, phase: crate::task::Phase) {
        self.phases.push(phase);
    }
    async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
        self.calls.push(name.into());
        let control = if args["direction"] == "down" {
            Control::VolumeDown
        } else {
            Control::VolumeUp
        };
        let action = Action {
            target: Target::Focused,
            effect: Effect::Control(control),
        };
        match self.executor.execute(action, |_| ()) {
            Ok(()) => ToolOutput {
                ok: true,
                text: "scrolled".into(),
                image: Some(Image {
                    mime: "image/png",
                    bytes: b"png".to_vec(),
                }),
            },
            Err(_) => ToolOutput {
                ok: false,
                text: "blocked by action safety".into(),
                image: None,
            },
        }
    }
}

pub fn frame() -> Image {
    Image {
        mime: "image/png",
        bytes: b"png".to_vec(),
    }
}

/// A 1x1 picture that a program can decode.
#[cfg(unix)]
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\xdac\x64\xf8\xcf\x50\x0f\0\x03\x86\x01\x80\x5a\x34\x7d\x6b\0\0\0\0IEND\xaeB\x60\x82";

/// The JSON body of a POST; anything else is answered with "not found".
#[cfg(unix)]
pub async fn post(socket: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> Option<Value> {
    let mut got = Vec::new();
    loop {
        let mut chunk = [0; 4096];
        let n = socket.read(&mut chunk).await.unwrap();
        got.extend_from_slice(&chunk[..n]);
        let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
            assert!(n > 0, "request cut short");
            continue;
        };
        let head = String::from_utf8_lossy(&got[..end]).to_ascii_lowercase();
        if !head.starts_with("post") {
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
            return None;
        }
        let length: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map_or(0, |v| v.trim().parse().unwrap());
        if got.len() >= end + 4 + length {
            return Some(serde_json::from_slice(&got[end + 4..]).unwrap());
        }
    }
}
