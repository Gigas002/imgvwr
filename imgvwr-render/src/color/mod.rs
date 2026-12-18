//! RGBA8 color representation and hex / `"transparent"` parser.

#[cfg(test)]
mod tests;

use std::fmt;
use std::str::FromStr;

/// Straight-alpha RGBA8 color (used for window backgrounds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel (`0` = transparent, `255` = opaque).
    pub a: u8,
}

impl Color {
    /// Opaque black (`#000000`).
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };

    /// Fully transparent (`#00000000`).
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// Construct a color from RGBA8 components.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Whether the color is fully opaque (`a == 255`).
    pub const fn is_opaque(self) -> bool {
        self.a == 255
    }

    /// Premultiplied little-endian ARGB8888 pixel `[B, G, R, A]` as required
    /// by Wayland `wl_shm::Format::Argb8888`.
    pub const fn to_premul_bgra8(self) -> [u8; 4] {
        let a = self.a as u16;
        let r = ((self.r as u16 * a + 127) / 255) as u8;
        let g = ((self.g as u16 * a + 127) / 255) as u8;
        let b = ((self.b as u16 * a + 127) / 255) as u8;
        [b, g, r, self.a]
    }

    /// Format as `#RRGGBB` when opaque, `"transparent"` when fully
    /// transparent black, else `#RRGGBBAA`.
    pub fn to_hex_string(self) -> String {
        if self == Self::TRANSPARENT {
            "transparent".to_owned()
        } else if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

/// Error returned when parsing a [`Color`] string fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorParseError {
    input: String,
}

impl fmt::Display for ColorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid color `{}` (expected `#RRGGBB`, `#RRGGBBAA`, or `transparent`)",
            self.input
        )
    }
}

impl std::error::Error for ColorParseError {}

impl FromStr for Color {
    type Err = ColorParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("transparent") {
            return Ok(Self::TRANSPARENT);
        }
        let hex = trimmed.strip_prefix('#').ok_or_else(|| ColorParseError {
            input: s.to_owned(),
        })?;
        let byte = |range: std::ops::Range<usize>| {
            u8::from_str_radix(&hex[range], 16).map_err(|_| ColorParseError {
                input: s.to_owned(),
            })
        };
        match hex.len() {
            6 => Ok(Self::rgba(byte(0..2)?, byte(2..4)?, byte(4..6)?, 255)),
            8 => Ok(Self::rgba(
                byte(0..2)?,
                byte(2..4)?,
                byte(4..6)?,
                byte(6..8)?,
            )),
            _ => Err(ColorParseError {
                input: s.to_owned(),
            }),
        }
    }
}
