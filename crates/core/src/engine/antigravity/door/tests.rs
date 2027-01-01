use super::{super::result, *};

#[tokio::test]
async fn the_door_opens_only_with_its_secret_and_passes_calls_on() {
    let tools = [ToolSpec {
        name: "scroll".into(),
        description: "Scroll the focused window.".into(),
        input_schema: json!({"type": "object"}),
    }];
    let (door, mut calls) = Door::open(&tools).await.unwrap();
    let server = door.server();
    let secret = server["headers"][0]["value"].as_str().unwrap().to_owned();
    let address = (server["url"].as_str().unwrap())
        .trim_start_matches("http://")
        .trim_end_matches("/mcp")
        .to_owned();
    let send = async |head: &str, secret: &str, body: Value| {
        // A refused request is not read to its end, so these have none.
        let mut stream = TcpStream::connect(&address).await.unwrap();
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let length = body.len();
        // As Go writes it, and in two parts.
        let head = format!(
            "{head} /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: {secret}\r\nContent-Length: {length}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        tokio::task::yield_now().await;
        stream.write_all(body.as_bytes()).await.unwrap();
        let mut got = String::new();
        stream.read_to_string(&mut got).await.unwrap();
        let (head, body) = got.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().to_owned();
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    };
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    assert_eq!(send("POST", "Bearer guess", Value::Null).await.0, "401");
    assert_eq!(send("GET", &secret, Value::Null).await.0, "405");
    let (status, listed): (_, Value) = send("POST", &secret, list).await;
    assert_eq!(status, "200");
    assert_eq!(listed["result"]["tools"][0]["name"], "scroll");
    let (_, unknown) = send(
        "POST",
        &secret,
        json!({"id": 2, "method": "server/discover"}),
    )
    .await;
    assert_eq!(unknown["error"]["code"], -32601);
    let note = json!({"method": "notifications/initialized"});
    assert_eq!(send("POST", &secret, note).await.0, "202");

    let call = json!({"id": 3, "method": "tools/call", "params": {"name": "scroll", "arguments": {"direction": "héllo"}}});
    let ((_, got), ()) = tokio::join!(send("POST", &secret, call), async {
        let call = calls.recv().await.unwrap();
        assert_eq!(call.name, "scroll");
        assert_eq!(call.args["direction"], "héllo");
        call.answer(result("ok", true));
    });
    assert_eq!(got["result"]["content"][0]["text"], "ok");
    drop(door);
    tokio::task::yield_now().await;
    assert!(TcpStream::connect(&address).await.is_err());
}
