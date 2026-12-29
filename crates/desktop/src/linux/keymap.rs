//! Exact text and shortcuts from an XKB keymap. Each character is resolved at dispatch to the
//! physical keys, modifiers and layout group that produce it, so AZERTY, QWERTZ, alternate groups and dead
//! keys type what was meant. Characters the keymap cannot produce are an error, never a guess.
use std::{
    cell::OnceCell,
    collections::HashMap,
    ffi::{CString, c_char},
    io, ptr,
};
use xkbcommon_dl::*;

const SHIFT: u8 = 1;
const ALTGR: u8 = 2;
const MAX_CHARS: usize = 4096;
// xkb keycodes are evdev codes plus 8.
const EVDEV: u32 = 8;
const KEYPAD: std::ops::RangeInclusive<u32> = 0xff80..=0xffbd;
const DEAD: std::ops::RangeInclusive<u32> = 0xfe50..=0xfe93;
const SPACE: u32 = 0x20;
const SHIFT_L: u32 = 0xffe1;
const CONTROL_L: u32 = 0xffe3;
const ALT_L: u32 = 0xffe9;
const SUPER_L: u32 = 0xffeb;
const LEVEL3: u32 = 0xfe03;

/// What the keyboard is doing right now, read at dispatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Active {
    pub group: u32,
    /// Locked modifier mask (Caps Lock, Num Lock).
    pub locked: u32,
    /// An input method is composing: key events would not arrive as typed.
    pub ime: bool,
    /// The backend can lock another layout group for a character and restore the user's.
    pub switch_group: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Linux evdev key code.
    Key {
        code: u32,
        down: bool,
    },
    Group(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Shift,
    Ctrl,
    Alt,
    Super,
}

#[derive(Clone, Copy, Debug)]
struct Stroke {
    code: u32,
    group: u32,
    mods: u8,
    sym: u32,
    ch: Option<char>,
}

impl Stroke {
    fn rank(&self, active: Active) -> (bool, u32, u32) {
        (
            self.group != active.group,
            self.mods.count_ones(),
            self.code,
        )
    }
}

struct Index {
    strokes: Vec<Stroke>,
    mod_keys: HashMap<u32, u32>,
}

pub struct Keymap {
    lib: &'static XkbCommon,
    ctx: *mut xkb_context,
    map: *mut xkb_keymap,
    state: *mut xkb_state,
    /// xkb modifier masks for Shift and the level-three chooser (AltGr).
    masks: [u32; 2],
    /// Read when first needed: parsing the table takes longer than compiling the keymap, and most text
    /// and every shortcut does without it.
    compose: OnceCell<Option<(&'static XkbCommonCompose, *mut xkb_compose_table)>>,
}

fn unsupported(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, why.to_owned())
}

/// The character xkbcommon gives a standard XKB key name, for names beyond ASCII.
pub(crate) fn named_char(name: &str) -> Option<char> {
    let lib = xkbcommon_option()?;
    let name = CString::new(name).ok()?;
    let flags = xkb_keysym_flags::XKB_KEYSYM_CASE_INSENSITIVE;
    char_of(unsafe { (lib.xkb_keysym_from_name)(name.as_ptr(), flags) }).filter(|c| !c.is_control())
}

fn char_of(sym: u32) -> Option<char> {
    if DEAD.contains(&sym) || KEYPAD.contains(&sym) {
        return None;
    }
    let lib = xkbcommon_option()?;
    match unsafe { (lib.xkb_keysym_to_utf32)(sym) } {
        0x0d => Some('\n'),
        0x09 => Some('\t'),
        u @ 0x20..=0x10ffff if !(0x7f..=0x9f).contains(&u) => char::from_u32(u),
        _ => None,
    }
}

enum Fed {
    Nothing,
    Composing,
    Composed(String),
    Cancelled,
}

struct Composer {
    lib: Option<&'static XkbCommonCompose>,
    state: *mut xkb_compose_state,
}

impl Composer {
    fn feed(&mut self, sym: u32) -> Fed {
        let Some(lib) = self.lib.filter(|_| !self.state.is_null()) else {
            return Fed::Nothing;
        };
        unsafe {
            (lib.xkb_compose_state_feed)(self.state, sym);
            match (lib.xkb_compose_state_get_status)(self.state) {
                xkb_compose_status::XKB_COMPOSE_NOTHING => Fed::Nothing,
                xkb_compose_status::XKB_COMPOSE_COMPOSING => Fed::Composing,
                xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                    let mut buf = [0 as c_char; 64];
                    (lib.xkb_compose_state_get_utf8)(self.state, buf.as_mut_ptr(), buf.len());
                    (lib.xkb_compose_state_reset)(self.state);
                    let bytes: Vec<u8> = buf
                        .iter()
                        .take_while(|&&b| b != 0)
                        .map(|&b| b as u8)
                        .collect();
                    Fed::Composed(String::from_utf8_lossy(&bytes).into_owned())
                }
                _ => {
                    (lib.xkb_compose_state_reset)(self.state);
                    Fed::Cancelled
                }
            }
        }
    }

    fn compose(&mut self, syms: &[u32]) -> Option<char> {
        if let Some(lib) = self.lib.filter(|_| !self.state.is_null()) {
            unsafe { (lib.xkb_compose_state_reset)(self.state) };
        }
        let mut last = Fed::Nothing;
        for &s in syms {
            last = self.feed(s);
        }
        match last {
            Fed::Composed(s) if s.chars().count() == 1 => s.chars().next(),
            _ => None,
        }
    }
}

impl Drop for Composer {
    fn drop(&mut self) {
        if let Some(lib) = self.lib.filter(|_| !self.state.is_null()) {
            unsafe { (lib.xkb_compose_state_unref)(self.state) };
        }
    }
}

impl Keymap {
    fn open(
        make: impl FnOnce(&XkbCommon, *mut xkb_context) -> *mut xkb_keymap,
    ) -> io::Result<Self> {
        Self::open_with_state(make, |lib, map| unsafe { (lib.xkb_state_new)(map) })
    }

    fn open_with_state(
        make: impl FnOnce(&XkbCommon, *mut xkb_context) -> *mut xkb_keymap,
        make_state: impl FnOnce(&XkbCommon, *mut xkb_keymap) -> *mut xkb_state,
    ) -> io::Result<Self> {
        let lib = xkbcommon_option().ok_or_else(|| unsupported("libxkbcommon is not installed"))?;
        unsafe {
            let ctx = (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                return Err(io::Error::other("cannot create an xkb context"));
            }
            let map = make(lib, ctx);
            if map.is_null() {
                (lib.xkb_context_unref)(ctx);
                return Err(io::Error::other("cannot compile the keymap"));
            }
            let state = make_state(lib, map);
            if state.is_null() {
                (lib.xkb_keymap_unref)(map);
                (lib.xkb_context_unref)(ctx);
                return Err(io::Error::other("cannot create an xkb keyboard state"));
            }
            let mask = |name: &[u8]| match (lib.xkb_keymap_mod_get_index)(map, name.as_ptr().cast())
            {
                XKB_MOD_INVALID => 0,
                i => 1 << i,
            };
            let masks = [mask(b"Shift\0"), mask(b"Mod5\0")];
            Ok(Self {
                lib,
                ctx,
                map,
                state,
                masks,
                compose: OnceCell::new(),
            })
        }
    }

    /// A keymap from rules, model, layout, variant and options, empty meaning the default.
    pub fn from_names(
        rules: &str,
        model: &str,
        layout: &str,
        variant: &str,
        options: &str,
    ) -> io::Result<Self> {
        let c = |s: &str| CString::new(s).map_err(|_| io::ErrorKind::InvalidInput);
        let (rules, model, layout, variant, options) =
            (c(rules)?, c(model)?, c(layout)?, c(variant)?, c(options)?);
        let names = xkb_rule_names {
            rules: rules.as_ptr(),
            model: model.as_ptr(),
            layout: layout.as_ptr(),
            variant: variant.as_ptr(),
            options: options.as_ptr(),
        };
        Self::open(|lib, ctx| unsafe {
            (lib.xkb_keymap_new_from_names)(
                ctx,
                &names,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        })
    }

    /// The compositor's own keymap text, as sent over EIS.
    pub fn from_text(text: &[u8]) -> io::Result<Self> {
        Self::open(|lib, ctx| unsafe {
            (lib.xkb_keymap_new_from_buffer)(
                ctx,
                text.as_ptr().cast(),
                text.len(),
                xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        })
    }

    fn composer(&self) -> Composer {
        // Dead-key sequences come from the standard en_US table, the same in every locale.
        let table = self.compose.get_or_init(|| {
            let lib = xkbcommon_compose_option()?;
            let table = unsafe {
                (lib.xkb_compose_table_new_from_locale)(
                    self.ctx,
                    c"en_US.UTF-8".as_ptr(),
                    xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS,
                )
            };
            (!table.is_null()).then_some((lib, table))
        });
        match *table {
            Some((lib, table)) => Composer {
                lib: Some(lib),
                state: unsafe {
                    (lib.xkb_compose_state_new)(
                        table,
                        xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS,
                    )
                },
            },
            None => Composer {
                lib: None,
                state: ptr::null_mut(),
            },
        }
    }

    fn set_state(&self, depressed: u32, locked: u32, group: u32) {
        unsafe { (self.lib.xkb_state_update_mask)(self.state, depressed, 0, locked, 0, 0, group) };
    }

    fn sym(&self, keycode: u32) -> u32 {
        unsafe { (self.lib.xkb_state_key_get_one_sym)(self.state, keycode) }
    }

    fn index(&self, locked: u32) -> Index {
        let (min, max) = unsafe {
            (
                (self.lib.xkb_keymap_min_keycode)(self.map),
                (self.lib.xkb_keymap_max_keycode)(self.map),
            )
        };
        let mut strokes = Vec::new();
        let mut mod_keys = HashMap::new();
        // Keys past 255 (media keys) are unreachable through X11 and never type text.
        for kc in min.max(EVDEV)..=max.min(255) {
            let groups = unsafe { (self.lib.xkb_keymap_num_layouts_for_key)(self.map, kc) };
            for group in 0..groups {
                let mut seen = Vec::new();
                for mods in 0..4u8 {
                    let mask = |bit, i| if mods & bit != 0 { self.masks[i] } else { 0 };
                    if (mods & SHIFT != 0 && self.masks[0] == 0)
                        || (mods & ALTGR != 0 && self.masks[1] == 0)
                    {
                        continue;
                    }
                    self.set_state(mask(SHIFT, 0) | mask(ALTGR, 1), locked, group);
                    let sym = self.sym(kc);
                    if sym == 0 || seen.contains(&sym) {
                        continue;
                    }
                    seen.push(sym);
                    if mods == 0 {
                        mod_keys.entry(sym).or_insert(kc - EVDEV);
                    }
                    strokes.push(Stroke {
                        code: kc - EVDEV,
                        group,
                        mods,
                        sym,
                        ch: char_of(sym),
                    });
                }
            }
        }
        // A stroke that needs a modifier the keymap has no key for cannot be typed.
        strokes.retain(|s| {
            (s.mods & SHIFT == 0 || mod_keys.contains_key(&SHIFT_L))
                && (s.mods & ALTGR == 0 || mod_keys.contains_key(&LEVEL3))
        });
        Index { strokes, mod_keys }
    }

    /// Keys that produce character c: directly, as a dead key plus space, or composed from a dead
    /// key and a base character.
    fn find(
        &self,
        ix: &Index,
        c: char,
        active: Active,
        comp: &mut Option<Composer>,
    ) -> Option<Vec<Stroke>> {
        let best = |keep: &dyn Fn(&Stroke) -> bool| {
            let mut v: Vec<Stroke> = ix.strokes.iter().filter(|s| keep(s)).copied().collect();
            v.sort_by_key(|s| s.rank(active));
            v
        };
        if let Some(&s) = best(&|s| s.ch == Some(c)).first() {
            return Some(vec![s]);
        }
        let space = *best(&|s| s.ch == Some(' ')).first()?;
        let dead = best(&|s| DEAD.contains(&s.sym));
        let comp = comp.get_or_insert_with(|| self.composer());
        for d in &dead {
            if comp.compose(&[d.sym, SPACE]) == Some(c) {
                return Some(vec![*d, space]);
            }
        }
        let bases = best(&|s| s.ch.is_some());
        for d in &dead {
            for b in &bases {
                if comp.compose(&[d.sym, b.sym]) == Some(c) {
                    return Some(vec![*d, *b]);
                }
            }
        }
        None
    }

    fn emit(
        ix: &Index,
        s: Stroke,
        group: &mut u32,
        switch: bool,
        out: &mut Vec<Step>,
    ) -> io::Result<()> {
        if s.group != *group {
            if !switch {
                return Err(unsupported(
                    "the active keyboard layout does not have a character of this text",
                ));
            }
            out.push(Step::Group(s.group));
            *group = s.group;
        }
        let mods: Vec<u32> = [(SHIFT, SHIFT_L), (ALTGR, LEVEL3)]
            .into_iter()
            .filter(|(bit, _)| s.mods & bit != 0)
            .map(|(_, sym)| ix.mod_keys[&sym])
            .collect();
        let key = |code, down| Step::Key { code, down };
        out.extend(mods.iter().map(|&m| key(m, true)));
        out.extend([key(s.code, true), key(s.code, false)]);
        out.extend(mods.iter().rev().map(|&m| key(m, false)));
        Ok(())
    }

    pub fn plan(&self, text: &str, active: Active) -> io::Result<Vec<Step>> {
        if active.ime {
            return Err(unsupported(
                "an input method would transform the key events",
            ));
        }
        let count = text.chars().count();
        if count == 0 || count > MAX_CHARS {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let ix = self.index(active.locked);
        let mut comp = None;
        let mut steps = Vec::new();
        let mut group = active.group;
        for c in text.chars() {
            let seq = self.find(&ix, c, active, &mut comp).ok_or_else(|| {
                unsupported("no keyboard layout here has a character of this text")
            })?;
            for s in seq {
                Self::emit(&ix, s, &mut group, active.switch_group, &mut steps)?;
            }
        }
        if group != active.group {
            steps.push(Step::Group(active.group));
        }
        Ok(steps)
    }

    /// Evdev codes for a shortcut by the character on its key, so Ctrl+Z is whichever key types z.
    /// A character only on another layout group (a non-Latin layout active, Ctrl+C) uses that group's key,
    /// unless it is `alone`: without a modifier that key types the active layout's character.
    pub fn shortcut(
        &self,
        mods: &[Modifier],
        key: char,
        active: Active,
        alone: bool,
    ) -> io::Result<Vec<u32>> {
        let ix = self.index(active.locked);
        let key = key.to_lowercase().next().unwrap_or(key);
        let target = ix
            .strokes
            .iter()
            .filter(|s| s.ch == Some(key) && s.mods == 0 && !(alone && s.group != active.group))
            .min_by_key(|s| s.rank(active))
            .ok_or_else(|| unsupported("shortcut key is not on the keymap"))?;
        let mut codes = Vec::new();
        for m in mods {
            let sym = match m {
                Modifier::Shift => SHIFT_L,
                Modifier::Ctrl => CONTROL_L,
                Modifier::Alt => ALT_L,
                Modifier::Super => SUPER_L,
            };
            codes.push(
                *ix.mod_keys
                    .get(&sym)
                    .ok_or_else(|| unsupported("modifier key is not on the keymap"))?,
            );
        }
        codes.push(target.code);
        Ok(codes)
    }

    /// What a client sees for key presses given as (evdev code, X11 event state), including dead
    /// key composition. Used to read back what the server actually delivered.
    pub fn decode(&self, presses: &[(u32, u32)]) -> String {
        let mut out = String::new();
        let mut comp = self.composer();
        for &(code, state) in presses {
            self.set_state(state & 0xff, 0, (state >> 13) & 3);
            let sym = self.sym(code + EVDEV);
            match comp.feed(sym) {
                Fed::Nothing => out.extend(char_of(sym)),
                Fed::Composed(s) => out.push_str(&s),
                Fed::Composing | Fed::Cancelled => {}
            }
        }
        out
    }
}

impl Drop for Keymap {
    fn drop(&mut self) {
        unsafe {
            if let Some(&Some((lib, table))) = self.compose.get() {
                (lib.xkb_compose_table_unref)(table);
            }
            (self.lib.xkb_state_unref)(self.state);
            (self.lib.xkb_keymap_unref)(self.map);
            (self.lib.xkb_context_unref)(self.ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEK: &str = "γεια σου";
    const A: Active = Active {
        group: 0,
        locked: 0,
        ime: false,
        switch_group: true,
    };

    fn map(layout: &str, variant: &str) -> Keymap {
        Keymap::from_names("evdev", "pc105", layout, variant, "").unwrap()
    }

    /// Replay steps through a real xkb state machine, as a client would see them.
    fn replay(k: &Keymap, steps: &[Step], group: u32, locked: u32) -> String {
        let lib = k.lib;
        let state = unsafe { (lib.xkb_state_new)(k.map) };
        let set = |g| {
            unsafe { (lib.xkb_state_update_mask)(state, 0, 0, locked, 0, 0, g) };
        };
        set(group);
        let mut comp = k.composer();
        let mut out = String::new();
        for step in steps {
            match *step {
                Step::Group(g) => set(g),
                Step::Key { code, down } => unsafe {
                    let kc = code + EVDEV;
                    if down {
                        let sym = (lib.xkb_state_key_get_one_sym)(state, kc);
                        match comp.feed(sym) {
                            Fed::Nothing => out.extend(char_of(sym)),
                            Fed::Composed(s) => out.push_str(&s),
                            _ => {}
                        }
                    }
                    let dir = if down {
                        xkb_key_direction::XKB_KEY_DOWN
                    } else {
                        xkb_key_direction::XKB_KEY_UP
                    };
                    (lib.xkb_state_update_key)(state, kc, dir);
                },
            }
        }
        unsafe { (lib.xkb_state_unref)(state) };
        out
    }

    fn types(layout: &str, variant: &str, text: &str) {
        let k = map(layout, variant);
        let steps = k
            .plan(text, A)
            .unwrap_or_else(|e| panic!("{layout}: {text}: {e}"));
        assert_eq!(replay(&k, &steps, 0, 0), text, "{layout} {variant}");
    }

    fn down(steps: &[Step]) -> Vec<u32> {
        steps
            .iter()
            .filter_map(|s| match s {
                Step::Key { code, down: true } => Some(*code),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn keyboard_state_creation_failure_returns_an_error() {
        let keymap = Keymap::open_with_state(
            |lib, ctx| unsafe {
                let names = xkb_rule_names {
                    rules: c"evdev".as_ptr(),
                    model: c"pc105".as_ptr(),
                    layout: c"us".as_ptr(),
                    variant: c"".as_ptr(),
                    options: c"".as_ptr(),
                };
                (lib.xkb_keymap_new_from_names)(
                    ctx,
                    &names,
                    xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
                )
            },
            |_, _| ptr::null_mut(),
        );
        let err = keymap.err().expect("a state was not created");
        assert_eq!(err.to_string(), "cannot create an xkb keyboard state");
    }

    #[test]
    fn azerty_types_text_and_shortcuts_by_character() {
        types("fr", "", "Bonjour, ça va ? 12 é è à ù ê ï €\n");
        let k = map("fr", "");
        // 'a' and 'q' swap places, digits need Shift.
        assert_eq!(down(&k.plan("a1", A).unwrap()), [16, 42, 2]);
        assert_eq!(
            k.shortcut(&[Modifier::Ctrl], 'a', A, false).unwrap(),
            [29, 16]
        );
        assert_eq!(
            k.shortcut(&[Modifier::Ctrl, Modifier::Shift], 'Z', A, false)
                .unwrap(),
            [29, 42, 17]
        );
    }

    #[test]
    fn qwertz_swaps_y_and_z_and_has_altgr() {
        types("de", "", "Zürich ß @ € Öl yz {} \\ ~ |");
        assert_eq!(
            map("de", "")
                .shortcut(&[Modifier::Ctrl], 'z', A, false)
                .unwrap(),
            [29, 21]
        );
    }

    #[test]
    fn non_latin_sentence_is_exact() {
        types("gr", "", GREEK);
        types("gr", "", "δοκιμη 123");
    }

    #[test]
    fn dead_keys_type_literal_and_composed_characters() {
        // On the international layout the apostrophe, quote and tilde are dead keys.
        types("us", "intl", "it's \"quoted\" ~ ^ \u{60} é ñ ü ç ê");
    }

    #[test]
    fn layout_switch_locks_the_needed_group_and_restores_the_users() {
        let k = map("us,gr", "");
        let text = format!("ok {GREEK}");
        let steps = k.plan(&text, A).unwrap();
        assert!(steps.contains(&Step::Group(1)));
        assert_eq!(steps.last(), Some(&Step::Group(0)));
        assert_eq!(replay(&k, &steps, 0, 0), text);
        // Switch for Latin text, then give the user their original group back.
        let on_second_group = Active { group: 1, ..A };
        let steps = k.plan("abc", on_second_group).unwrap();
        assert_eq!(replay(&k, &steps, 1, 0), "abc");
        assert_eq!(steps.last(), Some(&Step::Group(1)));
        // Ctrl+C with the other group active presses the Latin layout's C key.
        assert_eq!(
            k.shortcut(&[Modifier::Ctrl], 'c', on_second_group, false)
                .unwrap(),
            [29, 46]
        );
        // Alone, that key would type ψ: there is no key for c, and it is typed as text.
        assert!(k.shortcut(&[], 'c', on_second_group, true).is_err());
        assert_eq!(k.shortcut(&[], 'c', A, true).unwrap(), [46]);
        // A backend that cannot switch groups refuses instead of typing the wrong layout.
        let fixed = Active {
            switch_group: false,
            ..A
        };
        assert_eq!(
            k.plan(GREEK, fixed).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn caps_lock_does_not_change_the_text() {
        let k = map("us", "");
        let caps = Active { locked: 2, ..A };
        let steps = k.plan("Hello world", caps).unwrap();
        assert_eq!(replay(&k, &steps, 0, 2), "Hello world");
    }

    #[test]
    fn refuses_what_it_cannot_type_exactly() {
        let k = map("us", "");
        for text in ["", "日本", "tab\u{7}bell", "emoji 😀"] {
            assert!(k.plan(text, A).is_err(), "{text:?}");
        }
        let ime = Active { ime: true, ..A };
        assert_eq!(
            k.plan("hello", ime).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert!(k.plan(&"a".repeat(MAX_CHARS + 1), A).is_err());
        assert!(k.shortcut(&[Modifier::Ctrl], 'é', A, false).is_err());
    }
}
