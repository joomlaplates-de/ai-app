//! Laden und Speichern von Theme-Dateien.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Theme, ThemeError};

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> ThemeError + '_ {
    move |source| ThemeError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Lädt und validiert eine Theme-Datei.
pub fn load_file(path: &Path) -> Result<Theme, ThemeError> {
    let json = fs::read_to_string(path).map_err(io_err(path))?;
    Theme::from_json(&json)
}

/// Validiert und speichert ein Theme als formatiertes JSON.
/// Es wird erst in eine temporäre Datei geschrieben und dann umbenannt,
/// damit bei einem Absturz keine halbe Datei zurückbleibt.
pub fn save_file(theme: &Theme, path: &Path) -> Result<(), ThemeError> {
    theme.validate()?;
    let json = theme.to_json_pretty()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, json + "\n").map_err(io_err(&tmp))?;
    fs::rename(&tmp, path).map_err(io_err(path))
}

/// Lädt alle `*.json`-Themes eines Ordners. Ungültige Dateien werden
/// übersprungen und mit ihrem Fehler zurückgegeben.
/// Ein fehlender Ordner ist kein Fehler (noch keine eigenen Themes).
pub fn load_dir(dir: &Path) -> (Vec<Theme>, Vec<(PathBuf, ThemeError)>) {
    let mut themes = Vec::new();
    let mut errors = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (themes, errors),
        Err(e) => {
            errors.push((dir.to_path_buf(), io_err(dir)(e)));
            return (themes, errors);
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    for path in paths {
        match load_file(&path) {
            Ok(theme) => themes.push(theme),
            Err(e) => errors.push((path, e)),
        }
    }
    (themes, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_themes;

    #[test]
    fn save_and_load_dir() {
        let dir = tempfile::tempdir().unwrap();
        let mut theme = builtin_themes().remove(0);
        theme.id = "mein-theme".into();
        save_file(&theme, &dir.path().join("mein-theme.json")).unwrap();
        fs::write(dir.path().join("kaputt.json"), "{ nicht json").unwrap();
        fs::write(dir.path().join("notiz.txt"), "ignorieren").unwrap();

        let (themes, errors) = load_dir(dir.path());
        assert_eq!(themes, vec![theme]);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].0.ends_with("kaputt.json"));
    }

    #[test]
    fn missing_dir_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let (themes, errors) = load_dir(&dir.path().join("gibt-es-nicht"));
        assert!(themes.is_empty() && errors.is_empty());
    }

    #[test]
    fn save_refuses_invalid_theme() {
        let dir = tempfile::tempdir().unwrap();
        let mut theme = builtin_themes().remove(0);
        theme.id = String::new();
        let path = dir.path().join("x.json");
        assert!(save_file(&theme, &path).is_err());
        assert!(!path.exists());
    }
}
