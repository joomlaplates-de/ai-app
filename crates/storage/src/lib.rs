//! Lokale Speicherorte von ai-app (XDG-Verzeichnisse).
//!
//! In Meilenstein 1 nur die Pfade; Datenbank, Settings-Persistenz,
//! sichere API-Key-Ablage und JSON-Export/-Import folgen in **Meilenstein 2**.
//!
//! Alle Daten liegen außerhalb des Repositories:
//! - Konfiguration: `~/.config/ai-app/`
//! - Daten:         `~/.local/share/ai-app/`
//! - Cache:         `~/.cache/ai-app/`

use std::path::{Path, PathBuf};

use directories::ProjectDirs;

#[derive(Clone, Debug)]
pub struct AppPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
}

impl AppPaths {
    /// Ermittelt die Standardpfade. `None`, wenn kein Home-Verzeichnis
    /// bestimmt werden kann.
    pub fn discover() -> Option<Self> {
        let dirs = ProjectDirs::from("de", "joomlaplates", "ai-app")?;
        Some(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_dir().to_path_buf(),
            cache_dir: dirs.cache_dir().to_path_buf(),
        })
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Ordner für eigene Themes (`*.json`).
    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }
}
