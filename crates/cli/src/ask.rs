//! `highdive ask "<request>"`: one task through the running daemon, shown in the terminal.
use highdive_core::task::{EndKind, TaskEvent};
use std::io::{self, BufRead, Write};

fn line() -> Option<String> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).ok()?;
    Some(line.trim().to_owned()).filter(|l| !l.is_empty())
}

/// Text from the screen or the model can carry terminal escape codes or a newline that fakes a
/// prompt line: control characters are shown as `\u{1b}`, never sent to the terminal.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

fn show(event: &TaskEvent) {
    match event {
        TaskEvent::Call { text } | TaskEvent::Risky { text } => println!("> {}", plain(text)),
        TaskEvent::Result { ok: true, text } => println!("  {}", plain(text)),
        TaskEvent::Result { ok: false, text } => println!("  failed: {}", plain(text)),
        TaskEvent::Answer { text } => println!("{}", plain(text)),
        TaskEvent::Waiting { text, .. } if !text.is_empty() => println!("{}", plain(text)),
        TaskEvent::Waiting { .. }
        | TaskEvent::Progress { .. }
        | TaskEvent::Approve { .. }
        | TaskEvent::Annotate { .. }
        | TaskEvent::Pointer { .. }
        | TaskEvent::End(_) => {}
    }
}

/// The trusted prompt, in the terminal. Anything but y or yes is a no.
fn approve(what: &str) -> Option<bool> {
    print!("Allow {}? [y/N] ", plain(what));
    let _ = io::stdout().flush();
    Some(matches!(line().as_deref(), Some("y" | "Y" | "yes")))
}

/// True when the request was met (see [`Ended::succeeded`](highdive_core::task::Ended::succeeded)). The agent's questions are answered on stdin.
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
                println!("? {}", plain(&end.text));
                print!("> ");
                let _ = io::stdout().flush();
                match line() {
                    Some(answer) => request = answer,
                    None => return Ok(false),
                }
            }
            EndKind::Done | EndKind::Said => {
                if end.text.is_empty() {
                    eprintln!("The model returned an empty reply.");
                } else {
                    println!("{}", plain(&end.text));
                }
                return Ok(end.succeeded());
            }
            kind => {
                eprintln!("{kind:?}: {}", plain(&end.text));
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_core::task::Ended;

    fn end(kind: EndKind, text: &str, success: bool) -> Ended {
        Ended {
            kind,
            text: text.into(),
            success,
        }
    }

    #[test]
    fn a_spoken_reply_is_a_success_and_silence_or_a_failure_is_not() {
        assert!(end(EndKind::Done, "Opened.", true).succeeded());
        assert!(end(EndKind::Said, "It is sunny.", false).succeeded());
        assert!(!end(EndKind::Done, "Could not.", false).succeeded());
        assert!(!end(EndKind::Said, "", false).succeeded());
        assert!(!end(EndKind::Failed, "no", false).succeeded());
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(
            plain("a\u{1b}[2Jb\nAllow? y\r"),
            "a\\u{1b}[2Jb\\nAllow? y\\r"
        );
        assert_eq!(plain("Café 東京 1"), "Café 東京 1");
    }
}
