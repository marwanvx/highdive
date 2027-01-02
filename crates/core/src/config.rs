use crate::{
    engine::{Program, antigravity, claude, codex, plan},
    folders::config_home,
    providers,
    subtitle::{StylePatch, SubtitleStyle},
};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The Whisper sizes Highdive can download; `whisper_model` is one of these or a path to a ggml file.
pub const WHISPER_SIZES: [&str; 5] = ["tiny", "base", "small", "medium", "large-v3-turbo"];

/// The longest custom instructions, in characters.
pub const MAX_INSTRUCTIONS: usize = 4000;

/// Keys only older releases wrote. Any of them marks a file whose consent switches still count.
const LEGACY: [&str; 7] = [
    "language",
    "codex_consent",
    "provider_consent",
    "deepgram_consent",
    "daily_spend_cap_usd",
    "stop_hotkey",
    "diagnostics",
];

/// Bring an older file to today's keys, in memory on every read and on disk at the next save.
/// The provider is now the consent, so one the user never agreed to share with becomes unchosen.
fn migrate(doc: &mut toml_edit::DocumentMut) {
    // 0.2.3 and older: `speed` was faster or smarter.
    if let Some(old) = doc.get("speed").and_then(|i| i.as_value()).cloned() {
        let mut level = match old.as_str() {
            Some("faster") => "low".into(),
            Some("smarter") => "high".into(),
            _ => old.clone(),
        };
        if doc.contains_key("thinking") {
            remove(doc, "speed");
        } else {
            *level.decor_mut() = old.decor().clone();
            rename(doc, "speed", "thinking", level);
        }
    }
    if !LEGACY.iter().any(|key| doc.contains_key(key)) {
        return;
    }
    let agreed = |key: &str| doc.get(key).and_then(|i| i.as_bool()) == Some(true);
    // Older releases defaulted to Codex.
    let engine = match doc.get("engine") {
        None => Some("codex"),
        Some(item) => item.as_str(),
    };
    let engine = engine.map(|engine| {
        let key = if engine == "codex" {
            "codex_consent"
        } else {
            "provider_consent"
        };
        if agreed(key) { engine } else { "" }.to_owned()
    });
    let drop_flux = doc.get("voice_model").and_then(|i| i.as_str()) == Some("deepgram-flux")
        && !agreed("deepgram_consent");
    if let Some(engine) = engine {
        set(doc, "engine", engine.into());
    }
    if drop_flux {
        set(doc, "voice_model", "".into());
    }
    if !doc.contains_key("daily_spend_cap_cents")
        && let Some(cap) = doc.get("daily_spend_cap_usd").and_then(|i| i.as_value())
    {
        // It always held cents.
        let cap = cap.clone();
        rename(doc, "daily_spend_cap_usd", "daily_spend_cap_cents", cap);
    }
    for key in LEGACY {
        remove(doc, key);
    }
}

/// Set a value, keeping the spacing and the comment at the end of its line.
fn set(doc: &mut toml_edit::DocumentMut, key: &str, mut value: toml_edit::Value) {
    if let Some(old) = doc.get(key).and_then(|i| i.as_value()) {
        *value.decor_mut() = old.decor().clone();
    }
    doc[key] = toml_edit::value(value);
}

/// A live model is the model: its maker is the provider, whose key it uses and whose usual model does
/// what a live one cannot. Older files can have another provider beside it, or a live one as `model`.
fn follow_live(doc: &mut toml_edit::DocumentMut) -> io::Result<()> {
    let text = |doc: &toml_edit::DocumentMut, key: &str| {
        let value = doc.get(key).and_then(|i| i.as_str()).unwrap_or_default();
        value.to_owned()
    };
    let model = crate::live::model(&text(doc, "model"));
    if let Some(model) = model {
        set(doc, "model", "".into());
        if text(doc, "live_model").is_empty() {
            set(doc, "live_model", model.id.into());
        }
    }
    if let Some(live) = crate::live::model(&text(doc, "live_model")) {
        switch_engine(doc, live.provider)?;
        set(doc, "engine", live.provider.into());
    }
    Ok(())
}

/// Each provider keeps its own model, and each server of the user's its own address, so switching
/// never sends one the other's model name or points a server's provider at another's.
fn switch_engine(doc: &mut toml_edit::DocumentMut, new: &str) -> io::Result<()> {
    fn text(item: Option<&toml_edit::Item>) -> String {
        item.and_then(|i| i.as_str()).unwrap_or_default().to_owned()
    }
    fn keep(doc: &mut toml_edit::DocumentMut, table: &str, engine: &str, value: String) {
        let item = doc
            .entry(table)
            .or_insert_with(|| toml_edit::value(toml_edit::InlineTable::new()));
        if let Some(saved) = item.as_table_like_mut() {
            // Left at its default model it has nothing to keep, but Settings lists it as used.
            let used = providers::find(engine).is_some_and(|p| !p.model.is_empty());
            if value.is_empty() && !used {
                saved.remove(engine);
            } else {
                saved.insert(engine, toml_edit::value(value));
            }
        }
    }
    let old = text(doc.get("engine"));
    if old == new {
        return Ok(());
    }
    if !new.is_empty() && providers::find(new).is_none() {
        return Err(io::Error::other(format!("no provider named {new:?}")));
    }
    let custom = |id: &str| providers::find(id).is_some_and(providers::Provider::custom);
    if !old.is_empty() {
        keep(doc, "saved_models", &old, text(doc.get("model")));
        if custom(&old) {
            keep(doc, "saved_addresses", &old, text(doc.get("base_url")));
            set(doc, "base_url", "".into());
        }
    }
    let model = text(doc.get("saved_models").and_then(|t| t.get(new)));
    set(doc, "model", model.into());
    let address = text(doc.get("saved_addresses").and_then(|t| t.get(new)));
    if custom(new) && !address.is_empty() {
        set(doc, "base_url", address.into());
    }
    Ok(())
}

/// Put `new` where the old key was, with its comments.
fn rename(doc: &mut toml_edit::DocumentMut, old: &str, new: &str, value: toml_edit::Value) {
    let keys: Vec<String> = doc.iter().map(|(k, _)| k.to_owned()).collect();
    for name in keys {
        let Some((key, item)) = doc.remove_entry(&name) else {
            continue;
        };
        if name == old {
            let renamed = toml_edit::Key::new(new).with_leaf_decor(key.leaf_decor().clone());
            doc.insert_formatted(&renamed, toml_edit::value(value.clone()));
        } else {
            doc.insert_formatted(&key, item);
        }
    }
}

/// Drop a key; the comment lines above it stay with the next key.
fn remove(doc: &mut toml_edit::DocumentMut, name: &str) {
    let keys: Vec<String> = doc.iter().map(|(k, _)| k.to_owned()).collect();
    let next = keys.iter().skip_while(|k| *k != name).nth(1);
    let prefix = |decor: &toml_edit::Decor| {
        decor
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let Some((key, _)) = doc.remove_entry(name) else {
        return;
    };
    let comment = prefix(key.leaf_decor());
    if !comment.contains('#') {
        return;
    }
    if let Some(mut next) = next.and_then(|next| doc.key_mut(next)) {
        let joined = comment + &prefix(next.leaf_decor());
        next.leaf_decor_mut().set_prefix(joined);
        return;
    }
    let joined = comment + doc.trailing().as_str().unwrap_or_default();
    doc.set_trailing(joined);
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    voice_model: String,
    /// The language of speech recognition, reflex phrases and the reply voice: a code from
    /// `language::languages`, or empty for the system language (English when nothing local serves it).
    voice_language: String,
    /// A size from [`WHISPER_SIZES`] or the absolute path of the user's own ggml model.
    whisper_model: String,
    /// The absolute path of the `.gguf` model that `voice_model = "gguf"` runs, or empty.
    gguf_model: String,
    voice_activation: String,
    spoken_replies: bool,
    talk_hotkey: String,
    /// Opens the text box from idle (also `highdive type`).
    type_hotkey: String,
    /// Where requests go. Empty: not chosen, and nothing is sent. Choosing one is the consent.
    engine: String,
    /// The provider's model id; empty uses highdive's default for the engine.
    model: String,
    /// Only for the user's own server ("compatible", "compatible-anthropic"): its address, up to
    /// but not including /chat/completions or /v1/messages. For Databricks, the workspace's address.
    base_url: String,
    /// Empty means look for codex on PATH and the usual install folders.
    #[serde(skip_serializing_if = "String::is_empty")]
    codex_path: String,
    /// The `model` and `base_url` of the providers not chosen now, by engine (see `switch_engine`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    saved_models: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    saved_addresses: BTreeMap<String, String>,
    daily_spend_cap_cents: i64,
    /// Two Escape presses this close together stop the agent; 0 turns the shortcut off.
    double_escape_ms: u64,
    thinking: String,
    pointer_speed: String,
    /// The removed "Teach me" switch: read so that older files still load, never written. Not in
    /// `LEGACY`, whose keys make `migrate` judge the old consent switches.
    #[serde(skip_serializing)]
    teach_me: serde::de::IgnoredAny,
    approvals: Approvals,
    /// `#rrggbb` text and background of the bar's subtitles, and the text size in pixels.
    subtitle_color: String,
    subtitle_background: String,
    subtitle_size: u32,
    /// Where the user dragged the replies to, "x y" in thousandths of the work area; empty: under the bar.
    reply_place: String,
    /// Where the user dragged the bar to, in the same way; empty: at the top, in the middle.
    bar_place: String,
    /// The user's own words on how to work and answer, sent with every conversation.
    custom_instructions: String,
    /// Whether memories are saved, sent and offered to the model.
    memory: bool,
    /// The first-start guide is still to be shown. True only in a file Highdive has just created.
    show_guide: bool,
    /// Looks for a newer release once a day and downloads it. The user still chooses when to install.
    update_automatically: bool,
    /// Writes what happened, without any content, to a file in the state folder (see `debuglog`).
    debug_log: bool,
    /// Saves what was asked, said and done to files in the state folder (see `chats`).
    save_chats: bool,
    /// The live model that was chosen instead of `model` (see `live::MODELS`), or empty.
    live_model: String,
    /// Whether a live model that takes pictures also sees the focused window. Settings turns it on
    /// with such a model unless the user switches it off there.
    live_screen: bool,
}

pub const POINTER_SPEEDS: [(&str, Duration); 4] = [
    ("instant", Duration::ZERO),
    ("fast", Duration::from_millis(200)),
    ("normal", Duration::from_millis(600)),
    ("slow", Duration::from_millis(1500)),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Approvals {
    #[default]
    Dangerous,
    Never,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            voice_model: String::new(),
            voice_language: String::new(),
            whisper_model: "base".into(),
            gguf_model: String::new(),
            voice_activation: "hands-free".into(),
            spoken_replies: true,
            talk_hotkey: "Super+Alt+Space".into(),
            type_hotkey: "Ctrl+Alt+Return".into(),
            engine: String::new(),
            model: String::new(),
            base_url: String::new(),
            codex_path: String::new(),
            saved_models: BTreeMap::new(),
            saved_addresses: BTreeMap::new(),
            daily_spend_cap_cents: -1,
            double_escape_ms: 600,
            thinking: Thinking::default().name().into(),
            pointer_speed: "instant".into(),
            teach_me: serde::de::IgnoredAny,
            approvals: Approvals::default(),
            subtitle_color: SubtitleStyle::default().color,
            subtitle_background: SubtitleStyle::default().background,
            subtitle_size: SubtitleStyle::default().size,
            reply_place: String::new(),
            bar_place: String::new(),
            custom_instructions: String::new(),
            memory: false,
            show_guide: false,
            update_automatically: true,
            debug_log: false,
            save_chats: true,
            live_model: String::new(),
            live_screen: false,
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

    fn plan_consent(self) -> Option<plan::Consent> {
        let model = Some(self.model).filter(|m| !m.trim().is_empty());
        Some(match providers::find(&self.engine)?.program()? {
            Program::Codex => {
                let path =
                    Some(PathBuf::from(self.codex_path)).filter(|p| !p.as_os_str().is_empty());
                plan::Consent::Codex(codex::Consent::granted(path, model))
            }
            Program::Claude => plan::Consent::Claude(claude::Consent { model }),
            Program::Antigravity => plan::Consent::Antigravity(antigravity::Consent { model }),
        })
    }

    fn parse(text: &str) -> io::Result<Self> {
        let mut doc: toml_edit::DocumentMut = text.parse().map_err(io::Error::other)?;
        migrate(&mut doc);
        follow_live(&mut doc)?;
        let config: Self = toml::from_str(&doc.to_string()).map_err(io::Error::other)?;
        if !WHISPER_SIZES.contains(&config.whisper_model.as_str())
            && !Path::new(&config.whisper_model).is_absolute()
        {
            return Err(io::Error::other(
                "whisper_model must be tiny, base, small, medium, large-v3-turbo or an absolute path",
            ));
        }
        if !config.gguf_model.is_empty() && !Path::new(&config.gguf_model).is_absolute() {
            return Err(io::Error::other(
                "gguf_model must be empty or an absolute path",
            ));
        }
        // The retired Moonshine sizes still load: the listener says to choose again.
        if !matches!(
            config.voice_model.as_str(),
            "" | "tiny" | "small" | "medium" | "whisper" | "gguf" | "deepgram-flux" | "astra"
        ) {
            return Err(io::Error::other(
                "choose a supported speech model in Settings → Voice and microphone",
            ));
        }
        if !config.live_model.is_empty() && crate::live::model(&config.live_model).is_none() {
            // Built from the list, so the message cannot drift from it.
            let ids: Vec<_> = crate::live::MODELS.iter().map(|m| m.id).collect();
            return Err(io::Error::other(format!(
                "live_model must be empty or {}",
                ids.join(", ")
            )));
        }
        if !config.voice_language.is_empty()
            && crate::language::find(&config.voice_language).is_none()
        {
            return Err(io::Error::other(
                "voice_language must be empty (automatic) or a language listed in Settings → Voice and microphone",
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
            ("talk_hotkey", &config.talk_hotkey),
            ("type_hotkey", &config.type_hotkey),
        ] {
            if value.trim().is_empty() {
                return Err(io::Error::other(format!(
                    "{field} must be a non-empty string"
                )));
            }
        }
        if config.daily_spend_cap_cents < -1 {
            return Err(io::Error::other(
                "daily_spend_cap_cents must be -1 (no limit) or >= 0 (integer cents)",
            ));
        }
        if Thinking::named(&config.thinking).is_none() {
            return Err(io::Error::other("thinking must be low, medium or high"));
        }
        if !POINTER_SPEEDS
            .iter()
            .any(|(name, _)| *name == config.pointer_speed)
        {
            return Err(io::Error::other(
                "pointer_speed must be instant, fast, normal or slow",
            ));
        }
        if config.double_escape_ms > 5000 {
            return Err(io::Error::other("double_escape_ms must be 0 to 5000"));
        }
        if config.custom_instructions.chars().count() > MAX_INSTRUCTIONS {
            return Err(io::Error::other(format!(
                "custom_instructions can be at most {MAX_INSTRUCTIONS} characters"
            )));
        }
        config.subtitles().check().map_err(io::Error::other)?;
        for (key, spot) in [
            ("reply_place", &config.reply_place),
            ("bar_place", &config.bar_place),
        ] {
            let place: Vec<_> = spot.split(' ').map(str::parse::<u16>).collect();
            if !spot.is_empty()
                && !(place.len() == 2 && place.iter().all(|v| v.as_ref().is_ok_and(|v| *v <= 1000)))
            {
                return Err(io::Error::other(format!(
                    "{key} must be empty or two numbers from 0 to 1000, such as \"500 120\""
                )));
            }
        }
        Ok(config)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Personal {
    pub custom_instructions: String,
    pub memory: bool,
}

pub fn personal_settings() -> io::Result<Personal> {
    let c = load()?;
    Ok(Personal {
        custom_instructions: c.custom_instructions,
        memory: c.memory,
    })
}

/// Some only when the chosen engine is a plan, run by the user's own program.
pub fn plan_consent() -> io::Result<Option<plan::Consent>> {
    Ok(load()?.plan_consent())
}

/// The daily spend cap in US cents; 0 allows no paid request and `u64::MAX` is no limit.
pub fn daily_spend_cap_cents() -> io::Result<u64> {
    Ok(request_settings()?.cap_cents)
}

/// True for an endpoint on this computer: nothing is billed there, so no cap applies.
pub fn is_loopback(url: &str) -> bool {
    let url = url.trim();
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains(['@', '\\']) {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next(),
        None => authority.split(':').next(),
    }
    .unwrap_or_default();
    host == "localhost"
        || host
            .parse::<core::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// How close two Escape presses must be to stop the agent; None when the shortcut is off.
pub fn double_escape() -> io::Result<Option<std::time::Duration>> {
    let ms = load()?.double_escape_ms;
    Ok((ms > 0).then(|| std::time::Duration::from_millis(ms)))
}

pub fn subtitle_style() -> io::Result<SubtitleStyle> {
    Ok(load()?.subtitles())
}

/// Where the user dragged the replies to; empty: under the bar.
pub fn reply_place() -> io::Result<String> {
    Ok(load()?.reply_place)
}

/// Apply a change to the subtitle style and keep it in config.toml; the style that is now in effect.
/// A change that would be unreadable or out of bounds is an error and nothing is written. The other
/// settings, the comments and the layout of the file stay as they are.
pub fn change_subtitle_style(patch: &StylePatch) -> io::Result<SubtitleStyle> {
    change_subtitle_style_in(&config_home()?, patch)
}

fn change_subtitle_style_in(home: &Path, patch: &StylePatch) -> io::Result<SubtitleStyle> {
    let changes = [
        patch.color.as_deref().map(|s| ("subtitle_color", s.into())),
        patch
            .background
            .as_deref()
            .map(|s| ("subtitle_background", s.into())),
        patch.size.map(|n| ("subtitle_size", i64::from(n).into())),
    ];
    Ok(write_values(home, changes.into_iter().flatten())?.subtitles())
}

/// Config is edited on the GUI or task thread. Give another save a short chance to finish,
/// but a suspended writer must not freeze either caller indefinitely.
pub(crate) fn edit_lock(dir: &Path, name: &str) -> io::Result<fs::File> {
    let mut options = fs::File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    options.mode(0o600);
    let lock = options.open(dir.join(name))?;
    if !lock.metadata()?.is_file() {
        return Err(io::Error::other("expected a regular lock file"));
    }
    let until = Instant::now() + Duration::from_millis(50);
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "another settings change is in progress; try again",
                ));
            }
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Keep the lock file in place across edits. Renaming config.toml changes its inode, and the
/// daemon may already hold the directory lock if the runtime and config paths are the same.
/// Readers see complete revisions without taking the writer lock.
fn write_values<'a>(
    home: &Path,
    values: impl IntoIterator<Item = (&'a str, toml_edit::Value)>,
) -> io::Result<Config> {
    let dir = home.join("highdive");
    fs::create_dir_all(&dir)?;
    let _lock = edit_lock(&dir, "config.lock")?;
    let file = dir.join("config.toml");
    let text = config_text(&dir)?;
    Config::parse(&text)?; // An invalid user file must not be overwritten.
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(io::Error::other)?;
    migrate(&mut doc);
    follow_live(&mut doc)?;
    let mut values: Vec<_> = values.into_iter().collect();
    if let Some(engine) = values.iter().rev().find(|(key, _)| *key == "engine")
        && let Some(engine) = engine.1.as_str()
    {
        if doc.get("engine").and_then(|i| i.as_str()) != Some(engine) {
            set(&mut doc, "live_model", "".into());
        }
        switch_engine(&mut doc, engine)?;
    }
    // One choice of model: a live one is kept under its own name, with the screen, which every other
    // model gets too.
    if let Some(at) = values.iter().rposition(|(key, _)| *key == "model") {
        let picked = values[at].1.as_str().unwrap_or_default().trim();
        match crate::live::model(picked.trim_start_matches("models/")) {
            Some(live) => {
                values[at] = ("live_model", live.id.into());
                if doc.get("live_model").is_none_or(|i| i.as_str() == Some("")) {
                    values.push(("live_screen", true.into()));
                }
            }
            None => values.push(("live_model", "".into())),
        }
    }
    // Names only: a value can be the user's own words.
    let changed: Vec<_> = (values.iter().map(|(key, _)| crate::debuglog::Id::new(key))).collect();
    for (key, value) in values {
        set(&mut doc, key, value);
    }
    let text = doc.to_string();
    let config = Config::parse(&text)?;
    // A link, as into a dotfiles folder, stays a link: the file it names is replaced.
    let file = while_held(|| fs::canonicalize(&file))?;
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(&dir))?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file()
        .set_permissions(while_held(|| fs::metadata(&file))?.permissions())?;
    put_in_place(tmp, &file)?;
    if config.debug_log {
        crate::debuglog::record(crate::debuglog::Entry::Settings { changed });
    }
    Ok(config)
}

/// Whether the debug log is wanted. Reads the file only: asking must not create one.
pub fn debug_log_on() -> bool {
    config_home()
        .and_then(|home| fs::read_to_string(home.join("highdive/config.toml")))
        .and_then(|text| Config::parse(&text))
        .is_ok_and(|c| c.debug_log)
}

/// Whether chats are saved. As [`debug_log_on`], and on where there is no file yet.
pub fn save_chats_on() -> bool {
    let read = config_home().and_then(|home| fs::read_to_string(home.join("highdive/config.toml")));
    match read {
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        read => read
            .and_then(|text| Config::parse(&text))
            .is_ok_and(|c| c.save_chats),
    }
}

/// Replaces `path` with the finished file in one step.
pub fn put_in_place(tmp: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    let mut staged = Some(tmp);
    while_held(|| {
        let tmp = staged.take().expect("put back after every failure");
        tmp.persist(path).map(drop).map_err(|e| {
            staged = Some(e.file);
            e.error
        })
    })
}

/// Windows refuses to read or replace a file while another program (a virus scan, an indexer, an
/// editor) holds it without sharing it, usually only for a moment.
pub fn while_held<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + Duration::from_millis(500);
    loop {
        match op() {
            // Access denied, sharing violation, lock violation.
            Err(e)
                if cfg!(windows)
                    && matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

/// How long the model thinks before each step. Never off: that costs tasks, not only time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
pub enum Thinking {
    #[default]
    Low,
    Medium,
    High,
}

impl Thinking {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// As every provider calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.name() == name)
    }

    /// The level to ask for where a model takes only `levels`: the next one up, or its highest.
    pub fn among(self, levels: &[Self]) -> Option<Self> {
        let up = levels.iter().find(|level| **level >= self);
        up.or(levels.last()).copied()
    }
}

/// Policy and presentation settings from the same config revision, refreshed at each request.
/// Consent is deliberately not included: it must be checked again before transmission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestSettings {
    pub approvals: Approvals,
    pub glide: Duration,
    pub thinking: Thinking,
    pub cap_cents: u64,
}

impl Config {
    fn request_settings(&self) -> RequestSettings {
        RequestSettings {
            approvals: self.approvals,
            glide: POINTER_SPEEDS
                .iter()
                .find(|(name, _)| *name == self.pointer_speed)
                .map_or(Duration::ZERO, |(_, d)| *d),
            thinking: Thinking::named(&self.thinking).unwrap_or_default(),
            cap_cents: u64::try_from(self.daily_spend_cap_cents).unwrap_or(u64::MAX),
        }
    }
}

pub fn request_settings() -> io::Result<RequestSettings> {
    Ok(load()?.request_settings())
}

pub fn settings_json() -> io::Result<String> {
    serde_json::to_string(&settings_value(&load()?, |name| {
        env::var(name).is_ok_and(|value| !value.trim().is_empty())
    }))
    .map_err(io::Error::other)
}

fn settings_value(
    config: &Config,
    env_key_present: impl FnOnce(&str) -> bool,
) -> serde_json::Value {
    let env_key = providers::find(&config.engine).map_or("", |p| p.env_key);
    let listed: Vec<_> = providers::PROVIDERS
        .iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id,
                "name": p.name,
                "about": p.about,
                "custom": p.custom(),
                "needs_key": p.needs_key(),
                // Empty unless the user's own program answers.
                "program": p.program().map(|program| program.to_string()).unwrap_or_default(),
                "model": p.model,
                "key_page": p.key_page,
                "mark": providers::mark(p.icon),
                // Whether the daily limit can count what it charges.
                "counted": p.priced() || p.reports_cost,
            })
        })
        .collect();
    let model = match providers::find(&config.engine) {
        Some(p) if config.model.is_empty() => p.model,
        _ => &config.model,
    };
    // A live model has no level to choose.
    let levels = match config.live_model.as_str() {
        "" => providers::thinking(&config.engine, model),
        _ => &[],
    };
    let mut shown = serde_json::json!(config);
    shown["codex_path"] = config.codex_path.clone().into();
    serde_json::json!({
        "max_instructions": MAX_INSTRUCTIONS,
        // Whether each model's key is saved is asked of the keyring like any provider's.
        "live_models": crate::live::MODELS.iter().map(|m| serde_json::json!({
            "id": m.id,
            "name": m.name,
            "maker": m.maker,
            "provider": m.provider,
            "price": m.price,
            "screen": m.screen,
            "reads": m.reads(),
            "delegates": m.delegates(),
        })).collect::<Vec<_>>(),
        "max_request": crate::task::MAX_REQUEST_CHARS,
        "config": shown,
        "providers": listed,
        "deepgram_mark": providers::mark(providers::DEEPGRAM_ICON),
        // Empty: this model has no level to choose, or is not known.
        "thinking_levels": levels.iter().map(|level| level.name()).collect::<Vec<_>>(),
        "environment_key_name": env_key,
        "environment_key_available": !env_key.is_empty() && env_key_present(env_key),
        // Empty when no home folder is known.
        "debug_log_folder": crate::debuglog::folder().map(|f| f.display().to_string()).unwrap_or_default(),
    })
}

/// Change settings from the page: each value is text and takes the type of the setting it names
/// (true or false, a whole number, or text). All or nothing: an unknown key, a value of the wrong
/// type or a result that is not a valid config writes nothing. Comments and layout stay.
pub fn change_settings(changes: &[(String, String)]) -> io::Result<()> {
    change_settings_in(&config_home()?, changes)
}

fn change_settings_in(home: &Path, changes: &[(String, String)]) -> io::Result<()> {
    let mut known = toml::Table::try_from(Config::default()).map_err(io::Error::other)?;
    known.insert("codex_path".into(), String::new().into());
    let mut values = vec![];
    for (key, raw) in changes {
        let current = known
            .get(key)
            .ok_or_else(|| io::Error::other(format!("no setting named {key}")))?;
        let bad = |what| io::Error::other(format!("{key} must be {what}"));
        values.push((
            key.as_str(),
            match current {
                toml::Value::Boolean(_) => raw
                    .parse::<bool>()
                    .map_err(|_| bad("true or false"))?
                    .into(),
                toml::Value::Integer(_) => raw
                    .parse::<i64>()
                    .map_err(|_| bad("a whole number"))?
                    .into(),
                _ => raw.as_str().into(),
            },
        ));
    }
    write_values(home, values).map(|_| ())
}

/// The live model the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveSettings {
    pub model: &'static crate::live::Model,
    pub screen: bool,
}

pub fn live_settings() -> io::Result<Option<LiveSettings>> {
    let config = load()?;
    Ok(
        crate::live::model(&config.live_model).map(|model| LiveSettings {
            model,
            screen: config.live_screen && model.screen,
        }),
    )
}

/// The chosen key-based engine: where requests go, which the user agreed to by choosing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConsent {
    /// An id of [`providers::PROVIDERS`] other than a plan's.
    pub engine: String,
    pub model: Option<String>,
    /// Only for the user's own server: a listed provider's address is in the table.
    pub base_url: Option<String>,
}

/// Some only when an engine other than a plan is chosen. Says nothing about the engine itself: an unknown name fails where it is built.
pub fn provider_consent() -> io::Result<Option<ProviderConsent>> {
    let c = load()?;
    let some = |s: String| Some(s).filter(|s| !s.trim().is_empty());
    let known = providers::find(&c.engine);
    let keyed = !c.engine.is_empty() && known.is_none_or(|p| p.program().is_none());
    let custom = known.is_some_and(providers::Provider::custom);
    Ok(keyed.then(|| ProviderConsent {
        engine: c.engine,
        model: some(c.model),
        base_url: some(c.base_url).filter(|_| custom),
    }))
}

/// The chosen provider and model id, for the debug log.
pub fn engine_ids() -> (String, String) {
    let c = load().unwrap_or_default();
    (c.engine, c.model)
}

pub(crate) fn engine_label() -> String {
    let Ok(c) = load() else {
        return "engine unreadable".into();
    };
    let or = |s: String, none: &str| if s.is_empty() { none.into() } else { s };
    format!(
        "engine {} model {}",
        or(c.engine, "none"),
        or(c.model, "default")
    )
}

pub fn engine_name() -> io::Result<String> {
    Ok(load()?.engine)
}

pub struct VoiceSettings {
    pub spoken_replies: bool,
    pub model: String,
    /// A Whisper size or the path of the user's own model.
    pub whisper_model: String,
    /// The `.gguf` file that `model = "gguf"` runs; empty when none was chosen.
    pub gguf_model: String,
    /// `voice_language` as saved: empty means automatic. See `VoiceSettings::language`.
    pub language_setting: String,
    /// The talk key, always available beside the microphone button. `voice_activation` no longer
    /// decides anything; it is still read so that older files load.
    pub talk_hotkey: Option<String>,
    pub type_hotkey: String,
}

pub fn voice_settings() -> io::Result<VoiceSettings> {
    let c = load()?;
    Ok(VoiceSettings {
        whisper_model: c.whisper_model,
        gguf_model: c.gguf_model,
        spoken_replies: c.spoken_replies,
        model: c.voice_model,
        language_setting: c.voice_language,
        talk_hotkey: Some(c.talk_hotkey),
        type_hotkey: c.type_hotkey,
    })
}

impl VoiceSettings {
    /// The language in effect and why: the choice, the system language, or English.
    pub fn language(&self) -> crate::language::Resolved {
        crate::language::resolve(&self.language_setting)
    }
}

/// The signed-in ChatGPT plan's models that take audio, from Codex's model list, which runs no
/// model; none when Codex is missing or signed out. Blocks: not for a runtime thread.
pub fn plan_audio_models() -> io::Result<Vec<String>> {
    use crate::engine::EngineError;
    let path = Some(PathBuf::from(load()?.codex_path)).filter(|p| !p.as_os_str().is_empty());
    let consent = codex::Consent::granted(path, None);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    match runtime.block_on(codex::Codex::audio_models(&consent)) {
        Ok(ids) => Ok(ids),
        Err(EngineError::Launch(..) | EngineError::NotSignedIn(_)) => Ok(Vec::new()),
        Err(e) => Err(io::Error::other(e.to_string())),
    }
}

/// The program's own sign-in in the browser.
pub fn sign_in(program: Program) -> io::Result<()> {
    match program {
        Program::Codex => {
            let path =
                Some(PathBuf::from(load()?.codex_path)).filter(|p| !p.as_os_str().is_empty());
            codex::sign_in(path.as_deref())
        }
        Program::Claude => claude::sign_in(),
        Program::Antigravity => antigravity::sign_in(),
    }
}

/// An unreadable config leaves English only.
pub fn phrases() -> crate::commands::Phrases {
    voice_settings().map_or_else(
        |_| crate::commands::Phrases::english(),
        |s| crate::commands::Phrases::for_language(&s.language().code),
    )
}

pub(crate) fn load() -> io::Result<Config> {
    load_from(&config_home()?)
}

fn load_from(home: &Path) -> io::Result<Config> {
    Config::parse(&config_text(&home.join("highdive"))?)
}

fn config_text(dir: &Path) -> io::Result<String> {
    let file = dir.join("config.toml");
    match while_held(|| fs::read_to_string(&file)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => publish_defaults(dir, &file),
        result => result,
    }
}

/// Only a new install is guided: a file from before the key existed reads as false.
fn new_install() -> Config {
    Config {
        show_guide: true,
        ..Config::default()
    }
}

// Publish complete defaults only if another reader/writer has not already created the file.
fn publish_defaults(dir: &Path, file: &Path) -> io::Result<String> {
    fs::create_dir_all(dir)?;
    let defaults = toml::to_string(&new_install()).map_err(io::Error::other)?;
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = tempfile::Builder::new();
    // Match File::create_new's usual 0666 filtered through the caller's umask.
    #[cfg(unix)]
    builder.permissions(fs::Permissions::from_mode(0o666));
    let mut tmp = builder.tempfile_in(dir)?;
    tmp.write_all(defaults.as_bytes())?;
    match tmp.persist_noclobber(file) {
        Ok(_) => Ok(defaults),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => fs::read_to_string(file),
        Err(e) => Err(e.error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_policy_is_one_snapshot_not_a_live_view() {
        let home = tempfile::tempdir().unwrap();
        let read = || load_from(home.path()).map(|c| c.request_settings());
        assert_eq!(read().unwrap().approvals, Approvals::Dangerous);
        change_settings_in(
            home.path(),
            &[
                ("memory".into(), "true".into()),
                ("approvals".into(), "never".into()),
                ("pointer_speed".into(), "slow".into()),
                ("thinking".into(), "high".into()),
                ("daily_spend_cap_cents".into(), "42".into()),
            ],
        )
        .unwrap();
        let changed = read().unwrap();
        assert_eq!(
            changed,
            RequestSettings {
                approvals: Approvals::Never,
                glide: Duration::from_millis(1500),
                thinking: Thinking::High,
                cap_cents: 42
            }
        );
        fs::write(home.path().join("highdive/config.toml"), "not valid toml").unwrap();
        assert!(read().is_err());
    }

    #[test]
    fn a_live_model_is_chosen_like_any_other_and_its_maker_is_the_provider() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("highdive/config.toml");
        let save = |key: &str, v: &str| {
            change_settings_in(home.path(), &[(key.into(), v.into())]).unwrap();
        };
        let now = || {
            let c = load_from(home.path()).unwrap();
            (c.engine, c.model, c.live_model, c.live_screen)
        };
        let is = |engine: &str, model: &str, live: &str, screen: bool| {
            assert_eq!(now(), (engine.into(), model.into(), live.into(), screen));
        };
        save("engine", "gemini");
        save("model", "gemini-x");
        for model in &crate::live::MODELS {
            for typed in [model.id.to_owned(), format!(" models/{} ", model.id)] {
                save("model", &typed);
                assert_eq!(
                    (now().0.as_str(), now().2.as_str()),
                    (model.provider, model.id)
                );
            }
        }
        // The screen stays off for the next live model once the user turned it off.
        save("live_screen", "false");
        save("model", "gemini-4-live");
        is("gemini", "gemini-x", "gemini-4-live", false);
        // Any other model, or another provider, ends it.
        save("model", "");
        is("gemini", "", "", false);
        save("model", "gemini-4-live");
        is("gemini", "", "gemini-4-live", true);
        save("engine", "gemini");
        is("gemini", "", "gemini-4-live", true);
        save("engine", "codex");
        assert_eq!((now().0.as_str(), now().2.as_str()), ("codex", ""));
        // Files as older versions wrote them: another provider beside it, or a live one as `model`.
        fs::write(
            &file,
            "engine = \"codex\"\nmodel = \"m\"\nlive_model = \"gemini-live-1\"\n",
        )
        .unwrap();
        is("gemini", "", "gemini-live-1", false);
        save("model", "");
        is("gemini", "", "", false);
        save("engine", "codex");
        assert_eq!(now().1, "m", "the other provider keeps its model");
        fs::write(&file, "engine = \"gemini\"\nmodel = \"gemini-live-1\"\n").unwrap();
        is("gemini", "", "gemini-live-1", false);
    }

    #[test]
    fn the_voice_language_is_automatic_until_chosen_and_only_a_known_language_is_saved() {
        let home = tempfile::tempdir().unwrap();
        let read = || load_from(home.path()).unwrap().voice_language;
        assert_eq!(read(), "");
        let save =
            |v: &str| change_settings_in(home.path(), &[("voice_language".into(), v.into())]);
        save("es").unwrap();
        assert_eq!(read(), "es");
        assert!(save("klingon").is_err() && save("ES").is_err());
        assert_eq!(read(), "es");
        save("").unwrap();
        assert_eq!(read(), "");
    }

    #[test]
    fn approvals_are_opt_in_and_invalid_changes_are_atomic() {
        let home = tempfile::tempdir().unwrap();
        let read = || load_from(home.path()).unwrap().approvals;
        assert_eq!(read(), Approvals::Dangerous);
        let save =
            |value: &str| change_settings_in(home.path(), &[("approvals".into(), value.into())]);
        save("never").unwrap();
        assert!(save("always").is_err());
        assert_eq!(read(), Approvals::Never);
        save("dangerous").unwrap();
        assert_eq!(read(), Approvals::Dangerous);
    }

    #[test]
    fn custom_instructions_keep_any_text_within_the_limit_and_memory_starts_off() {
        let home = tempfile::tempdir().unwrap();
        let read = || load_from(home.path()).unwrap();
        assert!(!read().memory && read().custom_instructions.is_empty());
        let save =
            |v: &str| change_settings_in(home.path(), &[("custom_instructions".into(), v.into())]);
        let text =
            "Answer in Arabic: أجب بالعربية.\n\t\"\"\"quotes\"\"\" ''' \\ # not a comment 🚲";
        save(text).unwrap();
        assert_eq!(read().custom_instructions, text);
        save(&"é".repeat(MAX_INSTRUCTIONS)).unwrap();
        let refused = save(&"é".repeat(MAX_INSTRUCTIONS + 1)).unwrap_err();
        assert!(refused.to_string().contains("4000 characters"), "{refused}");
        assert_eq!(read().custom_instructions.chars().count(), MAX_INSTRUCTIONS);
        save("").unwrap();
        assert_eq!(read().custom_instructions, "");
    }

    #[test]
    fn a_new_install_listens_hands_free_and_never_binds_a_key_other_apps_own() {
        let config = Config::default();
        assert_eq!(config.voice_activation, "hands-free");
        // Taken by the Claude app on the user's desktop.
        assert_ne!(config.talk_hotkey, "Ctrl+Alt+Space");
        config
            .talk_hotkey
            .split('+')
            .for_each(|k| assert!(!k.is_empty()));
    }

    #[test]
    fn missing_file_writes_all_defaults() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(load_from(home.path()).unwrap(), new_install());
        let text = fs::read_to_string(home.path().join("highdive/config.toml")).unwrap();
        let saved = text.parse::<toml::Table>().unwrap();
        assert_eq!(saved["approvals"].as_str(), Some("dangerous"));
        assert_eq!(saved, toml::Table::try_from(new_install()).unwrap());
        // A file from before the guide never gets it.
        assert!(!Config::parse("engine = 'openai'").unwrap().show_guide);
        // A file written before the key existed saves chats too.
        assert!(Config::parse("engine = 'openai'").unwrap().save_chats);
        assert!(!Config::parse("save_chats = false").unwrap().save_chats);
        change_settings_in(home.path(), &[("show_guide".into(), "false".into())]).unwrap();
        assert!(Config::default().spoken_replies);
        change_settings_in(home.path(), &[("spoken_replies".into(), "false".into())]).unwrap();
        assert!(!load_from(home.path()).unwrap().spoken_replies);
        change_settings_in(home.path(), &[("spoken_replies".into(), "true".into())]).unwrap();
        assert_eq!(load_from(home.path()).unwrap(), Config::default());
    }

    #[test]
    fn racing_first_load_keeps_a_config_that_was_just_published() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let saved = "# user's settings\nmemory = true\n";
        // A different process published this after our initial NotFound.
        fs::write(&file, saved).unwrap();
        assert_eq!(publish_defaults(dir.path(), &file).unwrap(), saved);
        assert_eq!(fs::read_to_string(file).unwrap(), saved);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    // The daemon's lock on its directory, and the file mode, exist on Unix only.
    #[cfg(unix)]
    #[test]
    fn config_writes_do_not_share_the_daemon_directory_lock() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("highdive");
        fs::create_dir(&dir).unwrap();
        let daemon_lock = fs::File::open(&dir).unwrap();
        daemon_lock.try_lock().unwrap();

        change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
        assert!(load_from(home.path()).unwrap().memory);
        let lock = dir.join("config.lock").symlink_metadata().unwrap();
        assert!(lock.is_file());
        assert_eq!(lock.permissions().mode() & 0o077, 0);
    }

    #[test]
    fn a_busy_writer_never_blocks_readers_or_overwrites_the_current_file() {
        let home = tempfile::tempdir().unwrap();
        let original = load_from(home.path()).unwrap();
        let lock = edit_lock(&home.path().join("highdive"), "config.lock").unwrap();
        assert_eq!(load_from(home.path()).unwrap(), original);
        let change = [("memory".into(), "true".into())];
        assert_eq!(
            change_settings_in(home.path(), &change).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(load_from(home.path()).unwrap(), original);
        drop(lock);
        change_settings_in(home.path(), &change).unwrap();
        assert!(load_from(home.path()).unwrap().memory);
    }

    #[test]
    fn concurrent_first_loads_share_one_created_file() {
        use std::sync::{Arc, Barrier};
        let home = tempfile::tempdir().unwrap();
        let barrier = Arc::new(Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = home.path().to_path_buf();
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    load_from(&path).map(|c| c == new_install())
                })
            })
            .collect();
        for handle in handles {
            assert!(handle.join().unwrap().unwrap());
        }
        let text = fs::read_to_string(home.path().join("highdive/config.toml")).unwrap();
        assert_eq!(
            text.parse::<toml::Table>().unwrap(),
            toml::Table::try_from(new_install()).unwrap()
        );
    }

    fn legacy(text: &str) -> (String, String) {
        let c = Config::parse(text).unwrap();
        (c.engine, c.voice_model)
    }

    #[test]
    fn a_new_install_has_no_provider_so_nothing_can_be_sent() {
        let home = tempfile::tempdir().unwrap();
        let c = load_from(home.path()).unwrap();
        assert_eq!(c.engine, "");
        assert_eq!(c.request_settings().cap_cents, u64::MAX, "no limit");
        assert!(c.plan_consent().is_none());
        let text = fs::read_to_string(home.path().join("highdive/config.toml")).unwrap();
        assert!(!text.contains("codex_path"), "{text}");
        assert!(
            LEGACY.iter().all(|k| !text.contains(&format!("\n{k} ="))),
            "{text}"
        );
    }

    #[test]
    fn an_older_file_never_starts_sending_without_the_old_agreement() {
        let flux = "voice_model = 'deepgram-flux'\nvoice_activation = 'push-to-talk'\n";
        for (text, engine) in [
            // Never agreed, in every shape an older file can take.
            ("engine = 'codex'\ncodex_consent = false", ""),
            ("engine = 'openai'\nprovider_consent = false", ""),
            ("engine = 'openai'\ncodex_consent = true", ""),
            ("engine = 'codex'\nprovider_consent = true", ""),
            ("engine = 'codex'\ndiagnostics = false", ""),
            ("engine = 'gemini'\ndaily_spend_cap_usd = 5", ""),
            ("daily_spend_cap_usd = 5", ""),
            ("language = 'en'", ""),
            // Agreed.
            ("engine = 'codex'\ncodex_consent = true", "codex"),
            ("codex_consent = true", "codex"),
            ("engine = 'anthropic'\nprovider_consent = true", "anthropic"),
            // No legacy key: today's format, where choosing the provider is the consent.
            ("engine = 'openai'", "openai"),
            ("", ""),
        ] {
            assert_eq!(legacy(text).0, engine, "{text}");
        }
        assert_eq!(legacy(&format!("{flux}deepgram_consent = false")).1, "");
        assert_eq!(legacy(&format!("{flux}stop_hotkey = 'x'")).1, "");
        assert_eq!(
            legacy(&format!("{flux}deepgram_consent = true")).1,
            "deepgram-flux"
        );
        assert_eq!(legacy(flux).1, "deepgram-flux");
    }

    #[test]
    fn a_save_drops_old_keys_and_keeps_their_meaning_and_the_comments() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        let text = "# my setup\nlanguage = 'ar'\nengine = 'openai' # mine\n# said no\nprovider_consent = false\ndaily_spend_cap_usd = 0 # nothing paid\nstop_hotkey = 'F1'\ndiagnostics = true\ncodex_consent = false\ndeepgram_consent = false\n";
        fs::write(&file, text).unwrap();
        assert_eq!(load_from(home.path()).unwrap().daily_spend_cap_cents, 0);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            text,
            "reading writes nothing"
        );

        change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
        let saved = fs::read_to_string(&file).unwrap();
        for kept in [
            "# my setup\n",
            "# said no\n",
            "engine = \"\" # mine\n",
            "daily_spend_cap_cents = 0 # nothing paid\n",
        ] {
            assert!(saved.contains(kept), "{kept:?} missing from\n{saved}");
        }
        let table: toml::Table = saved.parse().unwrap();
        assert!(LEGACY.iter().all(|k| !table.contains_key(*k)), "{saved}");
        let c = load_from(home.path()).unwrap();
        assert_eq!((c.engine.as_str(), c.daily_spend_cap_cents), ("", 0));
        assert!(change_settings_in(home.path(), &[("language".into(), "en".into())]).is_err());
    }

    #[test]
    fn a_file_with_the_removed_teach_me_switch_keeps_everything() {
        // What 0.2.2 wrote on first start, then saved with a provider, a comment and the switch.
        for on in [false, true] {
            let text = format!(
                "# mine\nvoice_model = \"\"\nvoice_language = \"\"\nwhisper_model = \"base\"\ngguf_model = \"\"\nvoice_activation = \"hands-free\"\nspoken_replies = true\ntalk_hotkey = \"Super+Alt+Space\"\ntype_hotkey = \"Ctrl+Alt+Return\"\nengine = \"openai\" # chosen\nmodel = \"\"\nbase_url = \"\"\ndaily_spend_cap_cents = -1\ndouble_escape_ms = 600\nspeed = \"faster\"\npointer_speed = \"instant\"\nteach_me = {on} # was here\napprovals = \"dangerous\"\nsubtitle_color = \"#ffffff\"\nsubtitle_background = \"#000000\"\nsubtitle_size = 22\nreply_place = \"\"\nbar_place = \"\"\ncustom_instructions = \"\"\nmemory = false\nshow_guide = false\nupdate_automatically = true\n"
            );
            let home = tempfile::tempdir().unwrap();
            fs::create_dir(home.path().join("highdive")).unwrap();
            let file = home.path().join("highdive/config.toml");
            fs::write(&file, &text).unwrap();
            assert_eq!(load_from(home.path()).unwrap().engine, "openai");
            change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
            assert_eq!(
                fs::read_to_string(&file).unwrap(),
                text.replace("memory = false", "memory = true")
                    .replace("speed = \"faster\"\npointer", "thinking = \"low\"\npointer")
            );
            assert_eq!(load_from(home.path()).unwrap().engine, "openai");
            assert!(
                change_settings_in(home.path(), &[("teach_me".into(), "true".into())]).is_err()
            );
        }
    }

    #[test]
    fn a_retired_speech_model_still_loads_and_a_gguf_path_must_be_absolute() {
        for old in ["tiny", "small", "medium"] {
            let config = Config::parse(&format!("voice_model = '{old}'")).unwrap();
            assert_eq!(config.voice_model, old);
        }
        let own = if cfg!(windows) {
            r"C:\m.gguf"
        } else {
            "/m.gguf"
        };
        let text = format!("voice_model = 'gguf'\ngguf_model = '{own}'");
        assert_eq!(Config::parse(&text).unwrap().gguf_model, own);
        assert!(Config::parse("gguf_model = 'm.gguf'").is_err());
    }

    #[test]
    fn whisper_model_is_a_known_size_or_an_absolute_path() {
        let own = if cfg!(windows) {
            r"C:\models\ggml-mine.bin"
        } else {
            "/models/ggml-mine.bin"
        };
        for good in WHISPER_SIZES.iter().copied().chain([own]) {
            assert!(
                Config::parse(&format!("whisper_model = '{good}'")).is_ok(),
                "{good}"
            );
        }
        for bad in ["", "huge", "models/ggml.bin"] {
            assert!(
                Config::parse(&format!("whisper_model = '{bad}'")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn only_this_computer_is_loopback() {
        for yes in [
            "http://localhost:11434/v1",
            "https://127.0.0.1/v1",
            "http://[::1]:8080",
            "http://[0:0:0:0:0:0:0:1]/v1",
        ] {
            assert!(is_loopback(yes), "{yes}");
        }
        for no in [
            "https://api.example.com/v1",
            "http://localhost.evil.com",
            "http://localhost@evil.com",
            "http://127.0.0.1.evil.com",
            "localhost:11434",
            "",
        ] {
            assert!(!is_loopback(no), "{no}");
        }
    }

    #[test]
    fn one_voice_engine_at_a_time_and_either_way_of_talking() {
        assert!(Config::parse("").unwrap().voice_model.is_empty());
        let home = tempfile::tempdir().unwrap();
        let flux = ("voice_model".into(), "deepgram-flux".into());
        change_settings_in(home.path(), std::slice::from_ref(&flux)).unwrap();
        let saved = load_from(home.path()).unwrap();
        assert_eq!(saved.voice_model, "deepgram-flux");
        // The old key is still accepted and decides nothing.
        for activation in ["hands-free", "push-to-talk"] {
            change_settings_in(
                home.path(),
                &[("voice_activation".into(), activation.into())],
            )
            .unwrap();
        }
        // One engine: choosing one replaces the other, in both directions, and never the model
        // that does the tasks.
        change_settings_in(home.path(), &[("model".into(), "gpt-x".into())]).unwrap();
        for engine in ["astra", "medium", "astra", "deepgram-flux", "astra", ""] {
            change_settings_in(home.path(), &[("voice_model".into(), engine.into())]).unwrap();
            let saved = load_from(home.path()).unwrap();
            assert_eq!(
                (saved.voice_model.as_str(), saved.model.as_str()),
                (engine, "gpt-x")
            );
            let text = fs::read_to_string(home.path().join("highdive/config.toml")).unwrap();
            assert_eq!(text.matches("voice_model").count(), 1);
        }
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
    fn codex_session_identity_tracks_model_and_executable_but_not_speed() {
        let identity = |extra: &str| {
            Config::parse(&format!("engine = 'codex'\n{extra}"))
                .unwrap()
                .plan_consent()
        };
        let original = identity("model = 'first'\ncodex_path = '/opt/one/codex'");
        assert!(original.is_some());
        assert_eq!(
            original,
            identity("model = 'first'\ncodex_path = '/opt/one/codex'\nspeed = 'smarter'")
        );
        assert_ne!(
            original,
            identity("model = 'second'\ncodex_path = '/opt/one/codex'")
        );
        assert_ne!(
            original,
            identity("model = 'first'\ncodex_path = '/opt/two/codex'")
        );
        let other = Config::parse("engine = 'compatible'").unwrap();
        assert_eq!(other.plan_consent(), None);
        let claude = Config::parse("engine = 'claude-code'\nmodel = 'm'").unwrap();
        let model = Some("m".into());
        assert_eq!(
            claude.plan_consent(),
            Some(plan::Consent::Claude(claude::Consent { model }))
        );
        let google = Config::parse("engine = 'antigravity'").unwrap();
        assert_eq!(
            google.plan_consent(),
            Some(plan::Consent::Antigravity(antigravity::Consent {
                model: None
            }))
        );
    }

    #[test]
    fn the_settings_page_sets_everything_openrouter_needs_in_one_save() {
        let home = tempfile::tempdir().unwrap();
        change_settings_in(
            home.path(),
            &[
                ("engine".into(), "compatible".into()),
                ("base_url".into(), "https://openrouter.ai/api/v1".into()),
                ("model".into(), "google/gemini-2.5-flash".into()),
            ],
        )
        .unwrap();
        let c = load_from(home.path()).unwrap();
        assert_eq!(
            (c.engine.as_str(), c.base_url.as_str(), c.model.as_str()),
            (
                "compatible",
                "https://openrouter.ai/api/v1",
                "google/gemini-2.5-flash"
            )
        );
        let page: serde_json::Value = serde_json::to_value(&c).unwrap();
        assert_eq!(page["base_url"], "https://openrouter.ai/api/v1");
    }

    #[test]
    fn each_provider_keeps_its_own_model_and_each_server_its_own_address() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        // A file as an older release wrote it.
        fs::write(
            home.path().join("highdive/config.toml"),
            "engine = 'compatible'\nmodel = 'llama' # mine\nbase_url = 'http://localhost:11434/v1'\n",
        )
        .unwrap();
        let chosen = |changes: &[(&str, &str)]| {
            let changes: Vec<_> = changes
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            change_settings_in(home.path(), &changes).unwrap();
            let c = load_from(home.path()).unwrap();
            (c.model, c.base_url)
        };
        let is = |model: &str, address: &str| (model.to_string(), address.to_string());
        assert_eq!(chosen(&[("engine", "openrouter")]), is("", ""));
        chosen(&[("model", "a/b")]);
        assert_eq!(chosen(&[("engine", "compatible-anthropic")]), is("", ""));
        chosen(&[("base_url", "https://claude.example"), ("model", "c")]);
        assert_eq!(
            chosen(&[("engine", "compatible")]),
            is("llama", "http://localhost:11434/v1")
        );
        assert_eq!(chosen(&[("engine", "openrouter")]).0, "a/b");
        assert_eq!(chosen(&[("engine", "codex")]).0, "");
        assert_eq!(
            chosen(&[("engine", "compatible-anthropic")]),
            is("c", "https://claude.example")
        );
        // Settings lists those used before, also one left at its default model.
        chosen(&[("engine", "deepseek")]);
        assert_eq!(chosen(&[("engine", "codex")]).0, "");
        let used = load_from(home.path()).unwrap().saved_models;
        assert!(used.contains_key("deepseek") && used.contains_key("openrouter"));
        assert_eq!(chosen(&[("engine", "deepseek")]).0, "");
    }

    #[test]
    fn a_subtitle_change_is_kept_beside_the_other_settings_and_a_bad_one_writes_nothing() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        fs::write(&file, "daily_spend_cap_cents = 25").unwrap();
        let yellow = StylePatch {
            color: Some("#ffe14d".into()),
            background: Some("#000000".into()),
            size: Some(32),
        };
        let style = change_subtitle_style_in(home.path(), &yellow).unwrap();
        assert_eq!((style.color.as_str(), style.size), ("#ffe14d", 32));
        let loaded = load_from(home.path()).unwrap();
        assert_eq!(
            (loaded.daily_spend_cap_cents, loaded.subtitles()),
            (25, style.clone())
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
        let before = "# my setup\nvoice_model = 'small'   # my preference\n\n[ignored]\n";
        // A table is not a setting: the file is invalid, so nothing may be written over it.
        fs::write(&file, before).unwrap();
        let blue = StylePatch {
            background: Some("#0b1f4d".into()),
            ..StylePatch::default()
        };
        assert!(change_subtitle_style_in(home.path(), &blue).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        let before = "# my setup\nvoice_model = 'small'   # my preference\n\nsubtitle_size = 20 # big eyes\n# end\n";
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
            "voice_model = 'small'   # my preference\n\n",
            "subtitle_size = 30 # big eyes\n",
            "# end\n",
        ] {
            assert!(after.contains(kept), "{kept:?} missing from\n{after}");
        }
        assert!(after.contains("subtitle_background = \"#0b1f4d\""));
        assert_eq!(load_from(home.path()).unwrap().subtitle_size, 30);
    }

    #[test]
    fn the_page_changes_settings_by_name_and_a_bad_change_writes_nothing() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("highdive")).unwrap();
        let file = home.path().join("highdive/config.toml");
        fs::write(&file, "# mine\npointer_speed = 'fast' # watchable\n").unwrap();
        let set = |pairs: &[(&str, &str)]| {
            let pairs: Vec<_> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            change_settings_in(home.path(), &pairs)
        };
        set(&[
            ("pointer_speed", "slow"),
            ("memory", "true"),
            ("daily_spend_cap_cents", "250"),
            ("thinking", "high"),
            ("engine", "gemini"),
        ])
        .unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("# mine\n") && text.contains("pointer_speed = \"slow\" # watchable"),
            "{text}"
        );
        let c = load_from(home.path()).unwrap();
        assert_eq!(
            (
                c.pointer_speed.as_str(),
                c.memory,
                c.daily_spend_cap_cents,
                c.thinking.as_str(),
                c.engine.as_str()
            ),
            ("slow", true, 250, "high", "gemini")
        );
        // Each of these must leave the file exactly as it is, even when other keys in the same call were fine.
        for bad in [
            vec![("pointer_speed", "ludicrous")],
            vec![("memory", "maybe")],
            vec![("daily_spend_cap_cents", "2.5")],
            vec![("thinking", "high"), ("nonsense", "1")],
            vec![("thinking", "high"), ("engine", "claude")],
            vec![("thinking", "high"), ("voice_model", "huge")],
            vec![
                ("subtitle_color", "#ffffff"),
                ("subtitle_background", "#ffffff"),
            ],
        ] {
            assert!(set(&bad).is_err(), "{bad:?}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text, "{bad:?}");
        }
        assert!(
            set(&[
                ("subtitle_color", "#000000"),
                ("subtitle_background", "#ffffff")
            ])
            .is_ok(),
            "a pair that is readable together may be saved together"
        );
        assert_eq!(load_from(home.path()).unwrap().subtitle_color, "#000000");
    }

    #[test]
    fn the_page_snapshot_lists_the_settings() {
        let page = settings_value(&Config::default(), |_| {
            panic!("no engine, no API key field")
        });
        assert_eq!(page["config"]["pointer_speed"], "instant");
        assert_eq!(page["config"]["thinking"], "low");
        assert!(page["thinking_levels"].as_array().unwrap().is_empty());
        assert_eq!(page["config"]["codex_path"], "");
        assert_eq!(page["environment_key_available"], false);
    }

    #[test]
    fn the_page_reports_only_the_presence_of_the_selected_providers_environment_key() {
        for (engine, key) in [
            ("openai", "OPENAI_API_KEY"),
            ("anthropic", "ANTHROPIC_API_KEY"),
            ("gemini", "GEMINI_API_KEY"),
            ("compatible", "HIGHDIVE_COMPATIBLE_API_KEY"),
        ] {
            let config = Config {
                engine: engine.into(),
                ..Config::default()
            };
            let page = settings_value(&config, |name| name == key);
            assert_eq!(page["environment_key_name"], key);
            assert_eq!(page["environment_key_available"], true);
            assert_eq!(
                settings_value(&config, |_| false)["environment_key_available"],
                false
            );
        }
    }

    #[test]
    fn the_page_offers_the_levels_of_the_chosen_model() {
        let levels = |engine: &str, model: &str| {
            let config = Config {
                engine: engine.into(),
                model: model.into(),
                ..Config::default()
            };
            settings_value(&config, |_| false)["thinking_levels"].to_string()
        };
        let all = r#"["low","medium","high"]"#;
        for (engine, model) in [
            ("codex", ""),
            ("claude-code", ""),
            ("antigravity", ""),
            ("openai", ""),
            ("anthropic", ""),
            ("gemini", ""),
            ("openrouter", "google/gemini-3.8-flash"),
            ("vercel", "anthropic/claude-sonnet-5.6"),
        ] {
            assert_eq!(levels(engine, model), all, "{engine} {model}");
        }
        assert_eq!(levels("deepseek", ""), r#"["low","high"]"#);
        for (engine, model) in [
            ("", ""),
            ("gemini", "gemini-2.5-flash"),
            ("openrouter", "unknown/model"),
            ("openrouter", ""),
            ("compatible", "gpt-6-luna"),
        ] {
            assert_eq!(levels(engine, model), "[]", "{engine} {model}");
        }
        let two = providers::thinking("deepseek", "deepseek-flash");
        assert_eq!(Thinking::Low.among(two), Some(Thinking::Low));
        assert_eq!(Thinking::Medium.among(two), Some(Thinking::High));
        assert_eq!(Thinking::High.among(&[]), None);
    }

    #[test]
    fn the_old_speed_becomes_a_thinking_level_and_keeps_its_comment() {
        for (old, level) in [("faster", "low"), ("smarter", "high")] {
            let home = tempfile::tempdir().unwrap();
            fs::create_dir(home.path().join("highdive")).unwrap();
            let file = home.path().join("highdive/config.toml");
            fs::write(&file, format!("# mine\nspeed = '{old}' # so\n")).unwrap();
            assert_eq!(load_from(home.path()).unwrap().thinking, level);
            change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
            let saved = fs::read_to_string(&file).unwrap();
            assert!(
                saved.starts_with(&format!("# mine\nthinking = \"{level}\" # so\n")),
                "{saved}"
            );
            assert!(change_settings_in(home.path(), &[("speed".into(), old.into())]).is_err());
        }
        assert!(Config::parse("thinking = 'smarter'").is_err());
        assert!(Config::parse("speed = 'nonsense'").is_err());
    }

    #[test]
    fn negative_cap_names_field_and_range() {
        assert!(Config::parse("daily_spend_cap_cents = -1").is_ok());
        let err = Config::parse("daily_spend_cap_cents = -2")
            .unwrap_err()
            .to_string();
        assert!(err.contains("daily_spend_cap_cents") && err.contains(">= 0"));
    }

    #[test]
    fn rejects_invalid_settings() {
        for text in [
            "voice_model='large'",
            "voice_activation='always'",
            "talk_hotkey=' '",
            "type_hotkey=''",
            "spoken_replies=1",
            "model=1",
            "codex_path=1",
            "daily_spend_cap_usd=1.5",
            "daily_spend_cap_cents=1.5",
            "typo=true",
            "double_escape_ms=-1",
            "double_escape_ms=9000",
            "memory='yes'",
            "speed='fastest'",
            "pointer_speed='warp'",
            "reply_place='500'",
            "reply_place='500 1001'",
            "reply_place='-1 5'",
            "bar_place='500 1001'",
            "subtitle_size=13",
            "subtitle_size=49",
            "subtitle_size=-1",
            "subtitle_color='yellow'",
            "subtitle_color='#ffffff'\nsubtitle_background='#ffffff'",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_config_stays_a_link_and_its_target_gets_the_change() {
        let (home, dotfiles) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (link, real) = (
            home.path().join("highdive/config.toml"),
            dotfiles.path().join("highdive.toml"),
        );
        fs::create_dir(home.path().join("highdive")).unwrap();
        fs::write(&real, "# mine\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
        assert!(link.is_symlink());
        let text = fs::read_to_string(&real).unwrap();
        assert!(
            text.contains("# mine") && text.contains("memory = true"),
            "{text}"
        );
        assert!(load_from(home.path()).unwrap().memory);
    }

    /// Another program holds config.toml without sharing it, as a virus scanner does.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_is_waited_for_and_never_damaged() {
        use std::os::windows::fs::OpenOptionsExt;
        let home = tempfile::tempdir().unwrap();
        load_from(home.path()).unwrap();
        let file = home.path().join("highdive/config.toml");
        let before = fs::read_to_string(&file).unwrap();
        let held = || {
            let mut options = fs::File::options();
            options.read(true).share_mode(0);
            options.open(&file).unwrap()
        };
        let save = || change_settings_in(home.path(), &[("memory".into(), "true".into())]);
        let holder = held();
        assert!(save().is_err(), "saved while the file was held");
        drop(holder);
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
        let holder = held();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(holder);
        });
        save().unwrap();
        release.join().unwrap();
        assert!(load_from(home.path()).unwrap().memory);
    }

    /// Held so that reading works and replacing does not.
    #[cfg(windows)]
    #[test]
    fn a_file_held_open_for_reading_is_replaced_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        let home = tempfile::tempdir().unwrap();
        load_from(home.path()).unwrap();
        let mut options = fs::File::options();
        options.read(true).share_mode(SHARE_READ);
        let holder = options
            .open(home.path().join("highdive/config.toml"))
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(holder);
        });
        change_settings_in(home.path(), &[("memory".into(), "true".into())]).unwrap();
        release.join().unwrap();
        assert!(load_from(home.path()).unwrap().memory);
    }
}
