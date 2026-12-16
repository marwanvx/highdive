#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Up,
    Down,
}

pub fn scroll(text: &str) -> Option<Scroll> {
    let normalized = text
        .trim()
        .trim_end_matches(['.', '!', '?', ','])
        .to_ascii_lowercase();
    let mut words = normalized.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("scroll"), None, None) | (Some("scroll" | "go"), Some("down"), None) => {
            Some(Scroll::Down)
        }
        (Some("scroll" | "go"), Some("up"), None) => Some(Scroll::Up),
        _ => None,
    }
}

#[test]
fn only_complete_scroll_commands_scroll() {
    for text in ["Scroll down.", " SCROLL! ", "Go  down"] {
        assert_eq!(scroll(text), Some(Scroll::Down));
    }
    for text in ["scroll up", "Go up."] {
        assert_eq!(scroll(text), Some(Scroll::Up));
    }
    for text in [
        "",
        "go",
        "don't scroll",
        "scroll down twice",
        "go upstairs",
        "scroll-up",
        "turn the volume up",
    ] {
        assert_eq!(scroll(text), None);
    }
}
