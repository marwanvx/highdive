//! The desktop's accessibility settings the bar follows: text size, high contrast, reduced motion.
//! They are read from GNOME's settings (`gsettings`); anything unreadable means the plain defaults.
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    /// Text scaling factor, kept within what the bar's layout can hold.
    pub text_scale: f64,
    pub high_contrast: bool,
    pub animations: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            text_scale: 1.0,
            high_contrast: false,
            animations: true,
        }
    }
}

pub const MIN_SCALE: f64 = 0.75;
pub const MAX_SCALE: f64 = 2.0;

/// The values `gsettings get` printed for the scaling factor, high contrast and animations.
pub fn parse(scale: &str, contrast: &str, animations: &str) -> Appearance {
    let flag = |text: &str, default: bool| match text.trim() {
        "true" => true,
        "false" => false,
        _ => default,
    };
    Appearance {
        text_scale: scale
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|s| s.is_finite())
            .map_or(1.0, |s| s.clamp(MIN_SCALE, MAX_SCALE)),
        high_contrast: flag(contrast, false),
        animations: flag(animations, true),
    }
}

/// What Windows says: its text size in percent (absent until the user changes it), high contrast and
/// animations.
pub fn windows(text_percent: Option<u32>, high_contrast: bool, animations: bool) -> Appearance {
    Appearance {
        text_scale: (f64::from(text_percent.unwrap_or(100)) / 100.0).clamp(MIN_SCALE, MAX_SCALE),
        high_contrast,
        animations,
    }
}

/// What `command` prints, or nothing when it fails or is still running after `limit`: then it is killed
/// and reaped, so a broken dconf leaves no process behind.
fn run(mut command: Command, limit: Duration) -> String {
    let Ok(mut child) = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return String::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        return String::new();
    };
    let reader = thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let end = Instant::now() + limit;
    let finished = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let text = reader.join().unwrap_or_default();
    if finished { text } else { String::new() }
}

fn get(schema: &'static str, key: &'static str) -> String {
    // A second is far more than gsettings ever needs.
    let mut command = Command::new("gsettings");
    command.args(["get", schema, key]);
    run(command, Duration::from_secs(1))
}

pub fn read() -> Appearance {
    thread::scope(|scope| {
        let ask = |schema, key| scope.spawn(move || get(schema, key));
        let text = ask("org.gnome.desktop.interface", "text-scaling-factor");
        let contrast = ask("org.gnome.desktop.a11y.interface", "high-contrast");
        let animations = ask("org.gnome.desktop.interface", "enable-animations");
        let said = |answer: thread::ScopedJoinHandle<'_, String>| answer.join().unwrap_or_default();
        parse(&said(text), &said(contrast), &said(animations))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_gsettings_prints_is_understood() {
        assert_eq!(
            parse("1.25\n", "true\n", "false\n"),
            Appearance {
                text_scale: 1.25,
                high_contrast: true,
                animations: false,
            }
        );
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs sh and /proc")]
    fn a_command_that_outlives_its_limit_is_killed_and_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let mut hung = Command::new("sh");
        hung.args([
            "-c",
            r#"echo $$ > "$1"; echo partial; exec sleep 30"#,
            "fixture",
        ])
        .arg(&pid);
        let start = Instant::now();
        assert_eq!(run(hung, Duration::from_millis(500)), "");
        assert!(start.elapsed() < Duration::from_secs(5));
        let pid: u32 = std::fs::read_to_string(&pid)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(
            !std::path::Path::new("/proc").join(pid.to_string()).exists(),
            "the child is still there"
        );
        let mut quick = Command::new("echo");
        quick.arg("1.25");
        assert_eq!(run(quick, Duration::from_secs(5)), "1.25\n");
        assert_eq!(run(Command::new("false"), Duration::from_secs(5)), "");
    }

    #[test]
    fn windows_text_size_is_a_percentage_within_bounds() {
        assert_eq!(windows(None, false, true), Appearance::default());
        assert_eq!(windows(Some(150), true, false).text_scale, 1.5);
        assert_eq!(windows(Some(225), false, true).text_scale, MAX_SCALE);
        assert_eq!(windows(Some(0), false, true).text_scale, MIN_SCALE);
    }

    #[test]
    fn anything_unreadable_is_the_default_and_the_scale_stays_in_bounds() {
        assert_eq!(parse("", "", ""), Appearance::default());
        assert_eq!(parse("nan", "maybe", "1"), Appearance::default());
        assert_eq!(parse("9.0", "", "").text_scale, MAX_SCALE);
        assert_eq!(parse("0.1", "", "").text_scale, MIN_SCALE);
        assert_eq!(parse("inf", "", "").text_scale, 1.0);
    }
}
