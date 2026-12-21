//! What keys do: [`KeybindMap`] maps [`Key`]s to [`Action`]s. Key names (`"q"`,
//! `"bracketleft"`) are the platform's, resolved to codes before they get here.

#[cfg(test)]
mod tests;

use std::collections::HashMap;

/// A key, by the code the platform reports for it (on Wayland, its XKB keysym).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(pub u32);

/// Actions that can be triggered by a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Close the viewer.
    Quit,
    /// Turn the image a quarter counter-clockwise.
    RotateLeft,
    /// Turn the image a quarter clockwise.
    RotateRight,
    /// Delete the image on screen from disk and show the next one.
    DeleteFile,
}

/// Maps [`Key`]s to [`Action`]s for O(1) lookup in the event loop.
#[derive(Debug, Clone)]
pub struct KeybindMap {
    inner: HashMap<Key, Action>,
}

impl KeybindMap {
    /// The map of each action's key.
    pub fn new(quit: Key, rotate_left: Key, rotate_right: Key, delete: Key) -> Self {
        let mut inner = HashMap::with_capacity(4);
        inner.insert(quit, Action::Quit);
        inner.insert(rotate_left, Action::RotateLeft);
        inner.insert(rotate_right, Action::RotateRight);
        inner.insert(delete, Action::DeleteFile);
        KeybindMap { inner }
    }

    /// The [`Action`] bound to `key`, if any.
    pub fn lookup(&self, key: Key) -> Option<Action> {
        self.inner.get(&key).copied()
    }
}
