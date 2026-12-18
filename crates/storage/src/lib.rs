//! Lokale Speicherung von ai-app.
//!
//! - [`AppPaths`] – XDG-Verzeichnisse
//! - [`settings`] – `settings.json` (ohne Geheimnisse)
//! - [`db`] – SQLite-Datenbank für Projekte, Sessions und Nachrichten
//! - [`secrets`] – API-Keys im System-Keyring (Fallback: Datei mit Rechten 0600)
//! - [`export`] – JSON-Export/-Import mit `schema_version` und Validierung
//!
//! Alle Daten liegen außerhalb des Repositories:
//! - Konfiguration: `~/.config/ai-app/`
//! - Daten:         `~/.local/share/ai-app/`
//! - Cache:         `~/.cache/ai-app/`

pub mod db;
pub mod export;
pub mod secrets;
pub mod settings;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use thiserror::Error;

pub use db::Database;
pub use export::{ExportBundle, ExportKind, ImportReport, Imported};
pub use secrets::{SecretBackend, SecretStore};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("Datenbankfehler: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("JSON-Fehler: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Dateifehler bei {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("ungültige Daten: {0}")]
    Invalid(String),
    #[error("Secret-Store: {0}")]
    Secret(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

pub(crate) fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> StorageError + '_ {
    move |source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Schreibt eine Datei atomar. Mit `private` erhält sie die Rechte 0600.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let parent = path
        .parent()
        .ok_or_else(|| StorageError::Invalid(format!("kein Elternordner: {}", path.display())))?;
    fs::create_dir_all(parent).map_err(io_err(parent))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    if private {
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(io_err(&tmp))?;
    file.write_all(bytes).map_err(io_err(&tmp))?;
    file.sync_all().map_err(io_err(&tmp))?;
    drop(file);
    fs::rename(&tmp, path).map_err(io_err(path))
}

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

    /// Für Tests: alle Pfade unterhalb eines Basisordners.
    pub fn under(base: &Path) -> Self {
        Self {
            config_dir: base.join("config"),
            data_dir: base.join("data"),
            cache_dir: base.join("cache"),
        }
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

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    /// Fallback-Ablage für API-Keys, wenn kein System-Keyring verfügbar ist.
    pub fn secrets_file(&self) -> PathBuf {
        self.config_dir.join("secrets.json")
    }

    pub fn database_file(&self) -> PathBuf {
        self.data_dir.join("ai-app.db")
    }

    /// Eigenes Chrome-Profil für Browser-Use (getrennt vom normalen Profil).
    pub fn browser_profile_dir(&self) -> PathBuf {
        self.data_dir.join("browser-profile")
    }
}
