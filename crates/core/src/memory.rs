//! What the user let Highdive remember: one small JSON file in the state folder, so one per
//! operating system user. Readable and not encrypted. Its texts never go into a log or an error.
use crate::config::{edit_lock, put_in_place, while_held};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_ENTRIES: usize = 50;
/// Short enough for the approval question to show all of it in any script.
pub const MAX_CHARS: usize = 200;
/// Far above what the limits can fill.
const MAX_FILE: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u32,
    pub text: String,
    /// When it was last saved, in Unix seconds.
    pub saved: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    /// The highest id ever given: a reused one could make "forget 3" hit another memory.
    last: u32,
    memories: Vec<Entry>,
}

#[derive(Clone, Debug)]
pub struct Store(PathBuf);

impl Store {
    /// `highdive/memory.json` under this user's state folder.
    pub fn user() -> io::Result<Self> {
        Ok(Self(
            crate::folders::state_home()?.join("highdive/memory.json"),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn list(&self) -> io::Result<Vec<Entry>> {
        Ok(self.read()?.memories)
    }

    /// The same text twice is one memory.
    pub fn add(&self, text: &str) -> io::Result<Entry> {
        let text = check(text)?;
        self.change(|saved| {
            if let Some(same) = saved.memories.iter().find(|m| m.text == text) {
                return Ok(same.clone());
            }
            if saved.memories.len() >= MAX_ENTRIES {
                return Err(full());
            }
            saved.last = saved
                .last
                .checked_add(1)
                .ok_or_else(|| io::Error::other("no memory ids are left"))?;
            let entry = Entry {
                id: saved.last,
                text,
                saved: now(),
            };
            saved.memories.push(entry.clone());
            Ok(entry)
        })
    }

    pub fn replace(&self, id: u32, text: &str) -> io::Result<Entry> {
        let text = check(text)?;
        self.change(|saved| {
            let entry = saved
                .memories
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| missing(id))?;
            entry.text = text;
            entry.saved = now();
            Ok(entry.clone())
        })
    }

    pub fn remove(&self, id: u32) -> io::Result<()> {
        self.change(|saved| {
            let at = saved
                .memories
                .iter()
                .position(|m| m.id == id)
                .ok_or_else(|| missing(id))?;
            saved.memories.remove(at);
            Ok(())
        })
    }

    /// Delete them all. Only ever by the user's own command, so it also removes a damaged file.
    pub fn clear(&self) -> io::Result<()> {
        if !self.0.try_exists()? {
            return Ok(());
        }
        let _lock = edit_lock(self.folder()?, "memory.lock")?;
        match while_held(|| fs::remove_file(&self.0)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn folder(&self) -> io::Result<&Path> {
        self.0
            .parent()
            .ok_or_else(|| io::Error::other("the memory file has no folder"))
    }

    fn read(&self) -> io::Result<Saved> {
        let damaged = |why: String| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "the memory file {} is damaged ({why}). It was left as it is: repair it, or delete all memories.",
                    self.0.display()
                ),
            )
        };
        match fs::metadata(&self.0) {
            Ok(file) if file.len() > MAX_FILE => return Err(damaged("too large".into())),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Saved::default()),
            Err(e) => return Err(e),
        }
        let bytes = while_held(|| fs::read(&self.0))?;
        // serde's own message can quote the file.
        let saved: Saved = serde_json::from_slice(&bytes)
            .map_err(|e| damaged(format!("line {}, column {}", e.line(), e.column())))?;
        let ids: std::collections::HashSet<_> = saved.memories.iter().map(|m| m.id).collect();
        if saved.memories.len() > MAX_ENTRIES
            || ids.len() != saved.memories.len()
            || ids.iter().any(|id| *id > saved.last)
            || saved
                .memories
                .iter()
                .any(|m| m.text.chars().count() > MAX_CHARS)
        {
            return Err(damaged("over the limits, or ids that repeat".into()));
        }
        Ok(saved)
    }

    /// One writer at a time, and the file is replaced whole. A damaged one is never written over.
    fn change<T>(&self, change: impl FnOnce(&mut Saved) -> io::Result<T>) -> io::Result<T> {
        let dir = self.folder()?;
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(dir)?;
        let _lock = edit_lock(dir, "memory.lock")?;
        let mut saved = self.read()?;
        let done = change(&mut saved)?;
        // Readable by the owner alone, as temporary files are.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut file, &saved)?;
        put_in_place(file, &self.0)?;
        Ok(done)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn full() -> io::Error {
    io::Error::other(format!(
        "memory is full ({MAX_ENTRIES}): delete or replace one first"
    ))
}

fn missing(id: u32) -> io::Error {
    io::Error::other(format!("there is no memory {id}"))
}

/// The text as it is kept, one line, or why it is not.
pub fn check(text: &str) -> io::Result<String> {
    // Line breaks and direction overrides could disguise what the approval question shows.
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let text = text.trim();
    if text.is_empty() {
        return Err(io::Error::other("a memory needs some text"));
    }
    if text.chars().count() > MAX_CHARS {
        return Err(io::Error::other(format!(
            "a memory can be at most {MAX_CHARS} characters"
        )));
    }
    if looks_secret(text) {
        return Err(io::Error::other(
            "it holds what looks like a key, or a card, account, ID or phone number, which are not kept",
        ));
    }
    Ok(text.to_owned())
}

/// Shapes that need no language: nine or more digits, also grouped by spaces or dashes, and a long
/// unbroken run of letters mixed with digits.
/// shortcut: a password made of words, or a short code, passes; the approval question is what the
/// user has to catch those.
fn looks_secret(text: &str) -> bool {
    let mut digits = 0;
    for c in text.chars() {
        if c.is_numeric() {
            digits += 1;
            if digits >= 9 {
                return true;
            }
        } else if !(c.is_whitespace() || c == '-') {
            digits = 0;
        }
    }
    text.split(|c: char| !c.is_ascii_alphanumeric()).any(|run| {
        run.len() >= 16
            && run.bytes().any(|b| b.is_ascii_digit())
            && run.bytes().any(|b| b.is_ascii_alphabetic())
    })
}

#[cfg(test)]
mod tests;
