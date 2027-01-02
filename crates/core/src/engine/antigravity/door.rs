//! Our tools for the program, as an MCP server on this computer (the "streamable HTTP" transport,
//! answering every request at once). Only the program knows its secret, so nothing else here can act
//! through it. A server it starts itself would be one more process that has to find its way back.
use super::SERVER;
use crate::engine::ToolSpec;
use serde_json::{Value, json};
use std::{
    hash::{BuildHasher, RandomState},
    io,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;
/// A request is written at once; how long its parts may take to come.
const ARRIVES: Duration = Duration::from_secs(10);

/// A tool call of the model's, which waits for its answer.
pub(super) struct Call {
    pub name: String,
    pub args: Value,
    pub(super) answer: oneshot::Sender<Value>,
}

impl Call {
    pub fn answer(self, result: Value) {
        // The program may have given the call up.
        let _ = self.answer.send(result);
    }
}

pub(super) struct Door {
    url: String,
    secret: String,
    serving: JoinHandle<()>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// 128 bits nobody can guess: the standard library seeds its hasher's key from the system's random
/// numbers.
fn secret() -> String {
    let keyed = RandomState::new();
    format!("{:016x}{:016x}", keyed.hash_one(1), keyed.hash_one(2))
}

impl Door {
    pub async fn open(tools: &[ToolSpec]) -> io::Result<(Self, mpsc::Receiver<Call>)> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/mcp", listener.local_addr()?);
        let secret = secret();
        let tools: Vec<_> = (tools.iter())
            .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema}))
            .collect();
        let (calls, taken) = mpsc::channel(8);
        let shared = Arc::new((
            format!("authorization: bearer {secret}"),
            json!({"tools": tools}),
            calls,
        ));
        let serving = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let shared = shared.clone();
                        tokio::spawn(async move {
                            let (secret, tools, calls) = &*shared;
                            let _ = serve(stream, secret, tools, calls).await;
                        });
                    }
                    // Out of file handles, for example: no reason to spin.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        });
        let door = Self {
            url,
            secret,
            serving,
        };
        Ok((door, taken))
    }

    /// How the program is told of it.
    pub fn server(&self) -> Value {
        let secret = format!("Bearer {}", self.secret);
        json!({"type": "http", "name": SERVER, "url": self.url,
            "headers": [{"name": "Authorization", "value": secret}]})
    }
}

/// The body of a POST that knows the secret, or the status that refuses it.
async fn request(stream: &mut TcpStream, secret: &str) -> io::Result<Result<Value, &'static str>> {
    let mut got = Vec::new();
    let end = loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if got.len() > MAX_HEAD {
            return Ok(Err("431 Request Header Fields Too Large"));
        }
        if stream.read_buf(&mut got).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    };
    let head = String::from_utf8_lossy(&got[..end]).to_ascii_lowercase();
    if !head.lines().any(|line| line.trim_end() == secret) {
        return Ok(Err("401 Unauthorized"));
    }
    // It may ask for a stream of messages from us, which we do not have.
    if !head.starts_with("post ") {
        return Ok(Err("405 Method Not Allowed"));
    }
    let length = (head.lines())
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|length| length.trim().parse::<usize>().ok());
    let Some(length) = length else {
        return Ok(Err("411 Length Required"));
    };
    if length > MAX_BODY {
        return Ok(Err("413 Content Too Large"));
    }
    let mut body = got.split_off(end + 4);
    while body.len() < length {
        if stream.read_buf(&mut body).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    Ok(serde_json::from_slice(&body[..length]).map_err(|_| "400 Bad Request"))
}

async fn serve(
    mut stream: TcpStream,
    secret: &str,
    tools: &Value,
    calls: &mpsc::Sender<Call>,
) -> io::Result<()> {
    let (status, body) = match timeout(ARRIVES, request(&mut stream, secret)).await?? {
        Err(status) => (status, String::new()),
        // A notification wants no answer.
        Ok(rpc) if rpc["id"].is_null() => ("202 Accepted", String::new()),
        Ok(mut rpc) => {
            let mut reply = json!({"jsonrpc": "2.0", "id": rpc["id"]});
            match rpc["method"].as_str() {
                Some("initialize") => {
                    reply["result"] = json!({
                        "protocolVersion": rpc["params"]["protocolVersion"],
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")},
                    });
                }
                Some("tools/list") => reply["result"] = tools.clone(),
                Some("ping") => reply["result"] = json!({}),
                Some("tools/call") => {
                    let (answer, answered) = oneshot::channel();
                    let params = &mut rpc["params"];
                    let call = Call {
                        name: params["name"].as_str().unwrap_or_default().to_owned(),
                        args: params["arguments"].take(),
                        answer,
                    };
                    let _ = calls.send(call).await;
                    match answered.await {
                        Ok(result) => reply["result"] = result,
                        Err(_) => {
                            reply["error"] =
                                json!({"code": -32603, "message": "The task has ended."});
                        }
                    }
                }
                // A newer client may first ask what else we speak; this makes it fall back.
                _ => reply["error"] = json!({"code": -32601, "message": "Method not found"}),
            }
            ("200 OK", reply.to_string())
        }
    };
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests;
