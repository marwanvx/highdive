//! The desktop's accessibility settings the bar follows: text size, high contrast, reduced motion.
//! They are read from GNOME's settings (`gsettings`); anything unreadable means the plain defaults.
use std::{process::Command, sync::mpsc, thread, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    /// Text scaling factor, kept within what the bar's layout can hold.
    pub text_scale: f64,
    pub high_contrast: bool,
    /// False when the user turned animations off.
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

fn get(schema: &'static str, key: &'static str) -> String {
    // A broken dconf must not hold the bar: a second is far more than gsettings ever needs.
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let out = Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let _ = tx.send(out);
    });
    rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
}

/// The settings now in effect.
pub fn read() -> Appearance {
    parse(
        &get("org.gnome.desktop.interface", "text-scaling-factor"),
        &get("org.gnome.desktop.a11y.interface", "high-contrast"),
        &get("org.gnome.desktop.interface", "enable-animations"),
    )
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
    fn anything_unreadable_is_the_default_and_the_scale_stays_in_bounds() {
        assert_eq!(parse("", "", ""), Appearance::default());
        assert_eq!(parse("nan", "maybe", "1"), Appearance::default());
        assert_eq!(parse("9.0", "", "").text_scale, MAX_SCALE);
        assert_eq!(parse("0.1", "", "").text_scale, MIN_SCALE);
        assert_eq!(parse("inf", "", "").text_scale, 1.0);
    }
}
