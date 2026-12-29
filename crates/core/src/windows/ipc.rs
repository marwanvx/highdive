//! The control channel is a named pipe that only the current user can open, never from another
//! computer. The daemon claims the name, which also keeps a second daemon out, and a client checks
//! that the pipe belongs to its own user before it sends anything.
use crate::{
    daemon::pipe_name,
    windows::security::{self, Descriptor},
};
use ::windows::Win32::{
    Foundation::{ERROR_PIPE_BUSY, HANDLE},
    System::{
        Pipes::GetNamedPipeClientProcessId, RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
};
use std::{
    io,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    io::AsyncWriteExt,
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    runtime::Builder,
    signal::windows::{ctrl_break, ctrl_c, ctrl_close},
    time::{sleep, timeout},
};

pub(crate) fn runtime_dir() -> io::Result<PathBuf> {
    let dir = crate::folders::base("XDG_RUNTIME_DIR", "", false)?.join("highdive");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn session() -> io::Result<u32> {
    let mut session = 0;
    // SAFETY: `session` receives the number.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
        .map_err(io::Error::other)?;
    Ok(session)
}

/// The pipe of the daemon in this session. Remote Desktop and Windows Server can sign one account
/// in more than once, and each sign-in has a desktop of its own to be operated.
fn name_of(path: &Path) -> io::Result<String> {
    Ok(format!("{}-{}", pipe_name(path), session()?))
}

pub(crate) struct Lock;

/// Nothing to hold here: the first instance of the pipe is the daemon's claim.
pub(crate) fn lock(_dir: &Path) -> io::Result<Lock> {
    Ok(Lock)
}

pub(crate) struct Listener {
    name: String,
    only_this_user: Descriptor,
    /// Always one instance waiting, so the name is never free for another program to take.
    next: NamedPipeServer,
}

fn instance(name: &str, access: &Descriptor, first: bool) -> io::Result<NamedPipeServer> {
    let mut attributes = access.attributes();
    // Remote clients are rejected by default.
    let mut options = ServerOptions::new();
    options.first_pipe_instance(first);
    // SAFETY: `attributes` and the descriptor it points to live across the call.
    unsafe { options.create_with_security_attributes_raw(name, (&raw mut attributes).cast()) }
}

impl Listener {
    pub(crate) fn bind(path: &Path) -> io::Result<Self> {
        let name = name_of(path)?;
        let user = security::current_user()?;
        // An elevated daemon does what it is told with administrator rights, so only an elevated
        // program may tell it: without the label any program of this user could.
        let label = if security::elevated() == Some(true) {
            "S:(ML;;NW;;;HI)"
        } else {
            ""
        };
        let only_this_user = Descriptor::parse(&format!("O:{user}D:P(A;;GA;;;{user}){label}"))?;
        let next = instance(&name, &only_this_user, true).map_err(|error| {
            if error.kind() == io::ErrorKind::PermissionDenied {
                io::Error::other("already running")
            } else {
                error
            }
        })?;
        Ok(Self {
            name,
            only_this_user,
            next,
        })
    }

    /// The next connection, which the pipe's descriptor limits to this user, and its process.
    pub(crate) async fn accept(&mut self) -> io::Result<(NamedPipeServer, Option<u32>)> {
        loop {
            let connected = self.next.connect().await;
            let new = instance(&self.name, &self.only_this_user, false)?;
            let pipe = std::mem::replace(&mut self.next, new);
            // A client that left again before it was taken.
            if connected.is_err() {
                continue;
            }
            let mut pid = 0;
            // SAFETY: an open pipe handle; `pid` receives the id.
            let known = unsafe {
                GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid).is_ok()
            };
            return Ok((pipe, known.then_some(pid)));
        }
    }
}

/// A pipe is gone with its last handle.
pub(crate) fn unbind(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Connect, and check who owns the pipe before anything is sent. The server is not allowed to
/// act as us: tokio asks for identification only.
pub(crate) async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
    let name = name_of(path)?;
    let until = Instant::now() + Duration::from_secs(2);
    let pipe = loop {
        match ClientOptions::new().open(&name) {
            // Every instance is taken for the moment.
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && Instant::now() < until =>
            {
                sleep(Duration::from_millis(20)).await;
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && only_readable(&name) => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Highdive is running as administrator. Close it and start it normally, or run \
                     this as administrator too.",
                ));
            }
            done => break done?,
        }
    };
    if security::owner(pipe.as_raw_handle())? != security::current_user()? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Highdive's pipe belongs to another user",
        ));
    }
    Ok(pipe)
}

/// Whether the pipe is this user's and may be read, not written: its daemon is elevated and this
/// program is not.
fn only_readable(name: &str) -> bool {
    ClientOptions::new()
        .write(false)
        .open(name)
        .is_ok_and(|pipe| {
            security::owner(pipe.as_raw_handle()).ok() == security::current_user().ok()
        })
}

/// A blocking connection. The pipe lives on a thread of its own, because a caller may be inside an
/// async runtime (a live conversation tells the bar from there), where starting another one panics.
pub(crate) struct Writer {
    lines: Sender<Vec<u8>>,
    written: Receiver<io::Result<()>>,
}

/// Connect and send `first`.
pub(crate) fn writer(path: &Path, first: &[u8]) -> io::Result<Writer> {
    let (lines, waiting) = channel::<Vec<u8>>();
    let (done, written) = channel();
    let path = path.to_owned();
    thread::spawn(move || {
        let opened = Builder::new_current_thread()
            .enable_all()
            .build()
            .and_then(|runtime| {
                let pipe = runtime
                    .block_on(async { timeout(Duration::from_secs(2), connect(&path)).await? })?;
                Ok((runtime, pipe))
            });
        // The pipe is dropped before the runtime it is registered with.
        let (runtime, mut pipe) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let _ = done.send(Err(error));
                return;
            }
        };
        for line in waiting {
            // A daemon that stops reading must cost one second, not hang the recognizer.
            let wrote = runtime
                .block_on(async { timeout(Duration::from_secs(1), pipe.write_all(&line)).await? });
            if done.send(wrote).is_err() {
                return;
            }
        }
    });
    let mut writer = Writer { lines, written };
    io::Write::write_all(&mut writer, first)?;
    Ok(writer)
}

impl io::Write for Writer {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        // When the thread has ended, what it said last, if anything, is the reason.
        let _ = self.lines.send(buffer.to_vec());
        let wrote = self.written.recv();
        wrote.unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into()))?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Ready when the daemon is asked to end: Ctrl+C, Ctrl+Break or its console closing.
pub(crate) fn shutdown() -> io::Result<impl Future<Output = ()>> {
    let (mut c, mut stop, mut close) = (ctrl_c()?, ctrl_break()?, ctrl_close()?);
    Ok(async move {
        tokio::select! {
            _ = c.recv() => (),
            _ = stop.recv() => (),
            _ = close.recv() => (),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{EndKind, Ended, Jobs, TaskEvent};
    use ::windows::Win32::{
        Security::{
            Authorization::ConvertStringSidToSidW, DuplicateTokenEx, GetLengthSid,
            ImpersonateAnonymousToken, ImpersonateLoggedOnUser, PSID, RevertToSelf,
            SID_AND_ATTRIBUTES, SecurityImpersonation, SetTokenInformation, TOKEN_ADJUST_DEFAULT,
            TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
            TokenImpersonation, TokenIntegrityLevel,
        },
        System::{
            Console::{
                AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
                SetConsoleCtrlHandler,
            },
            Threading::{
                CREATE_NEW_CONSOLE, GetCurrentProcess, GetCurrentThread, OpenProcessToken,
            },
        },
    };
    use ::windows::core::w;
    use std::{
        fs,
        io::{BufRead, BufReader, Write as _},
        os::windows::{fs::OpenOptionsExt, process::CommandExt},
        process::{Child, Command, Stdio},
    };
    use tokio::{io::AsyncReadExt, runtime::Runtime};

    #[test]
    fn a_line_can_be_sent_from_inside_an_async_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let served = path.clone();
        let (ready, bound) = channel();
        let server = thread::spawn(move || {
            runtime().block_on(async {
                let mut listener = Listener::bind(&served).unwrap();
                ready.send(()).unwrap();
                let (mut pipe, _) = listener.accept().await.unwrap();
                let mut said = String::new();
                // The client's end of the pipe closing may be reported as an error.
                let _ = pipe.read_to_string(&mut said).await;
                said
            })
        });
        bound.recv().unwrap();
        // As a live conversation does when it tells the bar that it is ready.
        runtime().block_on(async {
            let mut pipe = writer(&path, b"first\n").unwrap();
            pipe.write_all(b"second\n").unwrap();
        });
        assert_eq!(server.join().unwrap(), "first\nsecond\n");
    }

    fn runtime() -> Runtime {
        Builder::new_current_thread().enable_all().build().unwrap()
    }

    /// Whether the anonymous identity, standing for anyone who is not us, may open this pipe even
    /// just to read it.
    fn anonymous_may_read(name: &str) -> io::Result<()> {
        let name = name.to_owned();
        std::thread::spawn(move || {
            // SAFETY: changes only this thread's identity, and is undone below.
            unsafe { ImpersonateAnonymousToken(GetCurrentThread()) }.unwrap();
            let opened = fs::File::options().read(true).open(name).map(drop);
            // SAFETY: back to the process's own identity.
            unsafe { RevertToSelf() }.unwrap();
            opened
        })
        .join()
        .unwrap()
    }

    #[test]
    fn only_the_current_user_may_open_the_pipe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let runtime = runtime();
        let _guard = runtime.enter();
        let listener = Listener::bind(&path).unwrap();
        // One account signed in twice has two daemons.
        let this = format!("-{}", session().unwrap());
        assert!(listener.name.ends_with(&this), "{}", listener.name);
        let described = security::describe(listener.next.as_raw_handle()).unwrap();
        println!("pipe: {described}");
        // One entry, and it names the owner.
        assert_eq!(described.matches('(').count(), 1, "{described}");
        assert!(described.contains("D:P(A;;"), "{described}");
        let error = anonymous_may_read(&listener.name).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        // The check can tell: a pipe with the default descriptor lets that identity read.
        let open = format!("{}-default", listener.name);
        let _default = ServerOptions::new().create(&open).unwrap();
        anonymous_may_read(&open).unwrap();
    }

    /// Give this thread the integrity of a program started without administrator rights.
    fn as_a_normal_program<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(move || {
            let (mut own, mut lowered) = (HANDLE::default(), HANDLE::default());
            let mut medium = PSID::default();
            // SAFETY: each handle and the SID receive what the next call takes; the label is as
            // long as the length passed with it. Only this thread changes, and it then ends.
            unsafe {
                OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE, &mut own).unwrap();
                DuplicateTokenEx(
                    own,
                    TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_ADJUST_DEFAULT,
                    None,
                    SecurityImpersonation,
                    TokenImpersonation,
                    &mut lowered,
                )
                .unwrap();
                ConvertStringSidToSidW(w!("S-1-16-8192"), &mut medium).unwrap();
                let label = TOKEN_MANDATORY_LABEL {
                    // SE_GROUP_INTEGRITY
                    Label: SID_AND_ATTRIBUTES {
                        Sid: medium,
                        Attributes: 0x20,
                    },
                };
                SetTokenInformation(
                    lowered,
                    TokenIntegrityLevel,
                    (&raw const label).cast(),
                    size_of_val(&label) as u32 + GetLengthSid(medium),
                )
                .unwrap();
                ImpersonateLoggedOnUser(lowered).unwrap();
            }
            work()
        })
        .join()
        .unwrap()
    }

    #[test]
    fn a_normal_program_is_told_that_highdive_runs_as_administrator() {
        assert_eq!(
            security::elevated(),
            Some(true),
            "needs an elevated test run"
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let server = runtime();
        let _guard = server.enter();
        let listener = Listener::bind(&path).unwrap();
        // What the label is for: without it such a program may write to the pipe.
        let user = security::current_user().unwrap();
        let unlabelled = Descriptor::parse(&format!("O:{user}D:P(A;;GA;;;{user})")).unwrap();
        let open = format!("{}-unlabelled", listener.name);
        let _other = instance(&open, &unlabelled, true).unwrap();
        let writable = as_a_normal_program(move || {
            fs::File::options()
                .read(true)
                .write(true)
                .open(open)
                .map(drop)
        });
        // Past the harness's capture, so that a passing run shows what Windows does by itself.
        writeln!(
            std::io::stderr(),
            "an unlabelled pipe of an elevated daemon, written to normally: {writable:?}"
        )
        .unwrap();
        let error =
            as_a_normal_program(move || runtime().block_on(connect(&path)).map(drop).unwrap_err());
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        assert!(error.to_string().contains("as administrator"), "{error}");
    }

    #[test]
    fn a_pipe_another_owner_created_first_is_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        runtime().block_on(async {
            // Owned by the Administrators group, not by this user, and open to everyone.
            let theirs = Descriptor::parse("O:BAD:(A;;GA;;;WD)").unwrap();
            let mut squatter = instance(&name_of(&path).unwrap(), &theirs, true)
                .expect("needs an elevated test run, as on CI");
            let heard = async {
                squatter.connect().await.unwrap();
                let mut heard = Vec::new();
                // The client hangs up; a broken pipe ends the read.
                let _ = squatter.read_to_end(&mut heard).await;
                heard
            };
            let (heard, asked) = tokio::join!(heard, crate::halt_at(&path, false));
            assert_eq!(asked.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert!(heard.is_empty(), "sent to a stranger: {heard:?}");
            let second = Listener::bind(&path).err().expect("took a claimed name");
            assert_eq!(second.to_string(), "already running");
        });
    }

    struct Daemon(Child);

    impl Drop for Daemon {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    const DAEMON: &str = "HIGHDIVE_TEST_DAEMON";
    const INTERRUPT: &str = "HIGHDIVE_TEST_INTERRUPT";
    const TEST: &str = "ipc::tests::the_daemon_answers_refuses_a_second_and_ends_on_ctrl_c";

    /// The stand-in agent answers each request with its text; "wait" lasts until cancelled.
    fn worker(mut jobs: Jobs) {
        while let Some(job) = jobs.queue.blocking_recv() {
            if job.request == "wait" {
                let _ = job.cancel.blocking_recv();
                eprintln!("cancelled");
                continue;
            }
            let _ = job.events.send(TaskEvent::End(Ended {
                kind: EndKind::Done,
                text: job.request,
                success: true,
            }));
        }
    }

    fn myself(role: &str, value: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", TEST, "--nocapture"])
            .env(role, value);
        command
    }

    #[test]
    fn the_daemon_answers_refuses_a_second_and_ends_on_ctrl_c() {
        if let Some(dir) = std::env::var_os(DAEMON) {
            // SAFETY: restores Ctrl+C, which a parent may have switched off for its children.
            unsafe { SetConsoleCtrlHandler(None, false) }.unwrap();
            crate::run_in(Path::new(&dir), worker).unwrap();
            return;
        }
        if let Ok(pid) = std::env::var(INTERRUPT) {
            // Ctrl+C reaches everything on a console, so it is pressed from the daemon's own.
            // SAFETY: plain console calls; this process exists only to make them.
            unsafe {
                let _ = FreeConsole();
                AttachConsole(pid.parse().unwrap()).unwrap();
                SetConsoleCtrlHandler(None, true).unwrap();
                GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0).unwrap();
            }
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sock");
        let daemon = || {
            let mut command = myself(DAEMON, dir.path());
            command
                .env("XDG_CONFIG_HOME", dir.path())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NEW_CONSOLE.0);
            command
        };
        let mut first = Daemon(daemon().spawn().unwrap());
        let mut said = BufReader::new(first.0.stderr.take().unwrap())
            .lines()
            .map(Result::unwrap);
        let mut until = |wanted: &str| {
            assert!(
                said.any(|line| line.contains(wanted)),
                "never said {wanted:?}"
            );
        };
        until("highdive ready");

        runtime().block_on(async {
            let ended = crate::ask_at(&path, "héllo 鍵", |_| {}, |_| None);
            let ended = timeout(Duration::from_secs(10), ended).await;
            assert_eq!(ended.unwrap().unwrap().text, "héllo 鍵");
            assert!(!crate::halt_at(&path, false).await.unwrap());
            // A client that hangs up cancels its task.
            let mut client = connect(&path).await.unwrap();
            client
                .write_all(b"{\"command\":\"ask\",\"request\":\"wait\"}\n")
                .await
                .unwrap();
            sleep(Duration::from_millis(500)).await;
        });
        until("cancelled");
        // A frame over the limit ends the connection.
        runtime().block_on(async {
            let mut client = connect(&path).await.unwrap();
            let endless = [b' '; crate::task::MAX_REQUEST_FRAME];
            client.write_all(&endless).await.unwrap();
            let mut byte = [0];
            let read = timeout(Duration::from_secs(10), client.read(&mut byte)).await;
            assert!(matches!(read.unwrap(), Ok(0) | Err(_)));
        });

        let second = daemon().output().unwrap();
        assert!(!second.status.success(), "a second daemon stayed");
        let why = String::from_utf8_lossy(&second.stderr);
        assert!(why.contains("already running"), "{why}");

        // Written in this user's temporary folder: nobody else is let in.
        let file = fs::File::options()
            .access_mode(0x0002_0000) // READ_CONTROL
            .open(dir.path().join("highdive/config.toml"))
            .unwrap();
        only_this_user_and_the_system(&security::describe(file.as_raw_handle()).unwrap());

        let pressed = myself(INTERRUPT, first.0.id().to_string())
            .status()
            .unwrap();
        assert!(pressed.success());
        let until = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = first.0.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < until, "Ctrl+C did not end the daemon");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(status.success(), "{status}");
    }

    /// No entry for Everyone, Users, Authenticated Users, the interactive user, guests or
    /// anonymous.
    fn only_this_user_and_the_system(described: &str) {
        println!("{described}");
        for broad in ["WD", "BU", "AU", "IU", "BG", "AN"] {
            assert!(
                !described.contains(&format!(";;;{broad})")),
                "{broad} in {described}"
            );
        }
    }

    #[test]
    fn the_folders_highdive_writes_to_are_private_to_the_user() {
        for roams in [true, false] {
            let folder = crate::windows::known_folder(roams).unwrap();
            let folder = fs::File::options()
                .access_mode(0x0002_0000) // READ_CONTROL
                // Needed to open a folder at all.
                .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
                .open(folder)
                .unwrap();
            only_this_user_and_the_system(&security::describe(folder.as_raw_handle()).unwrap());
        }
    }
}
