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

/// Gewähltes Modell: Anbieter-ID plus Modell-ID des Anbieters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub provider_id: String,
    pub model_id: String,
}

impl ModelRef {
    /// Anzeige- und Speicherform `anbieter/modell`.
    pub fn label(&self) -> String {
        format!("{}/{}", self.provider_id, self.model_id)
    }
}

/// Verhalten des Agenten.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Rein lesende Befehle (z. B. `ls`, `git status`) ohne Rückfrage ausführen.
    pub auto_run_read_only_commands: bool,
    /// Zeitlimit für Shell-Befehle in Sekunden.
    pub command_timeout_secs: u64,
    /// Höchstzahl an Modell-Anfragen pro Nutzer-Nachricht.
    pub max_steps: u32,
    /// Zusätzliche Anweisungen, die an den System-Prompt angehängt werden.
    pub extra_instructions: String,
}

impl AgentSettings {
    pub const TIMEOUT_RANGE: std::ops::RangeInclusive<u64> = 5..=3600;
    pub const STEPS_RANGE: std::ops::RangeInclusive<u32> = 1..=100;

    pub fn sanitized(mut self) -> Self {
        self.command_timeout_secs = self
            .command_timeout_secs
            .clamp(*Self::TIMEOUT_RANGE.start(), *Self::TIMEOUT_RANGE.end());
        self.max_steps = self
            .max_steps
            .clamp(*Self::STEPS_RANGE.start(), *Self::STEPS_RANGE.end());
        self
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            auto_run_read_only_commands: false,
            command_timeout_secs: 120,
            max_steps: 25,
            extra_instructions: String::new(),
        }
    }
}

/// Speech-to-Text-Engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SttEngine {
    /// OpenAI-kompatibler Endpunkt eines eingetragenen API-Anbieters.
    #[default]
    Cloud,
    WhisperCpp,
    FasterWhisper,
    /// Eigener Befehl, z. B. Blitztext.
    Command,
}

impl SttEngine {
    pub const ALL: [SttEngine; 4] = [
        SttEngine::Cloud,
        SttEngine::WhisperCpp,
        SttEngine::FasterWhisper,
        SttEngine::Command,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SttEngine::Cloud => "Cloud (OpenAI-kompatibel)",
            SttEngine::WhisperCpp => "whisper.cpp (lokal)",
            SttEngine::FasterWhisper => "faster-whisper (lokal)",
            SttEngine::Command => "Eigener Befehl, z. B. Blitztext (lokal)",
        }
    }

    pub fn is_local(self) -> bool {
        self != SttEngine::Cloud
    }
}

/// Einstellungen für Speech-to-Text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    pub engine: SttEngine,
    /// ISO-Sprachcode (`de`, `en` …) oder `auto`.
    pub language: String,
    /// API-Anbieter (ID), dessen Basis-URL und Key für die Cloud genutzt werden.
    pub cloud_provider_id: String,
    pub cloud_model: String,
    pub whisper_cpp_binary: String,
    pub whisper_cpp_model: String,
    pub faster_whisper_python: String,
    pub faster_whisper_model: String,
    /// Befehl mit Platzhaltern `{file}` und `{lang}`.
    pub command_template: String,
    /// Ist die lokale Engine nicht nutzbar, auf die Cloud ausweichen
    /// (aus: Audio verlässt den Rechner nie ungefragt).
    pub fallback_to_cloud: bool,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            engine: SttEngine::Cloud,
            language: "de".into(),
            cloud_provider_id: "openai".into(),
            cloud_model: "whisper-1".into(),
            whisper_cpp_binary: "whisper-cli".into(),
            whisper_cpp_model: String::new(),
            faster_whisper_python: "python3".into(),
            faster_whisper_model: "small".into(),
            command_template: String::new(),
            fallback_to_cloud: false,
        }
    }
}

/// Browser-Use (CDP).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    /// Programm oder Pfad; leer = automatisch suchen (google-chrome, chromium …).
    pub executable: String,
    /// Ohne sichtbares Fenster (nur Vorschau in der App).
    pub headless: bool,
    /// Browser-Werkzeuge für den Agenten anbieten.
    pub agent_tools: bool,
    /// Seiten ohne Rückfrage öffnen (sonst muss jede neue Adresse freigegeben werden).
    pub auto_navigate: bool,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            executable: String::new(),
            headless: true,
            agent_tools: true,
            auto_navigate: false,
        }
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
    /// Im Composer gewähltes Modell.
    pub model: Option<ModelRef>,
    /// Favorisierte Modelle in eigener Reihenfolge (oben in der Modellauswahl).
    pub favorite_models: Vec<ModelRef>,
    pub agent: AgentSettings,
    pub speech: SpeechSettings,
    pub browser: BrowserSettings,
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
            model: None,
            favorite_models: Vec::new(),
            agent: AgentSettings::default(),
            speech: SpeechSettings::default(),
            browser: BrowserSettings::default(),
        }
    }
}

impl AppSettings {
    /// Bringt geladene Werte in einen gültigen Zustand.
    pub fn sanitized(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.fonts = self.fonts.clamped();
        self.agent = self.agent.sanitized();
        if self.speech.language.trim().is_empty() {
            self.speech.language = "auto".into();
        }
        if self.theme_id.trim().is_empty() {
            self.theme_id = "dark".into();
        }
        // Leere Einträge und Doppelte entfernen (Reihenfolge bleibt).
        let mut seen = Vec::new();
        self.favorite_models.retain(|m| {
            let ok = !m.provider_id.trim().is_empty()
                && !m.model_id.trim().is_empty()
                && !seen.contains(m);
            if ok {
                seen.push(m.clone());
            }
            ok
        });
        // Mitgelieferte Anbieter immer verfügbar halten.
        for default in ProviderConfig::defaults() {
            if !self.providers.iter().any(|p| p.id == default.id) {
                self.providers.push(default);
            }
        }
        self
    }

    pub fn is_favorite(&self, model: &ModelRef) -> bool {
        self.favorite_models.contains(model)
    }

    /// Fügt ein Modell zu den Favoriten hinzu oder entfernt es; liefert den neuen Zustand.
    pub fn toggle_favorite(&mut self, model: &ModelRef) -> bool {
        if let Some(pos) = self.favorite_models.iter().position(|m| m == model) {
            self.favorite_models.remove(pos);
            false
        } else {
            self.favorite_models.push(model.clone());
            true
        }
    }

    /// Verschiebt einen Favoriten um `delta` Plätze (begrenzt auf die Liste).
    pub fn move_favorite(&mut self, index: usize, delta: isize) {
        let len = self.favorite_models.len();
        if index >= len {
            return;
        }
        let target = (index as isize + delta).clamp(0, len as isize - 1) as usize;
        let item = self.favorite_models.remove(index);
        self.favorite_models.insert(target, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_favorite_models() {
        let m = |p: &str, id: &str| ModelRef {
            provider_id: p.into(),
            model_id: id.into(),
        };
        let mut s = AppSettings::default();
        assert!(s.toggle_favorite(&m("openrouter", "a")));
        assert!(s.toggle_favorite(&m("openrouter", "b")));
        assert!(s.toggle_favorite(&m("openai", "c")));
        assert!(s.is_favorite(&m("openrouter", "b")));
        s.move_favorite(2, -5);
        assert_eq!(s.favorite_models[0], m("openai", "c"));
        s.move_favorite(0, 1);
        assert_eq!(s.favorite_models[1], m("openai", "c"));
        s.move_favorite(9, 1); // ignoriert
        assert!(!s.toggle_favorite(&m("openrouter", "a")));
        assert_eq!(s.favorite_models.len(), 2);

        s.favorite_models.push(m("openai", "c"));
        s.favorite_models.push(m("", "x"));
        let s = s.sanitized();
        assert_eq!(
            s.favorite_models,
            vec![m("openai", "c"), m("openrouter", "b")]
        );

        // Ältere settings.json ohne Feld
        let old: AppSettings = serde_json::from_str(r#"{"theme_id":"dark"}"#).unwrap();
        assert!(old.favorite_models.is_empty());
    }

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
    fn agent_settings_are_clamped() {
        let s = AppSettings {
            agent: AgentSettings {
                command_timeout_secs: 0,
                max_steps: 10_000,
                ..AgentSettings::default()
            },
            ..AppSettings::default()
        }
        .sanitized();
        assert_eq!(s.agent.command_timeout_secs, 5);
        assert_eq!(s.agent.max_steps, 100);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"theme_id":"nord"}"#).unwrap();
        assert_eq!(s.theme_id, "nord");
        assert_eq!(s.fonts, FontSizes::default());
    }
}
