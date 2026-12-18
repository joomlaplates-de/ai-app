//! Benutzer-Einstellungen. Gespeichert als `~/.config/ai-app/settings.json`.
//!
//! API-Keys stehen bewusst NICHT hier, sondern im Secret-Store
//! (System-Keyring bzw. geschützte Datei), adressiert über die Provider-ID.

use serde::{Deserialize, Serialize};

use crate::{ProjectId, SessionId};

/// Aktuelle Schema-Version der `settings.json`.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenRouter,
    OpenAiCompatible,
}

/// Ein API-Anbieter (ohne Schlüssel).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderConfig {
    /// Stabile ID, unter der auch der API-Key im Secret-Store liegt.
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub enabled: bool,
}

impl ProviderConfig {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                id: "openrouter".into(),
                name: "OpenRouter".into(),
                kind: ProviderKind::OpenRouter,
                base_url: "https://openrouter.ai/api/v1".into(),
                enabled: true,
            },
            Self {
                id: "openai".into(),
                name: "OpenAI-kompatibel".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.openai.com/v1".into(),
                enabled: false,
            },
        ]
    }

    /// Einfache Plausibilitätsprüfung der Basis-URL.
    pub fn base_url_is_valid(&self) -> bool {
        let url = self.base_url.trim();
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"));
        rest.is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub theme_id: String,
    pub fonts: FontSizes,
    pub providers: Vec<ProviderConfig>,
    /// Zuletzt geöffnetes Projekt / Session (für den Neustart).
    pub last_project: Option<ProjectId>,
    pub last_session: Option<SessionId>,
    /// Beispielprojekte wurden beim ersten Start angelegt.
    pub sample_data_created: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            theme_id: "dark".into(),
            fonts: FontSizes::default(),
            providers: ProviderConfig::defaults(),
            last_project: None,
            last_session: None,
            sample_data_created: false,
        }
    }
}

impl AppSettings {
    /// Bringt geladene Werte in einen gültigen Zustand.
    pub fn sanitized(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.fonts = self.fonts.clamped();
        if self.theme_id.trim().is_empty() {
            self.theme_id = "dark".into();
        }
        // Mitgelieferte Anbieter immer verfügbar halten.
        for default in ProviderConfig::defaults() {
            if !self.providers.iter().any(|p| p.id == default.id) {
                self.providers.push(default);
            }
        }
        self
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

    #[test]
    fn sanitize_restores_default_providers() {
        let s = AppSettings {
            providers: vec![],
            theme_id: " ".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(s.theme_id, "dark");
        assert!(s.providers.iter().any(|p| p.id == "openrouter"));
    }

    #[test]
    fn base_url_validation() {
        let mut p = ProviderConfig::defaults().remove(0);
        assert!(p.base_url_is_valid());
        p.base_url = "ftp://x".into();
        assert!(!p.base_url_is_valid());
        p.base_url = "https://".into();
        assert!(!p.base_url_is_valid());
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"theme_id":"nord"}"#).unwrap();
        assert_eq!(s.theme_id, "nord");
        assert_eq!(s.fonts, FontSizes::default());
    }
}
