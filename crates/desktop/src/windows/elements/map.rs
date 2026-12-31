//! Reading a window: the element map, its password fields and the message of a dialog.
use super::*;
use crate::{
    capture::filter::Rect,
    control_types::{self as kind, LISTED, clean},
    elements::{CONTENT, Handle, MAX_ELEMENTS, beside, first_line, is_field, unpunctuated},
};
use ::windows::Win32::{
    Foundation::RECT,
    System::{
        Com::SAFEARRAY,
        Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetUBound},
        Variant::VARIANT,
    },
    UI::WindowsAndMessaging::{GetWindowRect, IsWindow},
};

const DIALOG_CHARS: usize = 1000;
const DIALOG_TEXTS: i32 = 20;
/// Labels read inside one unnamed control, and objects looked at before an unnamed field.
const LABELS: usize = 12;
const BEFORE: usize = 6;
const RETRY: Duration = Duration::from_millis(100);

fn equals(
    uia: &IUIAutomation2,
    property: UIA_PROPERTY_ID,
    value: VARIANT,
) -> ::windows::core::Result<IUIAutomationCondition> {
    // SAFETY: the value is of the property's type and outlives the call.
    unsafe { uia.CreatePropertyCondition(property, &value) }
}

fn any_type(
    uia: &IUIAutomation2,
    types: &[i32],
) -> ::windows::core::Result<IUIAutomationCondition> {
    let each = types
        .iter()
        .map(|&t| equals(uia, UIA_ControlTypePropertyId, VARIANT::from(t)).map(Some))
        .collect::<::windows::core::Result<Vec<_>>>()?;
    // SAFETY: the conditions live through the call.
    unsafe { uia.CreateOrConditionFromNativeArray(&each) }
}

pub(super) fn listed(uia: &IUIAutomation2) -> ::windows::core::Result<IUIAutomationCondition> {
    let shown = equals(uia, UIA_IsOffscreenPropertyId, VARIANT::from(false))?;
    let types = any_type(uia, &LISTED)?;
    // SAFETY: both conditions live through the call.
    unsafe { uia.CreateAndCondition(&shown, &types) }
}

pub(super) fn all(array: &IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
    // SAFETY: indices within the length just read.
    unsafe {
        let len = array.Length().unwrap_or(0);
        (0..len).filter_map(|i| array.GetElement(i).ok()).collect()
    }
}

/// UI Automation's name for an element while it lives, as text.
pub(super) fn runtime_id(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: the array is ours to destroy, and holds 32-bit integers in one dimension.
    unsafe {
        let array: *mut SAFEARRAY = element.GetRuntimeId().ok()?;
        if array.is_null() {
            return None;
        }
        let mut id = Vec::new();
        for i in 0..=SafeArrayGetUBound(array, 1).ok()? {
            let mut part = 0i32;
            SafeArrayGetElement(array, &i, (&raw mut part).cast()).ok()?;
            id.push(part.to_string());
        }
        let _ = SafeArrayDestroy(array);
        Some(id.join("."))
    }
}

pub(super) fn control_type(element: &IUIAutomationElement) -> i32 {
    // SAFETY: a cached property, asked for in every request.
    unsafe { element.CachedControlType() }.map_or(0, |t| t.0)
}

pub(super) fn class(element: &IUIAutomationElement) -> String {
    // SAFETY: a cached property of the acting request.
    unsafe { element.CachedClassName() }.map_or_else(|_| String::new(), |c| c.to_string())
}

pub(super) fn automation_id(element: &IUIAutomationElement) -> String {
    // SAFETY: a cached property of the acting request.
    unsafe { element.CachedAutomationId() }.map_or_else(|_| String::new(), |id| id.to_string())
}

pub(super) fn name(element: &IUIAutomationElement) -> String {
    // SAFETY: as above.
    unsafe { element.CachedName() }.map_or_else(|_| String::new(), |n| clean(&n.to_string()))
}

/// Unknown counts as a password: nothing is read on a guess.
pub(super) fn password(element: &IUIAutomationElement) -> bool {
    // SAFETY: as above.
    unsafe { element.CachedIsPassword() }.map_or(true, |p| p.as_bool())
}

pub(super) fn bounds(element: &IUIAutomationElement) -> Rect {
    // SAFETY: as above.
    let r = unsafe { element.CachedBoundingRectangle() }.unwrap_or_default();
    super::super::monitors::rect(r)
}

pub(super) fn flag(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: a cached property of the request the element was built with.
    unsafe { element.GetCachedPropertyValue(property) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

/// Whether a document takes text. Editors report it through their value or their text; a page that is only read
/// says it is read-only, or takes no focus.
pub(super) fn editable(element: &IUIAutomationElement) -> bool {
    if flag(element, UIA_IsValuePatternAvailablePropertyId) {
        return !flag(element, UIA_ValueIsReadOnlyPropertyId);
    }
    if !flag(element, UIA_IsKeyboardFocusablePropertyId) {
        return false;
    }
    // SAFETY: live calls on the element; an element without the pattern fails the first.
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .and_then(|text| text.DocumentRange())
            .and_then(|range| range.GetAttributeValue(UIA_IsReadOnlyAttributeId))
            .ok()
            .and_then(|v| bool::try_from(&v).ok())
            == Some(false)
    }
}

/// The role the map gives this element; none for what is not listed, password fields among it.
pub(super) fn role(element: &IUIAutomationElement) -> Option<&'static str> {
    let control = control_type(element);
    if password(element) {
        return None;
    }
    kind::role(control, control == kind::DOCUMENT && editable(element))
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.width > 0
        && a.height > 0
        && a.x < b.x + b.width
        && b.x < a.x + a.width
        && a.y < b.y + b.height
        && b.y < a.y + a.height
}

/// `window` after the menus, pop-ups and dialogs its program has over it, which are what is operated first.
fn roots(s: &Session, window: u64) -> Vec<u64> {
    let mut roots = Vec::new();
    if let Ok(tops) = s.win32.tops()
        && let Some(at) = tops.iter().position(|top| top.id == window)
    {
        let pid = tops[at].pid;
        // The taskbar is Explorer's too and always on top, yet no pop-up of a folder's window.
        let bar = |class: &str| matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
        let over = tops[..at]
            .iter()
            .filter(|t| t.pid == pid && !t.minimized && !bar(&t.class));
        roots.extend(over.map(|t| t.id));
    }
    roots.push(window);
    roots
}

fn element_of(
    s: &Session,
    window: HWND,
    cache: &IUIAutomationCacheRequest,
) -> io::Result<IUIAutomationElement> {
    // SAFETY: a handle, which may be of a closed window: the call then fails.
    unsafe { s.uia.ElementFromHandleBuildCache(window, cache) }.map_err(failed)
}

/// A scroll bar's arrows and pages are buttons to Windows; Linux toolkits list no such thing, and the wheel does
/// what they do.
fn of_a_scroll_bar(s: &Session, element: &IUIAutomationElement) -> bool {
    // SAFETY: the walker and request are the session's own.
    unsafe { s.walker.GetParentElementBuildCache(element, &s.listing) }
        .is_ok_and(|parent| control_type(&parent) == kind::SCROLL_BAR)
}

fn has_children(s: &Session, element: &IUIAutomationElement) -> bool {
    // SAFETY: the walker and request are the session's own.
    unsafe { s.walker.GetFirstChildElementBuildCache(element, &s.listing) }.is_ok()
}

/// What a read learned about a Chromium window, whose pages arrive late.
#[derive(Default)]
struct Pages {
    chromium: bool,
    built: bool,
}

fn add(
    s: &mut Session,
    element: IUIAutomationElement,
    window: u64,
    area: Rect,
    out: &Mutex<Vec<Element>>,
    pages: &mut Pages,
) {
    // SAFETY: a cached property.
    if unsafe { element.CachedFrameworkId() }.is_ok_and(|f| f == "Chrome") {
        pages.chromium = true;
        pages.built |= control_type(&element) == kind::DOCUMENT && has_children(s, &element);
    }
    let rect = bounds(&element);
    // Toolkits report empty, off-window or sentinel boxes for things they do not draw.
    if !overlaps(rect, area) {
        return;
    }
    let (Some(role), Some(object)) = (role(&element), runtime_id(&element)) else {
        return;
    };
    if role == "button" && of_a_scroll_bar(s, &element) {
        return;
    }
    // SAFETY: a cached property.
    let pid = unsafe { element.CachedProcessId() }.unwrap_or(0);
    let mut out = out.lock().unwrap();
    if out.len() >= MAX_ELEMENTS || s.found.contains_key(&object) {
        return;
    }
    out.push(Element {
        role,
        name: name(&element),
        rect,
        handle: Some(Handle::new(pid.to_string(), object.clone())),
        borrowed: false,
    });
    s.found.insert(object, (element, window));
}

pub(super) fn map(
    s: &mut Session,
    window: u64,
    deadline: Instant,
    out: &Mutex<Vec<Element>>,
) -> io::Result<()> {
    live(window)?;
    loop {
        let start = Instant::now();
        s.found.clear();
        // The read before is only replaced once there is time for another.
        out.lock().unwrap().clear();
        let pages = read_window(s, window, deadline, out)?;
        // Chromium builds a page's tree only once somebody asks, and answers the first time without it. A window
        // that has no page at all is waited for once.
        let waiting = pages.chromium && !pages.built && !s.settled.contains(&window);
        // Another read takes about as long as this one did.
        if !waiting || Instant::now() + RETRY + start.elapsed() >= deadline {
            if pages.chromium {
                s.settled.insert(window);
            }
            name_the_unnamed(s, deadline, out);
            return Ok(());
        }
        std::thread::sleep(RETRY);
    }
}

/// What a control without a name of its own is called, in the order of the Linux side (`names.rs`): the label
/// for it, its tooltip, the words inside it. Windows itself takes the label before a classic field.
fn borrowed(s: &Session, element: &IUIAutomationElement, of: &Element) -> String {
    let words = |label: &str| clean(unpunctuated(label));
    // SAFETY: a live call; most elements have no label and give none.
    let linked = unsafe { element.CurrentLabeledBy().and_then(|l| l.CurrentName()) }
        .map(|name| words(&name.to_string()))
        .unwrap_or_default();
    if !linked.is_empty() {
        return linked;
    }
    let field = is_field(of.role);
    if field {
        let mut at = element.clone();
        for _ in 0..BEFORE {
            // SAFETY: the walker and request are the session's own.
            match unsafe {
                s.walker
                    .GetPreviousSiblingElementBuildCache(&at, &s.listing)
            } {
                Ok(before) => at = before,
                Err(_) => break,
            }
            // What stands before another control is that one's.
            if LISTED.contains(&control_type(&at)) {
                break;
            }
            if control_type(&at) == kind::TEXT {
                if beside(bounds(&at), of.rect) {
                    return words(&name(&at));
                }
                break;
            }
        }
    }
    // SAFETY: a cached property of the listing request.
    let tip = unsafe { element.CachedHelpText() }.map_or_else(|_| String::new(), |t| t.to_string());
    let tip = clean(first_line(&tip));
    // A row's tooltip says less than the row, and the words inside a field are its value.
    if field || !tip.is_empty() && !CONTENT.contains(&of.role) {
        return tip;
    }
    // SAFETY: the condition and request are the session's own.
    let labels = equals(&s.uia, UIA_ControlTypePropertyId, VARIANT::from(kind::TEXT)).and_then(
        |text| unsafe { element.FindAllBuildCache(TreeScope_Descendants, &text, &s.listing) },
    );
    let labels = labels.as_ref().map(all).unwrap_or_default();
    let lines: Vec<String> = (labels.iter().take(LABELS).map(name))
        .filter(|line| line.chars().any(char::is_alphanumeric))
        .collect();
    clean(&lines.join("\n"))
}

fn name_the_unnamed(s: &Session, deadline: Instant, out: &Mutex<Vec<Element>>) {
    // Not held during the calls: a caller that has run out of time takes what is there.
    let unnamed: Vec<Element> = (out.lock().unwrap().iter())
        .filter(|e| e.name.trim().is_empty())
        .cloned()
        .collect();
    for of in unnamed {
        if Instant::now() >= deadline {
            return;
        }
        let Some((element, _)) = of.handle.as_ref().and_then(|h| s.found.get(&h.object)) else {
            continue;
        };
        let name = borrowed(s, element, &of);
        if name.is_empty() {
            continue;
        }
        if let Some(e) = out
            .lock()
            .unwrap()
            .iter_mut()
            .find(|e| e.handle == of.handle)
        {
            (e.name, e.borrowed) = (name, true);
        }
    }
}

/// The window is read one child at a time, so that a slow part costs only what comes after it.
fn read_window(
    s: &mut Session,
    window: u64,
    deadline: Instant,
    out: &Mutex<Vec<Element>>,
) -> io::Result<Pages> {
    let mut pages = Pages::default();
    let full = |out: &Mutex<Vec<Element>>| out.lock().unwrap().len() >= MAX_ELEMENTS;
    for root in roots(s, window) {
        let mut area = RECT::default();
        // SAFETY: the pointer is to a local.
        if unsafe { GetWindowRect(hwnd(root), &mut area) }.is_err() {
            continue;
        }
        let area = super::super::monitors::rect(area);
        let parts = element_of(s, hwnd(root), &s.listing).and_then(|element| {
            // SAFETY: the condition and request are the session's own.
            unsafe {
                let view = s.uia.ControlViewCondition().map_err(failed)?;
                element
                    .FindAllBuildCache(TreeScope_Children, &view, &s.listing)
                    .map_err(failed)
            }
        });
        let parts = match parts {
            Ok(parts) => all(&parts),
            // A pop-up may close while it is read; the window itself must answer.
            Err(_) if root != window => continue,
            Err(why) => return Err(why),
        };
        for part in parts {
            if Instant::now() >= deadline || full(out) {
                return Ok(pages);
            }
            add(s, part.clone(), root, area, out, &mut pages);
            // SAFETY: as above.
            let below =
                unsafe { part.FindAllBuildCache(TreeScope_Descendants, &s.listed, &s.listing) };
            for element in below.as_ref().map(all).unwrap_or_default() {
                add(s, element, root, area, out, &mut pages);
            }
        }
    }
    Ok(pages)
}

pub(super) fn passwords(s: &mut Session, window: u64) -> io::Result<Vec<Rect>> {
    live(window)?;
    // The program does the searching and sends back only rectangles of what it found.
    // SAFETY: a request of the session's own connection, set before use.
    let request = unsafe {
        s.uia.CreateCacheRequest().and_then(|request| {
            request.AddProperty(UIA_BoundingRectanglePropertyId)?;
            request.SetAutomationElementMode(AutomationElementMode_None)?;
            s.uia.SetTransactionTimeout(PASSWORDS)?;
            Ok(request)
        })
    }
    .map_err(failed)?;
    let masks = search_passwords(s, window, &request);
    // SAFETY: a setting of the session's own connection.
    let _ = unsafe { s.uia.SetTransactionTimeout(TRANSACTION) };
    masks
}

fn search_passwords(
    s: &Session,
    window: u64,
    request: &IUIAutomationCacheRequest,
) -> io::Result<Vec<Rect>> {
    let secret = equals(&s.uia, UIA_IsPasswordPropertyId, VARIANT::from(true)).map_err(failed)?;
    let mut masks = Vec::new();
    for root in roots(s, window) {
        let found = element_of(s, hwnd(root), &s.listing).and_then(|element| {
            // SAFETY: the condition and request live through the call.
            unsafe { element.FindAllBuildCache(TreeScope_Subtree, &secret, request) }
                .map_err(failed)
        });
        match found {
            Ok(found) => masks.extend(
                all(&found)
                    .iter()
                    .map(bounds)
                    .filter(|r| r.width > 0 && r.height > 0),
            ),
            // A pop-up may close while it is searched; that must not cost the window its masks.
            // SAFETY: a handle, which may be of a closed window.
            Err(_) if root != window && !unsafe { IsWindow(Some(hwnd(root))) }.as_bool() => {}
            Err(why) => return Err(why),
        }
    }
    Ok(masks)
}

/// `#32770` is Windows' own dialog class.
pub(super) fn is_dialog(element: &IUIAutomationElement) -> bool {
    flag(element, UIA_IsDialogPropertyId)
        || flag(element, UIA_WindowIsModalPropertyId)
        // SAFETY: a cached property.
        || unsafe { element.CachedClassName() }.is_ok_and(|class| class == "#32770")
}

pub(super) fn holds(
    s: &Session,
    element: &IUIAutomationElement,
    types: &[i32],
) -> Vec<IUIAutomationElement> {
    let Ok(wanted) = any_type(&s.uia, types) else {
        return Vec::new();
    };
    // SAFETY: the condition and request live through the call.
    unsafe { element.FindAllBuildCache(TreeScope_Descendants, &wanted, &s.acting) }
        .map(|found| all(&found))
        .unwrap_or_default()
}

pub(super) fn dialog(s: &mut Session, window: u64) -> io::Result<String> {
    let root = element_of(s, live(window)?, &s.acting)?;
    let dialog = if is_dialog(&root) {
        root
    } else {
        // Toolkits that draw their dialogs inside the window.
        let says = equals(&s.uia, UIA_IsDialogPropertyId, VARIANT::from(true)).map_err(failed)?;
        // SAFETY: the condition and request live through the call.
        match unsafe { root.FindFirstBuildCache(TreeScope_Descendants, &says, &s.acting) } {
            Ok(dialog) => dialog,
            Err(_) => return Ok(String::new()),
        }
    };
    let mut message = name(&dialog);
    for text in holds(s, &dialog, &[kind::TEXT])
        .into_iter()
        .take(DIALOG_TEXTS as usize)
    {
        // SAFETY: a cached property.
        let Ok(line) = (unsafe { text.CachedName() }) else {
            continue;
        };
        message.push('\n');
        message.push_str(&line.to_string());
    }
    Ok(message.chars().take(DIALOG_CHARS).collect())
}
