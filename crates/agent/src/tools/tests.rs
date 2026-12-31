use super::*;

const SAMPLES: [(&str, &str); 31] = [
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
    ("scroll", r#"{"direction":"down","pages":1.5}"#),
    ("open_app", r#"{"name":"firefox"}"#),
    ("open_url", r#"{"url":"https://example.com"}"#),
    ("open_file", r#"{"path":"/tmp/a.txt"}"#),
    ("open_folder", r#"{"path":"/tmp"}"#),
    ("focus_window", r#"{"handle":"wh-0000000000000001"}"#),
    ("switch_window", r#"{"app":"firefox"}"#),
    ("clipboard_read", "{}"),
    ("clipboard_write", r#"{"text":"x"}"#),
    ("volume", r#"{"action":"set","level":30}"#),
    ("media", r#"{"action":"play_pause"}"#),
    ("wait_for_change", r#"{"timeout_ms":500}"#),
    ("check", r#"{"element":"Saved"}"#),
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
        "do",
        r#"{"steps":[{"op":"click","at":{"x":1,"y":2}},{"op":"type","text":"hi"},{"op":"key","keys":["enter"]}]}"#,
    ),
    ("ask_user", r#"{"question":"Which one?"}"#),
    ("done", r#"{"summary":"opened","success":true}"#),
];

#[test]
fn every_catalogue_tool_has_a_closed_schema_and_a_valid_call() {
    let names: Vec<_> = catalogue().iter().map(|t| t.name).collect();
    let offered = SAMPLES.iter().map(|(n, _)| *n);
    assert_eq!(
        names,
        offered
            .filter(|n| !STEP_ONLY.contains(n))
            .collect::<Vec<_>>()
    );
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
        ("click", r#"{"at":{"x":1,"y":1},"button":"fourth"}"#),
        ("move", r#"{"at":{"x":1}}"#),
        ("scroll", r#"{"direction":"down","pages":0}"#),
        ("do", r#"{"steps":[]}"#),
        ("do", r#"{"steps":[{"keys":["a"]}]}"#),
        (
            "do",
            r#"{"steps":[{"op":"done","summary":"x","success":true}]}"#,
        ),
        ("do", r#"{"steps":[{"op":"ask_user","question":"x"}]}"#),
        ("do", r#"{"steps":[{"op":"do","steps":[]}]}"#),
        (
            "do",
            r#"{"steps":[{"op":"key","keys":["a"]},{"op":"click"}]}"#,
        ),
        (
            "do",
            r#"{"steps":[{"op":"type","at":{"x":1,"y":1},"element":"1","text":"a"}]}"#,
        ),
        ("do", r#"{"steps":[{"op":"key","keys":"a","times":21}]}"#),
        (
            "do",
            r#"{"steps":[{"op":"key","keys":"a","times":20},{"op":"key","keys":"a","times":20},{"op":"key","keys":"a","times":20},{"op":"key","keys":"a"}]}"#,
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
        ("do", r#"{"steps":[{"op":"check"}]}"#),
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
            r#"{"shape":"circle","element":"1","to":{"x":1,"y":1}}"#,
        ),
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
fn a_length_limit_counts_characters_in_every_script() {
    let typed = |n| {
        let text = "字".repeat(n);
        parse("type_text", &format!(r#"{{"text":"{text}"}}"#)).is_ok()
    };
    assert!(typed(MAX_TEXT) && !typed(MAX_TEXT + 1));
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
        "do",
        r#"{"steps":[{"op":"key","keys":["enter"],"at":null,"element":""}]}"#,
    )
    .unwrap();
}

fn expanded(one: &str) -> Vec<(&'static str, Call)> {
    step(&serde_json::from_str(one).unwrap()).unwrap().1
}

#[test]
fn a_step_expands_into_ordinary_calls() {
    let calls = expanded(r#"{"op":"type","at":{"x":1,"y":2},"text":"hi","enter":true}"#);
    let want = [
        ("click", r#"{"at":{"x":1,"y":2}}"#),
        ("type_text", r#"{"text":"hi"}"#),
        ("press_keys", r#"{"keys":["enter"]}"#),
    ];
    assert_eq!(
        calls,
        want.map(|(name, args)| (name, parse(name, args).unwrap()))
    );
    assert_eq!(
        expanded(r#"{"op":"key","keys":"ctrl+s","times":3}"#).len(),
        3
    );
    for (target, tool) in [
        ("https://example.com", "open_url"),
        ("www.example.com", "open_url"),
        (if cfg!(windows) { r"C:\" } else { "/" }, "open_file"),
        ("/no/such/file.txt", "open_file"),
        ("browser", "open_app"),
        ("Text Editor", "open_app"),
    ] {
        let one = json!({"op": "open", "target": target}).to_string();
        assert_eq!(expanded(&one)[0].0, tool, "{target}");
    }
}

#[test]
fn sloppy_step_shapes_mean_what_they_say() {
    let want = parse("do", r#"{"steps":[{"op":"click","at":{"x":1,"y":2}}]}"#).unwrap();
    let Call::Do { steps, .. } = &want else {
        unreachable!()
    };
    let want = step(&steps[0]).unwrap();
    for args in [
        r#"{"op":"click","at":{"x":1,"y":2}}"#,
        r#"{"steps":{"op":"click","at":{"x":1,"y":2}}}"#,
        r#"{"steps":"[{\"op\":\"click\",\"at\":{\"x\":1,\"y\":2}}]"}"#,
        r#"{"steps":[{"op":"click","x":1,"y":2}]}"#,
    ] {
        let Ok(Call::Do { steps, .. }) = parse("do", args) else {
            panic!("{args}")
        };
        assert_eq!(step(&steps[0]).unwrap(), want, "{args}");
    }
    assert_eq!(
        expanded(r#"{"op":"click","element":4}"#),
        expanded(r#"{"op":"click","element":"4"}"#)
    );
    assert_eq!(
        expanded(r#"{"op":"drag","path":[{"x":1,"y":2},{"x":3,"y":4},{"x":5,"y":6}]}"#),
        expanded(r#"{"op":"drag","at":{"x":1,"y":2},"path":[{"x":3,"y":4}],"to":{"x":5,"y":6}}"#)
    );
    // A step that means one thing is not a reason to refuse all the others.
    assert_eq!(
        expanded(r#"{"op":"enter"}"#),
        expanded(r#"{"op":"key","keys":["enter"]}"#)
    );
    assert_eq!(
        expanded(r#"{"op":"click","number":4}"#),
        expanded(r#"{"op":"click","element":"4"}"#)
    );
    let many = vec![json!({"op":"key","keys":["a"]}); 70];
    assert!(parse("do", &json!({"steps": many}).to_string()).is_ok());
    for (value, field) in [
        (r#""20""#, r#""number":20"#),
        ("20", r#""number":20"#),
        (r#""Large""#, r#""item":"Large""#),
    ] {
        assert_eq!(
            expanded(&format!(
                r#"{{"op":"set","element":"Size","value":{value}}}"#
            )),
            expanded(&format!(r#"{{"op":"set","element":"Size",{field}}}"#))
        );
    }
    let long = format!(r#"{{"steps":["{}","b"],"current":1}}"#, "é".repeat(90));
    let Ok(Call::Plan { steps, .. }) = parse("plan", &long) else {
        panic!("a long milestone is cut")
    };
    assert_eq!(steps[0].chars().count(), 60);
    for (chord, keys) in [
        ("ctrl+s", r#"["ctrl","s"]"#),
        ("ctrl++", r#"["ctrl","+"]"#),
        ("+", r#"["+"]"#),
        ("Return", r#"["Return"]"#),
    ] {
        let one = json!({"op": "key", "keys": chord}).to_string();
        let list = format!(r#"{{"op":"key","keys":{keys}}}"#);
        assert_eq!(expanded(&one), expanded(&list), "{chord}");
    }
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
                    | "do"
                    | "script"
                    | "read_text"
                    | "elements"
                    | "wait_for_change"
                    | "check"
                    | "clipboard_read"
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

#[test]
fn every_position_of_a_call_is_taken_from_the_grid() {
    for (name, given, pixels) in [
        (
            "drag",
            r#"{"from":{"x":0,"y":100},"to":{"x":500,"y":1000},"path":[{"x":250,"y":200}]}"#,
            r#"{"from":{"x":0,"y":79.5},"to":{"x":799.5,"y":799},"path":[{"x":399.5,"y":159.5}]}"#,
        ),
        (
            "scroll",
            r#"{"direction":"down","at":{"x":500,"y":500}}"#,
            r#"{"direction":"down","at":{"x":799.5,"y":399.5}}"#,
        ),
        (
            "annotate",
            r#"{"shape":"circle","at":{"x":100,"y":100},"to":{"x":200,"y":200}}"#,
            r#"{"shape":"circle","at":{"x":159.5,"y":79.5},"to":{"x":319.5,"y":159.5}}"#,
        ),
        (
            "read_text",
            r#"{"region":{"x":100,"y":100,"w":50,"h":50}}"#,
            r#"{"region":{"x":160,"y":80,"w":80,"h":40}}"#,
        ),
        (
            "zoom",
            r#"{"region":{"x":0,"y":0,"w":1000,"h":1000}}"#,
            r#"{"region":{"x":0,"y":0,"w":1600,"h":800}}"#,
        ),
        ("click", r#"{"element":"7"}"#, r#"{"element":"7"}"#),
    ] {
        let mut call = parse(name, given).unwrap();
        call.ungrid(Some((1600, 800))).unwrap();
        assert_eq!(call, parse(name, pixels).unwrap(), "{name}");
    }
}
