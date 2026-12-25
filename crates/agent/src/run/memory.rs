//! The `memory` tool. A memory outlives its task and returns to the model in later ones, so a page
//! or file the model read must not be able to plant or erase one: every change is shown to the user
//! and asked about, under every approval setting.
use super::Tools;
use crate::{desktop::Desktop, tools::MemoryAction};
use highdive_core::{
    action::{Context, Effect, MemoryChange, Target},
    memory::{Entry, Store, check},
};

pub(crate) struct Remembering {
    pub(crate) store: Store,
    /// What this conversation was told; a difference from the file means it is out of date.
    pub(crate) known: Option<Vec<Entry>>,
    /// Asked when a change is made, so that turning memory off also stops a running task.
    pub(crate) on: fn() -> bool,
}

impl Remembering {
    pub(crate) fn new(store: Store, on: fn() -> bool) -> Self {
        let known = store
            .list()
            .inspect_err(|e| highdive_core::note!("highdive: {e}"))
            .ok();
        Self { store, known, on }
    }
}

impl<D: Desktop> Tools<D> {
    /// Offers the tool; None while memory is off.
    pub(crate) fn set_memory(&mut self, memory: Option<Remembering>) {
        self.memory = memory;
    }

    /// Told what was remembered or forgotten, for the reply to say.
    pub(crate) fn with_memory_notice(mut self, f: impl Fn(String) + Send + 'static) -> Self {
        self.remembered = Some(Box::new(f));
        self
    }

    /// Whether the conversation still matches the setting and the file. After the user edits or
    /// deletes a memory, the old text must not be sent again.
    pub(crate) fn memory_current(&self, on: bool) -> bool {
        match &self.memory {
            None => !on,
            Some(m) => on && m.store.list().ok() == m.known,
        }
    }

    pub(super) async fn memory(
        &mut self,
        action: MemoryAction,
        text: Option<String>,
        id: Option<u32>,
    ) -> Result<String, String> {
        let Some(m) = self.memory.as_ref().filter(|m| (m.on)()) else {
            return Err("memory is off".into());
        };
        let (store, saved) = (m.store.clone(), m.store.list().map_err(|e| e.to_string())?);
        let old = match id {
            Some(id) => Some(
                saved
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or_else(|| format!("there is no memory {id}"))?,
            ),
            None => None,
        };
        // Refused texts are refused before the user is asked.
        let text = match action {
            MemoryAction::Save => {
                Some(check(&text.unwrap_or_default()).map_err(|e| e.to_string())?)
            }
            MemoryAction::Forget => None,
        };
        if let Some(text) = &text
            && let Some(same) = saved.iter().find(|e| &e.text == text)
        {
            return Ok(format!("already saved as memory {}", same.id));
        }
        let change = match (&text, old) {
            (Some(text), None) => MemoryChange::Save(text.clone()),
            (Some(text), Some(old)) => MemoryChange::Replace {
                from: old.text.clone(),
                to: text.clone(),
            },
            (None, Some(old)) => MemoryChange::Forget(old.text.clone()),
            (None, None) => return Err("give the id to forget".into()),
        };
        self.gate(Target::Focused, Effect::Memory(change), Context::default())
            .await
            .map(drop)?;
        let Some(m) = self.memory.as_mut().filter(|m| (m.on)()) else {
            return Err("memory is off".into());
        };
        let (said, notice) = match (text, id) {
            (Some(text), None) => {
                let entry = store.add(&text).map_err(|e| e.to_string())?;
                // The conversation now holds it; after a replace or forget it holds the old text,
                // so the next request starts a new one.
                if let Some(known) = &mut m.known {
                    known.push(entry.clone());
                }
                (
                    format!("saved as memory {}", entry.id),
                    format!("Remembered: {}", entry.text),
                )
            }
            (Some(text), Some(id)) => {
                let entry = store.replace(id, &text).map_err(|e| e.to_string())?;
                (
                    format!("memory {id} replaced"),
                    format!("Remembered: {}", entry.text),
                )
            }
            (None, id) => {
                let id = id.unwrap_or_default();
                let gone = saved.iter().find(|e| e.id == id);
                store.remove(id).map_err(|e| e.to_string())?;
                (
                    format!("memory {id} forgotten"),
                    format!("Forgot: {}", gone.map_or("", |e| &e.text)),
                )
            }
        };
        if let Some(tell) = &self.remembered {
            tell(notice);
        }
        Ok(said)
    }
}

#[cfg(test)]
mod tests;
