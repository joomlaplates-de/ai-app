//! Laden und Speichern der `settings.json`.

use std::fs;
use std::path::Path;

use aiapp_core::AppSettings;

use crate::{Result, io_err, write_atomic};

/// Lädt die Einstellungen. Fehlt die Datei, gibt es Standardwerte.
/// Eine kaputte Datei wird als Fehler gemeldet (der Aufrufer entscheidet,
/// ob er mit Standardwerten weitermacht).
pub fn load(path: &Path) -> Result<AppSettings> {
    match fs::read_to_string(path) {
        Ok(json) => Ok(serde_json::from_str::<AppSettings>(&json)?.sanitized()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(e) => Err(io_err(path)(e)),
    }
}

pub fn save(path: &Path, settings: &AppSettings) -> Result<()> {
    let json = serde_json::to_string_pretty(settings)?;
    write_atomic(path, format!("{json}\n").as_bytes(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/settings.json");
        assert_eq!(load(&path).unwrap(), AppSettings::default());

        let mut s = AppSettings {
            theme_id: "nord".into(),
            ..Default::default()
        };
        s.fonts.chat_font_size = 18.0;
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap(), s);

        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(load(&path).is_err());
    }
}
