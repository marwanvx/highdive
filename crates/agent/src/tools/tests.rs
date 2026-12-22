use super::*;

const SAMPLES: [(&str, &str); 32] = [
    ("plan", r#"{"steps":["Find","Save"],"current":1}"#),
    ("note", r#"{"name":"price","value":"12","source":"page 1"}"#),
    ("screenshot", "{}"),
    ("zoom", r#"{"region":{"x":0,"y":0,"w":100,"h":50}}"#),
    ("elements", ""),
    ("move", r#"{"at":{"x":5,"y":6}}"#),
    ("click", r#"{"element":"3","button":"right"}"#),
    ("drag", r#"{"from":{"x":1,"y":2},"to":{"x":30,"y":40}}"#),
    ("type_text", r#"{"text":"hello","sensitive":false}"#),
    ("set_value", r#"{"element":"1","number":3}"#),
    ("press_keys", r#"{"keys":["ctrl","l"]}"#),
    ("scroll", r#"{"direction":"down","amount":3}"#),
    ("find_app", r#"{"name":"LibreOffice Writer"}"#),
    ("open_app", r#"{"name":"firefox"}"#),
    ("open_url", r#"{"url":"https://example.com"}"#),
    ("open_file", r#"{"path":"/tmp/a.txt"}"#),
    ("open_folder", r#"{"path":"/tmp"}"#),
    ("list_windows", "{}"),
    ("focus_window", r#"{"handle":"wh-0000000000000001"}"#),
    ("switch_window", r#"{"app":"firefox"}"#),
    ("clipboard_read", "{}"),
    ("clipboard_write", r#"{"text":"x"}"#),
    ("volume", r#"{"action":"set","level":30}"#),
    ("media", r#"{"action":"play_pause"}"#),
    ("wait_for_change", r#"{"timeout_ms":500}"#),
    ("read_text", r#"{"element":"1"}"#),
    (
        "annotate",
        r#"{"shape":"arrow","element":"2","text":"Click here","seconds":5}"#,
    ),
    (
        "set_subtitle_style",
        r#"{"color":"yellow","background":"black","size":32}"#,
    ),
    ("script", r#"{"code":"print(1)"}"#),
    (
        "act",
        r#"{"steps":[{"tool":"click","at":{"x":1,"y":2}},{"tool":"type_text","text":"hi"},{"tool":"press_keys","keys":["enter"]}]}"#,
    ),
    ("ask_user", r#"{"question":"Which one?"}"#),
    ("done", r#"{"summary":"opened","success":true}"#),
];

#[test]
fn every_catalogue_tool_has_a_closed_schema_and_a_valid_call() {
    let names: Vec<_> = catalogue().iter().map(|t| t.name).collect();
    assert_eq!(names, SAMPLES.map(|(n, _)| n));
    for t in catalogue() {
        assert_eq!(t.schema["type"], "object", "{}", t.name);
        assert_eq!(t.schema["additionalProperties"], false, "{}", t.name);
    }
    for (name, args) in SAMPLES {
        let call = parse(name, args).unwrap_or_else(|e| panic!("{name}: {e}"));
        let json = serde_json::to_value(format!("{call:?}")).unwrap();
        let debug = json.as_str().unwrap().to_lowercase().replace('_', "");
        assert!(
            debug.starts_with(&name.replace('_', "")),
            "{name} parsed as {debug}"
        );
    }
}

#[test]
fn no_tool_takes_a_command_line() {
    for t in catalogue() {
        let props = t.schema["properties"].as_object().unwrap();
        for banned in ["command", "cmd", "shell", "script", "argv", "exec"] {
            assert!(!props.contains_key(banned), "{} has {banned}", t.name);
        }
    }
}

#[test]
fn malformed_arguments_are_rejected() {
    let long = format!(
        r#"{{"shape":"text","at":{{"x":1,"y":1}},"text":"{}"}}"#,
        "x".repeat(81)
    );
    for (name, args) in [
        ("click", "{}"),
        ("click", r#"{"at":{"x":1,"y":1},"element":"e1"}"#),
        ("click", r#"{"at":{"x":-1,"y":1}}"#),
        ("click", r#"{"at":{"x":1,"y":1},"button":"middle"}"#),
        ("move", r#"{"at":{"x":1}}"#),
        ("scroll", r#"{"direction":"down","amount":0}"#),
        ("act", r#"{"steps":[]}"#),
        ("act", r#"{"steps":[{"keys":["a"]}]}"#),
        (
            "act",
            r#"{"steps":[{"tool":"done","summary":"x","success":true}]}"#,
        ),
        ("act", r#"{"steps":[{"tool":"ask_user","question":"x"}]}"#),
        ("act", r#"{"steps":[{"tool":"act","steps":[]}]}"#),
        (
            "act",
            r#"{"steps":[{"tool":"press_keys","keys":["a"]},{"tool":"click"}]}"#,
        ),
        ("scroll", r#"{"direction":"sideways"}"#),
        ("type_text", r#"{"text":""}"#),
        ("press_keys", r#"{"keys":[]}"#),
        ("volume", r#"{"action":"set"}"#),
        ("volume", r#"{"action":"up","level":5}"#),
        ("volume", r#"{"action":"set","level":101}"#),
        ("focus_window", r#"{"handle":"not-a-window-handle"}"#),
        ("zoom", r#"{"region":{"x":0,"y":0,"w":0,"h":10}}"#),
        ("read_text", "{}"),
        (
            "read_text",
            r#"{"element":"e1","region":{"x":0,"y":0,"w":1,"h":1}}"#,
        ),
        ("wait_for_change", r#"{"timeout_ms":0}"#),
        (
            "wait_for_change",
            r#"{"region":{"x":0,"y":0,"w":0,"h":1},"timeout_ms":5}"#,
        ),
        ("set_subtitle_style", "{}"),
        ("set_subtitle_style", r#"{"color":"magenta"}"#),
        ("set_subtitle_style", r##"{"color":"#ffff00"}"##),
        ("set_subtitle_style", r#"{"background":""}"#),
        ("set_subtitle_style", r#"{"size":13}"#),
        ("set_subtitle_style", r#"{"size":49}"#),
        ("set_subtitle_style", r#"{"size":"big"}"#),
        ("annotate", r#"{"shape":"circle"}"#),
        (
            "annotate",
            r#"{"shape":"circle","at":{"x":1,"y":1},"element":"1"}"#,
        ),
        ("annotate", r#"{"shape":"text","at":{"x":1,"y":1}}"#),
        (
            "annotate",
            r#"{"shape":"text","at":{"x":1,"y":1},"text":"  "}"#,
        ),
        (
            "annotate",
            r#"{"shape":"text","at":{"x":1,"y":1},"text":"a\nb"}"#,
        ),
        ("annotate", long.as_str()),
        ("annotate", r#"{"shape":"line","at":{"x":1,"y":1}}"#),
        (
            "annotate",
            r#"{"shape":"circle","at":{"x":1,"y":1},"seconds":0}"#,
        ),
        (
            "annotate",
            r#"{"shape":"circle","at":{"x":1,"y":1},"seconds":61}"#,
        ),
        ("done", r#"{"summary":"x"}"#),
        ("screenshot", r#"{"full":true}"#),
        ("open_url", "not json"),
    ] {
        assert!(
            matches!(parse(name, args), Err(Reject::BadArguments { .. })),
            "{name} {args}"
        );
    }
}

#[test]
fn forms_with_one_meaning_are_accepted() {
    for args in [
        r#"{"direction":"down","amount":500}"#,
        r#"{"direction":"Down","amount":3.0,"at":null,"element":""}"#,
        r#"{"direction":"down","amount":"3","x":10,"y":20}"#,
        r#"{"direction":"down","at":{"x":1,"y":2},"element":4}"#,
    ] {
        parse("scroll", args).unwrap_or_else(|e| panic!("{args}: {e}"));
    }
    // A flat step carries the unused fields of other tools as nulls.
    parse(
        "act",
        r#"{"steps":[{"tool":"press_keys","keys":["enter"],"at":null,"element":""}]}"#,
    )
    .unwrap();
}

#[test]
fn progress_is_bounded_plain_text_with_a_real_current_step() {
    for s in [
        r#"{"steps":[],"current":1}"#,
        r#"{"steps":["Find","Save"],"current":0}"#,
        r#"{"steps":["Find","Save"],"current":3}"#,
        r#"{"steps":["Find","  "],"current":2}"#,
        r#"{"steps":["Find","Save\nnow"],"current":2}"#,
        r#"{"steps":["Find","\u202eSave"],"current":2}"#,
    ] {
        assert!(parse("plan", s).is_err(), "{s}");
    }
    assert!(parse("plan", r#"{"steps":["Find","Save"],"current":2}"#).is_ok());
}

#[test]
fn catalogue_scheduling_is_explicit() {
    for (name, args) in SAMPLES {
        let policy = parse(name, args).unwrap().policy();
        assert_eq!(
            policy.counts(),
            !matches!(name, "plan" | "note" | "done" | "ask_user"),
            "{name}"
        );
        assert_eq!(
            policy.needs_frame(),
            !matches!(
                name,
                "plan"
                    | "note"
                    | "done"
                    | "ask_user"
                    // The batch always looks after a group; the tool itself is not an effect.
                    | "act"
                    | "script"
                    | "find_app"
                    | "read_text"
                    | "elements"
                    | "wait_for_change"
                    | "clipboard_read"
                    | "list_windows"
                    | "clipboard_write"
                    | "volume"
                    | "set_subtitle_style"
            ),
            "{name}"
        );
        assert_eq!(
            policy == Policy::Handoff,
            matches!(
                name,
                "focus_window"
                    | "switch_window"
                    | "open_app"
                    | "open_file"
                    | "open_folder"
                    | "open_url"
            ),
            "{name}"
        );
    }
    assert!(parse("switch_window", r#"{"app":"  "}"#).is_err());
}

#[test]
fn unfinished_work_is_incompatible_with_success() {
    for args in [
        r#"{"success":true,"summary":"Ready","remaining":"Check totals"}"#,
        r#"{"success":false,"summary":"Printed","remaining":" "}"#,
        r#"{"success":true,"summary":" "}"#,
    ] {
        assert!(parse("done", args).is_err());
    }
}
