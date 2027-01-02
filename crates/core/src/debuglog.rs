//! The opt-in debug log (`debug_log`): one JSON-lines file a day in the state folder, for a tester to
//! send. It says what happened and when, never what was on screen, said or typed. That is kept by
//! the types: an [`Entry`] holds only fixed words, numbers and checked ids, and no caller can hand
//! it a message.

use crate::task::{EndKind, Phase, TaskEvent};
use serde::Serialize;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A day's file stops growing here.
const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEPT_DAYS: u64 = 7;

/// A provider, model or setting id. Anything that could be a path, an address, a key or a sentence
/// is only "other".
#[derive(Debug, Serialize)]
pub struct Id(String);

impl Id {
    pub fn new(text: &str) -> Self {
        let plain = text.len() <= 64
            && !text.starts_with(['/', '.'])
            && !text.starts_with("sk-")
            && !text.starts_with("AIza")
            && text.matches('/').count() <= 1
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b));
        Self(if plain { text } else { "other" }.into())
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Entry {
    DaemonStart,
    /// A normal end. A start with none before it follows a crash or a kill.
    DaemonStop {
        why: &'static str,
    },
    /// Our own code gave up here: the place in the source, never the message, which may hold content.
    Panic {
        place: String,
    },
    /// Highdive ended without saying so. On Windows, by the process that watches it.
    Crash {
        code: String,
    },
    /// The bar's window by a fixed word: shown, hidden, minimized, or closed by the user.
    Bar {
        state: &'static str,
    },
    /// Why a picture of the screen could not be taken, by the capture's own code.
    CaptureError {
        why: &'static str,
    },
    TaskStart {
        task: u64,
        input: &'static str,
        provider: Id,
        model: Id,
    },
    Phase {
        task: u64,
        round: u32,
        ms: u64,
        phase: Phase,
    },
    Action {
        task: u64,
        round: u32,
        ms: u64,
        kind: &'static str,
    },
    ActionResult {
        task: u64,
        round: u32,
        ms: u64,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
        /// What a step that worked could not confirm.
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<&'static str>,
    },
    /// Something was put to the user, or the task waits for them.
    Told {
        task: u64,
        ms: u64,
        what: &'static str,
    },
    Approval {
        yes: bool,
    },
    /// A step of a live conversation by a fixed name; of a failure, its name, the maker's error
    /// code from our list, the HTTP status or close code and the kind of message sent last.
    Live {
        what: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<u16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        last: Option<&'static str>,
        /// The maker's id of the connection, for reporting a problem to it: checked, never its
        /// words. Only on the line that says the connection was made.
        #[serde(skip_serializing_if = "Option::is_none")]
        request: Option<Id>,
    },
    TaskEnd {
        task: u64,
        ms: u64,
        end: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<u16>,
    },
    Session {
        state: &'static str,
        why: &'static str,
    },
    Settings {
        changed: Vec<Id>,
    },
    VoiceStart,
    VoiceEnd {
        why: &'static str,
        ms: u64,
    },
    VoiceResult {
        outcome: &'static str,
    },
}

/// Where the files are, whether or not the log is on.
pub fn folder() -> io::Result<PathBuf> {
    Ok(crate::folders::state_home()?.join("highdive"))
}

/// Nothing when the log is off. A failure to write is ignored: it must never disturb a task.
pub fn record(entry: Entry) {
    if crate::config::debug_log_on()
        && let Ok(dir) = folder()
    {
        let _ = write_in(&dir, SystemTime::now(), &entry);
    }
}

/// Every panic of this process from here on is also written to the log.
pub fn record_panics() {
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        // First: writing the log could itself fail.
        told(panic);
        if let Some(at) = panic.location() {
            let place = place(at.file(), at.line());
            record(Entry::Panic { place });
        }
    }));
}

/// The end of a source path is enough to find it; its start names the folders of whoever built it.
fn place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    format!(
        "{}:{line}",
        parts[parts.len().saturating_sub(4)..].join("/")
    )
}

/// One event of a running task, as the daemon relays it. Only its kind is read from the texts.
pub(crate) fn task_event(task: u64, round: u32, ms: u64, event: &TaskEvent) {
    if crate::config::debug_log_on() {
        record(of(task, round, ms, event));
    }
}

fn of(task: u64, round: u32, ms: u64, event: &TaskEvent) -> Entry {
    let told = |what| Entry::Told { task, ms, what };
    match event {
        TaskEvent::Progress { phase } => Entry::Phase {
            task,
            round,
            ms,
            phase: *phase,
        },
        TaskEvent::Call { text } => Entry::Action {
            task,
            round,
            ms,
            kind: action(text),
        },
        TaskEvent::Result { ok, text } => Entry::ActionResult {
            task,
            round,
            ms,
            ok: *ok,
            error: (!*ok).then(|| category(text)),
            note: (*ok && text.contains("It has not taken focus")).then_some("focus_unconfirmed"),
        },
        TaskEvent::Risky { .. } => told("risk_notice"),
        TaskEvent::Answer { .. } => told("answer"),
        TaskEvent::Waiting { text, .. } if text.is_empty() => told("waiting_over"),
        // The text is one of Highdive's own.
        TaskEvent::Waiting { text, .. } => told(match category(text) {
            "administrator_window" => "waiting_administrator_window",
            "protected_screen" => "waiting_protected_screen",
            "screen_locked" => "waiting_screen_locked",
            _ => "waiting",
        }),
        TaskEvent::Approve { .. } => told("approval_asked"),
        TaskEvent::Annotate { .. } => told("drawing"),
        TaskEvent::Pointer { .. } => told("pointer"),
        TaskEvent::End(e) => {
            let failed = matches!(e.kind, EndKind::Failed | EndKind::Refused);
            Entry::TaskEnd {
                task,
                ms,
                end: match e.kind {
                    EndKind::Done if e.success => "done",
                    EndKind::Done => "done_without_success",
                    EndKind::Partial => "partial",
                    EndKind::Asked => "asked",
                    EndKind::Said => "said",
                    EndKind::Paused => "paused",
                    EndKind::Stopped => "stopped",
                    EndKind::Refused => "refused",
                    EndKind::Failed => "failed",
                },
                error: failed.then(|| category(&e.text)),
                status: status(&e.text).filter(|_| failed),
            }
        }
    }
}

/// The kind of a call, from a fixed list: the name a model sent is not to be trusted.
pub(crate) fn action(call: &str) -> &'static str {
    const KNOWN: &[&str] = &[
        "plan",
        "note",
        "screenshot",
        "zoom",
        "elements",
        "move",
        "click",
        "drag",
        "type_text",
        "set_value",
        "press_keys",
        "scroll",
        "open_app",
        "open_url",
        "open_file",
        "open_folder",
        "focus_window",
        "switch_window",
        "clipboard_read",
        "clipboard_write",
        "volume",
        "media",
        "wait_for_change",
        "read_text",
        "annotate",
        "set_subtitle_style",
        "script",
        "ask_user",
        "memory",
        "done",
    ];
    let name = call.split_whitespace().next();
    KNOWN
        .iter()
        .copied()
        .find(|&known| Some(known) == name)
        .unwrap_or("tool")
}

/// What sort of failure an error message tells of, as a fixed word of ours. The message itself can
/// quote content, so none of it is kept.
pub fn category(message: &str) -> &'static str {
    // Later lines list what is open.
    let message = message
        .lines()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    // The first match wins, so what is more exact stands first.
    [
        ("not approve", "not_approved"),
        ("safety policy", "policy"),
        ("action limit", "action_limit"),
        ("skipped", "skipped"),
        ("bad arguments", "invalid_arguments"),
        ("unknown tool", "unknown_tool"),
        // Its words may be "service unavailable".
        ("provider answered 5", "provider"),
        // The codes of a capture, which a failed look gives as its whole answer.
        ("own_window", "own_window"),
        ("no_window", "no_window"),
        ("minimized", "minimized"),
        ("off_screen", "off_screen"),
        ("see_through", "see_through"),
        ("restless", "restless"),
        ("administrator", "administrator_window"),
        ("protected_screen", "protected_screen"),
        ("protected screen", "protected_screen"),
        ("screen_locked", "screen_locked"),
        ("screen is locked", "screen_locked"),
        ("over that point", "point_covered"),
        ("point is covered", "point_covered"),
        ("covered", "covered"),
        ("mask_", "password_mask"),
        ("changed_", "screen_changed"),
        ("stream_closed", "stream_closed"),
        ("unavailable", "capture_unavailable"),
        ("stopped", "stopped"),
        ("paused", "paused"),
        ("timed out", "timeout"),
        ("_timeout", "timeout"),
        ("ran longer", "timeout"),
        ("not responding", "timeout"),
        ("gives no text", "no_text"),
        ("no credit", "no_credit"),
        ("sign in", "sign_in"),
        ("spending", "spend_limit"),
        ("provider answered", "provider"),
        ("could not reach", "network"),
        ("connection", "network"),
        ("no installed app matches", "no_app"),
        ("no window matches", "no_window_match"),
        ("several windows match", "several_windows"),
        ("window handle", "stale_handle"),
        ("window changed", "window_changed"),
        ("one in the screenshot", "window_changed"),
        ("layout changed", "layout_changed"),
        ("take a screenshot first", "no_view"),
        ("no such element", "element_not_found"),
        ("element changed", "element_changed"),
        ("element refused", "element_refused"),
        ("activation failed", "activation_failed"),
        ("to the front", "activation_refused"),
        ("another window took focus", "focus_moved"),
        ("focused window unknown", "focus_changed"),
        ("keyboard or mouse was used", "user_input"),
        ("another window is in front", "focus_moved"),
        ("another window came to the front", "focus_moved"),
        ("another window is over", "point_covered"),
        ("window moved since", "window_changed"),
        ("being held down", "key_held"),
        ("no control named", "control_not_found"),
        ("fits several", "several_controls"),
        ("the text arrived wrong", "text_wrong"),
        ("field did not change", "field_unchanged"),
        ("refused the input", "input_refused"),
        ("no key types", "no_such_key"),
        ("unknown key", "no_such_key"),
        ("control character", "no_such_key"),
        ("focus could not be verified", "focus_unconfirmed"),
        ("focus", "focus"),
        ("not found", "not_found"),
        ("is not there", "not_found"),
        ("cannot find", "not_found"),
        ("no window", "not_found"),
        ("nothing typed", "nothing_typed"),
        ("not set", "not_set"),
        ("clipboard", "clipboard"),
        ("media player", "no_media_player"),
    ]
    .iter()
    .find(|(words, _)| message.contains(words))
    .map_or("other", |(_, category)| category)
}

/// The status of "the provider answered 429: …".
fn status(message: &str) -> Option<u16> {
    let after = message.split_once("provider answered ")?.1;
    let code = after.get(..3)?.parse().ok()?;
    (100..600).contains(&code).then_some(code)
}

/// `2026-03-05T14:02:11Z`: sorts and slices as text.
pub fn utc(seconds: u64) -> String {
    let (days, day) = (seconds / 86_400, seconds % 86_400);
    // Days since 0000-03-01 to a civil date (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        day / 3600,
        day / 60 % 60,
        day % 60
    )
}

fn write_in(dir: &Path, now: SystemTime, entry: &Entry) -> io::Result<()> {
    let since = now.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    let seconds = since.as_secs();
    let stamp = utc(seconds);
    let time = format!("{}.{:03}Z", &stamp[..19], since.subsec_millis());
    let path = dir.join(format!("debug-{}.jsonl", &stamp[..10]));
    fs::create_dir_all(dir)?;
    let mut options = fs::File::options();
    options.append(true).create(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path)?;
    let size = file.metadata()?.len();
    if size >= MAX_BYTES {
        return Ok(());
    }
    #[derive(Serialize)]
    struct Line<'a, T: Serialize> {
        time: &'a str,
        #[serde(flatten)]
        entry: T,
    }
    let mut lines = Vec::new();
    if size == 0 {
        prune(dir, seconds);
        #[derive(Serialize)]
        struct Header {
            event: &'static str,
            version: &'static str,
            system: &'static str,
            arch: &'static str,
        }
        serde_json::to_writer(
            &mut lines,
            &Line {
                time: &time,
                entry: Header {
                    event: "log",
                    version: env!("CARGO_PKG_VERSION"),
                    system: std::env::consts::OS,
                    arch: std::env::consts::ARCH,
                },
            },
        )?;
        lines.push(b'\n');
    }
    serde_json::to_writer(&mut lines, &Line { time: &time, entry })?;
    lines.push(b'\n');
    // One write, so that the daemon's and the listener's lines do not mix.
    file.write_all(&lines)
}

/// Removes the files of days more than a week old.
fn prune(dir: &Path, seconds: u64) {
    let oldest = utc(seconds.saturating_sub((KEPT_DAYS - 1) * 86_400));
    let oldest = format!("debug-{}.jsonl", &oldest[..10]);
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("debug-") && name.ends_with(".jsonl") && *name < *oldest {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_day_has_one_private_capped_file_and_a_week_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let day = |n: u64| UNIX_EPOCH + Duration::from_secs(n * 86_400 + 3723);
        let other = dir.path().join("memory.json");
        fs::write(&other, "kept").unwrap();
        for n in 20_000..20_010 {
            write_in(dir.path(), day(n), &Entry::DaemonStart).unwrap();
        }
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), KEPT_DAYS as usize + 1, "{names:?}");
        assert_eq!(names[0], "debug-2024-10-07.jsonl");
        let newest = dir.path().join("debug-2024-10-13.jsonl");
        let text = fs::read_to_string(&newest).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines[0]["event"], "log");
        assert_eq!(lines[0]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(lines[1]["time"], "2024-10-13T01:02:03.000Z");
        assert_eq!(lines[1]["event"], "daemon_start");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&newest).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let full = fs::File::options().write(true).open(&newest).unwrap();
        full.set_len(MAX_BYTES).unwrap();
        write_in(dir.path(), day(20_009), &Entry::DaemonStart).unwrap();
        assert_eq!(fs::metadata(&newest).unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn a_panic_is_written_as_its_place_alone() {
        assert_eq!(
            place("/home/ann/highdive/crates/agent/src/run.rs", 7),
            "crates/agent/src/run.rs:7"
        );
        assert_eq!(place(r"src\main.rs", 7), "src/main.rs:7");
        let line = serde_json::to_string(&Entry::Panic {
            place: place("a/b.rs", 1),
        });
        assert_eq!(line.unwrap(), r#"{"event":"panic","place":"a/b.rs:1"}"#);
    }

    #[test]
    fn only_plain_ids_and_kinds_get_through() {
        for plain in [
            "gpt-5.5",
            "meta-llama/llama-3:free",
            "openrouter",
            "req_abc123",
        ] {
            assert_eq!(Id::new(plain).0, plain);
        }
        for content in [
            "/home/ann/model.gguf",
            "C:\\models\\a",
            "hf.co/ann/secret",
            "my model",
            "sk-abc123",
            "a@b.c",
            "../up",
        ] {
            assert_eq!(Id::new(content).0, "other", "{content}");
        }
        assert_eq!(action("click the Secret button"), "click");
        assert_eq!(action("Secret"), "tool");
        assert_eq!(
            category("the provider answered 429: \"Secret\""),
            "provider"
        );
        assert_eq!(
            category("the provider answered 503: Service unavailable"),
            "provider"
        );
        assert_eq!(status("the provider answered 429: Secret"), Some(429));
        assert_eq!(status("the provider answered abc"), None);
        assert_eq!(category("Secret"), "other");
    }

    #[test]
    fn each_failure_has_its_own_word_and_none_of_the_message() {
        for (message, word) in [
            ("own_window", "own_window"),
            ("covered", "covered"),
            ("minimized", "minimized"),
            ("no such element: call elements first", "element_not_found"),
            ("another window took focus", "focus_moved"),
            (
                "the keyboard or mouse was used since the screenshot, so nothing was sent: take a new one",
                "user_input",
            ),
            (
                "another window is over that point, so nothing was sent: take a new screenshot",
                "point_covered",
            ),
            ("no control named \"Secret\" appeared", "control_not_found"),
            (
                "\"Secret\" fits several, from the top down: button \"Secret\"",
                "several_controls",
            ),
            (
                "the app gives no text here. Use zoom to read it.",
                "no_text",
            ),
            (
                "no window matches; open apps: \"Secret\"",
                "no_window_match",
            ),
            ("Secret\nfocus", "other"),
        ] {
            assert_eq!(category(message), word, "{message}");
        }
        let line = |ok, text: &str| {
            let event = TaskEvent::Result {
                ok,
                text: text.into(),
            };
            serde_json::to_string(&of(1, 1, 1, &event)).unwrap()
        };
        let waiting = TaskEvent::Waiting {
            text: "Waiting: the screen is locked.".into(),
            administrator: false,
        };
        let waiting = serde_json::to_string(&of(1, 1, 1, &waiting)).unwrap();
        assert!(waiting.contains("waiting_screen_locked"), "{waiting}");
        let unfocused = line(
            true,
            "Launch sent for Secret. It has not taken focus; the focused window is x.",
        );
        assert!(
            unfocused.contains(r#""note":"focus_unconfirmed""#),
            "{unfocused}"
        );
        assert!(!unfocused.contains("Secret"));
        assert!(!line(true, "focus confirmed").contains("note"));
    }
}
