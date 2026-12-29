// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The app's winit boundary: normalize input, read native locks and call bbt-core.

use bbt_core::keyboard as protocol;
pub use protocol::named_key_bytes;
pub use protocol::Locks;
use std::collections::BTreeSet;
use winit::{
    event::{ElementState, KeyEvent, Modifiers as WinitModifiers},
    keyboard::{
        Key, KeyCode, KeyLocation, ModifiersKeyState, ModifiersState, NamedKey, PhysicalKey,
    },
    platform::modifier_supplement::KeyEventExtModifierSupplement,
};

/// All modifiers consumed by the pure encoder. Command is reserved by the app.
#[derive(Clone, Copy, Debug, Default)]
pub struct Modifiers {
    pub state: ModifiersState,
    pub locks: Locks,
}

/// Public winit fields plus its modifier-supplement values, without a private
/// platform-specific KeyEvent constructor in tests.
#[derive(Clone, Debug)]
pub struct Input<'a> {
    pub logical_key: Key,
    pub physical_key: PhysicalKey,
    pub unmodified_key: Key,
    pub text: Option<&'a str>,
    pub text_all_modifiers: Option<&'a str>,
    pub location: KeyLocation,
    pub state: ElementState,
    pub repeat: bool,
    pub modifiers: Modifiers,
}

/// Unmodified page keys cycle the focused cartridge's viewport.
pub fn cartridge_page_forward(input: &Input<'_>) -> Option<bool> {
    if !input.modifiers.state.is_empty() {
        return None;
    }
    match input.logical_key {
        Key::Named(NamedKey::PageDown) => Some(true),
        Key::Named(NamedKey::PageUp) => Some(false),
        _ => None,
    }
}

/// Translate a window key to the key code exposed by the WASM guest ABI.
pub fn cartridge_key_code(input: &Input<'_>) -> Option<u32> {
    use bbt_mux::cartridge::key;
    Some(match &input.logical_key {
        Key::Named(NamedKey::Enter) => key::ENTER,
        Key::Named(NamedKey::Escape) => key::ESCAPE,
        Key::Named(NamedKey::Space) => key::SPACE,
        Key::Named(NamedKey::ArrowLeft) => key::LEFT,
        Key::Named(NamedKey::ArrowRight) => key::RIGHT,
        Key::Named(NamedKey::ArrowUp) => key::UP,
        Key::Named(NamedKey::ArrowDown) => key::DOWN,
        Key::Named(NamedKey::Shift) => key::SHIFT,
        Key::Named(NamedKey::Backspace) => key::BACKSPACE,
        Key::Named(NamedKey::Tab) => key::TAB,
        Key::Character(text) if text.len() == 1 && text.is_ascii() => {
            u32::from(text.bytes().next()?.to_ascii_lowercase())
        }
        _ => return None,
    })
}

/// A browser pane's Command shortcuts, decoded here so the pane reads no key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserShortcut {
    /// Close, quit and new tab stay with the app's own router.
    App,
    Copy,
    Paste,
    Address,
    Reload,
}
pub fn browser_shortcut(input: &Input<'_>) -> Option<BrowserShortcut> {
    if !input.modifiers.state.super_key() {
        return None;
    }
    match shortcut_key(input)? {
        'w' | 'q' | 't' => Some(BrowserShortcut::App),
        'c' => Some(BrowserShortcut::Copy),
        'v' => Some(BrowserShortcut::Paste),
        'l' => Some(BrowserShortcut::Address),
        'r' => Some(BrowserShortcut::Reload),
        _ => None,
    }
}
/// What one key means to a browser pane's address field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressKey {
    Submit,
    Leave,
    Edit,
}
pub fn address_key(input: &Input<'_>) -> AddressKey {
    match input.logical_key {
        Key::Named(NamedKey::Enter) if !input.repeat => AddressKey::Submit,
        Key::Named(NamedKey::Escape | NamedKey::Tab) => AddressKey::Leave,
        _ => AddressKey::Edit,
    }
}
/// One key as the page's Chromium takes it: the platform scan code and the UTF-16
/// character with and without modifiers (macOS function-key code points for named keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserKey {
    pub native: u32,
    pub character: u16,
    pub unmodified: u16,
}
pub fn browser_key(input: &Input<'_>) -> BrowserKey {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    fn character(key: &Key, text: Option<&str>) -> u16 {
        let named = match key {
            Key::Named(NamedKey::Enter) => 0x0d,
            Key::Named(NamedKey::Tab) => 0x09,
            Key::Named(NamedKey::Backspace) => 0x7f,
            Key::Named(NamedKey::Escape) => 0x1b,
            Key::Named(NamedKey::ArrowUp) => 0xf700,
            Key::Named(NamedKey::ArrowDown) => 0xf701,
            Key::Named(NamedKey::ArrowLeft) => 0xf702,
            Key::Named(NamedKey::ArrowRight) => 0xf703,
            Key::Named(NamedKey::Delete) => 0xf728,
            Key::Named(NamedKey::Home) => 0xf729,
            Key::Named(NamedKey::End) => 0xf72b,
            Key::Named(NamedKey::PageUp) => 0xf72c,
            Key::Named(NamedKey::PageDown) => 0xf72d,
            _ => 0,
        };
        match text {
            Some(text) if text.encode_utf16().count() == 1 => {
                text.encode_utf16().next().unwrap_or(named)
            }
            Some(_) => 0,
            None => named,
        }
    }
    BrowserKey {
        native: input.physical_key.to_scancode().unwrap_or(0),
        character: character(&input.logical_key, input.text_all_modifiers.or(input.text)),
        unmodified: character(&input.unmodified_key, input.unmodified_key.to_text()),
    }
}

/// Character bindings follow the active layout, ignoring Shift/Option/Caps Lock.
/// Physical keys are reserved for press/release ownership and protocol metadata.
pub fn shortcut_key(input: &Input<'_>) -> Option<char> {
    fn single(text: &str) -> Option<char> {
        let mut chars = text.chars();
        let character = chars.next()?;
        chars.next().is_none().then_some(character)
    }
    let Key::Character(text) = &input.unmodified_key else {
        return None;
    };
    let base = single(text)?;
    #[cfg(target_os = "macos")]
    if input.modifiers.state.super_key() && !base.is_ascii() {
        // macOS non-Latin layouts have an ASCII Command layer (Russian е -> t).
        // Winit's text_with_all_modifiers preserves NSEvent.characters; its
        // modifierless key deliberately removes that Command translation.
        let command = input
            .text_all_modifiers
            .and_then(single)
            .filter(char::is_ascii_graphic)
            .or_else(|| match &input.logical_key {
                Key::Character(text) => single(text).filter(char::is_ascii_graphic),
                _ => None,
            });
        if let Some(command) = command {
            return Some(command.to_ascii_lowercase());
        }
    }
    Some(base.to_ascii_lowercase())
}

/// UI-owned adaptation state, not terminal state. It keeps a locally consumed
/// chord's repeat/release out of the PTY even if Command is released first.
#[derive(Default)]
pub struct State {
    held_modifiers: u8,
    local_keys: BTreeSet<PhysicalKey>,
}
impl State {
    /// Test-account fields enter at the same normalized boundary as winit events.
    pub fn structured<'a>(
        &mut self,
        input: &'a bbt_proto::gui::UiInput,
    ) -> Result<Input<'a>, String> {
        use bbt_proto::gui::{UiInput, UiKeyEvent};
        let UiInput::Key {
            logical,
            physical,
            unmodified,
            text,
            text_all_modifiers,
            event,
            modifiers,
            location,
        } = input
        else {
            return Err("invalid_ui_input: expected key".into());
        };
        fn named<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, String> {
            serde_json::from_value(serde_json::Value::String(s.into()))
                .map_err(|e| format!("invalid_ui_input: {e}"))
        }
        fn key(s: &str) -> Result<Key, String> {
            if s.chars().count() == 1 {
                Ok(Key::Character(s.into()))
            } else {
                named(s).map(Key::Named)
            }
        }
        // Parse every field before mutating modifier ownership.
        let logical_key = key(logical)?;
        let unmodified_key = key(unmodified)?;
        let physical_key = PhysicalKey::Code(named(physical)?);
        let location = named(location)?;
        let state = if *event == UiKeyEvent::Release {
            ElementState::Released
        } else {
            ElementState::Pressed
        };
        let mut modifiers = structured_modifiers(*modifiers);
        modifiers.state = self.event_modifiers(physical_key, state, modifiers.state);
        Ok(Input {
            logical_key,
            physical_key,
            unmodified_key,
            text: text.as_deref(),
            text_all_modifiers: text_all_modifiers.as_deref(),
            location,
            state,
            repeat: *event == UiKeyEvent::Repeat,
            modifiers,
        })
    }
    pub fn modifiers_changed(&mut self, modifiers: WinitModifiers) {
        let states = [
            modifiers.lshift_state(),
            modifiers.rshift_state(),
            modifiers.lalt_state(),
            modifiers.ralt_state(),
            modifiers.lcontrol_state(),
            modifiers.rcontrol_state(),
            modifiers.lsuper_state(),
            modifiers.rsuper_state(),
        ];
        self.held_modifiers = states.iter().enumerate().fold(0, |bits, (i, state)| {
            bits | (u8::from(*state == ModifiersKeyState::Pressed) << i)
        });
    }

    fn event_modifiers(
        &mut self,
        physical: PhysicalKey,
        state: ElementState,
        mut mods: ModifiersState,
    ) -> ModifiersState {
        let (index, flag) = match physical {
            PhysicalKey::Code(KeyCode::ShiftLeft) => (0, ModifiersState::SHIFT),
            PhysicalKey::Code(KeyCode::ShiftRight) => (1, ModifiersState::SHIFT),
            PhysicalKey::Code(KeyCode::AltLeft) => (2, ModifiersState::ALT),
            PhysicalKey::Code(KeyCode::AltRight) => (3, ModifiersState::ALT),
            PhysicalKey::Code(KeyCode::ControlLeft) => (4, ModifiersState::CONTROL),
            PhysicalKey::Code(KeyCode::ControlRight) => (5, ModifiersState::CONTROL),
            PhysicalKey::Code(KeyCode::SuperLeft) => (6, ModifiersState::SUPER),
            PhysicalKey::Code(KeyCode::SuperRight) => (7, ModifiersState::SUPER),
            _ => return mods,
        };
        if state.is_pressed() {
            self.held_modifiers |= 1 << index;
        } else {
            self.held_modifiers &= !(1 << index);
        }
        mods.set(flag, self.held_modifiers & (3 << (index & !1)) != 0);
        mods
    }

    pub fn event<'a>(&mut self, event: &'a KeyEvent, modifiers: ModifiersState) -> Input<'a> {
        Input {
            logical_key: event.logical_key.clone(),
            physical_key: event.physical_key,
            unmodified_key: event.key_without_modifiers(),
            text: event.text.as_deref(),
            text_all_modifiers: event.text_with_all_modifiers(),
            location: event.location,
            state: event.state,
            repeat: event.repeat,
            modifiers: Modifiers {
                state: self.event_modifiers(event.physical_key, event.state, modifiers),
                locks: platform_locks(),
            },
        }
    }

    pub fn suppressed(&mut self, physical: PhysicalKey, state: ElementState, repeat: bool) -> bool {
        if state == ElementState::Released {
            return self.local_keys.remove(&physical);
        }
        if !repeat {
            self.local_keys.remove(&physical);
            return false;
        }
        self.local_keys.contains(&physical)
    }
    /// Native menus retain raw press ownership here, alongside winit adaptation.
    /// Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
    pub fn consumed_scancode(&mut self, scancode: u32) {
        use winit::platform::scancode::PhysicalKeyExtScancode;
        self.consumed(PhysicalKey::from_scancode(scancode), ElementState::Pressed);
    }
    pub fn consumed(&mut self, physical: PhysicalKey, state: ElementState) {
        if state.is_pressed() {
            self.local_keys.insert(physical);
        }
    }
}

pub fn structured_modifiers(mods: bbt_proto::gui::UiModifiers) -> Modifiers {
    let mut state = ModifiersState::empty();
    state.set(ModifiersState::SHIFT, mods.shift);
    state.set(ModifiersState::ALT, mods.alt);
    state.set(ModifiersState::CONTROL, mods.control);
    state.set(ModifiersState::SUPER, mods.command);
    Modifiers {
        state,
        locks: Locks {
            caps: mods.caps_lock,
            num: mods.num_lock,
        },
    }
}

#[cfg(target_os = "macos")]
fn platform_locks() -> Locks {
    // SAFETY: NSEvent's class-level +modifierFlags returns NSUInteger without
    // arguments. AppKit is already linked; the caller is winit's UI callback.
    let flags: usize = unsafe { objc2::msg_send![objc2::class!(NSEvent), modifierFlags] };
    macos_locks(flags)
}
#[cfg(any(target_os = "macos", test))]
fn macos_locks(flags: usize) -> Locks {
    // macOS exposes Caps Lock (1<<16), but no Num Lock toggle. NumericPad
    // (1<<21) describes keypad/arrow origin and must never become Num Lock.
    Locks {
        caps: flags & (1 << 16) != 0,
        num: false,
    }
}
#[cfg(not(target_os = "macos"))]
fn platform_locks() -> Locks {
    Locks::default()
}

/// Adapt the event to the one neutral encoder. Command remains local to the app.
pub fn encode(input: &Input<'_>, modes: u64) -> Option<Vec<u8>> {
    if input.modifiers.state.super_key()
        || matches!(input.logical_key, Key::Named(NamedKey::Super))
        || matches!(
            input.physical_key,
            PhysicalKey::Code(KeyCode::SuperLeft | KeyCode::SuperRight)
        )
    {
        return None;
    }
    let mods = input.modifiers.state;
    let mut state = protocol::ModifiersState::empty();
    state.set(protocol::ModifiersState::SHIFT, mods.shift_key());
    state.set(protocol::ModifiersState::ALT, mods.alt_key());
    state.set(protocol::ModifiersState::CONTROL, mods.control_key());
    state.set(protocol::ModifiersState::SUPER, mods.super_key());
    let key = protocol::Input {
        logical_key: protocol_key(&input.logical_key),
        unmodified_key: protocol_key(&input.unmodified_key),
        physical_key: protocol_physical(input.physical_key),
        text: input.text,
        text_all_modifiers: input.text_all_modifiers,
        location: match input.location {
            KeyLocation::Standard => protocol::KeyLocation::Standard,
            KeyLocation::Left => protocol::KeyLocation::Left,
            KeyLocation::Right => protocol::KeyLocation::Right,
            KeyLocation::Numpad => protocol::KeyLocation::Numpad,
        },
        state: match input.state {
            ElementState::Pressed => protocol::ElementState::Pressed,
            ElementState::Released => protocol::ElementState::Released,
        },
        repeat: input.repeat,
        modifiers: protocol::Modifiers {
            state,
            locks: input.modifiers.locks,
        },
    };
    encode_protocol(&key, modes)
}
/// Encode Alternate Scroll cursor controls through the shared key adapter.
/// Only application-cursor mode applies to these cursor controls.
pub fn alternate_scroll(up: bool, application: bool) -> Vec<u8> {
    let (named, physical) = if up {
        (NamedKey::ArrowUp, KeyCode::ArrowUp)
    } else {
        (NamedKey::ArrowDown, KeyCode::ArrowDown)
    };
    encode(
        &Input {
            logical_key: Key::Named(named),
            unmodified_key: Key::Named(named),
            physical_key: PhysicalKey::Code(physical),
            text: None,
            text_all_modifiers: None,
            location: winit::keyboard::KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Default::default(),
        },
        if application {
            u64::from(bbt_core::term::TermMode::APP_CURSOR.bits())
        } else {
            0
        },
    )
    .expect("cursor control is encodable")
}

/// The adapter's one call into the neutral encoder, shared by the window's keys and the
/// operator's named keys (`ctl seat key`, #270).
fn encode_protocol(key: &protocol::Input<'_>, modes: u64) -> Option<Vec<u8>> {
    protocol::encode(key, modes)
}
fn protocol_key(key: &Key) -> protocol::Key {
    let named = match key {
        Key::Character(text) => return protocol::Key::Character(text.to_string()),
        Key::Named(named) => named,
        _ => return protocol::Key::Unidentified,
    };
    macro_rules! names { ($($name:ident),* $(,)?) => { match named { $(NamedKey::$name=>protocol::NamedKey::$name,)* _=>return protocol::Key::Unidentified } }; }
    protocol::Key::Named(names!(
        Alt,
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        AudioVolumeDown,
        AudioVolumeMute,
        AudioVolumeUp,
        Backspace,
        CapsLock,
        Clear,
        ContextMenu,
        Control,
        Delete,
        End,
        Enter,
        Escape,
        F1,
        F10,
        F11,
        F12,
        F13,
        F14,
        F15,
        F16,
        F17,
        F18,
        F19,
        F2,
        F20,
        F21,
        F22,
        F23,
        F24,
        F25,
        F26,
        F27,
        F28,
        F29,
        F3,
        F30,
        F31,
        F32,
        F33,
        F34,
        F35,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        Home,
        Hyper,
        Insert,
        MediaFastForward,
        MediaPause,
        MediaPlay,
        MediaPlayPause,
        MediaRecord,
        MediaRewind,
        MediaStop,
        MediaTrackNext,
        MediaTrackPrevious,
        Meta,
        NumLock,
        PageDown,
        PageUp,
        Pause,
        PrintScreen,
        ScrollLock,
        Shift,
        Space,
        Super,
        Tab
    ))
}
fn protocol_physical(key: PhysicalKey) -> protocol::PhysicalKey {
    let PhysicalKey::Code(code) = key else {
        return protocol::PhysicalKey::Unidentified;
    };
    macro_rules! codes { ($($name:ident),* $(,)?) => { match code { $(KeyCode::$name=>protocol::KeyCode::$name,)* _=>return protocol::PhysicalKey::Unidentified } }; }
    protocol::PhysicalKey::Code(codes!(
        Backquote,
        Backslash,
        BracketLeft,
        BracketRight,
        Comma,
        ControlLeft,
        Digit0,
        Digit1,
        Digit2,
        Digit3,
        Digit4,
        Digit5,
        Digit6,
        Digit7,
        Digit8,
        Digit9,
        Equal,
        F5,
        KeyA,
        KeyB,
        KeyC,
        KeyD,
        KeyE,
        KeyF,
        KeyG,
        KeyH,
        KeyI,
        KeyJ,
        KeyK,
        KeyL,
        KeyM,
        KeyN,
        KeyO,
        KeyP,
        KeyQ,
        KeyR,
        KeyS,
        KeyT,
        KeyU,
        KeyV,
        KeyW,
        KeyX,
        KeyY,
        KeyZ,
        Minus,
        Numpad0,
        Numpad1,
        Numpad2,
        Numpad3,
        Numpad4,
        Numpad5,
        Numpad6,
        Numpad7,
        Numpad8,
        Numpad9,
        NumpadAdd,
        NumpadComma,
        NumpadDecimal,
        NumpadDivide,
        NumpadEnter,
        NumpadEqual,
        NumpadMultiply,
        NumpadSubtract,
        Period,
        Quote,
        Semicolon,
        Slash,
        Space
    ))
}

/// Neutral modal intents keep raw native key classification at this boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiagramKey {
    Close,
    Select { backwards: bool },
    Submit,
    Pan([f32; 2]),
    ZoomIn,
    ZoomOut,
    Actual,
    Fit,
    Character,
    Ignore,
}
pub fn diagram_key(input: &Input<'_>) -> DiagramKey {
    match &input.logical_key {
        Key::Named(NamedKey::Escape) => DiagramKey::Close,
        Key::Named(NamedKey::Tab) => DiagramKey::Select {
            backwards: input.modifiers.state.shift_key(),
        },
        Key::Named(NamedKey::Enter | NamedKey::Space) => DiagramKey::Submit,
        Key::Named(NamedKey::ArrowLeft) => DiagramKey::Pan([-40., 0.]),
        Key::Named(NamedKey::ArrowRight) => DiagramKey::Pan([40., 0.]),
        Key::Named(NamedKey::ArrowUp) => DiagramKey::Pan([0., -40.]),
        Key::Named(NamedKey::ArrowDown) => DiagramKey::Pan([0., 40.]),
        Key::Character(key) => match key.as_str() {
            "+" | "=" => DiagramKey::ZoomIn,
            "-" => DiagramKey::ZoomOut,
            "0" => DiagramKey::Actual,
            "f" | "F" => DiagramKey::Fit,
            _ => DiagramKey::Character,
        },
        _ => DiagramKey::Ignore,
    }
}

/// Typed rich-face intents share this adapter's single key interpretation boundary.
pub enum RichKey {
    Global,
    Paste,
    Pane(crate::rich_pane::Input),
    Consumed,
}
pub fn rich_key(input: &Input<'_>) -> RichKey {
    use crate::rich_pane::Input as P;
    use bbt_ui::text_edit::{Command as E, Motion};
    let command = input
        .modifiers
        .state
        .contains(winit::keyboard::ModifiersState::SUPER);
    if command && matches!(shortcut_key(input), Some('q' | 'w' | 't' | 'n' | '1'..='9')) {
        return RichKey::Global;
    }
    if !input.state.is_pressed() {
        return RichKey::Consumed;
    }
    if command && shortcut_key(input) == Some('v') {
        return RichKey::Paste;
    }
    let action = match &input.logical_key {
        Key::Named(NamedKey::Tab)
            if !input.modifiers.state.intersects(
                ModifiersState::SUPER | ModifiersState::CONTROL | ModifiersState::ALT,
            ) =>
        {
            Some(P::Tab)
        }
        Key::Named(NamedKey::Enter)
            if input
                .modifiers
                .state
                .contains(winit::keyboard::ModifiersState::SHIFT) =>
        {
            Some(P::Edit(E::Insert("\n".into())))
        }
        Key::Named(NamedKey::Enter) if input.modifiers.state == ModifiersState::CONTROL => {
            (!input.repeat).then_some(P::Queue)
        }
        Key::Named(NamedKey::Enter) => Some(P::Enter),
        Key::Named(NamedKey::Escape) => Some(P::Cancel),
        Key::Named(NamedKey::Backspace) => Some(P::Edit(E::Delete { backwards: true })),
        Key::Named(NamedKey::Delete) => Some(P::Edit(E::Delete { backwards: false })),
        Key::Named(
            k @ (NamedKey::ArrowLeft
            | NamedKey::ArrowRight
            | NamedKey::ArrowUp
            | NamedKey::ArrowDown
            | NamedKey::Home
            | NamedKey::End),
        ) => Some(P::Edit(E::Move {
            motion: match k {
                NamedKey::ArrowLeft => Motion::Left,
                NamedKey::ArrowRight => Motion::Right,
                NamedKey::ArrowUp => Motion::Up,
                NamedKey::ArrowDown => Motion::Down,
                NamedKey::Home => Motion::LineStart,
                _ => Motion::LineEnd,
            },
            extend: input
                .modifiers
                .state
                .contains(winit::keyboard::ModifiersState::SHIFT),
        })),
        _ if command => match shortcut_key(input) {
            Some('a') => Some(P::Edit(E::SelectAll)),
            Some('z') => Some(P::Edit(E::Undo)),
            _ => None,
        },
        _ => input.text.map(|text| P::Edit(E::Insert(text.into()))),
    };
    action.map_or(RichKey::Consumed, RichKey::Pane)
}

#[cfg(test)]
pub(crate) fn assert_adapter() {
    source_guard();
    let mut term = bbt_core::Term::new(10, 2, 0);
    let mut input = Input {
        logical_key: Key::Named(NamedKey::Escape),
        unmodified_key: Key::Named(NamedKey::Escape),
        physical_key: PhysicalKey::Code(KeyCode::Escape),
        text: None,
        text_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        modifiers: Modifiers::default(),
    };
    for flags in 0..32 {
        term.advance(format!("\x1b[>{flags}u").as_bytes());
        let screen = bbt_proto::Screen::from_term(&term, String::new(), None, None);
        let esc = if flags & (1 | 8) != 0 {
            b"\x1b[27u".as_slice()
        } else {
            b"\x1b".as_slice()
        };
        assert_eq!(encode(&input, screen.modes), Some(esc.to_vec()));
        term.advance(b"\x1b[<u");
    }
    input.logical_key = Key::Character("?".into());
    input.unmodified_key = Key::Character("/".into());
    input.physical_key = PhysicalKey::Code(KeyCode::Slash);
    input.modifiers.state = ModifiersState::CONTROL | ModifiersState::SHIFT;
    input.text = Some("?");
    input.text_all_modifiers = Some("\x7f");
    assert_eq!(encode(&input, 0), Some(vec![127]));
    input.logical_key = Key::Character("Ф".into());
    input.unmodified_key = Key::Character("ф".into());
    input.physical_key = PhysicalKey::Code(KeyCode::KeyA);
    input.modifiers.state = ModifiersState::SHIFT;
    input.text = Some("Ф");
    input.text_all_modifiers = Some("Ф");
    assert_eq!(
        encode(&input, 31 << 18),
        Some(b"\x1b[1092:1060:97;2;1060u".to_vec())
    );
    input.repeat = true;
    assert_eq!(
        encode(&input, 31 << 18),
        Some(b"\x1b[1092:1060:97;2:2;1060u".to_vec())
    );
    input.repeat = false;
    input.state = ElementState::Released;
    assert_eq!(
        encode(&input, 31 << 18),
        Some(b"\x1b[1092:1060:97;2:3u".to_vec())
    );
    input.state = ElementState::Pressed;
    input.logical_key = Key::Named(NamedKey::Enter);
    input.unmodified_key = input.logical_key.clone();
    input.physical_key = PhysicalKey::Code(KeyCode::NumpadEnter);
    input.location = KeyLocation::Numpad;
    input.modifiers.state = ModifiersState::empty();
    assert_eq!(encode(&input, 1 << 18), Some(b"\x1b[57414u".to_vec()));
    input.logical_key = Key::Character("t".into());
    input.physical_key = PhysicalKey::Code(KeyCode::KeyT);
    input.modifiers.state = ModifiersState::SUPER;
    for event in [ElementState::Pressed, ElementState::Released] {
        input.state = event;
        assert_eq!(encode(&input, 31 << 18), None);
    }
    let physical = PhysicalKey::Code(KeyCode::KeyT);
    let mut state = State::default();
    state.consumed(physical, ElementState::Pressed);
    assert!(state.suppressed(physical, ElementState::Pressed, true));
    assert!(state.suppressed(physical, ElementState::Released, false));
    assert!(!state.suppressed(physical, ElementState::Pressed, false));
    let left = PhysicalKey::Code(KeyCode::ShiftLeft);
    let right = PhysicalKey::Code(KeyCode::ShiftRight);
    state.event_modifiers(left, ElementState::Pressed, ModifiersState::empty());
    state.event_modifiers(right, ElementState::Pressed, ModifiersState::SHIFT);
    assert!(
        state
            .event_modifiers(left, ElementState::Released, ModifiersState::SHIFT)
            .shift_key()
    );
    assert!(
        !state
            .event_modifiers(right, ElementState::Released, ModifiersState::SHIFT)
            .shift_key()
    );
    let caps = macos_locks((1 << 16) | (1 << 21));
    assert!(caps.caps && !caps.num);
    let keypad = macos_locks(1 << 21);
    assert!(!keypad.caps && !keypad.num);
}

#[cfg(test)]
#[test]
fn queued_attention_ctrl_enter_only() {
    use crate::rich_pane::Input as P;
    let mut input = Input {
        logical_key: Key::Named(NamedKey::Enter),
        unmodified_key: Key::Named(NamedKey::Enter),
        physical_key: PhysicalKey::Code(KeyCode::Enter),
        text: None,
        text_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        modifiers: Modifiers::default(),
    };
    assert!(matches!(rich_key(&input), RichKey::Pane(P::Enter)));
    input.modifiers.state = ModifiersState::SHIFT;
    assert!(
        matches!(rich_key(&input), RichKey::Pane(P::Edit(bbt_ui::text_edit::Command::Insert(s))) if s == "\n")
    );
    input.modifiers.state = ModifiersState::CONTROL;
    assert!(matches!(rich_key(&input), RichKey::Pane(P::Queue)));
    input.repeat = true;
    assert!(matches!(rich_key(&input), RichKey::Consumed));
    input.repeat = false;
    input.state = ElementState::Released;
    assert!(matches!(rich_key(&input), RichKey::Consumed));
}

#[cfg(test)]
#[test]
fn fullscreen_mermaid_modal_key_classifier_preserves_neutral_intents() {
    for (key, modifiers, expected) in [
        (
            Key::Named(NamedKey::Escape),
            ModifiersState::empty(),
            DiagramKey::Close,
        ),
        (
            Key::Named(NamedKey::Tab),
            ModifiersState::empty(),
            DiagramKey::Select { backwards: false },
        ),
        (
            Key::Named(NamedKey::Tab),
            ModifiersState::SHIFT,
            DiagramKey::Select { backwards: true },
        ),
        (
            Key::Named(NamedKey::Enter),
            ModifiersState::empty(),
            DiagramKey::Submit,
        ),
        (
            Key::Named(NamedKey::Space),
            ModifiersState::empty(),
            DiagramKey::Submit,
        ),
        (
            Key::Named(NamedKey::ArrowLeft),
            ModifiersState::empty(),
            DiagramKey::Pan([-40., 0.]),
        ),
        (
            Key::Named(NamedKey::ArrowRight),
            ModifiersState::empty(),
            DiagramKey::Pan([40., 0.]),
        ),
        (
            Key::Named(NamedKey::ArrowUp),
            ModifiersState::empty(),
            DiagramKey::Pan([0., -40.]),
        ),
        (
            Key::Named(NamedKey::ArrowDown),
            ModifiersState::empty(),
            DiagramKey::Pan([0., 40.]),
        ),
        (
            Key::Character("+".into()),
            ModifiersState::empty(),
            DiagramKey::ZoomIn,
        ),
        (
            Key::Character("=".into()),
            ModifiersState::empty(),
            DiagramKey::ZoomIn,
        ),
        (
            Key::Character("-".into()),
            ModifiersState::empty(),
            DiagramKey::ZoomOut,
        ),
        (
            Key::Character("0".into()),
            ModifiersState::empty(),
            DiagramKey::Actual,
        ),
        (
            Key::Character("f".into()),
            ModifiersState::empty(),
            DiagramKey::Fit,
        ),
        (
            Key::Character("F".into()),
            ModifiersState::SHIFT,
            DiagramKey::Fit,
        ),
        (
            Key::Character("w".into()),
            ModifiersState::SUPER,
            DiagramKey::Character,
        ),
        (
            Key::Character("q".into()),
            ModifiersState::SUPER,
            DiagramKey::Character,
        ),
        (
            Key::Named(NamedKey::F1),
            ModifiersState::empty(),
            DiagramKey::Ignore,
        ),
    ] {
        let input = Input {
            logical_key: key.clone(),
            unmodified_key: key,
            physical_key: PhysicalKey::Code(KeyCode::KeyA),
            text: None,
            text_all_modifiers: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers {
                state: modifiers,
                locks: Locks::default(),
            },
        };
        assert_eq!(diagram_key(&input), expected);
    }
}

#[test]
fn browser_pane_keys_are_decoded_by_the_adapter() {
    let input = |key: Key, text: Option<&'static str>, modifiers, repeat| Input {
        logical_key: key.clone(),
        unmodified_key: key,
        physical_key: PhysicalKey::Code(KeyCode::KeyS),
        text,
        text_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat,
        modifiers: Modifiers {
            state: modifiers,
            locks: Locks::default(),
        },
    };
    let none = ModifiersState::empty();
    let named = |key| browser_key(&input(Key::Named(key), None, none, false));
    assert_eq!(named(NamedKey::Enter).character, 0x0d);
    assert_eq!(named(NamedKey::ArrowLeft).character, 0xf702);
    assert_eq!(named(NamedKey::PageDown).unmodified, 0xf72d);
    assert_eq!(named(NamedKey::F1).character, 0);
    let a = browser_key(&input(Key::Character("a".into()), Some("a"), none, false));
    assert_eq!((a.character, a.unmodified), (0x61, 0x61));
    // Text longer than one UTF-16 unit is sent as text, never as a key character.
    let long = browser_key(&input(Key::Character("ab".into()), Some("ab"), none, false));
    assert_eq!(long.character, 0);
    // The physical key's scan code travels with it: S is 1 on macOS (A is 0).
    #[cfg(target_os = "macos")]
    assert_eq!(a.native, 1);

    let address = |key, repeat| address_key(&input(Key::Named(key), None, none, repeat));
    assert_eq!(address(NamedKey::Enter, false), AddressKey::Submit);
    assert_eq!(address(NamedKey::Enter, true), AddressKey::Edit);
    assert_eq!(address(NamedKey::Escape, false), AddressKey::Leave);
    assert_eq!(address(NamedKey::Tab, false), AddressKey::Leave);
    assert_eq!(address(NamedKey::ArrowLeft, false), AddressKey::Edit);

    let command = |c: &str, modifiers| {
        browser_shortcut(&input(Key::Character(c.into()), Some("x"), modifiers, false))
    };
    assert_eq!(command("c", none), None, "no Command, no shortcut");
    for (c, expected) in [
        ("w", BrowserShortcut::App),
        ("q", BrowserShortcut::App),
        ("t", BrowserShortcut::App),
        ("c", BrowserShortcut::Copy),
        ("v", BrowserShortcut::Paste),
        ("l", BrowserShortcut::Address),
        ("r", BrowserShortcut::Reload),
    ] {
        assert_eq!(command(c, ModifiersState::SUPER), Some(expected), "{c}");
    }
    assert_eq!(command("z", ModifiersState::SUPER), None);
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "offline invariant scans app sources; this function is test-only, never a UI callback"
)]
pub(crate) fn source_guard() {
    // KeyEvent/keysym interpretation is confined to the adapter and the
    // app's local shortcut router. Other modules receive opaque PTY bytes.
    fn scan(dir: &std::path::Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            if matches!(
                path.file_name().unwrap().to_str().unwrap(),
                "keyboard.rs" | "main.rs"
            ) {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            // browser_host.rs fills CEF's own `KeyEvent` from wire fields this adapter
            // already decoded; it reads no window key event.
            let cef_host = path.file_name().unwrap() == "browser_host.rs";
            for token in [
                "KeyEvent",
                "NamedKey",
                "PhysicalKey",
                "logical_key",
                "KeyboardInput",
                "shortcut_key(",
            ]
            .into_iter()
            .skip(usize::from(cef_host))
            {
                assert!(
                    !source.contains(token),
                    "second key interpretation: {}: {token}",
                    path.display()
                );
            }
        }
    }
    scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    let adapter = include_str!("keyboard.rs");
    let adapter = adapter.split("#[cfg(test)]").next().unwrap();
    assert_eq!(adapter.matches("protocol::encode(").count(), 1);
    for bypass in [
        "fn build_sequence",
        "struct SequenceBuilder",
        "fn legacy_control_or_text",
        "fn application_key",
        "as_bytes()",
        "into_bytes()",
        "\\x1b",
    ] {
        assert!(
            !adapter.contains(bypass),
            "app must only adapt keys: {bypass}"
        );
    }
    let source = include_str!("main.rs");
    assert_eq!(
        source.matches("WindowEvent::KeyboardInput {").count(),
        1,
        "second winit key path introduced"
    );
    let route = source
        .split_once("fn route_key(")
        .unwrap()
        .1
        .split_once("fn preedit_command(")
        .unwrap()
        .0;
    assert_eq!(route.matches("keyboard::encode(input, modes)").count(), 2);
    for bypass in [
        "\\x1b",
        "Vec::",
        "vec![",
        "to_vec()",
        "into_bytes()",
        "terminal_input(",
    ] {
        assert!(!route.contains(bypass), "key-to-bytes bypass: {bypass}");
    }
    let callback = source
        .split_once("WindowEvent::KeyboardInput { event, .. } =>")
        .unwrap()
        .1
        .split_once("WindowEvent::RedrawRequested =>")
        .unwrap()
        .0;
    assert!(callback.contains("self.keyboard.event("));
    assert!(callback.contains("self.key_input(&input)"));
    let input = source
        .split_once("fn key_input(")
        .unwrap()
        .1
        .split_once("fn apply_ui(")
        .unwrap()
        .0;
    let compact: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    for required in [
        "self.keyboard.consumed(",
        "route_input(",
        "screen.modes",
        "modes.is_some()",
        "self.queue(live::UiMsg::Input{",
    ] {
        assert!(
            compact.contains(required),
            "live key route lost: {required}"
        );
    }
    for bypass in [
        "\\x1b",
        "as_bytes()",
        "into_bytes()",
        "vec![",
        "extend_from_slice",
    ] {
        assert!(
            !input.contains(bypass),
            "key callback encodes outside keyboard.rs: {bypass}"
        );
    }
    let local = source
        .split_once("fn route_input(")
        .unwrap()
        .1
        .split_once("fn preedit_command(")
        .unwrap()
        .0;
    for required in [
        "state.suppressed(",
        "route_key(input, modes, query)",
        "RoutedKey::Terminal(_)",
        "state.consumed(",
    ] {
        assert!(
            local.contains(required),
            "local lifecycle route lost: {required}"
        );
    }
    let old = source.split_once("fn terminal_input(").unwrap().0;
    assert!(
        old.trim_end().ends_with("#[cfg(test)]"),
        "legacy encoder reintroduced in production"
    );
}
