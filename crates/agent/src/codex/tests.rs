use super::*;
use crate::{
    fake::{Fake, Shared, tools},
    spend::Meter,
};
use highdive_core::action::{Button, InputEvent, Text};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex},
    task::JoinHandle,
};

/// What the fake app-server saw the client do.
#[derive(Default)]
struct Seen {
    dynamic_tools: Vec<String>,
    turn_input: Value,
    /// The result of each tool call, in order.
    responses: Vec<Value>,
}

/// A scripted app-server: it answers the handshake, then calls the given tools one at a time,
/// waiting for each answer like Codex does, and ends the turn with a message.
fn serve(
    rx: DuplexStream,
    mut tx: DuplexStream,
    calls: Vec<(&'static str, Value)>,
) -> JoinHandle<Seen> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(rx).lines();
        let mut seen = Seen::default();
        let mut send = async |msg: Value| {
            tx.write_all(format!("{msg}\n").as_bytes()).await.unwrap();
        };
        while let Some(line) = lines.next_line().await.unwrap() {
            let msg: Value = serde_json::from_str(&line).unwrap();
            let (Some(method), id) = (msg["method"].as_str(), msg["id"].clone()) else {
                continue;
            };
            let result = match method {
                "initialize" => json!({"userAgent": "fake"}),
                "account/read" => {
                    json!({"account": {"type": "chatgpt", "email": null, "planType": "plus"}, "requiresOpenaiAuth": true})
                }
                "model/list" => {
                    json!({"data": [{"id": "gpt-vision", "isDefault": true, "hidden": false, "inputModalities": ["text", "image"]}]})
                }
                "thread/start" => {
                    seen.dynamic_tools = msg["params"]["dynamicTools"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|t| t["name"].as_str().unwrap().to_owned())
                        .collect();
                    json!({"thread": {"id": "th1"}})
                }
                "turn/start" => {
                    seen.turn_input = msg["params"]["input"].clone();
                    json!({"turn": {"id": "t1", "items": [], "status": "inProgress"}})
                }
                _ => continue,
            };
            send(json!({"id": id, "result": result})).await;
            if method != "turn/start" {
                continue;
            }
            for (n, (tool, args)) in calls.iter().enumerate() {
                let call_id = format!("c{n}");
                send(json!({"id": call_id, "method": "item/tool/call", "params": {"threadId": "th1", "turnId": "t1", "callId": format!("k{n}"), "tool": tool, "arguments": args}})).await;
                let answer = loop {
                    let line = lines.next_line().await.unwrap().unwrap();
                    let answer: Value = serde_json::from_str(&line).unwrap();
                    if answer["id"] == call_id {
                        break answer;
                    }
                };
                seen.responses.push(answer["result"].clone());
            }
            let item = json!({"type": "agentMessage", "id": "m", "text": "ok"});
            send(json!({"method": "item/completed", "params": {"threadId": "th1", "turnId": "t1", "item": item}})).await;
            send(json!({"method": "turn/completed", "params": {"threadId": "th1", "turn": {"id": "t1", "items": [], "status": "completed"}}})).await;
            return seen;
        }
        seen
    })
}

struct Run {
    outcome: Outcome,
    seen: Seen,
    desktop: Shared,
    spend: Spend,
}

async fn run(calls: Vec<(&'static str, Value)>, rounds: usize, setup: impl FnOnce(&Shared)) -> Run {
    let (client_tx, server_rx) = duplex(1 << 23);
    let (server_tx, client_rx) = duplex(1 << 23);
    let server = serve(server_rx, server_tx, calls);
    let (tools, desktop): (Tools<Fake>, Shared) = tools(true);
    setup(&desktop);
    let mut host = Host::new(tools).rounds(rounds);
    let spend = Spend::new(Meter::open(None, 0, 0).unwrap());
    let mut codex = Codex::attach(client_rx, client_tx, &tool_specs(), INSTRUCTIONS)
        .await
        .unwrap();
    let outcome = ask(&mut codex, &mut host, "open the settings", Some(&spend))
        .await
        .unwrap();
    Run {
        outcome,
        seen: server.await.unwrap(),
        desktop,
        spend,
    }
}

fn events(s: &Shared) -> Vec<InputEvent> {
    std::mem::take(&mut *s.events.lock().unwrap())
}

fn has_image(result: &Value) -> bool {
    result["contentItems"].as_array().unwrap().iter().any(|i| {
        i["type"] == "inputImage"
            && i["imageUrl"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
    })
}

#[tokio::test(flavor = "current_thread")]
async fn a_request_runs_through_codex_the_registry_the_executor_and_the_desktop_to_done() {
    let at = json!({"x": 100, "y": 60});
    let r = run(
        vec![
            ("screenshot", json!({})),
            ("click", json!({"at": at, "element": "e1"})),
            ("click", json!({"at": at})),
            ("type_text", json!({"text": "hi"})),
            ("done", json!({"summary": "opened it", "success": true})),
        ],
        40,
        |s| *s.field.lock().unwrap() = Some(String::new()),
    )
    .await;
    assert_eq!(
        r.outcome,
        Outcome::Done {
            summary: "opened it".into(),
            success: true
        }
    );
    // The model's calls reached the fake desktop through the executor, in order.
    assert_eq!(
        events(&r.desktop),
        [
            InputEvent::Move { x: 150., y: 80. },
            InputEvent::Click(Button::Left),
            InputEvent::Text(Text {
                text: "hi".into(),
                sensitive: false
            }),
        ]
    );
    let ok: Vec<bool> = r
        .seen
        .responses
        .iter()
        .map(|x| x["success"] == true)
        .collect();
    assert_eq!(ok, [true, false, true, true, true]);
    let bad = r.seen.responses[1]["contentItems"][0]["text"]
        .as_str()
        .unwrap();
    assert!(bad.contains("give either at or element"), "{bad}");
    // Every call but done ends with a fresh frame, as PNG.
    assert!(r.seen.responses[..4].iter().all(has_image));
    assert!(!has_image(&r.seen.responses[4]));
    // Codex was offered exactly the catalogue, the first frame went with the request, and the
    // plan turn was counted without money.
    let names: Vec<_> = catalogue().iter().map(|t| t.name.to_owned()).collect();
    assert_eq!(r.seen.dynamic_tools, names);
    assert_eq!(r.seen.turn_input[0]["type"], "image");
    assert_eq!(r.seen.turn_input[1]["text"], "open the settings");
    let day = r.spend.today();
    assert_eq!((day.plan_turns, day.nano_usd), (1, 0));
}

#[tokio::test(flavor = "current_thread")]
async fn the_step_limit_pauses_the_task() {
    let at = json!({"at": {"x": 100, "y": 60}});
    let r = run(vec![("move", at.clone()); 3], 2, |_| ()).await;
    assert_eq!(
        r.outcome,
        Outcome::Paused("Paused after 2 steps. Say continue.".into())
    );
    assert_eq!(events(&r.desktop).len(), 2, "the third call never ran");
    assert_eq!(r.seen.responses[2]["success"], false);
}

#[tokio::test(flavor = "current_thread")]
async fn lost_characters_and_shell_calls_never_come_back_as_success() {
    let r = run(
        vec![
            ("type_text", json!({"text": "hello world"})),
            ("shell", json!({"command": "rm -rf ~"})),
        ],
        40,
        |s| {
            *s.field.lock().unwrap() = Some(String::new());
            *s.lose.lock().unwrap() = vec![1, 3];
        },
    )
    .await;
    let typed = r.seen.responses[0]["contentItems"][0]["text"]
        .as_str()
        .unwrap();
    assert_eq!(r.seen.responses[0]["success"], false);
    assert!(
        typed.contains("did not arrive intact") && typed.contains("hlo world"),
        "{typed}"
    );
    assert_eq!(r.seen.responses[1]["success"], false);
    // No done, so nothing claims success.
    assert_eq!(r.outcome, Outcome::Said("ok".into()));
    assert_eq!(
        events(&r.desktop).len(),
        1,
        "only the typing reached the desktop"
    );
}
