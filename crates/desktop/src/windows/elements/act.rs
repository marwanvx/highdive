//! Operating one element through its patterns, so the pointer never moves. Everything is decided from what the
//! element exposes now; nothing depends on which program it is. A "done" is never taken as proof: the outcome of a
//! change comes from reading the element back.
use super::{map::*, *};
use crate::control_types::{self as kind, clean};
use ::windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::{
                BM_CLICK, GA_ROOT, GetAncestor, GetForegroundWindow, PostMessageW,
                RealGetWindowClassW,
            },
        },
    },
    core::{BSTR, Interface},
};
use highdive_core::action::Button;

/// How long a sent change may take to show in what the element reports.
const SETTLE: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(10);
/// Parents looked at between an element and what a hit test or a container check finds.
pub(super) const CLIMB: usize = 16;
const SELECTABLE: [&str; 3] = ["listitem", "tab", "treeitem"];

fn pattern<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: the pattern was asked for in the request the element was built with.
    unsafe { element.GetCachedPatternAs(id) }.ok()
}

fn no_such_item() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "not exactly one item with that name",
    )
}

fn numeric(role: &str) -> bool {
    matches!(role, "slider" | "spinbutton")
}

/// Writes a choice or a number as text, for controls that offer nothing else, and reads it back.
fn write_value(
    value: &IUIAutomationValuePattern,
    wanted: &str,
    same: impl Fn(&str) -> bool,
    ignored: Option<io::Error>,
    flags: &Flags,
    seen: &mut Option<String>,
) -> io::Result<bool> {
    let before = value_of(value)?;
    if same(&before) {
        *seen = Some(before);
        return Ok(true);
    }
    // SAFETY: a call on the pattern with a string that outlives it.
    let done = send(flags, || unsafe { value.SetValue(&BSTR::from(wanted)) });
    let shown = settled(seen, || {
        let now = value_of(value)?;
        Ok((same(&now), Some(now)))
    })?;
    if !shown && seen.as_deref() == Some(before.as_str()) {
        // Nothing changed, so another way of doing this cannot do it twice.
        return match (done, ignored) {
            (Err(why), _) | (Ok(()), Some(why)) => {
                *flags.sent.lock().unwrap() = false;
                Err(why)
            }
            (Ok(()), None) => Ok(false),
        };
    }
    done.map(|()| shown)
}

fn unsupported() -> io::Error {
    io::ErrorKind::Unsupported.into()
}

/// Sent, but the program did not say it was done in time: it may well be showing a dialog.
fn timed_out(error: &Error) -> bool {
    error.code().0 as u32 == UIA_E_TIMEOUT
}

/// `element` and its ancestors, the nearest first.
pub(super) fn lineage(s: &Session, element: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
    let mut up = vec![element.clone()];
    while up.len() < CLIMB {
        let last = up.last().expect("starts with one");
        // SAFETY: the walker and request are the session's own.
        match unsafe { s.walker.GetParentElementBuildCache(last, &s.acting) } {
            Ok(parent) => up.push(parent),
            Err(_) => break,
        }
    }
    up
}

/// One element of the last map, read again.
struct Checked {
    now: IUIAutomationElement,
    enabled: bool,
    /// Enabled and, outside a web page, what a hit test at its centre finds.
    reachable: bool,
    /// Inside a web page, where nothing is operated by a click-like action: that would run the page's handler on
    /// an element something may cover.
    web: bool,
}

/// The element must still be what the map showed: a stale number never reaches a different control.
/// `scrolled_away` allows one that is no longer on screen, to bring it back.
fn check(s: &Session, element: &Element, scrolled_away: bool) -> io::Result<Checked> {
    let handle = element.handle.as_ref().ok_or_else(unsupported)?;
    let (cached, window) = s.found.get(&handle.object).ok_or_else(changed)?;
    let window = live(*window)?;
    // SAFETY: the request is the session's own; a vanished element fails the call.
    let now = unsafe { cached.BuildUpdatedCache(&s.acting) }.map_err(|_| changed())?;
    let away = flag(&now, UIA_IsOffscreenPropertyId);
    if role(&now) != Some(element.role)
        || name(&now) != element.name
        || (!scrolled_away && (away || bounds(&now) != element.rect))
    {
        return Err(changed());
    }
    // A window behind its own modal dialog is disabled, whatever its controls say.
    // SAFETY: a handle, which may be of a closed window.
    let enabled =
        flag(&now, UIA_IsEnabledPropertyId) && unsafe { IsWindowEnabled(window) }.as_bool();
    let up = lineage(s, &now);
    let web = up.iter().skip(1).any(|a| {
        control_type(a) == kind::DOCUMENT
            // SAFETY: a cached property.
            && unsafe { a.CachedFrameworkId() }.is_ok_and(|f| f == "Chrome")
    });
    let reachable = enabled && !scrolled_away && (web || uncovered(s, &now));
    Ok(Checked {
        now,
        enabled,
        reachable,
        web,
    })
}

/// Whether a hit test at the element's centre finds it or a part of it.
fn uncovered(s: &Session, element: &IUIAutomationElement) -> bool {
    let r = bounds(element);
    let at = POINT {
        x: r.x + r.width / 2,
        y: r.y + r.height / 2,
    };
    // SAFETY: the request is the session's own.
    let Ok(hit) = (unsafe { s.uia.ElementFromPointBuildCache(at, &s.acting) }) else {
        return false;
    };
    lineage(s, &hit).iter().any(|part| {
        // SAFETY: two live elements of this session.
        unsafe { s.uia.CompareElements(part, element) }.is_ok_and(|same| same.as_bool())
    })
}

/// Text that can take focus and be written. A combo box only with a field of its own: a drop-down list reports a
/// writable value too, and typing into it does not write it.
fn takes_text(s: &Session, c: &Checked, role: &str) -> bool {
    (role == "textbox" || role == "combobox" && !holds(s, &c.now, &[kind::EDIT]).is_empty())
        && c.reachable
        && flag(&c.now, UIA_IsKeyboardFocusablePropertyId)
        && !(flag(&c.now, UIA_IsValuePatternAvailablePropertyId)
            && flag(&c.now, UIA_ValueIsReadOnlyPropertyId))
}

/// What a left click does to it, short of focusing a text field.
enum Press {
    Invoke(IUIAutomationInvokePattern),
    Toggle(IUIAutomationTogglePattern),
    Select(IUIAutomationSelectionItemPattern),
    Unfold(IUIAutomationExpandCollapsePattern),
}

fn press(c: &Checked) -> Option<Press> {
    if !c.reachable || c.web {
        return None;
    }
    let now = &c.now;
    // Invoking an item that can also be selected opens it, as a double click does: a click is the
    // pointer's to give.
    if role(now).is_some_and(|role| SELECTABLE.contains(&role))
        && pattern::<IUIAutomationInvokePattern>(now, UIA_InvokePatternId).is_some()
        && pattern::<IUIAutomationSelectionItemPattern>(now, UIA_SelectionItemPatternId).is_some()
    {
        return None;
    }
    pattern(now, UIA_InvokePatternId)
        .map(Press::Invoke)
        .or_else(|| pattern(now, UIA_TogglePatternId).map(Press::Toggle))
        .or_else(|| pattern(now, UIA_SelectionItemPatternId).map(Press::Select))
        .or_else(|| pattern(now, UIA_ExpandCollapsePatternId).map(Press::Unfold))
}

fn value_pattern(c: &Checked) -> Option<IUIAutomationValuePattern> {
    (c.enabled && !flag(&c.now, UIA_ValueIsReadOnlyPropertyId))
        .then(|| pattern(&c.now, UIA_ValuePatternId))
        .flatten()
}

fn selectable(c: &Checked, role: &str) -> Option<IUIAutomationSelectionItemPattern> {
    (c.reachable && !c.web && SELECTABLE.contains(&role))
        .then(|| pattern(&c.now, UIA_SelectionItemPatternId))
        .flatten()
}

pub(super) fn operability(s: &mut Session, element: &Element) -> io::Result<Operability> {
    let c = check(s, element, false)?;
    let edit = takes_text(s, &c, element.role);
    let range = pattern::<IUIAutomationRangeValuePattern>(&c.now, UIA_RangeValuePatternId);
    Ok(Operability {
        activate: !edit && press(&c).is_some(),
        edit,
        replace: edit && value_pattern(&c).is_some(),
        // A slider of an old toolkit has no range, only its value as text.
        number: c.reachable
            && match range {
                // SAFETY: a live property of the pattern.
                Some(r) => unsafe { r.CurrentIsReadOnly() }.is_ok_and(|b| !b.as_bool()),
                None => numeric(element.role) && value_pattern(&c).is_some(),
            },
        select_text: pattern::<IUIAutomationTextPattern>(&c.now, UIA_TextPatternId).is_some(),
        select: selectable(&c, element.role).is_some(),
        choose: element.role == "combobox"
            && c.reachable
            && !c.web
            && (value_pattern(&c).is_some() && !edit
                || pattern::<IUIAutomationExpandCollapsePattern>(
                    &c.now,
                    UIA_ExpandCollapsePatternId,
                )
                .is_some()),
        reveal: pattern::<IUIAutomationScrollItemPattern>(&c.now, UIA_ScrollItemPatternId)
            .is_some(),
    })
}

pub(super) fn operate(s: &mut Session, element: &Element, event: &InputEvent) -> io::Result<()> {
    let c = check(s, element, false)?;
    if !matches!(event, InputEvent::Click(Button::Left)) {
        return Err(unsupported());
    }
    let text = takes_text(s, &c, element.role);
    let press = if text { None } else { press(&c) };
    if !text && press.is_none() {
        return Err(unsupported());
    }
    let unfolded = match &press {
        // SAFETY: a live property of the pattern.
        Some(Press::Unfold(p)) => {
            unsafe { p.CurrentExpandCollapseState() }.map_err(failed)?
                == ExpandCollapseState_Expanded
        }
        _ => false,
    };
    if let Some(Press::Invoke(_) | Press::Toggle(_) | Press::Select(_)) = press
        && let Some(button) = native_button(&c.now)
    {
        // Windows may drop a posted click while the button's window is not the active one, and says
        // nothing: the pointer does it then, with every check of an input.
        // SAFETY: handles just read; both calls accept a null or closed one.
        if unsafe { GetForegroundWindow() != GetAncestor(button, GA_ROOT) } {
            return Err(unsupported());
        }
        // Asked through the pattern, a button that opens a dialog holds its program inside our call, and it
        // answers nothing until the dialog is closed. Posted, the click is the program's own business.
        // SAFETY: a message without pointers to a window just read.
        return send(&s.flags, || unsafe {
            PostMessageW(Some(button), BM_CLICK, WPARAM(0), LPARAM(0))
        });
    }
    // SAFETY: a setting of the session's own connection.
    unsafe { s.uia.SetTransactionTimeout(PRESS) }.map_err(failed)?;
    let done = send(&s.flags, || {
        // SAFETY: calls on patterns and the element just read.
        unsafe {
            match press {
                None => c.now.SetFocus(),
                Some(Press::Invoke(p)) => p.Invoke(),
                Some(Press::Toggle(p)) => p.Toggle(),
                Some(Press::Select(p)) => p.Select(),
                Some(Press::Unfold(p)) if unfolded => p.Collapse(),
                Some(Press::Unfold(p)) => p.Expand(),
            }
        }
    });
    // SAFETY: as above.
    let _ = unsafe { s.uia.SetTransactionTimeout(TRANSACTION) };
    done
}

/// Makes a call that changes something. Waiting for it may run out: it may have happened, and is not made again.
fn send(flags: &Flags, call: impl FnOnce() -> ::windows::core::Result<()>) -> io::Result<()> {
    flags.effect()?;
    match call() {
        Ok(()) => Ok(()),
        Err(why) if timed_out(&why) => Ok(()),
        Err(why) => Err(failed(why)),
    }
}

/// The window of an element that is one of Windows' own buttons, however a toolkit has dressed it up.
fn native_button(element: &IUIAutomationElement) -> Option<HWND> {
    // SAFETY: a cached property.
    let window = unsafe { element.CachedNativeWindowHandle() }.ok()?;
    let mut class = [0u16; 8];
    // SAFETY: a handle, which may be of a closed window, and a buffer of the length passed.
    let n = unsafe { RealGetWindowClassW(window, &mut class) } as usize;
    (!window.is_invalid() && String::from_utf16_lossy(&class[..n]) == "Button").then_some(window)
}

/// Look until the result shows or the program has had its time; what was last read is kept in `seen`.
fn settled(
    seen: &mut Option<String>,
    mut look: impl FnMut() -> io::Result<(bool, Option<String>)>,
) -> io::Result<bool> {
    let end = Instant::now() + SETTLE;
    loop {
        let (shown, read) = look()?;
        *seen = read;
        if shown || Instant::now() >= end {
            return Ok(shown);
        }
        std::thread::sleep(POLL);
    }
}

/// An edit control ends its lines its own way.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn value_of(value: &IUIAutomationValuePattern) -> io::Result<String> {
    // SAFETY: a live property of the pattern.
    unsafe { value.CurrentValue() }
        .map(|v| v.to_string())
        .map_err(failed)
}

/// The name of the selected item of a combo box, or what its field holds.
fn chosen(s: &Session, combo: &IUIAutomationElement) -> Option<String> {
    let value = pattern::<IUIAutomationValuePattern>(combo, UIA_ValuePatternId)
        .and_then(|v| value_of(&v).ok())
        .filter(|v| !v.is_empty());
    value.map(|v| clean(&v)).or_else(|| {
        holds(s, combo, &[kind::LIST_ITEM])
            .iter()
            .find(|item| {
                pattern::<IUIAutomationSelectionItemPattern>(item, UIA_SelectionItemPatternId)
                    // SAFETY: a live property of the pattern.
                    .is_some_and(|p| unsafe { p.CurrentIsSelected() }.is_ok_and(|b| b.as_bool()))
            })
            .map(name)
    })
}

fn change(
    s: &mut Session,
    element: &Element,
    op: &ElementOp,
    seen: &mut Option<String>,
) -> io::Result<bool> {
    let c = check(s, element, matches!(op, ElementOp::Reveal))?;
    let flags = s.flags.clone();
    match op {
        ElementOp::Replace(text) if takes_text(s, &c, element.role) => {
            let value = value_pattern(&c).ok_or_else(unsupported)?;
            // SAFETY: a call on the pattern with a string that outlives it.
            send(&flags, || unsafe {
                value.SetValue(&BSTR::from(text.text.as_str()))
            })?;
            let wanted = lines(&text.text);
            settled(seen, || {
                let now = value_of(&value)?;
                Ok((lines(&now) == wanted, Some(now)))
            })
        }
        ElementOp::Number(wanted) if c.reachable => {
            let range = pattern::<IUIAutomationRangeValuePattern>(&c.now, UIA_RangeValuePatternId);
            let Some(range) = range else {
                let value = value_pattern(&c).filter(|_| numeric(element.role));
                let value = value.ok_or_else(unsupported)?;
                let same = |now: &str| now.trim().parse() == Ok(*wanted);
                return write_value(&value, &wanted.to_string(), same, None, &flags, seen);
            };
            // SAFETY: live properties and a call on the pattern.
            let (min, max) = unsafe {
                (
                    range.CurrentMinimum().map_err(failed)?,
                    range.CurrentMaximum().map_err(failed)?,
                )
            };
            if !wanted.is_finite() || *wanted < min || *wanted > max {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("outside the range {min} to {max}"),
                ));
            }
            // SAFETY: as above.
            send(&flags, || unsafe { range.SetValue(*wanted) })?;
            settled(seen, || {
                // SAFETY: as above.
                let now = unsafe { range.CurrentValue() }.map_err(failed)?;
                Ok(((now - wanted).abs() < 1e-6, Some(now.to_string())))
            })
        }
        ElementOp::SelectText => {
            let text = pattern::<IUIAutomationTextPattern>(&c.now, UIA_TextPatternId)
                .ok_or_else(unsupported)?;
            // SAFETY: calls on the pattern and its ranges.
            let all = unsafe { text.DocumentRange() }.map_err(failed)?;
            // SAFETY: as above.
            send(&flags, || unsafe { all.Select() })?;
            // SAFETY: as above.
            let want = unsafe { all.GetText(-1) }.map_err(failed)?.to_string();
            settled(&mut None, || {
                // SAFETY: as above.
                let now = unsafe {
                    text.GetSelection()
                        .and_then(|ranges| ranges.GetElement(0))
                        .and_then(|range| range.GetText(-1))
                };
                Ok((now.map_or(want.is_empty(), |n| n == want.as_str()), None))
            })
        }
        ElementOp::Select => {
            let item = selectable(&c, element.role).ok_or_else(unsupported)?;
            // SAFETY: a live property and a call on the pattern.
            let selected = || {
                unsafe { item.CurrentIsSelected() }
                    .map(|b| b.as_bool())
                    .map_err(failed)
            };
            if selected()? {
                return Ok(true);
            }
            // SAFETY: as above.
            send(&flags, || unsafe { item.Select() })?;
            settled(&mut None, || Ok((selected()?, None)))
        }
        ElementOp::Choose(item) if c.reachable && !c.web && element.role == "combobox" => {
            if pattern::<IUIAutomationExpandCollapsePattern>(&c.now, UIA_ExpandCollapsePatternId)
                .is_some()
            {
                choose(s, &c.now, &item.text, seen)
            } else {
                // A drop-down list that only reports its value takes the name of one of its items as that.
                let value = value_pattern(&c).ok_or_else(unsupported)?;
                let same = |now: &str| now == item.text;
                let ignored = Some(no_such_item());
                write_value(&value, &item.text, same, ignored, &flags, seen)
            }
        }
        ElementOp::Reveal => {
            let scroll = pattern::<IUIAutomationScrollItemPattern>(&c.now, UIA_ScrollItemPatternId)
                .ok_or_else(unsupported)?;
            if !flag(&c.now, UIA_IsOffscreenPropertyId) {
                return Ok(true);
            }
            // SAFETY: a call on the pattern.
            send(&flags, || unsafe { scroll.ScrollIntoView() })?;
            settled(&mut None, || {
                // SAFETY: the request is the session's own.
                let now = unsafe { c.now.BuildUpdatedCache(&s.acting) }.map_err(failed)?;
                Ok((!flag(&now, UIA_IsOffscreenPropertyId), None))
            })
        }
        _ => Err(unsupported()),
    }
}

/// Opens the box, selects the one item of that name, and closes it again.
fn choose(
    s: &Session,
    combo: &IUIAutomationElement,
    wanted: &str,
    seen: &mut Option<String>,
) -> io::Result<bool> {
    let list = pattern::<IUIAutomationExpandCollapsePattern>(combo, UIA_ExpandCollapsePatternId)
        .ok_or_else(unsupported)?;
    if chosen(s, combo).as_deref() == Some(wanted) {
        *seen = Some(wanted.to_owned());
        return Ok(true);
    }
    // SAFETY: a call on the pattern.
    send(&s.flags, || unsafe { list.Expand() })?;
    let mut items = Vec::new();
    // Some toolkits make the items only once the box is open.
    let found = settled(&mut None, || {
        items = holds(s, combo, &[kind::LIST_ITEM]);
        items.retain(|item| name(item) == wanted);
        Ok((!items.is_empty(), None))
    })?;
    let item = (found && items.len() == 1)
        .then(|| {
            pattern::<IUIAutomationSelectionItemPattern>(&items[0], UIA_SelectionItemPatternId)
        })
        .flatten();
    let done = match &item {
        // SAFETY: a call on the pattern.
        Some(item) => send(&s.flags, || unsafe { item.Select() }),
        None => {
            // Opening the box chose nothing: it is still as it was.
            *s.flags.sent.lock().unwrap() = false;
            Err(no_such_item())
        }
    };
    // SAFETY: as above. Left open it would cover the window.
    let _ = unsafe { list.Collapse() };
    done?;
    settled(seen, || {
        let now = chosen(s, combo);
        Ok((now.as_deref() == Some(wanted), now))
    })
}

pub(super) fn set(s: &mut Session, element: &Element, op: &ElementOp) -> Outcome {
    let mut seen = None;
    let done = change(s, element, op, &mut seen);
    match done {
        Ok(true) => Outcome::Confirmed(seen),
        Ok(false) => Outcome::Unknown(seen),
        Err(_) if s.flags.sent() => Outcome::Unknown(seen),
        Err(why) => Outcome::NotSent(why),
    }
}
