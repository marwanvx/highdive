//! What UI Automation's control types and texts mean in Highdive's terms. Plain logic, so every system tests it.
use crate::elements::NAME_CHARS;
use std::ops::Range;

pub const BUTTON: i32 = 50000;
pub const CHECK_BOX: i32 = 50002;
pub const COMBO_BOX: i32 = 50003;
pub const EDIT: i32 = 50004;
pub const HYPERLINK: i32 = 50005;
pub const LIST_ITEM: i32 = 50007;
pub const LIST: i32 = 50008;
pub const MENU_ITEM: i32 = 50011;
pub const RADIO_BUTTON: i32 = 50013;
pub const SLIDER: i32 = 50015;
pub const SPINNER: i32 = 50016;
pub const SCROLL_BAR: i32 = 50014;
pub const TAB: i32 = 50018;
pub const TAB_ITEM: i32 = 50019;
pub const TEXT: i32 = 50020;
pub const TREE: i32 = 50023;
pub const TREE_ITEM: i32 = 50024;
pub const DATA_GRID: i32 = 50028;
pub const DATA_ITEM: i32 = 50029;
pub const DOCUMENT: i32 = 50030;
pub const SPLIT_BUTTON: i32 = 50031;

/// The control types that can be in the element map.
pub const LISTED: [i32; 15] = [
    BUTTON,
    CHECK_BOX,
    COMBO_BOX,
    EDIT,
    HYPERLINK,
    LIST_ITEM,
    MENU_ITEM,
    RADIO_BUTTON,
    SLIDER,
    SPINNER,
    TAB_ITEM,
    TREE_ITEM,
    DATA_ITEM,
    DOCUMENT,
    SPLIT_BUTTON,
];

/// What a dialog holds when it asks more of the user than to answer it.
pub const ASKS_FOR_INPUT: [i32; 11] = [
    CHECK_BOX,
    COMBO_BOX,
    EDIT,
    RADIO_BUTTON,
    SLIDER,
    SPINNER,
    LIST,
    TREE,
    TAB,
    DATA_GRID,
    DOCUMENT,
];

/// The role as the element map and the policy name it on Linux. A document counts only when it takes text: a
/// page that is only read is not a control.
pub fn role(control: i32, editable: bool) -> Option<&'static str> {
    Some(match control {
        BUTTON | SPLIT_BUTTON => "button",
        CHECK_BOX => "checkbox",
        COMBO_BOX => "combobox",
        EDIT => "textbox",
        DOCUMENT if editable => "textbox",
        HYPERLINK => "link",
        LIST_ITEM | DATA_ITEM => "listitem",
        MENU_ITEM => "menuitem",
        RADIO_BUTTON => "radio",
        SLIDER => "slider",
        SPINNER => "spinbutton",
        TAB_ITEM => "tab",
        TREE_ITEM => "treeitem",
        _ => return None,
    })
}

/// A name as the map shows it: no control characters, cut short.
pub fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(NAME_CHARS)
        .collect()
}

/// The selection as byte offsets of `text`, from what stands before it and what it holds. None when the pieces do
/// not add up to the text, as when it changed between the reads.
pub fn selection(text: &str, before: &str, selected: &str) -> Option<Range<usize>> {
    let range = before.len()..before.len().checked_add(selected.len())?;
    (text.starts_with(before) && text.get(range.clone()) == Some(selected)).then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_types_have_the_roles_linux_gives() {
        assert_eq!(role(SPLIT_BUTTON, false), Some("button"));
        assert_eq!(role(EDIT, false), Some("textbox"));
        assert_eq!(role(DOCUMENT, true), Some("textbox"));
        assert_eq!(role(DOCUMENT, false), None);
        assert_eq!(role(TEXT, false), None);
        for listed in LISTED {
            assert!(role(listed, true).is_some(), "{listed}");
        }
    }

    #[test]
    fn names_are_cut_and_selections_must_fit_the_text() {
        assert_eq!(clean("Sa\rve\n"), "Save");
        assert_eq!(clean(&"é".repeat(300)).chars().count(), NAME_CHARS);
        let text = "éa\u{301}🦊Ω";
        assert_eq!(selection(text, "é", "a\u{301}🦊"), Some(2..9));
        assert_eq!(selection(text, text, ""), Some(text.len()..text.len()));
        assert_eq!(selection(text, "e", "a"), None);
        assert_eq!(selection(text, "é", "x"), None);
    }
}
