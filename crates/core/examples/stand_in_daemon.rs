//! The daemon with a worker that stands in for the agent, for the bar's screen test on Windows
//! (`crates/ui/tests/windows/screen.ps1`): the real control channel and the real bar, no model and no desktop.
//! A request starting with `ask` wants an approval, one starting with `long` runs until it is stopped.
#[cfg(any(target_os = "linux", windows))]
use highdive_core::task::{EndKind, Ended, Jobs, TaskEvent};

#[cfg(any(target_os = "linux", windows))]
fn worker(mut jobs: Jobs) {
    let supervisor = jobs.supervisor();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        while let Some(mut job) = jobs.next().await {
            supervisor.reset();
            eprintln!("stand-in: request {}", job.request);
            let say = |event| {
                let _ = job.events.send(event);
            };
            say(TaskEvent::Call {
                text: r#"open_app {"name":"Notepad"}"#.into(),
            });
            let (kind, text) = if job.request.starts_with("ask") {
                say(TaskEvent::Approve {
                    id: 1,
                    text: "Send the stand-in message?".into(),
                });
                let yes = job.answers.recv().await.is_some_and(|answer| answer.yes);
                eprintln!("stand-in: answered {yes}");
                (EndKind::Done, "Sent.")
            } else if job.request.starts_with("long") {
                tokio::select! {
                    () = supervisor.stopped() => {}
                    _ = job.cancel => {}
                }
                eprintln!("stand-in: stopped");
                (EndKind::Stopped, "Stopped")
            } else {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                (EndKind::Done, "Done: the stand-in worker answered.")
            };
            say(TaskEvent::End(Ended {
                kind,
                text: text.into(),
                success: kind == EndKind::Done,
            }));
        }
    });
}

#[cfg(any(target_os = "linux", windows))]
fn main() -> std::io::Result<()> {
    fn silent(_: Option<&str>, _: &str, _: &dyn Fn() -> bool, _: &dyn Fn()) {}
    let bar = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: stand_in_daemon <highdive-ui>"))?;
    highdive_core::run_with_bar(worker, silent, std::process::Command::new(bar))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}
