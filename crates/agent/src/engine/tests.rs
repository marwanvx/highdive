use super::*;

struct Fake {
    script: Vec<RawCall>,
    offered: Vec<&'static str>,
}

impl Engine for Fake {
    async fn turn(&mut self, tools: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        self.offered = tools.iter().map(|t| t.name).collect();
        Ok(std::mem::take(&mut self.script))
    }
}

fn raw(id: &str, name: &str, args: &str) -> RawCall {
    RawCall {
        id: id.into(),
        name: name.into(),
        args: args.into(),
    }
}

fn run(script: Vec<RawCall>) -> (Vec<Parsed>, Vec<&'static str>) {
    let mut engine = Fake {
        script,
        offered: vec![],
    };
    let parsed = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(turn(&mut engine, Input::Request("open youtube".into())))
        .unwrap();
    (parsed, engine.offered)
}

#[test]
fn engine_is_offered_only_the_catalogue() {
    let (_, offered) = run(vec![]);
    assert_eq!(
        offered,
        catalogue().iter().map(|t| t.name).collect::<Vec<_>>()
    );
    for banned in [
        "bash",
        "shell",
        "exec",
        "run_command",
        "apply_patch",
        "web_search",
    ] {
        assert!(!offered.contains(&banned));
    }
    assert!(!offered.iter().any(|n| n.starts_with("mcp")));
}

#[test]
fn inherited_unknown_and_command_calls_never_parse() {
    let script = vec![
        raw("1", "shell", r#"{"command":"rm -rf ~"}"#),
        raw("2", "bash", r#"{"cmd":"ls"}"#),
        raw("3", "mcp__fs__read_file", r#"{"path":"/etc/passwd"}"#),
        raw("4", "apply_patch", "{}"),
        raw("5", "web_search", r#"{"q":"x"}"#),
        raw("6", "click_all_the_things", "{}"),
        raw("7", "open_app", r#"{"name":"term","command":"rm -rf ~"}"#),
        raw("8", "type_text", r#"{"text":"ls","shell":true}"#),
        raw("9", "click", r#"{"at":{"x":10,"y":20}}"#),
    ];
    let (parsed, _) = run(script);
    assert_eq!(parsed.len(), 9);
    for p in &parsed[..8] {
        assert!(p.call.is_err(), "{} must be rejected", p.id);
    }
    assert!(matches!(parsed[0].call, Err(Reject::UnknownTool(_))));
    assert!(matches!(parsed[6].call, Err(Reject::BadArguments { .. })));
    // The ninth call is fine: rejections do not poison valid neighbours.
    assert!(matches!(parsed[8].call, Ok(Call::Click { .. })));
}
