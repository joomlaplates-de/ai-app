//! Theme-System von ai-app.
//!
//! Ein Theme ist eine JSON-Datei mit `schema_version`, `id`, `name`, `author`,
//! `mode`, `typography` und `colors`. Alle Farben sind Hex-Strings `#RRGGBB`.
//! Dieses Crate ist bewusst UI-unabhängig; die Umsetzung in egui-Farben
//! passiert im `ui`-Crate.

mod color;
mod presets;
mod store;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use color::HexColor;
pub use presets::{builtin_themes, is_builtin_id};
pub use store::{load_dir, load_file, save_file};

/// Aktuell unterstützte Schema-Version der Theme-Dateien.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("ungültiges JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ungültige Farbe {0:?} (erwartet #RRGGBB)")]
    InvalidColor(String),
    #[error("schema_version {found} wird nicht unterstützt (unterstützt: {supported})")]
    UnsupportedSchema { found: u64, supported: u32 },
    #[error("Feld `{field}` fehlt oder ist ungültig: {reason}")]
    InvalidField { field: &'static str, reason: String },
    #[error("Dateifehler bei {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    pub mode: ThemeMode,
    #[serde(default)]
    pub typography: Typography,
    pub colors: ThemeColors,
}

/// Schriftfamilien des Themes. `"default"` = in die App eingebaute Schrift.
/// (Schriftgrößen sind Benutzer-Einstellungen und liegen nicht im Theme.)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Typography {
    pub ui_font: String,
    pub code_font: String,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            ui_font: "default".into(),
            code_font: "default".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeColors {
    pub background: BackgroundColors,
    pub text: TextColors,
    pub border: BorderColors,
    pub accent: AccentColors,
    pub status: StatusColors,
    pub syntax: SyntaxColors,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundColors {
    /// Hintergrund des Chat-Bereichs.
    pub app: HexColor,
    /// Seitenleisten, Kopf-/Statusleiste, Fenster.
    pub panel: HexColor,
    /// Eingabefelder, Buttons.
    pub input: HexColor,
    /// Code-Blöcke und Terminal-Ausgaben.
    pub code: HexColor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextColors {
    pub primary: HexColor,
    pub secondary: HexColor,
    pub muted: HexColor,
    /// Text auf Akzentflächen (z. B. aktiver Button).
    pub on_accent: HexColor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BorderColors {
    pub default: HexColor,
    pub focus: HexColor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccentColors {
    pub primary: HexColor,
    pub hover: HexColor,
    pub selection: HexColor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusColors {
    pub success: HexColor,
    pub warning: HexColor,
    pub error: HexColor,
    pub info: HexColor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyntaxColors {
    pub keyword: HexColor,
    pub string: HexColor,
    pub comment: HexColor,
    pub function: HexColor,
    #[serde(rename = "type")]
    pub type_: HexColor,
    pub number: HexColor,
    pub diff_add: HexColor,
    pub diff_add_bg: HexColor,
    pub diff_remove: HexColor,
    pub diff_remove_bg: HexColor,
}

/// Eine editierbare Farbgruppe: (JSON-Schlüssel der Gruppe, Felder).
pub type ColorGroupMut<'a> = (&'static str, Vec<(&'static str, &'a mut HexColor)>);

impl ThemeColors {
    /// Alle Farben als veränderbare Liste – für den Farbeditor.
    /// Die Schlüssel entsprechen exakt den JSON-Feldnamen.
    pub fn groups_mut(&mut self) -> Vec<ColorGroupMut<'_>> {
        let Self {
            background: bg,
            text,
            border,
            accent,
            status,
            syntax: sx,
        } = self;
        vec![
            (
                "background",
                vec![
                    ("app", &mut bg.app),
                    ("panel", &mut bg.panel),
                    ("input", &mut bg.input),
                    ("code", &mut bg.code),
                ],
            ),
            (
                "text",
                vec![
                    ("primary", &mut text.primary),
                    ("secondary", &mut text.secondary),
                    ("muted", &mut text.muted),
                    ("on_accent", &mut text.on_accent),
                ],
            ),
            (
                "border",
                vec![
                    ("default", &mut border.default),
                    ("focus", &mut border.focus),
                ],
            ),
            (
                "accent",
                vec![
                    ("primary", &mut accent.primary),
                    ("hover", &mut accent.hover),
                    ("selection", &mut accent.selection),
                ],
            ),
            (
                "status",
                vec![
                    ("success", &mut status.success),
                    ("warning", &mut status.warning),
                    ("error", &mut status.error),
                    ("info", &mut status.info),
                ],
            ),
            (
                "syntax",
                vec![
                    ("keyword", &mut sx.keyword),
                    ("string", &mut sx.string),
                    ("comment", &mut sx.comment),
                    ("function", &mut sx.function),
                    ("type", &mut sx.type_),
                    ("number", &mut sx.number),
                    ("diff_add", &mut sx.diff_add),
                    ("diff_add_bg", &mut sx.diff_add_bg),
                    ("diff_remove", &mut sx.diff_remove),
                    ("diff_remove_bg", &mut sx.diff_remove_bg),
                ],
            ),
        ]
    }
}

impl Theme {
    /// Parst und validiert ein Theme aus JSON.
    ///
    /// Die `schema_version` wird zuerst geprüft, damit Dateien aus einer
    /// neueren App-Version eine verständliche Fehlermeldung erhalten.
    pub fn from_json(json: &str) -> Result<Self, ThemeError> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        let found = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| ThemeError::InvalidField {
                field: "schema_version",
                reason: "fehlt oder ist keine Zahl".into(),
            })?;
        if found != u64::from(SCHEMA_VERSION) {
            return Err(ThemeError::UnsupportedSchema {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        let theme: Theme = serde_json::from_value(value)?;
        theme.validate()?;
        Ok(theme)
    }

    pub fn to_json_pretty(&self) -> Result<String, ThemeError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Prüft die Felder, die serde allein nicht abdeckt.
    pub fn validate(&self) -> Result<(), ThemeError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ThemeError::UnsupportedSchema {
                found: u64::from(self.schema_version),
                supported: SCHEMA_VERSION,
            });
        }
        if !is_valid_id(&self.id) {
            return Err(ThemeError::InvalidField {
                field: "id",
                reason: "1–64 Zeichen, nur a–z, 0–9, '-' und '_'".into(),
            });
        }
        let name_len = self.name.trim().chars().count();
        if name_len == 0 || name_len > 80 {
            return Err(ThemeError::InvalidField {
                field: "name",
                reason: "darf nicht leer und höchstens 80 Zeichen lang sein".into(),
            });
        }
        if self.author.chars().count() > 80 {
            return Err(ThemeError::InvalidField {
                field: "author",
                reason: "höchstens 80 Zeichen".into(),
            });
        }
        Ok(())
    }
}

fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Erzeugt aus einem Anzeigenamen eine gültige Theme-ID
/// (z. B. `"Mein Nord (warm)"` → `"mein-nord-warm"`).
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars().flat_map(char::to_lowercase) {
        let mapped = match ch {
            'ä' => Some("ae"),
            'ö' => Some("oe"),
            'ü' => Some("ue"),
            'ß' => Some("ss"),
            _ => None,
        };
        if let Some(m) = mapped {
            out.push_str(m);
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed: String = out.trim_end_matches('-').chars().take(64).collect();
    let trimmed = trimmed.trim_end_matches('-').to_owned();
    if trimmed.is_empty() {
        "custom-theme".into()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Theme {
        builtin_themes()
            .into_iter()
            .next()
            .expect("mindestens ein Preset")
    }

    #[test]
    fn roundtrip_json() {
        let theme = sample();
        let json = theme.to_json_pretty().unwrap();
        assert_eq!(Theme::from_json(&json).unwrap(), theme);
    }

    #[test]
    fn rejects_unsupported_schema() {
        let mut value = serde_json::to_value(sample()).unwrap();
        value["schema_version"] = 99.into();
        let err = Theme::from_json(&value.to_string()).unwrap_err();
        assert!(matches!(
            err,
            ThemeError::UnsupportedSchema { found: 99, .. }
        ));
    }

    #[test]
    fn rejects_invalid_color_in_json() {
        let mut value = serde_json::to_value(sample()).unwrap();
        value["colors"]["accent"]["primary"] = "blue".into();
        assert!(Theme::from_json(&value.to_string()).is_err());
    }

    #[test]
    fn rejects_unknown_fields() {
        let mut value = serde_json::to_value(sample()).unwrap();
        value["colors"]["backgrund"] = serde_json::json!({});
        assert!(Theme::from_json(&value.to_string()).is_err());
    }

    #[test]
    fn rejects_missing_color() {
        let mut value = serde_json::to_value(sample()).unwrap();
        value["colors"]["syntax"]
            .as_object_mut()
            .unwrap()
            .remove("diff_add");
        assert!(Theme::from_json(&value.to_string()).is_err());
    }

    #[test]
    fn rejects_bad_id_and_name() {
        let mut t = sample();
        t.id = "Mit Leerzeichen".into();
        assert!(t.validate().is_err());
        let mut t = sample();
        t.name = "   ".into();
        assert!(t.validate().is_err());
    }

    #[test]
    fn slugify_produces_valid_ids() {
        assert_eq!(slugify("Mein Nord (warm)"), "mein-nord-warm");
        assert_eq!(slugify("Grün & Grau"), "gruen-grau");
        assert_eq!(slugify("!!!"), "custom-theme");
        assert!(is_valid_id(&slugify(&"x".repeat(200))));
    }

    #[test]
    fn groups_mut_covers_all_colors() {
        let mut t = sample();
        let count: usize = t.colors.groups_mut().iter().map(|(_, f)| f.len()).sum();
        assert_eq!(count, 4 + 4 + 2 + 3 + 4 + 10);
    }
}
