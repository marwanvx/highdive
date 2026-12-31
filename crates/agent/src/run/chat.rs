//! A call on its way into the saved chat (`highdive_core::chats`). What goes into a field the system
//! marks as hidden is left out, and so is text whose field could not be told or was never checked.
//! The clipboard's text is never saved, as the bar never shows it.

use crate::{engine::ToolResult, tools::Call};
use highdive_core::{
    action::{Element, InputEvent},
    chats::{self, HIDDEN},
    risk,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) type Chat = Arc<dyn Fn(Value) + Send + Sync>;

/// What the inputs of the running call have shown about where they landed. None: nothing was
/// typed yet. A script's steps add up in it.
#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    hidden: Option<bool>,
    clipboard: bool,
}

impl Seen {
    /// Before an input is sent: where it lands, as the accessibility layer told it just now.
    pub(super) fn input(&mut self, event: &InputEvent, element: Option<&Element>) {
        if risk::types(event) {
            self.typed_into(element);
        }
    }

    pub(super) fn typed_into(&mut self, element: Option<&Element>) {
        let hidden = element.is_none_or(risk::private_field);
        self.hidden = self.hidden.max(Some(hidden));
    }

    /// The text holds a Tab, which carries the rest of it to a field nobody looked at.
    pub(super) fn moves_on(&mut self) {
        self.hidden = Some(true);
    }

    /// A script's step is over: what it saw holds for the script too.
    pub(super) fn add(&mut self, outer: Self) {
        self.hidden = self.hidden.max(outer.hidden);
        self.clipboard |= outer.clipboard;
    }
}

/// The call's line. Typed text and code wait for what the inputs show; every other call is written
/// at once, so that one which hangs is there to see.
pub(super) struct Told {
    chat: Chat,
    tool: String,
    waiting: Option<Value>,
}

impl Told {
    pub(super) fn new(chat: Chat, call: &Call, seen: &mut Seen) -> Self {
        let mut value = serde_json::to_value(call).unwrap_or_default();
        let tool = value["name"].as_str().unwrap_or("?").to_owned();
        let mut args = value["args"].take();
        if let Some(args) = args.as_object_mut() {
            args.retain(|_, v| !v.is_null());
        }
        if let Call::ClipboardWrite { .. } = call {
            args["text"] = HIDDEN.into();
        }
        seen.clipboard |= matches!(call, Call::ClipboardRead {} | Call::ClipboardWrite { .. });
        // Marked here, so that a script which types a secret hides its code too.
        if let Call::TypeText {
            sensitive: Some(true),
            ..
        } = call
        {
            seen.hidden = Some(true);
        }
        let line = json!({"event": "call", "tool": tool, "args": args});
        let waits = matches!(
            call,
            Call::TypeText { .. } | Call::PressKeys { .. } | Call::Script { .. }
        );
        if !waits {
            chat(line.clone());
        }
        Self {
            chat,
            tool,
            waiting: waits.then_some(line),
        }
    }

    /// The call ended.
    pub(super) fn done(mut self, result: &ToolResult, seen: Seen) {
        let secret = seen.hidden == Some(true);
        if let Some(line) = self.waiting.take() {
            let open = match self.tool.as_str() {
                // Code that typed nothing has nothing to hide, unless it wrote the clipboard.
                "script" => !secret && !seen.clipboard,
                _ => seen.hidden == Some(false),
            };
            self.write(line, !open, secret);
        }
        let read = seen.clipboard && self.tool != "clipboard_write";
        let text = if read || secret && result.ok {
            HIDDEN.into()
        } else if secret {
            // A failure can quote what arrived: only the kind of it is kept.
            let why = highdive_core::debuglog::category(&result.text);
            format!("{HIDDEN} failed: {why}")
        } else {
            result.text.clone()
        };
        (self.chat)(json!({"event": "result", "tool": self.tool, "ok": result.ok, "text": text}));
    }

    fn write(&self, mut line: Value, hide: bool, secret: bool) {
        if hide {
            let args = &mut line["args"];
            match self.tool.as_str() {
                "type_text" => {
                    if secret && let Some(text) = args["text"].as_str() {
                        chats::hide(text);
                    }
                    args["text"] = HIDDEN.into();
                }
                // One key at a time spells a password too; Enter or Ctrl+V say nothing.
                "press_keys" if spells(&args["keys"]) => args["keys"] = HIDDEN.into(),
                "script" => args["code"] = HIDDEN.into(),
                _ => {}
            }
        }
        (self.chat)(line);
    }
}

impl Drop for Told {
    /// Stopped in the middle: nobody saw where the text went.
    fn drop(&mut self) {
        if let Some(line) = self.waiting.take() {
            self.write(line, true, true);
        }
    }
}

/// Whether these keys write a character.
fn spells(keys: &Value) -> bool {
    let keys: Vec<_> = keys
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let held = |k: &str| {
        ["ctrl", "alt", "super"]
            .iter()
            .any(|m| k.eq_ignore_ascii_case(m))
    };
    !keys.iter().any(|k| held(k)) && keys.iter().any(|k| k.chars().count() == 1)
}
