pub use keyboard_types::{Code as KeyCode, NamedKey};
use smol_str::SmolStr;

use super::ElementState;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Named(NamedKey),
    Character(SmolStr),
    Dead(Option<char>),
    Unidentified,
}

impl PartialEq<NamedKey> for Key {
    fn eq(&self, other: &NamedKey) -> bool {
        matches!(self, Key::Named(named) if named == other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// The key as the keyboard layout names it.
    pub logical_key: Key,
    /// Where the key sits on the keyboard, whatever the layout.
    pub code: Option<KeyCode>,
    /// The platform's own number for the key.
    pub scancode: Option<u32>,
    pub text: Option<SmolStr>,
    pub state: ElementState,
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModifiersState {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl ModifiersState {
    pub fn shift_key(self) -> bool {
        self.shift
    }

    pub fn control_key(self) -> bool {
        self.control
    }

    pub fn alt_key(self) -> bool {
        self.alt
    }

    pub fn meta_key(self) -> bool {
        self.meta
    }
}
