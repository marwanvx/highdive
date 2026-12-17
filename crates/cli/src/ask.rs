//! `highdive ask "<request>"`: one task through the running daemon, shown in the terminal.
use highdive_core::task::{EndKind, Ended, TaskEvent};
use std::io::{self, BufRead, Write};

fn line() -> Option<String> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).ok()?;
    Some(line.trim().to_owned()).filter(|l| !l.is_empty())
}

fn show(event: &TaskEvent) {
    match event {
        TaskEvent::Call { text } | TaskEvent::Risky { text } => println!("> {text}"),
        TaskEvent::Result { ok: true, text } => println!("  {text}"),
        TaskEvent::Result { ok: false, text } => println!("  failed: {text}"),
        TaskEvent::Approve { .. } | TaskEvent::Annotate { .. } | TaskEvent::End(_) => {}
    }
}

/// The trusted prompt, in the terminal. Anything but y or yes is a no.
fn approve(what: &str) -> Option<bool> {
    print!("Allow {what}? [y/N] ");
    let _ = io::stdout().flush();
    Some(matches!(line().as_deref(), Some("y" | "Y" | "yes")))
}

/// Whether the request got what it asked for: a task that finished well, or a reply to a question
/// (the model answered in words and had nothing to do).
fn succeeded(end: &Ended) -> bool {
    match end.kind {
        EndKind::Done => end.success,
        EndKind::Said => !end.text.is_empty(),
        _ => false,
    }
}

/// True when the request was met (see `succeeded`). The agent's questions are answered on stdin.
pub fn run(request: &str) -> io::Result<bool> {
    let mut request = request.to_owned();
    loop {
        let end = highdive_core::ask(&request, show, approve).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                io::Error::other("the daemon is not running: start it with `highdive daemon`")
            }
            _ => e,
        })?;
        match end.kind {
            EndKind::Asked => {
                println!("? {}", end.text);
                print!("> ");
                let _ = io::stdout().flush();
                match line() {
                    Some(answer) => request = answer,
                    None => return Ok(false),
                }
            }
            EndKind::Done | EndKind::Said => {
                println!("{}", end.text);
                return Ok(succeeded(&end));
            }
            kind => {
                eprintln!("{kind:?}: {}", end.text);
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(kind: EndKind, text: &str, success: bool) -> Ended {
        Ended {
            kind,
            text: text.into(),
            success,
        }
    }

    #[test]
    fn a_spoken_reply_is_a_success_and_silence_or_a_failure_is_not() {
        assert!(succeeded(&end(EndKind::Done, "Opened.", true)));
        assert!(succeeded(&end(EndKind::Said, "It is sunny.", false)));
        assert!(!succeeded(&end(EndKind::Done, "Could not.", false)));
        assert!(!succeeded(&end(EndKind::Said, "", false)));
        assert!(!succeeded(&end(EndKind::Failed, "no", false)));
    }
}
