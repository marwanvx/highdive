//! The agent's desktop on Linux: one adapter for the Wayland portals and one for X11, and the
//! clipboard, volume, media and launching they share.
pub mod clipboard;
pub(crate) mod clock;
pub mod control;
pub(crate) mod elements;
pub(crate) mod files;
pub mod open;
pub(crate) mod os;
pub mod portal;
pub mod x11;
