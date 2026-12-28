//! Why a system would swallow input, as plain logic over what its adapter reads, so every system tests it.

use std::{fmt, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    HigherRights,
    SecureScreen,
    LockScreen,
}

impl Block {
    /// A fixed word for the debug log.
    pub fn code(self) -> &'static str {
        match self {
            Self::HigherRights => "administrator_window",
            Self::SecureScreen => "protected_screen",
            Self::LockScreen => "screen_locked",
        }
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::HigherRights => {
                "that window runs as administrator, so Windows does not let Highdive control it; do this step yourself"
            }
            Self::SecureScreen => {
                "Windows is showing a permission prompt or another protected screen; answer it, then ask again"
            }
            Self::LockScreen => "the screen is locked; unlock it, then ask again",
        })
    }
}

impl std::error::Error for Block {}

impl From<Block> for io::Error {
    fn from(block: Block) -> Self {
        io::Error::new(io::ErrorKind::PermissionDenied, block)
    }
}

/// `locked` is the session's lock state and `desktop` the name of the desktop receiving input, none when it
/// cannot be opened. Ordinary programs live on the desktop named "Default".
pub fn screen(locked: bool, desktop: Option<&str>) -> Option<Block> {
    if locked {
        Some(Block::LockScreen)
    } else if desktop.is_none_or(|name| !name.eq_ignore_ascii_case("Default")) {
        Some(Block::SecureScreen)
    } else {
        None
    }
}

/// Integrity levels. One that cannot be read counts as higher.
pub fn window(ours: Option<u32>, theirs: Option<u32>) -> Option<Block> {
    match (ours, theirs) {
        (Some(ours), Some(theirs)) if theirs <= ours => None,
        _ => Some(Block::HigherRights),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ordinary_desktop_takes_input() {
        assert_eq!(screen(false, Some("Default")), None);
        assert_eq!(screen(false, Some("default")), None);
        assert_eq!(screen(false, Some("Winlogon")), Some(Block::SecureScreen));
        assert_eq!(screen(false, None), Some(Block::SecureScreen));
        assert_eq!(screen(true, Some("Default")), Some(Block::LockScreen));
        assert_eq!(screen(true, None), Some(Block::LockScreen));
    }

    #[test]
    fn a_higher_or_unreadable_level_is_refused() {
        let (medium, high) = (Some(0x2000), Some(0x3000));
        assert_eq!(window(medium, medium), None);
        assert_eq!(window(high, medium), None);
        assert_eq!(window(medium, high), Some(Block::HigherRights));
        assert_eq!(window(medium, None), Some(Block::HigherRights));
        assert_eq!(window(None, medium), Some(Block::HigherRights));
        assert_eq!(window(None, None), Some(Block::HigherRights));
    }
}
