//! Model-free reference path through the real agent loop. The engine is scripted,
//! not an evaluation of which action any particular live model would choose.
use super::*;
use highdive_core::action::{Control, Element, Open};
use highdive_desktop::open_windows::Window;
use serde_json::json;

const NOTE: &str = "Shopping list\nCafé, eggs & milk.";
const EDITOR: &str = "org.gnome.TextEditor";

struct NotePlan;

impl Engine for NotePlan {
    async fn turn(&mut self, _: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        let next = match input {
            Input::Request(_) => call(1, "switch_window", "{}"),
            Input::Results(results) => {
                let [r] = results.as_slice() else {
                    panic!("expected exactly one result per round");
                };
                // As a model would: an app that did not take focus is not typed into.
                // A focus that names no window only lists them.
                if !r.ok && r.id != "c1" || r.text.contains("has not taken focus") {
                    return Ok(vec![call(
                        0,
                        "ask_user",
                        r#"{"question":"I cannot continue safely."}"#,
                    )]);
                }
                match r.id.as_str() {
                    "c1" => {
                        assert!(r.text.lines().any(|line| line.contains("app=\"browser\"")));
                        assert!(!r.text.contains(&format!("app={EDITOR:?}")));
                        call(2, "open_app", r#"{"name":"Text Editor"}"#)
                    }
                    "c2" => call(3, "type_text", &json!({"text":NOTE}).to_string()),
                    "c3" => call(4, "read_text", r#"{"region":{"x":2,"y":2,"w":8,"h":8}}"#),
                    "c4" => {
                        let value: String = serde_json::from_str(
                            r.text
                                .strip_prefix("text: ")
                                .expect("actual text from read_text"),
                        )
                        .expect("fixture text");
                        let second_line = value.lines().nth(1).expect("editor contains two lines");
                        call(
                            5,
                            "done",
                            &json!({"summary":second_line,"success":true}).to_string(),
                        )
                    }
                    other => panic!("unexpected call id {other}"),
                }
            }
        };
        Ok(vec![next])
    }
}

#[tokio::test(start_paused = true)]
async fn launch_closed_editor_write_and_read_second_line_without_manual_setup() {
    // Same request and engine for each case. The editor appears ONLY after a real
    // Open dispatch in the fake; only the browser owns focus at the start.
    for (installed, accepts_focus) in [(true, true), (false, true), (true, false)] {
        let (mut tools, s) = tools(false);
        s.windows.lock().unwrap().push(Window {
            id: 1,
            app: "browser".into(),
            title: "".into(),
            package: String::new(),
        });
        *s.appears.lock().unwrap() = Some(Window {
            id: 2,
            app: EDITOR.into(),
            title: "Untitled".into(),
            package: String::new(),
        });
        *s.activation_does_not_focus.lock().unwrap() = !accepts_focus;
        if !installed {
            tools = tools.with_app_dirs(vec![]);
        }
        let fixture = s.clone();
        let tools = tools.with_observer(move |_, result| {
            let Some(r) = result else { return };
            let focused = || {
                fixture
                    .context
                    .lock()
                    .unwrap()
                    .window
                    .as_ref()
                    .map(|w| w.id)
            };
            if r.id == "c2" && focused() == Some(2) {
                // A fresh editor document starts empty; the browser has no text field.
                *fixture.field.lock().unwrap() = Some(String::new());
                fixture.context.lock().unwrap().element = Some(Element {
                    role: "document text".into(),
                    name: "Untitled".into(),
                    ..Default::default()
                });
            }
            if r.id == "c3" && r.ok {
                assert_eq!(
                    focused(),
                    Some(2),
                    "typing reached the editor, not the browser"
                );
                // The accessibility hit returns what the input adapter actually wrote,
                // never the string the test asked for.
                *fixture.under.lock().unwrap() = fixture.field.lock().unwrap().clone();
            }
        });
        let result = Agent::new(NotePlan, tools)
            .run(format!("Open Text Editor, create a blank note containing:\n{NOTE}\nThen read back the second line."))
            .await.unwrap();
        let opened = s.opened.lock().unwrap();
        if installed {
            assert!(
                matches!(opened.as_slice(), [Open::App { entry, .. }] if entry.ends_with("org.gnome.TextEditor.desktop"))
            );
        } else {
            assert!(opened.is_empty());
        }
        if installed && accepts_focus {
            assert_eq!(
                result,
                Outcome::Done {
                    summary: "Café, eggs & milk.".into(),
                    success: true
                }
            );
            assert_eq!(s.field.lock().unwrap().as_deref(), Some(NOTE));
            assert!(matches!(
                s.controls.lock().unwrap().as_slice(),
                [Control::Focus { id: 2, .. }]
            ));
            assert!(
                s.asked.lock().unwrap().is_some(),
                "read_text reached the adapter"
            );
        } else {
            assert!(matches!(result, Outcome::Asked(_)));
            assert!(
                s.events.lock().unwrap().is_empty(),
                "no typing into the browser"
            );
            assert!(s.field.lock().unwrap().is_none());
        }
        assert_eq!(*s.approvals.lock().unwrap(), 0);
    }
}
