//! Windows' own dangers, as plain logic over what its adapter reports, so every system tests it.
use super::Window;

/// Window classes of the console host, which shows any console program under whatever name, of Windows
/// Terminal, and of terminals that keep their class when renamed.
const TERMINAL_CLASSES: &[&str] = &[
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "VirtualConsoleClass", // ConEmu
    "mintty",
    "PuTTY",
];
/// Package family names of the terminals Microsoft ships as packaged apps.
const TERMINAL_PACKAGES: &[&str] = &[
    "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
    "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe",
    "Microsoft.WindowsTerminalCanary_8wekyb3d8bbwe",
    "Microsoft.PowerShell_8wekyb3d8bbwe",
    "Microsoft.PowerShell-LTS_8wekyb3d8bbwe",
    "Microsoft.PowerShellPreview_8wekyb3d8bbwe",
];
/// Program file names without `.exe`.
const TERMINAL_PROGRAMS: &[&str] = &[
    "cmd",
    "powershell",
    "powershell_ise",
    "pwsh",
    "windowsterminal",
    "wt",
    "openconsole",
    "conhost",
    "wsl",
    "bash",
    "mintty",
    "putty",
    "alacritty",
    "wezterm",
    "wezterm-gui",
    "conemu",
    "conemu64",
    "conemuc",
    "conemuc64",
    "cmder",
    "tabby",
    "hyper",
    "kitty",
    "warp",
    "rio",
    "ghostty",
    "termius",
    "mobaxterm",
    "securecrt",
    "xshell",
    "ttermpro",
    "git-bash",
    "nu",
    "fluentterminal.app",
];
/// The Start menu and Windows search: a command typed there runs on Enter, so typing there is like typing into
/// a terminal. Program file names of their windows, across Windows versions.
const LAUNCHER_PROGRAMS: &[&str] = &[
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "searchui.exe",
];
/// Extensions of files that run or install something when opened. PATHEXT and the registered
/// handler add to these and never take away.
pub(super) const PROGRAM_EXTENSIONS: &[&str] = &[
    "com",
    "exe",
    "bat",
    "cmd",
    "scr",
    "pif",
    "cpl",
    "msc",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "wsc",
    "hta",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "psc1",
    "py",
    "pyw",
    "sh",
    "jar",
    "msi",
    "msp",
    "mst",
    "msu",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "gadget",
    "diagcab",
    "settingcontent-ms",
    "lnk",
    "url",
    "reg",
    "inf",
    // The rest of what Outlook blocks and Windows calls high-risk, and the files that point Explorer
    // or a viewer at a server: opening them installs, mounts, runs or signs in somewhere.
    "ade",
    "adp",
    "app",
    "apk",
    "appcontent-ms",
    "asp",
    "aspx",
    "asx",
    "bas",
    "bgi",
    "cab",
    "cdxml",
    "cer",
    "chm",
    "cnt",
    "crt",
    "csh",
    "der",
    "fxp",
    "grp",
    "hlp",
    "hpj",
    "htc",
    "img",
    "ins",
    "iso",
    "isp",
    "its",
    "jnlp",
    "ksh",
    "library-ms",
    "mad",
    "maf",
    "mag",
    "mam",
    "maq",
    "mar",
    "mas",
    "mat",
    "mau",
    "mav",
    "maw",
    "mcf",
    "mda",
    "mdb",
    "mde",
    "mdt",
    "mdw",
    "mdz",
    "mht",
    "mhtml",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
    "ops",
    "osd",
    "pcd",
    "pl",
    "plg",
    "prf",
    "prg",
    "printerexport",
    "ps2",
    "ps2xml",
    "psc2",
    "psdm1",
    "pssc",
    "pst",
    "pyc",
    "pyo",
    "pyz",
    "pyzw",
    "scf",
    "sct",
    "search-ms",
    "shb",
    "shs",
    "theme",
    "udl",
    "vb",
    "vbp",
    "vhd",
    "vhdx",
    "vsmacros",
    "vss",
    "vst",
    "vsw",
    "webpnp",
    "website",
    "ws",
    "wsb",
    "xbap",
    "xll",
    "xnk",
    "searchconnector-ms",
    "themepack",
    "deskthemepack",
    "vsix",
    "rdp",
];

/// What Windows makes of the last part of a path: letter case and trailing dots and spaces do not
/// count, and a `:` begins a stream, which is judged as a name of its own.
fn names(path: &str) -> impl Iterator<Item = String> {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .split(':')
        .map(|part| part.trim_end_matches(['.', ' ']).to_lowercase())
}

pub(super) fn terminal(window: &Window) -> bool {
    let one_of =
        |value: &str, list: &[&str]| list.iter().any(|item| value.eq_ignore_ascii_case(item));
    one_of(&window.class, TERMINAL_CLASSES)
        || one_of(&window.package, TERMINAL_PACKAGES)
        || names(&window.app)
            .any(|name| TERMINAL_PROGRAMS.contains(&name.strip_suffix(".exe").unwrap_or(&name)))
}

pub(super) fn launcher_window(window: &Window) -> bool {
    LAUNCHER_PROGRAMS
        .iter()
        .any(|program| window.app.eq_ignore_ascii_case(program))
}

/// A window with a box that runs what is typed, for when nothing says which control has the keyboard:
/// File Explorer's address bar, the Run dialog and Task Manager's "Run new task".
pub(super) fn may_run_typed(window: &Window) -> bool {
    let app = |name| window.app.eq_ignore_ascii_case(name);
    window.class.eq_ignore_ascii_case("CabinetWClass")
        || window.class == "#32770" && (app("explorer.exe") || app("taskmgr.exe"))
}

/// Win+R (run a command) and Win+X (system menu). Evdev: Win 125/126, R 19 and X 45 where a US
/// layout has them; `layout` adds where the target's own layout has them.
pub(super) fn run_chord(codes: &[u32], layout: &[u32]) -> bool {
    codes.split_last().is_some_and(|(key, mods)| {
        mods.iter().any(|m| matches!(m, 125 | 126))
            && (matches!(key, 19 | 45) || layout.contains(key))
    })
}

/// Whether opening this file runs code. `pathext` is the PATHEXT variable and `command` the open
/// command registered for the file's type, when there is one.
pub fn runs_code(file: &str, pathext: &str, command: Option<&str>) -> bool {
    // A handler that starts the file itself, or passes arguments on to it as to a script.
    let executes = command.is_some_and(|command| {
        let start = command.trim_start().trim_start_matches('"');
        start.starts_with("%1")
            || start.to_ascii_lowercase().starts_with("%l")
            || command.contains("%*")
    });
    executes
        || names(file).any(|name| {
            name.rsplit_once('.').is_some_and(|(_, extension)| {
                PROGRAM_EXTENSIONS.contains(&extension)
                    || pathext.split(';').any(|listed| {
                        listed.trim().trim_start_matches('.').to_lowercase() == extension
                    })
            })
        })
}
