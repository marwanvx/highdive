//! The Windows calls behind what `highdive-core` does the same way everywhere.
mod folders;
pub(crate) mod job;
mod security;
pub(crate) use folders::known_folder;
