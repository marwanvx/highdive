//! `highdive bench --tasks`: the 30-task suite on its own X server. The first run starts Xvfb and a private D-Bus
//! session and runs itself again inside them, so nothing ever touches the user's desktop.
use highdive_agent::{
    engine::keyed::{Key, Provider},
    live::keyed_engine,
    spend::Spend,
    suite::{Lang, Options, Plan, Row, Status, report, run, selected},
};
use std::{
    env,
    ffi::OsString,
    io,
    path::PathBuf,
    process::{Command, ExitCode},
    time::Duration,
};

const USAGE: &str = "Usage: highdive bench --tasks [--engine fake|openai|anthropic|gemini|compatible] [--lang en|ar|both] [--only <text>] [--json <file>] [--strict] [--list]";

struct Args {
    engine: String,
    langs: Vec<Lang>,
    only: Option<String>,
    json: Option<PathBuf>,
    strict: bool,
    list: bool,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let mut out = Args {
        engine: "fake".into(),
        langs: vec![Lang::En, Lang::Ar],
        only: None,
        json: None,
        strict: false,
        list: false,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let flag = flag.to_str().ok_or("option name must be UTF-8")?;
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        let mut text = || {
            value()?
                .to_str()
                .ok_or_else(|| format!("{flag} needs UTF-8 text"))
        };
        match flag {
            "--engine" => out.engine = text()?.into(),
            "--lang" => {
                out.langs = match text()? {
                    "en" => vec![Lang::En],
                    "ar" => vec![Lang::Ar],
                    "both" => vec![Lang::En, Lang::Ar],
                    other => return Err(format!("--lang is en, ar or both, not {other:?}")),
                }
            }
            "--only" => out.only = Some(text()?.into()),
            "--json" => out.json = Some(value()?.into()),
            "--strict" => out.strict = true,
            "--list" => out.list = true,
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    if out.engine != "fake" && Provider::parse(&out.engine).is_none() {
        return Err(format!(
            "--engine {:?} is not fake, openai, anthropic, gemini or compatible",
            out.engine
        ));
    }
    Ok(out)
}

fn list(only: Option<&str>) {
    for t in selected(only) {
        println!("{:<26} {:<9} {:?} | {}", t.id, t.category, t.en, t.ar);
    }
}

/// Keep the keymap across gaps between X clients, including after setxkbmap exits.
/// Run again on a private X server (1280x720, the size the fixtures are laid out for) and D-Bus session.
/// A key stays in the environment of that child only.
fn on_private_display(args: &[OsString], engine: &str) -> ExitCode {
    let exe = env::current_exe().expect("the path of this program");
    let mut command = Command::new("xvfb-run");
    command
        .args([
            "-a",
            "-s",
            "-noreset -screen 0 1280x720x24",
            "dbus-run-session",
            "--",
            "env",
            "-u",
            "WAYLAND_DISPLAY",
        ])
        .args(["XDG_SESSION_TYPE=x11", "HIGHDIVE_BENCH_XVFB=1"])
        .arg(exe)
        .args(["bench", "--tasks"])
        .args(args);
    if let Some(key) = Provider::parse(engine).and_then(|p| Key::read(p).map(|k| (p, k))) {
        command.env(key.0.env_key(), key.1.reveal());
    }
    match command.status() {
        Ok(status) => status
            .code()
            .map_or(ExitCode::FAILURE, |c| ExitCode::from(c as u8)),
        Err(e) => {
            eprintln!(
                "highdive: cannot start xvfb-run ({e}); install xvfb, xauth and x11-xkb-utils"
            );
            ExitCode::FAILURE
        }
    }
}

fn line(row: &Row) {
    let (word, why) = match &row.result {
        Status::Pass => ("PASS", String::new()),
        Status::Fail(why) => ("FAIL", format!("  {why}; {}", row.ended)),
        Status::Skipped(why) => ("SKIP", format!("  {why}")),
    };
    println!(
        "{word} {} {:<26} {:>5.1}s{why}",
        row.lang.code(),
        row.task,
        row.seconds
    );
}

fn summary(rows: &[Row]) {
    for lang in [Lang::En, Lang::Ar] {
        let of = |s: fn(&Status) -> bool| {
            rows.iter()
                .filter(|r| r.lang == lang && s(&r.result))
                .count()
        };
        let total = rows.iter().filter(|r| r.lang == lang).count();
        if total > 0 {
            println!(
                "{}: {} of {total} passed, {} skipped",
                lang.code(),
                of(|s| *s == Status::Pass),
                of(|s| matches!(s, Status::Skipped(_)))
            );
        }
    }
    let seconds: f32 = rows.iter().map(|r| r.seconds).sum();
    println!("{seconds:.0} s in all");
}

pub fn run_tasks(args: &[OsString]) -> ExitCode {
    let parsed = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("highdive: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if parsed.list {
        list(parsed.only.as_deref());
        return ExitCode::SUCCESS;
    }
    if env::var("HIGHDIVE_BENCH_XVFB").as_deref() != Ok("1") {
        return on_private_display(args, &parsed.engine);
    }
    let fake = parsed.engine == "fake";
    let spend = if fake {
        None
    } else {
        match Spend::from_config() {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("highdive: {e}");
                return ExitCode::FAILURE;
            }
        }
    };
    let options = Options {
        langs: parsed.langs.clone(),
        only: parsed.only.clone(),
        limit: Duration::from_secs(if fake { 60 } else { 300 }),
        spend,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let rows = if fake {
        runtime.block_on(run(
            &options,
            |task, lang| Ok(Plan::for_task(task, lang)),
            line,
        ))
    } else {
        let name = parsed.engine.clone();
        runtime.block_on(run(
            &options,
            move |_, _| keyed_engine(&name).map_err(io::Error::other),
            line,
        ))
    };
    summary(&rows);
    if let Some(path) = &parsed.json
        && let Err(e) = std::fs::write(path, report(&parsed.engine, &rows).to_string())
    {
        eprintln!("highdive: cannot write {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    let failed = rows.iter().any(|r| matches!(r.result, Status::Fail(_)));
    let skipped = rows.iter().any(|r| matches!(r.result, Status::Skipped(_)));
    // Only the fake engine has a right answer for every task; a real engine's misses are the data.
    if fake && (failed || (parsed.strict && skipped)) || rows.is_empty() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn json_output_keeps_the_exact_path_bytes() {
        let path = OsString::from_vec(b"report-\xff.json".to_vec());
        let args = [OsString::from("--json"), path.clone()];
        assert_eq!(parse(&args).unwrap().json, Some(PathBuf::from(path)));
    }
}
