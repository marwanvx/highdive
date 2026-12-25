//! The Windows calls behind what `highdive-core` does the same way everywhere.
mod folders;
pub(crate) mod job;
pub(crate) use folders::known_folder;
