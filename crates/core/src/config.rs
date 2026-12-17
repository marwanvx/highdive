use crate::subtitle::{StylePatch, SubtitleStyle};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    language: String,
    voice_model: String,
    voice_activation: String,
    talk_hotkey: String,
    engine: String,
    codex_consent: bool,
    /// Empty means look for codex on PATH and the usual install folders.
    codex_path: String,
    stop_hotkey: String,
    diagnostics: bool,
    daily_spend_cap_usd: i64,
    /// Two Escape presses this close together stop the agent; 0 turns the shortcut off.
    double_escape_ms: u64,
    /// The agent shows with annotations and never acts: the executor refuses every input, open and control.
    teach_me: bool,
    /// `#rrggbb` text and background of the bar's subtitles, and the text size in pixels.
    subtitle_color: String,
    subtitle_background: String,
    subtitle_size: u32,
}

/// The only disk writer for screenshots, audio and transcripts.
pub struct Diagnostics(bool);

impl Diagnostics {
    pub fn load() -> io::Result<Self> {
        Ok(Self(load()?.diagnostics))
    }

    /// The caller supplies a fresh path in an existing private directory.
    pub fn write_content(&self, path: &Path, content: &[u8]) -> io::Result<()> {
        if !self.0 {
            return Ok(());
        }
        fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?
            .write_all(content)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            voice_model: "medium".into(),
            voice_activation: "push-to-talk".into(),
            talk_hotkey: "Ctrl+Alt+Space".into(),
            engine: "codex".into(),
            codex_consent: false,
            codex_path: String::new(),
            stop_hotkey: "Ctrl+Alt+Esc".into(),
            diagnostics: false,
            daily_spend_cap_usd: 0,
            double_escape_ms: 600,
            teach_me: false,
            subtitle_color: SubtitleStyle::default().color,
            subtitle_background: SubtitleStyle::default().background,
            subtitle_size: SubtitleStyle::default().size,
        }
    }
}

impl Config {
    fn subtitles(&self) -> SubtitleStyle {
        SubtitleStyle {
            color: self.subtitle_color.clone(),
            background: self.subtitle_background.clone(),
            size: self.subtitle_size,
        }
    }

    fn parse(text: &str) -> io::Result<Self> {
        let config: Self = toml::from_str(text).map_err(io::Error::other)?;
        if !matches!(config.language.as_str(), "en" | "ar" | "auto") {
            return Err(io::Error::other("language must be en, ar or auto"));
        }
        if !matches!(
            config.voice_model.as_str(),
            "tiny" | "small" | "medium" | "whisper"
        ) {
            return Err(io::Error::other(
                "voice_model must be tiny, small, medium or whisper",
            ));
        }
        if !matches!(
            config.voice_activation.as_str(),
            "push-to-talk" | "hands-free"
        ) {
            return Err(io::Error::other(
                "voice_activation must be push-to-talk or hands-free",
            ));
        }
        for (field, value) in [
            ("engine", &config.engine),
            ("talk_hotkey", &config.talk_hotkey),
            ("stop_hotkey", &config.stop_hotkey),
        ] {
            if value.trim().is_empty() {
                return Err(io::Error::other(format!(
                    "{field} must be a non-empty string"
                )));
            }
        }
        if config.daily_spend_cap_usd < 0 {
            return Err(io::Error::other(
                "daily_spend_cap_usd must be >= 0 (integer cents)",
            ));
        }
        if config.double_escape_ms > 5000 {
            return Err(io::Error::other("double_escape_ms must be 0 to 5000"));
        }
        config.subtitles().check().map_err(io::Error::other)?;
        Ok(config)
    }
}

/// Some only after the user set `codex_consent = true`; nothing is sent to Codex before that.
pub fn codex_consent() -> io::Result<Option<crate::engine::codex::Consent>> {
    let c = load()?;
    Ok(c.codex_consent.then(|| {
        let path = Some(PathBuf::from(c.codex_path)).filter(|p| !p.as_os_str().is_empty());
        crate::engine::codex::Consent::granted(path)
    }))
}

/// The daily spend cap in US cents; 0 allows no paid request.
pub fn daily_spend_cap_cents() -> io::Result<u64> {
    Ok(u64::try_from(load()?.daily_spend_cap_usd).unwrap_or(0))
}

/// How close two Escape presses must be to stop the agent; None when the shortcut is off.
pub fn double_escape() -> io::Result<Option<std::time::Duration>> {
    let ms = load()?.double_escape_ms;
    Ok((ms > 0).then(|| std::time::Duration::from_millis(ms)))
}

/// Whether teach-me mode is on: the agent shows what to do instead of doing it.
pub fn teach_me() -> io::Result<bool> {
    Ok(load()?.teach_me)
}

/// The subtitle style of the bar.
pub fn subtitle_style() -> io::Result<SubtitleStyle> {
    Ok(load()?.subtitles())
}

/// Apply a change to the subtitle style and keep it in config.toml; the style that is now in effect.
/// A change that would be unreadable or out of bounds is an error and nothing is written. The other
/// settings, the comments and the layout of the file stay as they are.
pub fn change_subtitle_style(patch: &StylePatch) -> io::Result<SubtitleStyle> {
    change_subtitle_style_in(&config_home()?, patch)
}

fn change_subtitle_style_in(home: &Path, patch: &StylePatch) -> io::Result<SubtitleStyle> {
    let style = load_from(home)?
        .subtitles()
        .patched(patch)
        .map_err(io::Error::other)?;
    write_values(
        home,
        [
            ("subtitle_color", style.color.clone().into()),
            ("subtitle_background", style.background.clone().into()),
            ("subtitle_size", i64::from(style.size).into()),
        ],
    )?;
    Ok(style)
}

/// Set keys in config.toml in place: comments, order and spacing are kept, the result must still be a
/// valid config (or nothing is written), and the file is replaced whole so a crash never leaves half of it.
fn write_values(
    home: &Path,
    values: impl IntoIterator<Item = (&'static str, toml_edit::Value)>,
) -> io::Result<()> {
    load_from(home)?;
    let file = home.join("highdive/config.toml");
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&file)?
        .parse()
        .map_err(io::Error::other)?;
    for (key, mut value) in values {
        // The decor holds the spacing and the comment at the end of the line.
        if let Some(old) = doc.get(key).and_then(|i| i.as_value()) {
            *value.decor_mut() = old.decor().clone();
        }
        doc[key] = toml_edit::value(value);
    }
    let text = doc.to_string();
    Config::parse(&text)?;
    let tmp = file.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::set_permissions(&tmp, fs::metadata(&file)?.permissions())?;
    fs::rename(tmp, file)
}

/// The configured engine name.
pub fn engine_name() -> io::Result<String> {
    Ok(load()?.engine)
}

pub struct VoiceSettings {
    pub language: String,
    pub model: String,
    /// The push-to-talk shortcut; `None` means hands-free.
    pub talk_hotkey: Option<String>,
}

pub fn voice_settings() -> io::Result<VoiceSettings> {
    let c = load()?;
    Ok(VoiceSettings {
        language: c.language,
        model: c.voice_model,
        talk_hotkey: (c.voice_activation == "push-to-talk").then_some(c.talk_hotkey),
    })
}

fn config_home() -> io::Result<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| io::Error::other("set XDG_CONFIG_HOME or HOME to an absolute path"))
}

pub(crate) fn load() -> io::Result<Config> {
    load_from(&config_home()?)
}

fn load_from(home: &Path) -> io::Result<Config> {
    let dir = home.join("highdive");
    let file = dir.join("config.toml");
    match fs::read_to_string(&file) {
        Ok(text) => Config::parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let defaults = Config::default();
            let text = toml::to_string(&defaults).map_err(io::Error::other)?;
            fs::create_dir_all(dir)?;
            fs::File::create_new(file)?.write_all(text.as_bytes())?;
            Ok(defaults)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_files_are_private_and_never_overwritten() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("transcript.txt");
        let diagnostics = Diagnostics(true);
        diagnostics.write_content(&file, b"first").unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
        let err = diagnostics.write_content(&file, b"second").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(file).unwrap(), b"first");
    }

    #[test]
    fn missing_file_writes_all_defaults() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(load_from(home.path()).unwrap(), Config::default());
        let text = fs::read_to_string(home.path().join("highdive/config.toml")).unwrap();
        assert_eq!(text.parse::<toml::Table>().unwrap().len(), 15);
        assert_eq!(load_from(home.path()).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_preserves_overrides() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        let text = "language = 'ar'\ndaily_spend_cap_usd = 25";
        fs::write(&file, text).unwrap();
        assert_eq!(
            load_from(home.path()).unwrap(),
            Config {
                language: "ar".into(),
                daily_spend_cap_usd: 25,
                ..Config::default()
            }
        );
        assert_eq!(fs::read_to_string(file).unwrap(), text);
    }

    #[test]
    fn explicit_model_choice_is_never_replaced_by_a_recommendation() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        for model in ["tiny", "small", "medium", "whisper"] {
            fs::write(&file, format!("voice_model = '{model}'")).unwrap();
            assert_eq!(load_from(home.path()).unwrap().voice_model, model);
        }
    }

    #[test]
    fn codex_stays_off_until_the_user_consents() {
        let home = tempfile::tempdir().unwrap();
        assert!(!load_from(home.path()).unwrap().codex_consent);
        assert!(Config::parse("codex_consent = true").unwrap().codex_consent);
    }

    #[test]
    fn a_subtitle_change_is_kept_beside_the_other_settings_and_a_bad_one_writes_nothing() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        fs::write(&file, "language = 'ar'\ndaily_spend_cap_usd = 25").unwrap();
        let yellow = StylePatch {
            color: Some("#ffe14d".into()),
            background: Some("#000000".into()),
            size: Some(32),
        };
        let style = change_subtitle_style_in(home.path(), &yellow).unwrap();
        assert_eq!((style.color.as_str(), style.size), ("#ffe14d", 32));
        let loaded = load_from(home.path()).unwrap();
        assert_eq!(
            (
                loaded.language.as_str(),
                loaded.daily_spend_cap_usd,
                loaded.subtitles()
            ),
            ("ar", 25, style.clone())
        );
        // Unreadable, out of bounds or not a colour: an error, and the file is exactly as it was.
        let kept = fs::read_to_string(&file).unwrap();
        for bad in [
            StylePatch {
                background: Some("#ffe14d".into()),
                ..StylePatch::default()
            },
            StylePatch {
                size: Some(99),
                ..StylePatch::default()
            },
            StylePatch {
                color: Some("yellow".into()),
                ..StylePatch::default()
            },
        ] {
            assert!(change_subtitle_style_in(home.path(), &bad).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), kept);
        }
        assert!(!home.path().join("highdive/config.toml.tmp").exists());
        // A later partial change keeps the rest of the style.
        let bigger = StylePatch {
            size: Some(40),
            ..StylePatch::default()
        };
        let style = change_subtitle_style_in(home.path(), &bigger).unwrap();
        assert_eq!(
            (style.color.as_str(), style.background.as_str(), style.size),
            ("#ffe14d", "#000000", 40)
        );
    }

    #[test]
    fn a_save_keeps_the_users_comments_and_layout() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        let before = "# my setup\nlanguage = 'ar'   # Arabic, always\n\n[ignored]\n";
        // A table is not a setting: the file is invalid, so nothing may be written over it.
        fs::write(&file, before).unwrap();
        let blue = StylePatch {
            background: Some("#0b1f4d".into()),
            ..StylePatch::default()
        };
        assert!(change_subtitle_style_in(home.path(), &blue).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        let before = "# my setup\nlanguage = 'ar'   # Arabic, always\n\nsubtitle_size = 20 # big eyes\n# end\n";
        fs::write(&file, before).unwrap();
        change_subtitle_style_in(
            home.path(),
            &StylePatch {
                size: Some(30),
                ..blue
            },
        )
        .unwrap();
        let after = fs::read_to_string(&file).unwrap();
        for kept in [
            "# my setup\n",
            "language = 'ar'   # Arabic, always\n\n",
            "subtitle_size = 30 # big eyes\n",
            "# end\n",
        ] {
            assert!(after.contains(kept), "{kept:?} missing from\n{after}");
        }
        assert!(after.contains("subtitle_background = \"#0b1f4d\""));
        assert_eq!(load_from(home.path()).unwrap().subtitle_size, 30);
    }

    #[test]
    fn negative_cap_names_field_and_range() {
        let err = Config::parse("daily_spend_cap_usd = -1")
            .unwrap_err()
            .to_string();
        assert!(err.contains("daily_spend_cap_usd") && err.contains(">= 0"));
    }

    #[test]
    fn rejects_invalid_settings() {
        for text in [
            "language='fr'",
            "voice_model='large'",
            "voice_activation='always'",
            "talk_hotkey=' '",
            "engine=' '",
            "stop_hotkey=''",
            "diagnostics=1",
            "codex_consent='yes'",
            "codex_path=1",
            "daily_spend_cap_usd=1.5",
            "typo=true",
            "double_escape_ms=-1",
            "double_escape_ms=9000",
            "teach_me='yes'",
            "subtitle_size=13",
            "subtitle_size=49",
            "subtitle_size=-1",
            "subtitle_color='yellow'",
            "subtitle_color='#ffffff'\nsubtitle_background='#ffffff'",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
}
