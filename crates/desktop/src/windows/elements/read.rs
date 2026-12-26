//! What an input lands on and what a field holds. A password field is never read.
use super::{act::lineage, map::*, *};
use crate::{
    capture::filter::Rect,
    control_types::{self as kind, ASKS_FOR_INPUT, selection},
    elements::{FieldTarget, SELECTED_CHARS},
};
use ::windows::{
    Win32::{
        Foundation::POINT,
        Globalization::{GetUserPreferredUILanguages, LCIDToLocaleName, MUI_LANGUAGE_NAME},
    },
    core::PWSTR,
};
use highdive_core::{
    action::Context,
    risk::{self, in_terminal},
};
use std::ops::Range;

/// Longer texts are read this far.
const WHOLE: usize = 16384;
/// STATE_SYSTEM_DEFAULT of the older accessibility interface, which UI Automation passes on.
const DEFAULT: i32 = 0x100;
const CUT: usize = 40;
/// Selected ranges that are read; only an editor with several carets has more than one.
const RANGES: i32 = 8;
/// The class of the hidden field xterm.js takes its keys through: the terminal of VS Code and other editors,
/// which UI Automation otherwise reports as any text field.
const XTERM: &str = "xterm-helper-textarea";

/// The language tag of a locale the element reports, else the user's own, which Windows does not put in the
/// environment the policy reads it from.
fn language(element: &IUIAutomationElement) -> String {
    // SAFETY: a cached property.
    let culture = unsafe { element.CachedCulture() }.unwrap_or(0);
    let mut name = [0u16; 85];
    // SAFETY: the buffers are as long as said.
    unsafe {
        if culture > 0 && LCIDToLocaleName(culture as u32, Some(&mut name), 0) > 1 {
            return first(&name);
        }
        let mut count = 0;
        let mut len = name.len() as u32;
        let asked = GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(name.as_mut_ptr())),
            &mut len,
        );
        if asked.is_err() {
            return String::new();
        }
    }
    first(&name)
}

fn first(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// The nearest of the element and its ancestors that is a control of some kind, not a part of its label.
fn control(up: &[IUIAutomationElement]) -> Option<(usize, &'static str)> {
    up.iter().enumerate().find_map(|(i, element)| {
        if password(element) {
            return Some((i, "password text"));
        }
        role(element).map(|role| (i, role))
    })
}

fn pid(element: &IUIAutomationElement) -> i32 {
    // SAFETY: a cached property.
    unsafe { element.CachedProcessId() }.unwrap_or(0)
}

/// Whether the element is in `window` or in a menu or pop-up of the program that owns it.
fn inside(window: HWND, up: &[IUIAutomationElement]) -> bool {
    let mut owner = 0;
    // SAFETY: the pointer is to a local.
    unsafe {
        ::windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
            window,
            Some(&mut owner),
        )
    };
    up.iter().any(|a| {
        // SAFETY: a cached property.
        unsafe { a.CachedNativeWindowHandle() }.is_ok_and(|h| h == window) || pid(a) == owner as i32
    })
}

fn focused_element(s: &Session) -> io::Result<IUIAutomationElement> {
    // SAFETY: the request is the session's own.
    unsafe { s.uia.GetFocusedElementBuildCache(&s.acting) }.map_err(failed)
}

fn hit(s: &Session, x: f64, y: f64) -> io::Result<IUIAutomationElement> {
    let at = POINT {
        x: x as i32,
        y: y as i32,
    };
    // SAFETY: as above.
    unsafe { s.uia.ElementFromPointBuildCache(at, &s.acting) }.map_err(failed)
}

/// A console, or a terminal of another kind: what its text area holds is the screen, not a value to prove.
fn terminal(s: &Session, window: u64) -> bool {
    s.win32.identity(window).is_some_and(|window| {
        in_terminal(&Context {
            window: Some(window),
            element: None,
        })
    })
}

/// Whether Windows runs what is typed into the element `up` starts with: the box of the Run dialog, which Task
/// Manager's "Run new task" shares, and the address bar of File Explorer and of the file dialogs. Told by class
/// and automation id, which no language changes. The name field of a file dialog has neither.
fn runs_typed(up: &[IUIAutomationElement]) -> bool {
    let explorer = up.iter().any(|a| class(a) == "CabinetWClass");
    up.iter()
        .any(|a| match (class(a).as_str(), automation_id(a).as_str()) {
            ("ComboBox", "12298") | ("Edit", "41477") => true,
            (_, "PART_AutoSuggestBox") => explorer,
            _ => false,
        })
}

pub(super) fn target(
    s: &mut Session,
    window: u64,
    at: Option<(f64, f64)>,
) -> io::Result<Option<action::Element>> {
    let console = terminal(s, window);
    let window = live(window)?;
    let element = match at {
        Some((x, y)) => hit(s, x, y)?,
        None => focused_element(s)?,
    };
    let up = lineage(s, &element);
    if !inside(window, &up) {
        return Ok(None);
    }
    // Consoles and documents that are only read still say where the keys go.
    let (i, role) = match control(&up) {
        Some(found) => found,
        None if at.is_none() && control_type(&element) == kind::DOCUMENT => (0, "document"),
        None => return Ok(None),
    };
    let element = &up[i];
    // As the policy knows it from Linux.
    let role = match role {
        "textbox" if console || class(element) == XTERM => "terminal",
        other => other,
    };
    let state = |p| {
        // SAFETY: a cached property.
        unsafe { element.GetCachedPropertyValue(p) }
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .unwrap_or(0)
    };
    let mut structure = action::Structure {
        default: state(UIA_LegacyIAccessibleStatePropertyId) & DEFAULT != 0,
        runs_typed: runs_typed(&up[i..]),
        ..Default::default()
    };
    if let Some(dialog) = up[i + 1..].iter().find(|a| is_dialog(a)) {
        let asks = holds(s, dialog, &ASKS_FOR_INPUT);
        structure.in_dialog = true;
        structure.dialog_input = asks
            .iter()
            .any(|a| matches!(control_type(a), kind::EDIT | kind::COMBO_BOX) || editable(a));
        // SAFETY: a cached property.
        let says = unsafe { dialog.CachedAriaRole() };
        // A question the program wants answered: it offers nothing but its answers.
        structure.alert = asks.is_empty() || says.is_ok_and(|role| role == "alertdialog");
    }
    Ok(Some(action::Element {
        role: role.into(),
        name: if role == "password text" {
            String::new()
        } else {
            name(element)
        },
        locale: language(element),
        structure,
    }))
}

/// The element's text, up to the limit, and whether that was all of it. None for an element without text.
fn read(element: &IUIAutomationElement) -> Option<(String, bool)> {
    if password(element) {
        return None;
    }
    // SAFETY: cached patterns of the element and calls on them.
    let text = unsafe {
        match element.GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            Ok(value) => value.CurrentValue().ok()?.to_string(),
            Err(_) => element
                .GetCachedPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .ok()?
                .DocumentRange()
                .ok()?
                .GetText(WHOLE as i32 + 1)
                .ok()?
                .to_string(),
        }
    };
    let complete = text.chars().count() <= WHOLE;
    Some((text.chars().take(WHOLE).collect(), complete))
}

/// Where the caret or the selection is in `text`, in bytes.
fn caret(element: &IUIAutomationElement, text: &str) -> Option<Range<usize>> {
    // SAFETY: the cached pattern of the element and calls on it and its ranges.
    unsafe {
        let pattern = element
            .GetCachedPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok()?;
        let ranges = pattern.GetSelection().ok()?;
        if ranges.Length().ok()? != 1 {
            return None;
        }
        let selected = ranges.GetElement(0).ok()?;
        let before = pattern.DocumentRange().ok()?.Clone().ok()?;
        before
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &selected,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
        selection(
            text,
            &before.GetText(-1).ok()?.to_string(),
            &selected.GetText(-1).ok()?.to_string(),
        )
    }
}

fn field(element: &IUIAutomationElement) -> bool {
    !password(element)
        && match control_type(element) {
            kind::EDIT => !flag(element, UIA_ValueIsReadOnlyPropertyId),
            kind::DOCUMENT => editable(element),
            kind::COMBO_BOX => {
                flag(element, UIA_IsValuePatternAvailablePropertyId)
                    && !flag(element, UIA_ValueIsReadOnlyPropertyId)
            }
            _ => false,
        }
}

/// The focused field, when it is in `window` (any window without one).
fn focused_field(s: &Session, window: Option<u64>) -> io::Result<Option<IUIAutomationElement>> {
    let window = window.map(live).transpose()?;
    let element = focused_element(s)?;
    let here = window.is_none_or(|w| inside(w, &lineage(s, &element)));
    Ok((here && field(&element)).then_some(element))
}

pub(super) fn focused(
    s: &mut Session,
    window: Option<u64>,
    want: Option<FieldTarget>,
    before: bool,
) -> io::Result<Option<FieldSample>> {
    let Some(element) = focused_field(s, window)? else {
        return Ok(None);
    };
    let Some((text, complete)) = read(&element) else {
        return Ok(None);
    };
    // Proof needs the window, the whole text and a field whose value is its text.
    let target = window
        .filter(|&w| {
            complete
                && control_type(&element) != kind::COMBO_BOX
                && class(&element) != XTERM
                && !terminal(s, w)
        })
        .zip(runtime_id(&element))
        .map(|(window, object)| {
            FieldTarget::new(
                window,
                s.epoch,
                pid(&element).to_string(),
                window.to_string(),
                object,
            )
        });
    if want.is_some() && want != target {
        return Ok(None);
    }
    let edit = if target.is_some() && before {
        caret(&element, &text)
    } else {
        None
    };
    Ok(Some(FieldSample { text, target, edit }))
}

/// The text selected in the focused element of `window`, or in the document around it, and whether there
/// is more than was read.
pub(super) fn selected(s: &mut Session, window: u64) -> io::Result<Option<(String, bool)>> {
    let window = live(window)?;
    let element = focused_element(s)?;
    let up = lineage(s, &element);
    if !inside(window, &up) {
        return Ok(None);
    }
    for element in &up {
        if password(element) {
            return Ok(None);
        }
        // SAFETY: a cached pattern of the element.
        let pattern =
            unsafe { element.GetCachedPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) };
        let Ok(pattern) = pattern else { continue };
        let found = selection_of(&pattern).map_err(failed)?;
        let field = field(element);
        if let Some((ranges, more)) = found {
            let private = field
                && risk::private_field(&action::Element {
                    role: "textbox".into(),
                    name: name(element),
                    ..Default::default()
                });
            return Ok((!private && !ranges.is_empty()).then(|| (ranges.join("\n"), more)));
        }
        // A field with nothing selected: what is around it is not looked at.
        if field {
            break;
        }
    }
    Ok(None)
}

/// The selected ranges' texts. None: nothing is selected. An empty list: the selection holds a
/// password box, so none of it is read.
fn selection_of(
    pattern: &IUIAutomationTextPattern,
) -> ::windows::core::Result<Option<(Vec<String>, bool)>> {
    // SAFETY: calls on the element's text pattern and on the ranges and elements it returns.
    unsafe {
        // A control without selection answers with no array at all.
        let Ok(ranges) = pattern.GetSelection() else {
            return Ok(None);
        };
        let count = ranges.Length()?;
        let mut texts = Vec::new();
        for i in 0..count.min(RANGES) {
            let range = ranges.GetElement(i)?;
            // One more than is sent, so that a cut shows. A caret alone is an empty range.
            let text = range.GetText(SELECTED_CHARS as i32 + 1)?.to_string();
            if text.is_empty() {
                continue;
            }
            let held = range.GetChildren()?;
            for j in 0..held.Length()? {
                if held.GetElement(j)?.CurrentIsPassword()?.as_bool() {
                    return Ok(Some((Vec::new(), false)));
                }
            }
            texts.push(text);
        }
        Ok((!texts.is_empty()).then(|| (texts, count > RANGES)))
    }
}

pub(super) fn text_at(s: &mut Session, x: f64, y: f64) -> io::Result<Option<String>> {
    let element = hit(s, x, y)?;
    let up = lineage(s, &element);
    for element in &up {
        if password(element) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "password field",
            ));
        }
        if let Some((text, _)) = read(element) {
            return Ok(Some(text));
        }
        // A label holds its text in its name.
        if control_type(element) == kind::TEXT {
            return Ok(Some(name(element)).filter(|n| !n.is_empty()));
        }
    }
    Ok(None)
}

pub(super) fn field_bounds(s: &mut Session, window: u64) -> io::Result<Option<Rect>> {
    Ok(focused_field(s, Some(window))?.map(|e| bounds(&e)))
}

pub(super) struct Before {
    object: String,
    text: Option<String>,
}

fn snapshot(element: &IUIAutomationElement) -> Option<Before> {
    Some(Before {
        object: runtime_id(element)?,
        text: read(element).map(|(text, _)| text),
    })
}

pub(super) fn listen(s: &mut Session) -> io::Result<()> {
    s.heard = focused_element(s).ok().as_ref().and_then(snapshot);
    Ok(())
}

/// Role and quoted name, as the model reads it.
fn said(element: &IUIAutomationElement) -> String {
    if password(element) {
        return "a password field".into();
    }
    let role = role(element).unwrap_or(match control_type(element) {
        kind::DOCUMENT => "document",
        _ => "control",
    });
    let name: String = name(element).trim().chars().take(CUT).collect();
    if name.is_empty() {
        format!("a {role} without a name")
    } else {
        format!("{role} {name:?}")
    }
}

/// UI Automation is asked rather than listened to: what matters is where things stand once the program has dealt
/// with the input, which its own answer shows.
pub(super) fn heard(s: &mut Session, typing: bool) -> io::Result<Option<String>> {
    let Some(before) = s.heard.take() else {
        return Ok(None);
    };
    let end = Instant::now() + Duration::from_millis(400);
    loop {
        let element = focused_element(s)?;
        let Some(now) = snapshot(&element) else {
            return Ok(None);
        };
        let moved = now.object != before.object;
        let changed = now.text != before.text;
        let answer = match typing {
            true if changed && !password(&element) && field(&element) => {
                Some(format!("it went into {}", said(&element)))
            }
            false if moved => Some(format!("the keyboard is now on {}", said(&element))),
            _ => None,
        };
        if answer.is_some() || Instant::now() >= end {
            return Ok(answer.or_else(|| {
                (typing && !password(&element) && !field(&element)).then(|| {
                    format!(
                        "but no text field reported receiving it: the keyboard is on {}",
                        said(&element)
                    )
                })
            }));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
