//! Benutzer-Einstellungen (Persistenz folgt in Meilenstein 2).

use serde::{Deserialize, Serialize};

/// Unabhängig einstellbare Schriftgrößen in Punkt (egui-Punkte).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSizes {
    pub ui_font_size: f32,
    pub chat_font_size: f32,
    pub code_font_size: f32,
    pub terminal_font_size: f32,
}

impl FontSizes {
    pub const MIN: f32 = 9.0;
    pub const MAX: f32 = 32.0;

    /// Begrenzt alle Werte auf den erlaubten Bereich (z. B. nach dem Laden).
    pub fn clamped(self) -> Self {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(Self::MIN, Self::MAX)
            } else {
                Self::MIN
            }
        };
        Self {
            ui_font_size: c(self.ui_font_size),
            chat_font_size: c(self.chat_font_size),
            code_font_size: c(self.code_font_size),
            terminal_font_size: c(self.terminal_font_size),
        }
    }
}

impl Default for FontSizes {
    fn default() -> Self {
        Self {
            ui_font_size: 14.0,
            chat_font_size: 15.0,
            code_font_size: 13.0,
            terminal_font_size: 13.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme_id: String,
    pub fonts: FontSizes,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme_id: "dark".into(),
            fonts: FontSizes::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_font_sizes() {
        let f = FontSizes {
            ui_font_size: 2.0,
            chat_font_size: 100.0,
            code_font_size: f32::NAN,
            terminal_font_size: 12.0,
        }
        .clamped();
        assert_eq!(f.ui_font_size, FontSizes::MIN);
        assert_eq!(f.chat_font_size, FontSizes::MAX);
        assert_eq!(f.code_font_size, FontSizes::MIN);
        assert_eq!(f.terminal_font_size, 12.0);
    }
}
