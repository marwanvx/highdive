//! The one HTTPS transport (ureq with rustls, as the model downloads use) and the API key.
use super::Provider;
use serde_json::Value;
use std::{
    fmt,
    io::{self, BufRead, BufReader, Read},
    time::Duration,
};

/// An API key. It has no Display and its Debug prints nothing, so it cannot reach a log by accident.
#[derive(Clone)]
pub struct Key(String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Key {
    pub fn new(key: impl Into<String>) -> Option<Self> {
        Some(key.into().trim().to_owned())
            .filter(|k| !k.is_empty())
            .map(Self)
    }

    /// For a header value, or to hand to a child process that reads the provider's variable.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    pub(super) fn same_secret(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    /// The key the settings page saved in the Secret Service (attributes `application highdive`,
    /// `provider <engine>`), then the provider's usual environment variable. None when neither holds one.
    pub fn read(provider: Provider) -> Option<Self> {
        Self::read_with(provider, highdive_core::secret::find)
    }

    pub(super) fn read_with(
        provider: Provider,
        find: impl FnOnce(&str) -> io::Result<Option<String>> + Send,
    ) -> Option<Self> {
        // The lookup runs its own runtime, which must not start inside the daemon's.
        let stored = std::thread::scope(|s| s.spawn(|| find(provider.engine())).join().ok())
            .and_then(Result::ok)
            .flatten();
        Self::stored_or_env(provider, stored)
    }

    pub(crate) async fn read_async(provider: Provider) -> Option<Self> {
        let stored = highdive_core::secret::find_async(provider.engine()).await;
        Self::stored_or_env(provider, stored.ok().flatten())
    }

    fn stored_or_env(provider: Provider, stored: Option<String>) -> Option<Self> {
        stored
            .and_then(Self::new)
            .or_else(|| Self::new(std::env::var(provider.env_key()).ok()?))
    }
}

/// A POST with a JSON body. Debug shows the address only: headers carry the key.
pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request").field("url", &self.url).finish()
    }
}

pub trait Post: Send + Sync {
    /// Sends the request and calls `data` with the payload of each server-sent event as it
    /// arrives. A non-2xx answer is an error carrying the provider's message.
    fn post(
        &self,
        request: &Request,
        data: &mut dyn FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()>;

    /// Have a connection to this address open for the next request. Sends no key and no content.
    fn warm(&self, _origin: &str) {}
}

/// A provider that sends nothing at all for this long is not coming back.
pub(super) const NO_ANSWER: Duration = Duration::from_secs(90);

/// How long an online provider may take to begin its answer. Over a connection that silently died
/// nothing ever comes, and the next try takes seconds. A local model may still be reading the prompt.
const NO_START: Duration = Duration::from_secs(30);

/// The request got no answer because the connection failed or the provider is briefly down.
pub(super) const UNREACHABLE: io::ErrorKind = io::ErrorKind::NotConnected;

pub struct Ureq(ureq::Agent);

impl Ureq {
    pub fn new() -> Self {
        // ring avoids aws-lc's C++ build. An Err means a provider is already installed.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self(ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(15)))
                // A step can take longer than the default 15 s between two requests.
                .max_idle_age(Duration::from_secs(90))
                // Keepalives must not renew a stalled round indefinitely.
                .timeout_global(Some(highdive_core::budget::scaled(NO_ANSWER * 2)))
                .timeout_per_read(Some(highdive_core::budget::scaled(NO_ANSWER)))
                .http_status_as_error(false)
                // A redirect would carry the key and the screen to a server nobody chose.
                .max_redirects(0)
                .build(),
        ))
    }
}

impl Ureq {
    /// A GET answered with JSON, such as the provider's list of models.
    pub fn get_json(&self, url: &str, headers: &[(&'static str, String)]) -> io::Result<Value> {
        let mut builder = self.0.get(url);
        for (name, value) in headers {
            builder = builder.header(*name, value.as_str());
        }
        let mut response = builder.call().map_err(io::Error::other)?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(io::Error::other)?;
        if !(200..300).contains(&status) {
            return Err(redacted(answer(status, &body), headers));
        }
        serde_json::from_str(&body).map_err(io::Error::other)
    }
}

impl Default for Ureq {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn answer(status: u16, body: &str) -> io::Error {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            let e = v.get("error").unwrap_or(&v);
            e.get("message").and_then(Value::as_str).map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    let kind = match status {
        401 | 403 => io::ErrorKind::PermissionDenied,
        502 | 503 | 529 => UNREACHABLE,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, format!("the provider answered {status}: {message}"))
}

/// A server may quote the key back; it must not reach the screen or a log.
pub(super) fn redacted(error: io::Error, headers: &[(&'static str, String)]) -> io::Error {
    let mut message = error.to_string();
    let before = message.len();
    for (name, value) in headers {
        let secret = value.strip_prefix("Bearer ").unwrap_or(value);
        // Shorter strings are placeholders of local servers and would blank out ordinary words.
        if matches!(*name, "authorization" | "x-api-key" | "x-goog-api-key") && secret.len() >= 8 {
            message = message.replace(secret, "[key]");
        }
    }
    if message.len() == before {
        error
    } else {
        io::Error::new(error.kind(), message)
    }
}

impl Post for Ureq {
    fn warm(&self, origin: &str) {
        // HEAD, so no page is sent back. What the provider answers does not matter.
        let _ = self.0.head(origin).call();
    }

    fn post(
        &self,
        request: &Request,
        data: &mut dyn FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        let start = request
            .url
            .starts_with("https://")
            .then(|| highdive_core::budget::scaled(NO_START));
        let mut builder = self
            .0
            .post(&request.url)
            .config()
            .timeout_send_body(start)
            .timeout_recv_response(start)
            .build()
            .header("content-type", "application/json");
        for (name, value) in &request.headers {
            builder = builder.header(*name, value.as_str());
        }
        let mut response = builder
            .send(request.body.to_string())
            .map_err(|e| match e {
                ureq::Error::Timeout(_) => io::ErrorKind::TimedOut.into(),
                ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
                    io::Error::new(UNREACHABLE, e)
                }
                e => io::Error::other(e),
            })?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = response.body_mut().read_to_string().unwrap_or_default();
            return Err(redacted(answer(status, &body), &request.headers));
        }
        let mut body = BufReader::new(response.into_body().into_reader());
        for line in body.by_ref().lines() {
            // Cut off before the first event, the request is worth sending again.
            let line = line.map_err(|e| match e.kind() {
                io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset => {
                    io::Error::new(UNREACHABLE, e)
                }
                _ => e,
            })?;
            if let Some(payload) = line.strip_prefix("data:") {
                let payload = payload.trim();
                data(payload)?;
                // A finish_reason can precede a separate usage event. Only the
                // terminal sentinel ends the body early, never the first tool call.
                if payload == "[DONE]" {
                    // Only a body read to its end leaves the connection open for the next reply;
                    // a new one costs three or more round trips. The turn does not wait for it.
                    std::thread::spawn(move || io::copy(&mut body, &mut io::sink()));
                    break;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_request_uses_the_connection_opened_ahead() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            // Only one connection is ever accepted, so a second one would get no answer.
            let (mut stream, _) = listener.accept().unwrap();
            // A HEAD answer names the length of a body it does not send.
            for (method, status, body) in [("HEAD ", "404 Not Found", ""), ("GET ", "200 OK", "{}")]
            {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                assert!(head.starts_with(method.as_bytes()), "{method}");
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: 2\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        let http = Ureq::new();
        http.warm(&origin);
        assert_eq!(http.get_json(&origin, &[]).unwrap(), serde_json::json!({}));
        server.join().unwrap();
    }

    #[test]
    fn a_redirect_is_not_followed_so_the_key_stays_with_its_server() {
        use std::io::{Read, Write};
        let elsewhere = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        elsewhere.set_nonblocking(true).unwrap();
        let target = format!("http://{}/v1/models", elsewhere.local_addr().unwrap());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut seen = Vec::new();
                let mut byte = [0];
                while !seen.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    seen.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&seen).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .map_or(0, |n| n.trim().parse().unwrap());
                stream.read_exact(&mut vec![0; length]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 307 Temporary Redirect\r\nlocation: {target}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        let http = Ureq::new();
        let headers = vec![("x-api-key", "sk-test-key-123".to_owned())];
        let listed = http.get_json(&format!("{origin}/v1/models"), &headers);
        let request = Request {
            url: format!("{origin}/v1/messages"),
            headers,
            body: serde_json::json!({}),
        };
        let posted = http.post(&request, &mut |_| panic!("no events"));
        server.join().unwrap();
        for error in [listed.unwrap_err(), posted.unwrap_err()] {
            assert!(error.to_string().contains("307"), "{error}");
        }
        assert_eq!(
            elsewhere.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }
}
