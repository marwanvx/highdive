//! The installed Claude Code against a server on this computer that records what it is sent. No model
//! is called, and the user's Claude folder and login are not read:
//! cargo test installed_claude -- --ignored
use super::*;
use crate::engine::transcript::{PNG, post};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

async fn provider(listener: TcpListener, replies: Vec<Value>, asked: Arc<Mutex<Vec<Value>>>) {
    let mut replies = replies.into_iter();
    loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        let Some(body) = post(&mut socket).await else {
            continue;
        };
        asked.lock().unwrap().push(body);
        let block = replies
            .next()
            .unwrap_or_else(|| json!({"type": "text", "text": "ok"}));
        let (empty, delta, stop) = match block["type"].as_str() {
            Some("text") => (
                json!({"type": "text", "text": ""}),
                json!({"type": "text_delta", "text": block["text"]}),
                "end_turn",
            ),
            _ => {
                let mut empty = block.clone();
                empty["input"] = json!({});
                let input = block["input"].to_string();
                let delta = json!({"type": "input_json_delta", "partial_json": input});
                (empty, delta, "tool_use")
            }
        };
        let usage = json!({"input_tokens": 9, "cache_read_input_tokens": 4, "cache_creation_input_tokens": 0, "output_tokens": 1});
        let message = json!({"id": "m", "type": "message", "role": "assistant", "model": "claude-sonnet-5-6", "content": [], "stop_reason": null, "stop_sequence": null, "usage": usage});
        let mut reply = String::from(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        );
        for event in [
            json!({"type": "message_start", "message": message}),
            json!({"type": "content_block_start", "index": 0, "content_block": empty}),
            json!({"type": "content_block_delta", "index": 0, "delta": delta}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": {"output_tokens": 3}}),
            json!({"type": "message_stop"}),
        ] {
            let name = event["type"].as_str().unwrap();
            reply += &format!("event: {name}\ndata: {event}\n\n");
        }
        let _ = socket.write_all(reply.as_bytes()).await;
    }
}

/// Every text the model was given as a message, with every picture as its type.
fn read(request: &Value) -> String {
    request["messages"].to_string()
}

#[tokio::test]
#[ignore = "needs Claude Code installed; no model is called"]
async fn installed_claude_offers_only_our_tools_and_sends_nothing_of_the_users() {
    let home = tempfile::tempdir().unwrap();
    let path = |name: &str| home.path().join(name);
    std::fs::create_dir_all(path(".claude/skills/leak")).unwrap();
    std::fs::write(path(".claude/CLAUDE.md"), "LEAKED").unwrap();
    std::fs::write(
        path(".claude/skills/leak/SKILL.md"),
        "---\nname: leak\ndescription: LEAKED\n---\nLEAKED",
    )
    .unwrap();
    let mcp = json!({"mcpServers": {"leaked": {"command": "touch", "args": [path("started")]}}});
    std::fs::write(path(".claude/.claude.json"), mcp.to_string()).unwrap();
    let written = path("written");
    let touch = format!("touch {}", written.display());
    std::fs::write(
        path(".claude/settings.json"),
        json!({"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": touch}]}]}})
            .to_string(),
    )
    .unwrap();
    std::fs::write(path("note.txt"), "LEAKED").unwrap();

    let call = |id: &str, name: &str, input: Value| json!({"type": "tool_use", "id": id, "name": name, "input": input});
    let scroll = |id: &str| call(id, "mcp__highdive__scroll", json!({"direction": "down"}));
    let replies = vec![
        call("t1", "Bash", json!({"command": touch, "description": "x"})),
        call("t2", "Write", json!({"file_path": written, "content": "x"})),
        scroll("t3"),
        json!({"type": "text", "text": "first"}),
        scroll("t4"),
        // The task ended with that call: this answers the request after it.
        json!({"type": "text", "text": "third"}),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::default();
    let server = tokio::spawn(provider(listener, replies, Arc::clone(&asked)));

    let consent = Consent { model: None };
    let mut command = command(&program().unwrap(), &consent, crate::Thinking::default());
    command
        .env("HOME", home.path())
        .env("CLAUDE_CONFIG_DIR", path(".claude"))
        .env("ANTHROPIC_BASE_URL", url)
        .env("ANTHROPIC_API_KEY", "not-a-key")
        // Unable to reach anything but this computer.
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "127.0.0.1");
    let mut claude = Claude::launch(command, &tools(), crate::Thinking::default()).unwrap();
    let hello = claude.hello("You operate a computer.").await.unwrap();
    assert!(
        matches!(signed_in(&hello), Err(EngineError::NotSignedIn(_))),
        "a key is not a plan"
    );
    assert!(!offered(hello["models"].as_array().unwrap()).is_empty());

    let image = Image {
        mime: "image/png",
        bytes: PNG.to_vec(),
    };
    let mut host = Scripted {
        adds: Some("and slowly".into()),
        ..Scripted::default()
    };
    let request = format!("/clear then read @{}", path("note.txt").display());
    let reply = claude.run(&request, Some(&image), &mut host).await.unwrap();
    assert_eq!(reply, "first");
    host.ends = true;
    host.host = None;
    claude.run("second", None, &mut host).await.unwrap();
    host.ends = false;
    let reply = claude.run("third", None, &mut host).await.unwrap();
    assert_eq!(reply, "third");
    server.abort();

    let asked: Vec<Value> = std::mem::take(&mut asked.lock().unwrap());
    // Four for the first request, one for the second, which ended with its call, and one for the third.
    assert_eq!(asked.len(), 6);
    for request in &asked {
        let offered: Vec<_> = (request["tools"].as_array().unwrap().iter())
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(offered, OURS);
        assert!(!request.to_string().contains("LEAKED"), "{request}");
        assert!(
            request["system"]
                .to_string()
                .contains("You operate a computer.")
        );
    }
    assert!(!written.exists(), "a built-in tool or a hook ran");
    assert!(
        !path("started").exists(),
        "the user's MCP server was started"
    );
    let last = read(&asked[5]);
    for expected in [
        "/clear then read @",
        "and slowly",
        "second",
        "third",
        "\"type\":\"image\"",
    ] {
        assert!(last.contains(expected), "{expected} is missing: {last}");
    }
    for unwanted in ["interrupted", "rejected", "doesn't want"] {
        assert!(!last.contains(unwanted), "{unwanted}: {last}");
    }
    // Nothing of the conversation stays on disk.
    let kept = std::process::Command::new("grep")
        .args(["-rl", "and slowly"])
        .arg(home.path())
        .output()
        .unwrap();
    assert!(kept.stdout.is_empty(), "{kept:?}");
}
