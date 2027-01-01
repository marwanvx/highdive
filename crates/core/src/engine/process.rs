//! Finding and starting the user's own AI programs.
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

#[cfg(unix)]
pub(super) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
pub(super) fn is_executable(path: &Path) -> bool {
    path.is_file()
        && path.extension().is_some_and(|e| {
            ["exe", "cmd", "bat", "com"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        })
}

/// PATH, `~/.local/bin`, `~/.nvm/versions/node/*/bin` and, on Windows, npm's folder: a desktop
/// launcher does not carry the shell's PATH.
/// shortcut: nvm folders are compared as text, so node v9 sorts after v24.
pub(super) fn folders(path: Option<&OsStr>, home: Option<&Path>) -> Vec<PathBuf> {
    // A relative PATH entry would let the current folder supply the program.
    let mut dirs: Vec<PathBuf> = path
        .map(|p| env::split_paths(p).filter(|d| d.is_absolute()).collect())
        .unwrap_or_default();
    if let Some(home) = home {
        dirs.push(home.join(".local/bin"));
        let mut nvm: Vec<PathBuf> = fs::read_dir(home.join(".nvm/versions/node"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("bin"))
            .collect();
        nvm.sort_by(|a, b| b.cmp(a));
        dirs.extend(nvm);
        if cfg!(windows) {
            dirs.push(home.join("AppData/Roaming/npm"));
        }
    }
    dirs
}

/// The first of `dirs` that holds the program. npm installs a `.cmd` shim on Windows.
pub(super) fn first(dirs: &[PathBuf], program: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    dirs.iter()
        .flat_map(|d| endings.iter().map(move |e| d.join(format!("{program}{e}"))))
        .find(|f| is_executable(f))
}

/// The user's home folder, as both programs look for it.
pub(super) fn home() -> Option<PathBuf> {
    if cfg!(windows) {
        env::home_dir()
    } else {
        env::var_os("HOME").map(PathBuf::from)
    }
}

/// The npm shim starts with `env node`, so the folder holding the program (node sits beside it under nvm) goes first.
pub(super) fn child_path(program: &Path, inherited: Option<OsString>) -> OsString {
    let first = program.parent().map(Path::to_path_buf).into_iter();
    let rest = inherited.iter().flat_map(env::split_paths);
    env::join_paths(first.chain(rest)).unwrap_or_default()
}

/// What a helper started, to be ended with it. npm's shim runs `node` under `cmd.exe`, and ending
/// that alone leaves `node` running. Elsewhere the helper is the program itself.
#[cfg(windows)]
pub(super) type Tree = Option<std::os::windows::io::OwnedHandle>;
#[cfg(not(windows))]
pub(super) type Tree = ();

/// Start a helper that must not outlive Highdive, nor the `Tree` given with it.
pub(super) fn spawn(cmd: &mut Command) -> std::io::Result<(tokio::process::Child, Tree)> {
    let child = cmd.spawn()?;
    #[cfg(windows)]
    let tree = match child.raw_handle() {
        // On failure the drop ends the child.
        Some(process) => {
            crate::end_with_highdive(process)?;
            Some(crate::windows::job::job_of_its_own(process)?)
        }
        None => None,
    };
    #[cfg(not(windows))]
    let tree = ();
    Ok((child, tree))
}

/// The program, run from a neutral folder, without a window, and ended with Highdive.
pub(super) fn base(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("PATH", child_path(program, env::var_os("PATH")))
        .current_dir(env::temp_dir())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(::windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        // cmd.exe, which runs npm's shim, would otherwise take a `node` from the current folder.
        .env("NoDefaultCurrentDirectoryInExePath", "1");
    cmd
}

/// Run the program's own sign-in, which opens the browser and ends once the user is done there.
/// shortcut: the program opens that browser itself, so from a Highdive restarted as administrator it
/// has those rights too; start it through the shell if anyone signs in that way.
pub(super) fn sign_in(login: Command) -> std::io::Result<()> {
    let mut login = login.into_std();
    login.stdin(Stdio::null()).stderr(Stdio::inherit());
    // Take its place, so that ending this process ends the sign-in.
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut login));
    #[cfg(not(unix))]
    match login.status()? {
        status if status.success() => Ok(()),
        status => Err(std::io::Error::other(format!(
            "the sign-in ended with {status}"
        ))),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn child_path_starts_with_the_programs_folder() {
        let path = child_path(Path::new("/n/bin/codex"), Some("/usr/bin".into()));
        assert_eq!(path, OsString::from("/n/bin:/usr/bin"));
    }
}
