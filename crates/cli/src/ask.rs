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
        TaskEvent::Approve { .. } | TaskEvent::Annotate { .. } | TaskEvent::End(_) => {}
    }
}

/// The trusted prompt, in the terminal. Anything but y or yes is a no.
fn approve(what: &str) -> Option<bool> {
    print!("Allow {}? [y/N] ", plain(what));
    let _ = io::stdout().flush();
    Some(matches!(line().as_deref(), Some("y" | "Y" | "yes")))
}

/// True when the task finished and succeeded. The agent's questions are answered on stdin.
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
            EndKind::Done => {
                println!("{}", plain(&end.text));
                return Ok(end.success);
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
    use super::plain;

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(
            plain("a\u{1b}[2Jb\nAllow? y\r"),
            "a\\u{1b}[2Jb\\nAllow? y\\r"
        );
        assert_eq!(plain("نص عادي 1"), "نص عادي 1");
    }
}
