use super::*;

/// Puts `text` on the clipboard the way another program would, with extra formats.
fn other_program(text: Option<&str>, formats: &[(&str, u32)]) {
    let _open = Clipboard::open().unwrap();
    // SAFETY: the clipboard is open for our window.
    unsafe { EmptyClipboard() }.unwrap();
    for (name, value) in formats {
        set(format(name), &value.to_le_bytes()).unwrap();
    }
    if let Some(text) = text {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        set(u32::from(CF_UNICODETEXT.0), &bytes).unwrap();
    }
}

fn powershell(script: &str) -> String {
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Sta", "-Command"])
        .arg(format!(
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; {script}"
        ))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// One test, because there is one clipboard.
#[test]
fn text_crosses_and_marked_content_stays_put() {
    let words = "Zoë خلدون 日本 🎉";
    // Ours is read by other programs, and by us, but is marked to stay out of the history.
    write(words).unwrap();
    assert_eq!(powershell("Get-Clipboard"), words);
    assert_eq!(read().unwrap(), words);
    {
        let _open = Clipboard::open().unwrap();
        for name in ALLOWED {
            assert_eq!(get(format(name), 4), Some(vec![0; 4]), "{name}");
        }
    }
    // Theirs is read too.
    powershell("Set-Clipboard -Value 'from another program'");
    assert_eq!(read().unwrap(), "from another program");

    for marks in [
        &[("ExcludeClipboardContentFromMonitorProcessing", 1)][..],
        &[("Clipboard Viewer Ignore", 1)],
        &[("CanIncludeInClipboardHistory", 0)],
        &[("CanUploadToCloudClipboard", 0)],
    ] {
        other_program(Some("hunter2"), marks);
        let refused = read().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{marks:?}");
    }
    other_program(
        Some("public"),
        &[
            ("CanIncludeInClipboardHistory", 1),
            ("CanUploadToCloudClipboard", 1),
        ],
    );
    assert_eq!(read().unwrap(), "public");
    other_program(None, &[]);
    assert!(read().unwrap_err().to_string().contains("no plain text"));

    other_program(Some(&"خ".repeat(MAX_READ)), &[]);
    let long = read().unwrap();
    assert!(long.starts_with('خ') && long.contains("[Cut here"));
}
