use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    language: String,
    engine: String,
    stop_hotkey: String,
    diagnostics: bool,
    daily_spend_cap_usd: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            engine: "codex".into(),
            stop_hotkey: "Ctrl+Alt+Esc".into(),
            diagnostics: false,
            daily_spend_cap_usd: 0,
        }
    }
}

impl Config {
    fn parse(text: &str) -> io::Result<Self> {
        let config: Self = toml::from_str(text).map_err(io::Error::other)?;
        if !matches!(config.language.as_str(), "en" | "ar" | "auto") {
            return Err(io::Error::other("language must be en, ar or auto"));
        }
        for (field, value) in [
            ("engine", &config.engine),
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
        Ok(config)
    }
}

pub(crate) fn load() -> io::Result<Config> {
    let home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| io::Error::other("set XDG_CONFIG_HOME or HOME to an absolute path"))?;
    load_from(&home)
}

fn load_from(home: &Path) -> io::Result<Config> {
    let dir = home.join("sahm");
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
    fn missing_file_writes_all_defaults() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(load_from(home.path()).unwrap(), Config::default());
        let text = fs::read_to_string(home.path().join("sahm/config.toml")).unwrap();
        assert_eq!(text.parse::<toml::Table>().unwrap().len(), 5);
        assert_eq!(load_from(home.path()).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_preserves_overrides() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("sahm")).unwrap();
        let file = home.path().join("sahm/config.toml");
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
            "engine=' '",
            "stop_hotkey=''",
            "diagnostics=1",
            "daily_spend_cap_usd=1.5",
            "typo=true",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
}
