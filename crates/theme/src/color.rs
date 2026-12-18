//! Farbwert im Format `#RRGGBB`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ThemeError;

/// Eine sRGB-Farbe, im JSON immer als `#RRGGBB` gespeichert.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct HexColor(pub [u8; 3]);

impl HexColor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b])
    }

    /// Strenges Parsen: genau `#` + 6 Hex-Ziffern.
    pub fn parse(s: &str) -> Result<Self, ThemeError> {
        let invalid = || ThemeError::InvalidColor(s.to_owned());
        let hex = s.strip_prefix('#').ok_or_else(invalid)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| invalid());
        Ok(Self([channel(0)?, channel(2)?, channel(4)?]))
    }

    pub fn to_hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

impl fmt::Display for HexColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for HexColor {
    type Err = ThemeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for HexColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for HexColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_colors() {
        assert_eq!(
            HexColor::parse("#88C0D0").unwrap(),
            HexColor::rgb(0x88, 0xC0, 0xD0)
        );
        assert_eq!(
            HexColor::parse("#00ff7f").unwrap(),
            HexColor::rgb(0, 255, 127)
        );
    }

    #[test]
    fn rejects_invalid_colors() {
        for bad in [
            "",
            "#",
            "88C0D0",
            "#88C0D",
            "#88C0D0FF",
            "#GG0000",
            "#12 456",
            "#ÄÖÜ123",
        ] {
            assert!(
                HexColor::parse(bad).is_err(),
                "sollte ungültig sein: {bad:?}"
            );
        }
    }

    #[test]
    fn formats_uppercase() {
        assert_eq!(HexColor::rgb(0xab, 0x01, 0xff).to_hex(), "#AB01FF");
    }
}
