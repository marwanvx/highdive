//! The installed Codex CLI against a model provider on this computer that records what it is
//! sent. No model is called and the user's Codex folder is not read:
//! cargo test installed_codex -- --ignored
use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

async fn provider(
    listener: TcpListener,
    mut replies: Vec<Value>,
    asked: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
) {
    replies.reverse();
    loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut got = Vec::new();
        let body = loop {
            let mut chunk = [0; 4096];
            let n = socket.read(&mut chunk).await.unwrap();
            got.extend_from_slice(&chunk[..n]);
            let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                assert!(n > 0, "request cut short");
                continue;
            };
            let head = String::from_utf8_lossy(&got[..end]).to_ascii_lowercase();
            if !head.starts_with("post") {
                break None;
            }
            let length: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .map_or(0, |v| v.trim().parse().unwrap());
            if got.len() >= end + 4 + length {
                break Some(got[end + 4..].to_vec());
            }
        };
        let Some(body) = body else {
            // Codex tries a WebSocket first and falls back to plain requests.
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
            continue;
        };
        asked
            .lock()
            .unwrap()
            .push(serde_json::from_slice(&body).unwrap());
        let item = replies.pop().unwrap_or_else(|| {
            json!({"type": "message", "role": "assistant", "id": "m", "content": [{"type": "output_text", "text": "ok"}]})
        });
        let usage = json!({"input_tokens": 9, "input_tokens_details": {"cached_tokens": 4}, "output_tokens": 3, "output_tokens_details": {"reasoning_tokens": 2}, "total_tokens": 12});
        let events = [
            json!({"type": "response.created", "response": {"id": "r"}}),
            json!({"type": "response.output_item.done", "item": item}),
            json!({"type": "response.completed", "response": {"id": "r", "usage": usage}}),
        ];
        let mut reply = String::from(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        );
        for event in events {
            reply += &format!("data: {event}\n\n");
        }
        let _ = socket.write_all(reply.as_bytes()).await;
    }
}

/// The shared host, with a picture Codex can decode: a 1x1 PNG.
struct Pictured(Host);

impl ToolHost for Pictured {
    async fn call(&mut self, name: &str, args: Value) -> super::super::super::ToolOutput {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\xdac\x64\xf8\xcf\x50\x0f\0\x03\x86\x01\x80\x5a\x34\x7d\x6b\0\0\0\0IEND\xaeB\x60\x82";
        let mut out = self.0.call(name, args).await;
        if let Some(image) = &mut out.image {
            image.bytes = PNG.to_vec();
        }
        out
    }

    fn progress(&mut self, phase: crate::task::Phase) {
        self.0.progress(phase);
    }
}

/// Every tool a request offers, however the CLI nests them.
fn offered(request: &Value) -> Vec<String> {
    fn names(tool: &Value, into: &mut Vec<String>) {
        match tool["tools"].as_array() {
            Some(inside) => inside.iter().for_each(|t| names(t, into)),
            None => into.push(
                tool["name"]
                    .as_str()
                    .or(tool["type"].as_str())
                    .unwrap_or_default()
                    .into(),
            ),
        }
    }
    let mut found = Vec::new();
    let added = request["input"].as_array().into_iter().flatten();
    let lists = added
        .filter(|i| i["type"] == "additional_tools")
        .chain([request]);
    for tool in lists.filter_map(|l| l["tools"].as_array()).flatten() {
        names(tool, &mut found);
    }
    found
}

#[tokio::test]
#[ignore = "needs the codex CLI installed; no model is called"]
async fn installed_codex_offers_only_our_tools_and_its_own_change_nothing() {
    let home = tempfile::tempdir().unwrap();
    let target = home.path().join("written-by-codex");
    let patch = format!(
        "*** Begin Patch\n*** Add File: {}\n+x\n*** End Patch\n",
        target.display()
    );
    let custom = |id: &str, name: &str, input: &str| json!({"type": "custom_tool_call", "id": id, "call_id": id, "name": name, "input": input});
    let function = |id: &str, name: &str, args: &str| json!({"type": "function_call", "id": id, "call_id": id, "name": name, "arguments": args});
    let mut spawn = function("c3", "spawn_agent", r#"{"task_name":"a","message":"hi"}"#);
    spawn["namespace"] = json!("collaboration");
    let script = format!("await tools.apply_patch({});", json!(patch));
    let touch = json!({"cmd": format!("touch {}", target.display())}).to_string();
    let calls = vec![
        custom("c1", "exec", &script),
        custom("c2", "apply_patch", &patch),
        spawn,
        function("c4", "read_mcp_resource", r#"{"server":"x","uri":"y"}"#),
        function("c5", "exec_command", &touch),
        function("c6", "scroll", r#"{"direction":"down"}"#),
    ];
    let user_home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let path = std::env::var_os("PATH");
    let real = launch::find_codex(None, path.as_deref(), user_home.as_deref()).unwrap();
    // With Codex's own model list too: another CLI version may not take ours.
    for plain in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let asked = std::sync::Arc::default();
        let server = tokio::spawn(provider(
            listener,
            calls.clone(),
            std::sync::Arc::clone(&asked),
        ));
        std::fs::write(
            home.path().join("config.toml"),
            format!("openai_base_url = {url:?}\n"),
        )
        .unwrap();
        // The real CLI in a throwaway folder, unable to reach anything but this computer.
        let wrapper = home.path().join("codex");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexport HOME='{home}' CODEX_HOME='{home}' HTTPS_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1\nPATH='{bin}':$PATH exec '{real}' \"$@\"\n",
                home = home.path().display(),
                bin = real.parent().unwrap().display(),
                real = real.display()
            ),
        )
        .unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&wrapper, mode).unwrap();
        let consent = Consent::granted(Some(wrapper), None);
        let mut codex = Codex::launch(&consent).await.unwrap();
        assert!(codex.catalog.is_some(), "this CLI lists its models");
        if !plain {
            codex.catalog = None;
        }
        let hello = json!({"clientInfo": {"name": "highdive", "title": "Highdive", "version": "0"}, "capabilities": {"experimentalApi": true}});
        codex.request("initialize", hello).await.unwrap();
        codex
            .send(json!({"method": "initialized", "params": {}}))
            .await
            .unwrap();
        let models = codex.request("model/list", json!({})).await.unwrap();
        let model = pick(models["data"].as_array().unwrap(), None)
            .unwrap()
            .to_owned();
        codex
            .start_thread(&model, &tools(), "You operate a computer.", json!({}))
            .await
            .unwrap();
        let mut host = Pictured(Host::new());
        let reply = codex.run("scroll down", None, &mut host).await.unwrap();
        assert_eq!(reply, "ok");
        server.abort();

        let asked: Vec<Value> = std::mem::take(&mut asked.lock().unwrap());
        assert!(
            !asked[0].to_string().contains("SKILL.md"),
            "the user's skills were listed"
        );
        let tools = offered(&asked[0]);
        println!("plain list {plain}, {model}: offered {tools:?}");
        if plain {
            assert_eq!(tools, ["scroll"]);
        }
        assert_eq!(
            host.0.calls,
            ["scroll"],
            "only our tool reaches the executor"
        );
        assert!(
            !target.exists(),
            "plain list {plain}: a built-in tool wrote"
        );
        // Every reply is counted, with the numbers the provider sent.
        let counted = |p: &crate::task::Phase| matches!(p, crate::task::Phase::Reply(r) if (r.input, r.cached, r.output, r.thinking) == (Some(9), Some(4), Some(3), Some(2)));
        assert_eq!(
            host.0.phases.iter().filter(|p| counted(p)).count(),
            asked.len()
        );
        // Each request starts with the whole of the one before, so the provider can cache it.
        for pair in asked.windows(2) {
            let [mut before, mut after] = [pair[0].clone(), pair[1].clone()];
            let [old, new] = [&mut before, &mut after].map(|r| r["input"].take());
            assert!(
                new.as_array().unwrap().starts_with(old.as_array().unwrap()),
                "an earlier item changed"
            );
            // Per-turn ids, not part of the prompt.
            for r in [&mut before, &mut after] {
                r.as_object_mut().unwrap().remove("client_metadata");
            }
            assert_eq!(before, after, "something other than the input changed");
        }
        let outputs: Vec<&Value> = asked.last().unwrap()["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["type"].as_str().is_some_and(|t| t.ends_with("_output")))
            .collect();
        assert_eq!(outputs.len(), calls.len(), "every call was answered");
        let ours = outputs.iter().find(|o| o["call_id"] == "c6").unwrap();
        assert!(
            ours["output"]
                .as_array()
                .is_some_and(|a| a.iter().any(|c| c["type"] == "input_image")),
            "the picture arrives as a picture: {ours}"
        );
    }
}
