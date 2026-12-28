//! The Windows calls behind what `highdive-core` does the same way everywhere.
mod folders;
pub(crate) mod job;
pub(crate) mod security;
pub(crate) mod shell;
pub(crate) use folders::{known_folder, save_folders};
