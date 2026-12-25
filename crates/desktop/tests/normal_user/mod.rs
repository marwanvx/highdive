//! Runs one of this test program's own tests with the rights of a standard user: the administrator group switched
//! off and the integrity level lowered to medium, which is what an ordinary account's programs have.

use std::{fs::File, os::windows::io::AsRawHandle};
use windows::{
    Win32::{
        Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
                SDDL_REVISION_1,
            },
            CreateRestrictedToken, GetLengthSid, GetSecurityDescriptorDacl, LUA_TOKEN,
            PSECURITY_DESCRIPTOR, PSID, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ALL_ACCESS,
            TOKEN_DEFAULT_DACL, TOKEN_MANDATORY_LABEL, TokenDefaultDacl, TokenIntegrityLevel,
        },
        System::Threading::{
            CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
            PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
            TerminateProcess, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    },
    core::{Owned, PWSTR, w},
};

fn standard_user_token() -> Owned<HANDLE> {
    // SAFETY: each handle is owned; the label points at a SID that outlives the call (and the test process, which
    // never frees it).
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own).unwrap();
        let own = Owned::new(own);
        let mut token = HANDLE::default();
        CreateRestrictedToken(*own, LUA_TOKEN, None, None, None, &mut token).unwrap();
        let token = Owned::new(token);
        let mut medium = PSID::default();
        ConvertStringSidToSidW(w!("S-1-16-8192"), &mut medium).unwrap();
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: medium,
                // SE_GROUP_INTEGRITY
                Attributes: 0x20,
            },
        };
        // What an elevated process makes is open to administrators only, which this token no longer is: without
        // another default the new process could not open even its own pipes.
        let mut everyone = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:(A;;GA;;;WD)"),
            SDDL_REVISION_1,
            &mut everyone,
            None,
        )
        .unwrap();
        let mut dacl = TOKEN_DEFAULT_DACL::default();
        let (mut present, mut defaulted) = Default::default();
        GetSecurityDescriptorDacl(
            everyone,
            &mut present,
            &mut dacl.DefaultDacl,
            &mut defaulted,
        )
        .unwrap();
        SetTokenInformation(
            *token,
            TokenDefaultDacl,
            (&raw const dacl).cast(),
            size_of::<TOKEN_DEFAULT_DACL>() as u32,
        )
        .unwrap();
        SetTokenInformation(
            *token,
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(medium),
        )
        .unwrap();
        token
    }
}

/// Fails unless the named test passes in the lowered process; its output is printed.
pub fn run(test: &str, environment: &[(&str, String)]) {
    let token = standard_user_token();
    let log = std::env::temp_dir().join(format!("highdive-{test}-{}.log", std::process::id()));
    let file = File::create(&log).unwrap();
    let output = HANDLE(file.as_raw_handle());
    let program = std::env::current_exe().unwrap();
    let mut command: Vec<u16> = format!(
        "\"{}\" --exact {test} --ignored --nocapture --test-threads=1",
        program.display()
    )
    .encode_utf16()
    .chain([0])
    .collect();
    for (name, value) in environment {
        // SAFETY: the tests run one at a time, and no other thread of theirs reads the environment meanwhile.
        unsafe { std::env::set_var(name, value) };
    }
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdOutput: output,
        hStdError: output,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: the pointers are to locals that outlive the call, and the command line is writable and closed by zero.
    let (ended, code) = unsafe {
        SetHandleInformation(output, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        // The child takes the foreground for its own window.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        CreateProcessAsUserW(
            Some(*token),
            None,
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            true,
            PROCESS_CREATION_FLAGS(0),
            None,
            None,
            &start,
            &mut process,
        )
        .unwrap();
        let handle = Owned::new(process.hProcess);
        let _thread = Owned::new(process.hThread);
        let ended = WaitForSingleObject(*handle, 600_000) == WAIT_OBJECT_0;
        if !ended {
            let _ = TerminateProcess(*handle, 1);
        }
        let mut code = 1;
        GetExitCodeProcess(*handle, &mut code).unwrap();
        (ended, code)
    };
    for (name, _) in environment {
        // SAFETY: as above.
        unsafe { std::env::remove_var(name) };
    }
    drop(file);
    let output = std::fs::read_to_string(&log).unwrap_or_default();
    println!("--- {test} as a standard user ---\n{output}---");
    let _ = std::fs::remove_file(&log);
    assert!(ended, "the lowered process did not finish");
    assert_eq!(code, 0, "{test} failed as a standard user");
}
