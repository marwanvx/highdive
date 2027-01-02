//! Where a byte can leave the machine. Reflexes, local speech-to-text, input and capture must have no way
//! to reach the network at all, so the places that can are a short list, and each is inspected by
//! its own tests: model downloads (a GET of public files, nothing of the user's) plus opt-in Flux audio and the key-based
//! engines (the payload tests in `crates/agent/src/engine/keyed`). The Codex, Claude Code and Antigravity routes are child processes.
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Source that opens an internet connection or names an HTTP client.
const NETWORK: &[&str] = &[
    "tungstenite",
    "TcpStream",
    "TcpListener",
    "UdpSocket",
    "std::net",
    "ureq",
    "reqwest",
    "hyper::",
    "hyper =",
    "isahc",
    "attohttpc",
    "native_tls",
    "native-tls",
];

/// Paths (from the workspace root) that may.
const ALLOWED: &[&str] = &[
    "crates/voice/src/models.rs",
    "crates/voice/src/flux.rs",
    "crates/voice/Cargo.toml",
    "crates/agent/src/engine/keyed/http.rs",
    "crates/agent/Cargo.toml",
    // A live model, if picked: audio and, if chosen, masked screen pictures to Google or OpenAI
    // at fixed hosts, no redirects. Every field sent is checked against the makers' examples in
    // wire_tests.rs, which serves them on 127.0.0.1.
    "crates/voice/src/live/socket.rs",
    "crates/voice/src/live/wire_tests.rs",
    // The same conversation over WebRTC, for GPT-Live with the screen: UDP to the addresses in the
    // answer of OpenAI's fixed host. rtc_tests.rs serves it on 127.0.0.1.
    "crates/voice/src/live/rtc.rs",
    "crates/voice/src/live/rtc_tests.rs",
    // Listens on 127.0.0.1 for the user's own Antigravity, which has to know a secret. It opens no
    // connection itself.
    "crates/core/src/engine/antigravity/door.rs",
    "crates/core/src/engine/antigravity/door/tests.rs",
    // An ignored test: a stand-in model provider that listens on 127.0.0.1 only.
    "crates/core/src/engine/claude/tests/installed.rs",
    "crates/core/src/engine/codex/tests/installed.rs",
    // The same, ignored too: the scripted model of the whole-task test on Windows.
    "crates/cli/tests/windows_task.rs",
];

fn reaches_network(text: &str) -> Vec<&'static str> {
    NETWORK
        .iter()
        .copied()
        .filter(|n| text.contains(n))
        .collect()
}

fn files(dir: &Path, found: &mut Vec<PathBuf>) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "toml")
        ) {
            found.push(path);
        }
    }
}

#[test]
fn only_reviewed_network_paths_can_reach_the_internet() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = vec![];
    for krate in fs::read_dir(root.join("crates")).unwrap() {
        let krate = krate.unwrap().path();
        files(&krate.join("src"), &mut found);
        files(&krate.join("tests"), &mut found);
        found.push(krate.join("Cargo.toml"));
    }
    // A crate names what it inherits, so a renamed package would hide there.
    let shared = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(
        !shared.contains("package = "),
        "a renamed shared dependency"
    );
    let mut leaks = vec![];
    for path in found.iter().filter(|p| p.exists()) {
        let relative = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file lists the names it looks for.
        if relative == "crates/core/tests/egress.rs" || ALLOWED.contains(&relative.as_str()) {
            continue;
        }
        let hits = reaches_network(&fs::read_to_string(path).unwrap());
        if !hits.is_empty() {
            leaks.push(format!("{relative}: {hits:?}"));
        }
    }
    assert!(
        leaks.is_empty(),
        "network access outside the inspected files:\n{}",
        leaks.join("\n")
    );
}

#[test]
fn the_check_flags_a_connection_it_has_not_been_told_about() {
    assert!(reaches_network("tokio_tungstenite::connect_async").contains(&"tungstenite"));
    assert!(reaches_network("use std::net::TcpStream;").contains(&"TcpStream"));
    assert!(reaches_network("tokio::net::UnixStream::connect(path)").is_empty());
    assert!(reaches_network("ureq = \"3\"").contains(&"ureq"));
    assert!(reaches_network("let c = reqwest::Client::new();").contains(&"reqwest"));
}
