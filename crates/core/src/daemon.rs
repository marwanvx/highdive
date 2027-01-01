use crate::{ipc, supervisor::Supervisor, task::Jobs};
use std::{io, path::Path};

pub(crate) use ipc::runtime_dir;

/// Unoptimized builds put about a megabyte of async frames on this thread, past the 2 MiB default.
/// Stack pages are only backed once used, so the spare room costs nothing.
pub const WORKER_STACK: usize = 16 << 20;

/// Say a reply in the language in effect (a catalog code): text, language, cancelled, started.
/// No text prepares the voice for a coming reply; empty text drops what was prepared.
pub type Speak = fn(Option<&str>, &str, &dyn Fn() -> bool, &dyn Fn());

/// Runs the daemon in the user's runtime directory (`$XDG_RUNTIME_DIR/highdive` on Linux). `worker` runs on its own thread and takes the
/// agent tasks that arrive on the control socket.
pub fn run_with_speech(worker: impl FnOnce(Jobs) + Send + 'static, speak: Speak) -> io::Result<()> {
    start(&runtime_dir()?, worker, Some(speak), None)
}

/// Desktop launcher owns both processes. Bind before spawning the subscriber.
pub fn run_with_bar(
    worker: impl FnOnce(Jobs) + Send + 'static,
    speak: Speak,
    bar: std::process::Command,
) -> io::Result<()> {
    start(&runtime_dir()?, worker, Some(speak), Some(bar))
}

async fn bar_exit(bar: Option<std::process::Command>) -> io::Result<()> {
    let Some(command) = bar else {
        return std::future::pending().await;
    };
    let mut child = tokio::process::Command::from(command)
        .spawn()
        .map_err(|err| {
            if cfg!(windows) && err.kind() == io::ErrorKind::NotFound {
                io::Error::other(
                    "highdive-ui.exe is missing from Highdive's folder. Download Highdive again.",
                )
            } else {
                err
            }
        })?;
    #[cfg(windows)]
    if let Some(process) = child.raw_handle() {
        crate::end_with_highdive(process).inspect_err(|_| drop(child.start_kill()))?;
    }
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else if cfg!(windows) {
        Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            "Highdive's bar stopped unexpectedly, so Highdive has closed. Open it again.\n\n\
             If this keeps happening, run `highdive doctor` in a terminal and send what it \
             says with your report.",
        ))
    } else {
        Err(io::Error::other(format!(
            "highdive-ui exited with {status}"
        )))
    }
}

pub fn run_in(dir: &Path, worker: impl FnOnce(Jobs) + Send + 'static) -> io::Result<()> {
    start(dir, worker, None, None)
}

#[tokio::main(flavor = "current_thread")]
async fn start(
    dir: &Path,
    worker: impl FnOnce(Jobs) + Send + 'static,
    speech: Option<Speak>,
    bar: Option<std::process::Command>,
) -> io::Result<()> {
    let shutdown = ipc::shutdown()?;
    let _lock = ipc::lock(dir)?;
    let _config = crate::config::load()?;
    let path = dir.join("control.sock");
    let listener = ipc::Listener::bind(&path)?;
    crate::engine::antigravity::clean(dir);
    let supervisor = Supervisor::default();
    let (jobs, jobs_for_worker) = Jobs::channel(supervisor.clone());
    std::thread::Builder::new()
        .name("highdive-agent".into())
        .stack_size(WORKER_STACK)
        .spawn(move || worker(jobs_for_worker))?;
    crate::note!("highdive ready");
    crate::debuglog::record(crate::debuglog::Entry::DaemonStart);
    let (result, why) = tokio::select! {
        result = bar_exit(bar) => (result, "bar_closed"),
        () = shutdown => (Ok(()), "signal"),
        result = crate::control::serve(listener, jobs, supervisor,speech) => (result, "socket_closed"),
    };
    crate::debuglog::record(crate::debuglog::Entry::DaemonStop {
        why: if result.is_ok() { why } else { "error" },
    });
    crate::chats::flush();
    crate::engine::antigravity::clean(dir);
    if let Some(speak) = speech {
        speak(Some(""), "", &|| true, &|| {});
    }
    ipc::unbind(&path)?;
    result
}

/// The named pipe that stands for a control path on Windows, where a path is not a socket.
#[cfg(any(windows, test))]
pub(crate) fn pipe_name(path: &Path) -> String {
    // FNV-1a, which is the same in every build. Windows paths do not differ by letter case.
    let hash = path
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!(r"\\.\pipe\highdive-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{EndKind, Ended, TaskEvent};
    use std::{
        io::Read,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    /// Echoes each request, after writing to the error output as the agent does.
    fn talkative(mut jobs: Jobs) {
        while let Some(job) = jobs.queue.blocking_recv() {
            crate::note!("working on {}", job.request);
            let _ = job.events.send(TaskEvent::End(Ended {
                kind: EndKind::Done,
                text: job.request,
                success: true,
            }));
        }
    }

    /// Ends the daemon it holds, so a failed test leaves none behind.
    struct Child(std::process::Child);

    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn the_daemon_outlives_whatever_read_its_messages() {
        const DIR: &str = "HIGHDIVE_TEST_DEAF_DAEMON";
        const TEST: &str = "daemon::tests::the_daemon_outlives_whatever_read_its_messages";
        if let Some(dir) = std::env::var_os(DIR) {
            // Nothing is written before the reading end is gone.
            let _ = std::io::stdin().read(&mut [0]);
            run_in(Path::new(&dir), talkative).unwrap();
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let mut daemon = Child(
            Command::new(std::env::current_exe().unwrap())
                // Uncaptured, so it writes to the real error output.
                .args(["--exact", TEST, "--nocapture"])
                .env(DIR, dir.path())
                .env("XDG_CONFIG_HOME", dir.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        drop(daemon.0.stderr.take());
        drop(daemon.0.stdin.take());
        let path = dir.path().join("control.sock");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let said = loop {
            let ended = runtime.block_on(crate::ask_at(&path, "héllo", |_| {}, |_| None));
            match ended {
                Ok(end) => break end.text,
                Err(error) => {
                    assert!(daemon.0.try_wait().unwrap().is_none(), "the daemon died");
                    assert!(Instant::now() < until, "no answer: {error}");
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        };
        assert_eq!(said, "héllo");
    }

    /// A task with marked words wherever content can be: each must stay out of the debug log.
    fn secretive(mut jobs: Jobs) {
        use crate::task::Phase;
        while let Some(mut job) = jobs.queue.blocking_recv() {
            let send = |event| job.events.send(event).unwrap();
            crate::change_settings(&[("custom_instructions".into(), "SECRETinstructions".into())])
                .unwrap();
            send(TaskEvent::Progress {
                phase: Phase::Round,
            });
            send(TaskEvent::Call {
                text: "type_text SECRETtyped".into(),
            });
            send(TaskEvent::Result {
                ok: false,
                text: "window \"SECRETtitle\" SECRETbare was not found".into(),
            });
            send(TaskEvent::Call {
                text: "SECRETtool".into(),
            });
            send(TaskEvent::Waiting {
                text: "SECRETwaiting".into(),
                administrator: false,
            });
            send(TaskEvent::Approve {
                text: "Click the SECRETcontrol button in /home/SECRETpath".into(),
                id: 7,
            });
            assert!(job.answers.blocking_recv().is_some_and(|a| a.yes));
            send(TaskEvent::Answer {
                text: "SECRETanswer".into(),
            });
            send(TaskEvent::End(Ended {
                kind: EndKind::Failed,
                text: "the provider answered 402: SECRETerror".into(),
                success: false,
            }));
        }
    }

    #[test]
    fn the_debug_log_holds_no_content_and_nothing_when_off() {
        const DIR: &str = "HIGHDIVE_TEST_LOGGING_DAEMON";
        const TEST: &str = "daemon::tests::the_debug_log_holds_no_content_and_nothing_when_off";
        if let Some(dir) = std::env::var_os(DIR) {
            run_in(Path::new(&dir), secretive).unwrap();
            return;
        }
        for on in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("highdive");
            std::fs::create_dir(&config).unwrap();
            std::fs::write(
                config.join("config.toml"),
                format!(
                    "debug_log = {on}\nengine = \"openrouter\"\nmodel = \"/home/SECRETmodel\"\n"
                ),
            )
            .unwrap();
            let state = dir.path().join("state");
            let daemon = Child(
                Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", TEST])
                    .env(DIR, dir.path())
                    .env("XDG_CONFIG_HOME", dir.path())
                    .env("XDG_STATE_HOME", &state)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            let path = dir.path().join("control.sock");
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                let ask = crate::ask_at(&path, "SECRETrequest", |_| {}, |_| Some(true));
                match runtime.block_on(ask) {
                    Ok(end) => {
                        assert!(end.text.contains("SECRETerror"), "{}", end.text);
                        break;
                    }
                    Err(error) => {
                        assert!(Instant::now() < until, "no answer: {error}");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
            drop(daemon);
            let files: Vec<_> = std::fs::read_dir(state.join("highdive"))
                .into_iter()
                .flatten()
                .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
                .collect();
            if !on {
                assert!(files.is_empty(), "{files:?}");
                continue;
            }
            let log = files.concat();
            assert!(!log.contains("SECRET"), "{log}");
            for fact in [
                r#""event":"daemon_start""#,
                r#""event":"task_start","task":1,"input":"text","provider":"openrouter","model":"other""#,
                r#""phase":"round""#,
                r#""kind":"type_text""#,
                r#""ok":false,"error":"not_found""#,
                r#""kind":"tool""#,
                r#""what":"approval_asked""#,
                r#""event":"approval","yes":true"#,
                r#""changed":["custom_instructions"]"#,
                r#""end":"failed","error":"provider","status":402"#,
            ] {
                assert!(log.contains(fact), "{fact}\n{log}");
            }
        }
    }

    #[test]
    fn a_control_path_names_one_pipe_whatever_its_letter_case() {
        let name = pipe_name(Path::new("/Users/Zoë/run/control.sock"));
        assert_eq!(name, pipe_name(Path::new("/users/zoë/RUN/control.sock")));
        assert_ne!(name, pipe_name(Path::new("/users/zoe/run/control.sock")));
        assert!(
            name.starts_with(r"\\.\pipe\highdive-") && name.len() == 34,
            "{name}"
        );
    }
}
