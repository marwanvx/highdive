//! Highdive's helper processes are kept in one job object. Windows ends a job's processes when the
//! last handle to it closes, which happens when Highdive ends, however it ends. Apps opened for
//! the user are never put in it.
use ::windows::{
    Win32::{
        Foundation::{HANDLE, STILL_ACTIVE},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
                JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{CREATE_BREAKAWAY_FROM_JOB, GetExitCodeProcess},
        },
    },
    core::PCWSTR,
};
use std::{
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    sync::OnceLock,
};

fn create(limit: JOB_OBJECT_LIMIT) -> io::Result<OwnedHandle> {
    // SAFETY: no name and no attributes, so the handle is private and not inherited.
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io::Error::other)?;
    // SAFETY: the call succeeded, so this is an open handle that nothing else closes.
    let job = unsafe { OwnedHandle::from_raw_handle(job.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | limit;
    // SAFETY: the pointer and size describe `limits`, the structure this class takes.
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    }
    .map_err(io::Error::other)?;
    Ok(job)
}

/// End this helper, and whatever it starts, when Highdive ends. `process` is the handle of a child
/// just started.
/// shortcut: what the helper starts before this call escapes the job; the standard library cannot
/// yet create a process inside one.
pub fn end_with_highdive(process: RawHandle) -> io::Result<()> {
    static JOB: OnceLock<OwnedHandle> = OnceLock::new();
    let job = match JOB.get() {
        Some(job) => job,
        None => {
            // Only what asks to leave does: see `start_apart`.
            let new = create(JOB_OBJECT_LIMIT_BREAKAWAY_OK)?;
            JOB.get_or_init(|| new)
        }
    };
    assign(job, process)
}

/// Start a program that is to outlive Highdive: the installer, which ends Highdive to replace it.
/// Fails, starting nothing, when a job this process is in lets nothing leave.
pub fn start_apart(command: &mut Command) -> io::Result<Child> {
    command.creation_flags(CREATE_BREAKAWAY_FROM_JOB.0).spawn()
}

/// A job of its own for one helper, inside Highdive's: dropping it ends the helper and whatever it
/// started, which ending the helper alone does not.
pub(crate) fn job_of_its_own(process: RawHandle) -> io::Result<OwnedHandle> {
    let job = create(JOB_OBJECT_LIMIT::default())?;
    assign(&job, process)?;
    Ok(job)
}

fn assign(job: &OwnedHandle, process: RawHandle) -> io::Result<()> {
    // SAFETY: both are open handles; a wrong one makes the call fail.
    let assigned =
        unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(process)) };
    assigned.or_else(|error| {
        let mut code = 0;
        // SAFETY: `code` receives the exit code.
        let ended = unsafe { GetExitCodeProcess(HANDLE(process), &mut code) }.is_ok()
            && code != STILL_ACTIVE.0 as u32;
        // A helper that has already finished needs no job.
        if ended {
            Ok(())
        } else {
            Err(io::Error::other(error))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
            WaitForSingleObject,
        },
    };
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
        time::Duration,
    };

    /// Held from before the parent dies, so the id cannot be taken over by another process.
    fn open(pid: u32) -> OwnedHandle {
        // SAFETY: plain call; the result is owned at once.
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid).unwrap();
            OwnedHandle::from_raw_handle(process.0)
        }
    }

    fn ends_within(process: &OwnedHandle, limit: Duration) -> bool {
        // SAFETY: the handle is open and may be waited on.
        let waited = unsafe {
            WaitForSingleObject(HANDLE(process.as_raw_handle()), limit.as_millis() as u32)
        };
        assert!(
            waited == WAIT_OBJECT_0 || waited == WAIT_TIMEOUT,
            "{waited:?}"
        );
        waited == WAIT_OBJECT_0
    }

    fn sleeper() -> Command {
        let mut ping = Command::new("ping");
        ping.args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null());
        ping
    }

    fn after(mark: &str, from: impl std::io::Read) -> String {
        BufReader::new(from)
            .lines()
            .map(Result::unwrap)
            .find_map(|line| line.split_once(mark).map(|(_, rest)| rest.to_owned()))
            .expect("the line never came")
    }

    // Neither stand-in waits for its children: they are ended first.
    #[allow(clippy::zombie_processes)]
    #[test]
    fn only_what_is_started_apart_outlives_highdive() {
        const ROLE: &str = "HIGHDIVE_TEST_APART";
        let stand_in = |role: &str| {
            let mut test = Command::new(std::env::current_exe().unwrap());
            test.args([
                "--exact",
                "windows::job::tests::only_what_is_started_apart_outlives_highdive",
                "--nocapture",
            ])
            .env(ROLE, role)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
            test
        };
        match std::env::var(ROLE).as_deref() {
            // The bar: once it is in the job, it starts the installer and another helper.
            Ok("bar") => {
                std::io::stdin().read_line(&mut String::new()).unwrap();
                let installer = start_apart(&mut sleeper()).unwrap();
                let helper = sleeper().spawn().unwrap();
                println!("pids {} {}", installer.id(), helper.id());
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_secs(60));
                return;
            }
            Ok(_) => {
                let mut bar = stand_in("bar").spawn().unwrap();
                end_with_highdive(bar.as_raw_handle()).unwrap();
                bar.stdin.take().unwrap().write_all(b"go\n").unwrap();
                println!("pids {}", after("pids ", bar.stdout.take().unwrap()));
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_secs(60));
                return;
            }
            Err(_) => {}
        }
        let mut highdive = stand_in("highdive").spawn().unwrap();
        let pids = after("pids ", highdive.stdout.take().unwrap());
        let [installer, helper]: [OwnedHandle; 2] = pids
            .split_whitespace()
            .map(|pid| open(pid.parse().unwrap()))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        highdive.kill().unwrap();
        highdive.wait().unwrap();
        let ended = ends_within(&helper, Duration::from_secs(5));
        let stayed = !ends_within(&installer, Duration::from_secs(1));
        // SAFETY: the handle was opened with the right to terminate.
        let _ = unsafe { TerminateProcess(HANDLE(installer.as_raw_handle()), 0) };
        assert!(ended, "a helper outlived Highdive");
        assert!(stayed, "the installer was ended with Highdive");
    }

    // The stand-in never waits for its children: it is ended first.
    #[allow(clippy::zombie_processes)]
    #[test]
    fn helpers_end_with_highdive_and_opened_apps_stay() {
        const ROLE: &str = "HIGHDIVE_TEST_JOB";
        if std::env::var_os(ROLE).is_some() {
            // The stand-in for Highdive. Its helper is a shim that starts another program, as
            // npm's codex.cmd does.
            let mut helper = Command::new("cmd")
                // Without spaces, so cmd.exe sees no quotes to reinterpret.
                .args(["/d", "/c", "powershell", "-NoProfile", "-Command"])
                .arg("Write-Output('inner='+$PID);Start-Sleep(60)")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            end_with_highdive(helper.as_raw_handle()).unwrap();
            let inner = after("inner=", helper.stdout.take().unwrap());
            let app = sleeper().spawn().unwrap();
            println!("pids {} {inner} {}", helper.id(), app.id());
            std::io::stdout().flush().unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let mut highdive = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::job::tests::helpers_end_with_highdive_and_opened_apps_stay",
                "--nocapture",
            ])
            .env(ROLE, "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pids = after("pids ", highdive.stdout.take().unwrap());
        let [helper, inner, app]: [OwnedHandle; 3] = pids
            .split_whitespace()
            .map(|pid| open(pid.parse().unwrap()))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert!(!ends_within(&helper, Duration::ZERO) && !ends_within(&inner, Duration::ZERO));
        // Ended from outside, as a crash or Task Manager would: nothing of it gets to run.
        highdive.kill().unwrap();
        highdive.wait().unwrap();
        let limit = Duration::from_secs(5);
        assert!(ends_within(&helper, limit), "the helper outlived Highdive");
        assert!(
            ends_within(&inner, limit),
            "what the helper started lived on"
        );
        let stayed = !ends_within(&app, Duration::from_secs(1));
        // SAFETY: the handle was opened with the right to terminate.
        unsafe { TerminateProcess(HANDLE(app.as_raw_handle()), 0) }.unwrap();
        assert!(stayed, "the opened app was ended too");
    }
}
