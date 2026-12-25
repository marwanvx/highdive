//! Per-language vocabulary for the risk policy, loaded from `words.toml`. English is in `risk.rs`
//! and always checked; the languages here add to it. See the header of the data file for the rules.
use std::{collections::BTreeMap, sync::OnceLock};

type Table = BTreeMap<String, Vec<String>>;

const COMMIT: &[&str] = &[
    "send",
    "post",
    "submit",
    "delete",
    "overwrite",
    "buy",
    "pay",
    "confirm",
    "transfer",
    "install",
    "run",
    "discard",
];

/// Unicode lowercase; a Turkish capital dotted I would otherwise leave a combining dot behind.
fn norm(s: &str) -> String {
    s.to_lowercase().replace('\u{307}', "")
}

fn tables() -> &'static BTreeMap<String, Table> {
    static TABLES: OnceLock<BTreeMap<String, Table>> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut all: BTreeMap<String, Table> =
            toml::from_str(include_str!("words.toml")).expect("risk/words.toml is valid");
        for word in all.values_mut().flat_map(|t| t.values_mut().flatten()) {
            *word = norm(word);
        }
        all
    })
}

/// Languages that have a table, for tests and docs.
#[cfg(test)]
pub fn languages() -> impl Iterator<Item = &'static str> {
    tables().keys().map(String::as_str)
}

#[cfg(test)]
pub fn entries(language: &str, key: &str) -> &'static [String] {
    tables()[language].get(key).map_or(&[], Vec::as_slice)
}

fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric()).collect()
}

/// A phrase, or a word of a script with no word spaces, is a substring; the rest are whole words.
fn mentions(text: &str, tokens: &[&str], entry: &str) -> bool {
    if entry.contains(char::is_whitespace) || super::has_uncased_letters(entry) {
        text.contains(entry)
    } else {
        tokens.contains(&entry)
    }
}

fn any(text: &str, table: &Table, keys: &[&str]) -> bool {
    let text = norm(text);
    let tokens = words(&text);
    keys.iter()
        .filter_map(|k| table.get(*k))
        .flatten()
        .any(|entry| mentions(&text, &tokens, entry))
}

/// A commit word of any shipped language: the page may not be in the language of the desktop.
pub fn commit(text: &str) -> bool {
    tables().values().any(|t| any(text, t, COMMIT))
}

pub fn sends(text: &str) -> bool {
    tables().values().any(|t| any(text, t, &["send"]))
}

pub fn transfers(text: &str) -> bool {
    tables().values().any(|t| any(text, t, &["transfer"]))
}

pub fn pays(text: &str) -> bool {
    tables()
        .values()
        .any(|t| any(text, t, &["buy", "pay", "transfer"]))
}

/// Plain substring match of `key` in every language. Short ASCII entries (pin, otp) stay whole words.
pub fn contains(text: &str, key: &str) -> bool {
    let text = norm(text);
    let tokens = words(&text);
    tables()
        .values()
        .filter_map(|t| t.get(key))
        .flatten()
        .any(|entry| {
            if entry.is_ascii() && entry.len() <= 4 {
                tokens.contains(&entry.as_str())
            } else {
                text.contains(entry.as_str())
            }
        })
}

/// The languages detected for one control: the control's own locale and the session's.
pub struct Langs {
    tables: Vec<&'static Table>,
    /// A language was detected that has no table here: ask more instead of trusting the words.
    pub unknown: bool,
}

/// `fr_FR.UTF-8`, `pt-BR`, `zh_CN@x` to `fr`, `pt`, `zh`; C, POSIX and empty name no language.
fn language(tag: &str) -> Option<String> {
    let lang = tag
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    (!matches!(lang.as_str(), "" | "c" | "posix")).then_some(lang)
}

/// The tags the session names: LANGUAGE (a colon list), LC_ALL, LC_MESSAGES, LANG.
#[cfg(any(not(windows), test))]
pub fn session_tags(get: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut tags: Vec<String> = get("LANGUAGE")
        .map(|v| v.split(':').map(str::to_owned).collect())
        .unwrap_or_default();
    tags.extend(
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| get(k)),
    );
    tags
}

fn session() -> &'static [String] {
    // Hermetic tests: the machine's own locale must not decide a test.
    #[cfg(test)]
    return &[];
    #[cfg(not(test))]
    {
        static SESSION: OnceLock<Vec<String>> = OnceLock::new();
        #[cfg(not(windows))]
        let tags = || session_tags(|k| std::env::var(k).ok());
        // Windows says it in the user's settings, not in variables. An app may be in the display
        // language or follow the formats, so both count.
        #[cfg(windows)]
        let tags = crate::language::windows_languages;
        SESSION.get_or_init(tags)
    }
}

impl Langs {
    pub fn from_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Self {
        let (mut selected, mut unknown) = (Vec::new(), false);
        for lang in tags.into_iter().filter_map(language) {
            match tables().get(&lang) {
                Some(table) => selected.push(table),
                None => unknown |= lang != "en",
            }
        }
        Self {
            tables: selected,
            unknown,
        }
    }

    pub fn of(element_locale: &str) -> Self {
        Self::from_tags(std::iter::once(element_locale).chain(session().iter().map(String::as_str)))
    }

    /// Whether a detected language has a table, so that its labels can be read.
    pub fn known(&self) -> bool {
        !self.tables.is_empty()
    }

    /// A field that only navigates (search, address, filter) in a detected language.
    pub fn navigates(&self, name: &str) -> bool {
        self.tables.iter().any(|t| any(name, t, &["navigate"]))
    }

    fn exact(&self, label: &str, keys: &[&str]) -> bool {
        let label = norm(label);
        let label = label
            .trim()
            .trim_end_matches(['.', '…', '?', '!', '。'])
            .trim();
        self.tables
            .iter()
            .flat_map(|t| keys.iter().filter_map(|k| t.get(*k)).flatten())
            .any(|w| w == label)
    }

    /// Cancel, save, keep editing: what keeps a discard dialog safe.
    pub fn cancels(&self, label: &str) -> bool {
        self.exact(label, &["cancel"])
    }

    /// A button that only dismisses (cancel, close, no, later, back).
    pub fn dismisses(&self, label: &str) -> bool {
        self.exact(label, &["cancel", "dismiss"])
    }
}
