//! How the bar's subtitles look: colour, background and size inside fixed bounds, so a request such as
//! "bigger yellow text on black" can never produce text nobody can read.

pub const MIN_SIZE: u32 = 14;
pub const MAX_SIZE: u32 = 48;
/// WCAG AA for normal text.
pub const MIN_CONTRAST: f64 = 4.5;

/// The colours a request may name; config.toml may hold any other `#rrggbb` that passes [`SubtitleStyle::check`].
pub const PALETTE: [(&str, &str); 10] = [
    ("white", "#ffffff"),
    ("yellow", "#ffe14d"),
    ("cyan", "#5fe0ff"),
    ("green", "#63e6be"),
    ("orange", "#ffb36b"),
    ("red", "#ff8a8a"),
    ("black", "#000000"),
    ("navy", "#0b1f4d"),
    ("dark", "#161c26"),
    ("grey", "#3a3f4b"),
];

/// The hex of a palette name.
pub fn palette(name: &str) -> Option<&'static str> {
    PALETTE
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, hex)| *hex)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleStyle {
    pub color: String,
    pub background: String,
    pub size: u32,
}

/// A change to the style: what is left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StylePatch {
    pub color: Option<String>,
    pub background: Option<String>,
    pub size: Option<u32>,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            color: "#f5f8ff".into(),
            background: "#161c26".into(),
            size: 17,
        }
    }
}

fn luminance(hex: &str) -> Option<f64> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let channel = |i: usize| {
        let v = f64::from(u8::from_str_radix(digits.get(i..i + 2)?, 16).ok()?) / 255.;
        Some(if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        })
    };
    Some(0.2126 * channel(0)? + 0.7152 * channel(2)? + 0.0722 * channel(4)?)
}

/// WCAG contrast ratio, 1 to 21; None when either is not `#rrggbb`.
pub fn contrast(a: &str, b: &str) -> Option<f64> {
    let (a, b) = (luminance(a)?, luminance(b)?);
    Some((a.max(b) + 0.05) / (a.min(b) + 0.05))
}

impl SubtitleStyle {
    pub fn check(&self) -> Result<(), String> {
        if !(MIN_SIZE..=MAX_SIZE).contains(&self.size) {
            return Err(format!("size must be {MIN_SIZE} to {MAX_SIZE}"));
        }
        let ratio = contrast(&self.color, &self.background).ok_or("colours must be #rrggbb")?;
        if ratio < MIN_CONTRAST {
            return Err(format!(
                "that text colour on that background is hard to read (contrast {ratio:.1}, at least {MIN_CONTRAST} is needed)"
            ));
        }
        Ok(())
    }

    /// This style with the patch applied, or why that would be unreadable or out of bounds.
    pub fn patched(&self, patch: &StylePatch) -> Result<Self, String> {
        let next = Self {
            color: patch.color.clone().unwrap_or_else(|| self.color.clone()),
            background: patch
                .background
                .clone()
                .unwrap_or_else(|| self.background.clone()),
            size: patch.size.unwrap_or(self.size),
        };
        next.check()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(color: &str, background: &str, size: u32) -> StylePatch {
        StylePatch {
            color: palette(color).map(Into::into),
            background: palette(background).map(Into::into),
            size: Some(size),
        }
    }

    #[test]
    fn the_default_and_every_readable_palette_pair_pass() {
        assert!(SubtitleStyle::default().check().is_ok());
        let light = ["white", "yellow", "cyan", "green", "orange", "red"];
        for fg in light {
            for bg in ["black", "navy", "dark"] {
                assert!(
                    SubtitleStyle::default().patched(&patch(fg, bg, 30)).is_ok(),
                    "{fg} on {bg}"
                );
            }
        }
    }

    #[test]
    fn unreadable_pairs_and_out_of_range_sizes_are_refused_and_name_why() {
        let base = SubtitleStyle::default();
        for (fg, bg) in [
            ("yellow", "white"),
            ("black", "navy"),
            ("grey", "dark"),
            ("white", "yellow"),
        ] {
            let why = base.patched(&patch(fg, bg, 20)).unwrap_err();
            assert!(why.contains("hard to read"), "{fg} on {bg}: {why}");
        }
        for size in [0, MIN_SIZE - 1, MAX_SIZE + 1, 400] {
            assert!(
                base.patched(&patch("white", "black", size))
                    .unwrap_err()
                    .contains("size"),
                "{size}"
            );
        }
        for bad in ["", "red", "#fff", "#ggg000", "#ffffffff", "ffffff"] {
            let p = StylePatch {
                color: Some(bad.into()),
                ..StylePatch::default()
            };
            assert!(base.patched(&p).is_err(), "{bad:?}");
        }
        // The bounds themselves are fine.
        assert!(base.patched(&patch("white", "black", MIN_SIZE)).is_ok());
        assert!(base.patched(&patch("white", "black", MAX_SIZE)).is_ok());
    }

    #[test]
    fn a_patch_changes_only_what_it_names() {
        let base = SubtitleStyle::default();
        let bigger = base
            .patched(&StylePatch {
                size: Some(40),
                ..StylePatch::default()
            })
            .unwrap();
        assert_eq!(
            (bigger.color, bigger.background, bigger.size),
            (base.color, base.background, 40)
        );
        assert!((contrast("#000000", "#ffffff").unwrap() - 21.).abs() < 1e-9);
    }
}
