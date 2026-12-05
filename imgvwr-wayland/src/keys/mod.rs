//! Key names, as the config file gives them: `"q"`, `"bracketleft"`, `"Delete"`, or the
//! character on the key (`"["`, `"="`), resolved to the XKB keysym that input events carry.

use xkbcommon::xkb::{self, KEYSYM_NO_FLAGS, Keysym};

#[cfg(test)]
mod tests;

/// A key name xkbcommon does not know.
#[derive(Debug)]
pub struct KeyNameError(String);

impl std::fmt::Display for KeyNameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown key name: {:?}", self.0)
    }
}

impl std::error::Error for KeyNameError {}

/// The keysym of the key named `name` (an XKB keysym name, or a single character), as
/// [`crate::InputEvent::Key`] reports it.
///
/// # Errors
///
/// [`KeyNameError`] when xkbcommon does not know the name.
pub fn keysym_from_str(name: &str) -> Result<u32, KeyNameError> {
    let mut sym = xkb::keysym_from_name(name, KEYSYM_NO_FLAGS);
    if sym == Keysym::NoSymbol {
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            sym = xkb::utf32_to_keysym(c.into());
        }
    }
    if sym == Keysym::NoSymbol {
        Err(KeyNameError(name.to_owned()))
    } else {
        Ok(sym.raw())
    }
}
