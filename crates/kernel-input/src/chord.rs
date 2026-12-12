//! `const`-comparable input codes, modifier bitmasks, and [`KeyChord`] badges.
//!
//! Uses `#[repr(u16)]` [`Key`] and `#[repr(u8)]` [`MouseBtn`] so keymap
//! collision validation runs in stable Rust `edition = "2021"` `const fn`
//! without relying on non-`const` `PartialEq` on `bevy::input::keyboard::KeyCode`.

use bevy::input::{
    keyboard::KeyCode,
    mouse::MouseButton,
};

/// `const`-comparable keyboard key subset mapped 1:1 to Bevy's [`KeyCode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Key {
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
    Tab,
    Space,
    Escape,
    Enter,
    Backspace,
    Delete,
    BracketLeft,
    BracketRight,
    Minus,
    Equal,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

impl Key {
    /// Convert to Bevy's [`KeyCode`].
    pub const fn to_bevy(self) -> KeyCode {
        match self {
            Self::KeyA => KeyCode::KeyA,
            Self::KeyB => KeyCode::KeyB,
            Self::KeyC => KeyCode::KeyC,
            Self::KeyD => KeyCode::KeyD,
            Self::KeyE => KeyCode::KeyE,
            Self::KeyF => KeyCode::KeyF,
            Self::KeyG => KeyCode::KeyG,
            Self::KeyH => KeyCode::KeyH,
            Self::KeyI => KeyCode::KeyI,
            Self::KeyJ => KeyCode::KeyJ,
            Self::KeyK => KeyCode::KeyK,
            Self::KeyL => KeyCode::KeyL,
            Self::KeyM => KeyCode::KeyM,
            Self::KeyN => KeyCode::KeyN,
            Self::KeyO => KeyCode::KeyO,
            Self::KeyP => KeyCode::KeyP,
            Self::KeyQ => KeyCode::KeyQ,
            Self::KeyR => KeyCode::KeyR,
            Self::KeyS => KeyCode::KeyS,
            Self::KeyT => KeyCode::KeyT,
            Self::KeyU => KeyCode::KeyU,
            Self::KeyV => KeyCode::KeyV,
            Self::KeyW => KeyCode::KeyW,
            Self::KeyX => KeyCode::KeyX,
            Self::KeyY => KeyCode::KeyY,
            Self::KeyZ => KeyCode::KeyZ,
            Self::Digit0 => KeyCode::Digit0,
            Self::Digit1 => KeyCode::Digit1,
            Self::Digit2 => KeyCode::Digit2,
            Self::Digit3 => KeyCode::Digit3,
            Self::Digit4 => KeyCode::Digit4,
            Self::Digit5 => KeyCode::Digit5,
            Self::Digit6 => KeyCode::Digit6,
            Self::Digit7 => KeyCode::Digit7,
            Self::Digit8 => KeyCode::Digit8,
            Self::Digit9 => KeyCode::Digit9,
            Self::Tab => KeyCode::Tab,
            Self::Space => KeyCode::Space,
            Self::Escape => KeyCode::Escape,
            Self::Enter => KeyCode::Enter,
            Self::Backspace => KeyCode::Backspace,
            Self::Delete => KeyCode::Delete,
            Self::BracketLeft => KeyCode::BracketLeft,
            Self::BracketRight => KeyCode::BracketRight,
            Self::Minus => KeyCode::Minus,
            Self::Equal => KeyCode::Equal,
            Self::ArrowUp => KeyCode::ArrowUp,
            Self::ArrowDown => KeyCode::ArrowDown,
            Self::ArrowLeft => KeyCode::ArrowLeft,
            Self::ArrowRight => KeyCode::ArrowRight,
            Self::ShiftLeft => KeyCode::ShiftLeft,
            Self::ShiftRight => KeyCode::ShiftRight,
            Self::ControlLeft => KeyCode::ControlLeft,
            Self::ControlRight => KeyCode::ControlRight,
            Self::AltLeft => KeyCode::AltLeft,
            Self::AltRight => KeyCode::AltRight,
            Self::F1 => KeyCode::F1,
            Self::F2 => KeyCode::F2,
            Self::F3 => KeyCode::F3,
            Self::F4 => KeyCode::F4,
            Self::F5 => KeyCode::F5,
            Self::F6 => KeyCode::F6,
            Self::F7 => KeyCode::F7,
            Self::F8 => KeyCode::F8,
            Self::F9 => KeyCode::F9,
            Self::F10 => KeyCode::F10,
            Self::F11 => KeyCode::F11,
            Self::F12 => KeyCode::F12,
        }
    }

    /// Short human-readable key label for UI shortcut badges.
    pub const fn label(self) -> &'static str {
        match self {
            Self::KeyA => "A",
            Self::KeyB => "B",
            Self::KeyC => "C",
            Self::KeyD => "D",
            Self::KeyE => "E",
            Self::KeyF => "F",
            Self::KeyG => "G",
            Self::KeyH => "H",
            Self::KeyI => "I",
            Self::KeyJ => "J",
            Self::KeyK => "K",
            Self::KeyL => "L",
            Self::KeyM => "M",
            Self::KeyN => "N",
            Self::KeyO => "O",
            Self::KeyP => "P",
            Self::KeyQ => "Q",
            Self::KeyR => "R",
            Self::KeyS => "S",
            Self::KeyT => "T",
            Self::KeyU => "U",
            Self::KeyV => "V",
            Self::KeyW => "W",
            Self::KeyX => "X",
            Self::KeyY => "Y",
            Self::KeyZ => "Z",
            Self::Digit0 => "0",
            Self::Digit1 => "1",
            Self::Digit2 => "2",
            Self::Digit3 => "3",
            Self::Digit4 => "4",
            Self::Digit5 => "5",
            Self::Digit6 => "6",
            Self::Digit7 => "7",
            Self::Digit8 => "8",
            Self::Digit9 => "9",
            Self::Tab => "Tab",
            Self::Space => "Space",
            Self::Escape => "Esc",
            Self::Enter => "Enter",
            Self::Backspace => "Bksp",
            Self::Delete => "Del",
            Self::BracketLeft => "[",
            Self::BracketRight => "]",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::ArrowUp => "Up",
            Self::ArrowDown => "Down",
            Self::ArrowLeft => "Left",
            Self::ArrowRight => "Right",
            Self::ShiftLeft | Self::ShiftRight => "Shift",
            Self::ControlLeft | Self::ControlRight => "Ctrl",
            Self::AltLeft | Self::AltRight => "Alt",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
        }
    }
}

impl From<Key> for KeyCode {
    fn from(value: Key) -> Self {
        value.to_bevy()
    }
}

/// `const`-comparable mouse button mapped 1:1 to Bevy's [`MouseButton`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MouseBtn {
    Left,
    Right,
    Middle,
}

impl MouseBtn {
    pub const fn to_bevy(self) -> MouseButton {
        match self {
            Self::Left => MouseButton::Left,
            Self::Right => MouseButton::Right,
            Self::Middle => MouseButton::Middle,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "LMB",
            Self::Right => "RMB",
            Self::Middle => "MMB",
        }
    }
}

impl From<MouseBtn> for MouseButton {
    fn from(value: MouseBtn) -> Self {
        value.to_bevy()
    }
}

/// Unified physical input trigger (`Key`, `MouseBtn`, or `ScrollUp`/`ScrollDown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputCode {
    Key(Key),
    Mouse(MouseBtn),
    ScrollUp,
    ScrollDown,
}

impl InputCode {
    /// `const`-compatible equality check used by [`crate::KeymapProfile::validate`].
    pub const fn const_eq(
        self,
        other: Self,
    ) -> bool {
        match (self, other) {
            (Self::Key(a), Self::Key(b)) => (a as u16) == (b as u16),
            (Self::Mouse(a), Self::Mouse(b)) => (a as u8) == (b as u8),
            (Self::ScrollUp, Self::ScrollUp) => true,
            (Self::ScrollDown, Self::ScrollDown) => true,
            _ => false,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Key(k) => k.label(),
            Self::Mouse(m) => m.label(),
            Self::ScrollUp => "ScrollUp",
            Self::ScrollDown => "ScrollDown",
        }
    }
}

/// Bitmask of active keyboard modifiers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(pub u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1 << 0);
    pub const SHIFT: Self = Self(1 << 1);
    pub const ALT: Self = Self(1 << 2);
    pub const META: Self = Self(1 << 3);

    pub const fn union(
        self,
        other: Self,
    ) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(
        self,
        other: Self,
    ) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// Controls how [`KeyChord::mods`] matches live keyboard modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModifierMatch {
    /// Exact bitmask match (e.g. `Ctrl+Z`, `Tab`). Consumes `InputCode` for the
    /// frame so `Ctrl+S` never also fires bare `S`.
    Exact,
    /// Matches with `mods` OR `mods | SHIFT` (e.g. `WASD` movement while holding
    /// `Shift` to sprint). Still rejects `Ctrl+W` / `Alt+W`.
    AllowShift,
}

/// A physical input + modifier specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub input: InputCode,
    pub mods: Modifiers,
    pub match_mode: ModifierMatch,
}

impl KeyChord {
    pub const fn key(key: Key) -> Self {
        Self {
            input: InputCode::Key(key),
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::Exact,
        }
    }

    pub const fn key_allow_shift(key: Key) -> Self {
        Self {
            input: InputCode::Key(key),
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::AllowShift,
        }
    }

    pub const fn ctrl(key: Key) -> Self {
        Self {
            input: InputCode::Key(key),
            mods: Modifiers::CTRL,
            match_mode: ModifierMatch::Exact,
        }
    }

    pub const fn shift(key: Key) -> Self {
        Self {
            input: InputCode::Key(key),
            mods: Modifiers::SHIFT,
            match_mode: ModifierMatch::Exact,
        }
    }

    pub const fn mouse(btn: MouseBtn) -> Self {
        Self {
            input: InputCode::Mouse(btn),
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::Exact,
        }
    }

    pub const fn mouse_allow_shift(btn: MouseBtn) -> Self {
        Self {
            input: InputCode::Mouse(btn),
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::AllowShift,
        }
    }

    pub const fn scroll_up() -> Self {
        Self {
            input: InputCode::ScrollUp,
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::Exact,
        }
    }

    pub const fn scroll_down() -> Self {
        Self {
            input: InputCode::ScrollDown,
            mods: Modifiers::NONE,
            match_mode: ModifierMatch::Exact,
        }
    }

    /// Returns `true` if `live_mods` satisfies this chord's modifier requirement.
    pub const fn matches_modifiers(
        self,
        live_mods: Modifiers,
    ) -> bool {
        match self.match_mode {
            ModifierMatch::Exact => live_mods.0 == self.mods.0,
            ModifierMatch::AllowShift => {
                live_mods.0 == self.mods.0
                    || live_mods.0 == (self.mods.0 | Modifiers::SHIFT.0)
            },
        }
    }

    /// Returns `true` if two chords can both match the same physical input &
    /// modifier combination.
    pub const fn collides_with(
        self,
        other: Self,
    ) -> bool {
        if !self.input.const_eq(other.input) {
            return false;
        }
        let s = Modifiers::SHIFT.0;
        match (self.match_mode, other.match_mode) {
            (ModifierMatch::Exact, ModifierMatch::Exact) => {
                self.mods.0 == other.mods.0
            },
            (ModifierMatch::AllowShift, ModifierMatch::Exact) => {
                other.mods.0 == self.mods.0 || other.mods.0 == (self.mods.0 | s)
            },
            (ModifierMatch::Exact, ModifierMatch::AllowShift) => {
                self.mods.0 == other.mods.0 || self.mods.0 == (other.mods.0 | s)
            },
            (ModifierMatch::AllowShift, ModifierMatch::AllowShift) => {
                (self.mods.0 & !s) == (other.mods.0 & !s)
            },
        }
    }

    /// Format a human-readable shortcut badge (e.g. `"Ctrl+K"`, `"Tab"`, `"RMB"`).
    pub fn format_badge(self) -> String {
        let mut parts: Vec<&'static str> = Vec::with_capacity(4);
        if self.mods.contains(Modifiers::CTRL) {
            parts.push("Ctrl");
        }
        if self.mods.contains(Modifiers::ALT) {
            parts.push("Alt");
        }
        if self.mods.contains(Modifiers::META) {
            parts.push("Meta");
        }
        if self.mods.contains(Modifiers::SHIFT) {
            parts.push("Shift");
        }
        parts.push(self.input.label());
        parts.join("+")
    }
}
