//! Dateisystem-Werkzeuge von ai-app.
//!
//! - [`tree`] – lesender Dateibaum (Lazy-Loading, beachtet `.gitignore`)
//! - [`sandbox`] – Pfadauflösung, die den Projektordner nie verlässt
//! - [`ops`] – Textdateien lesen und atomar schreiben
//! - [`edit`] – Suchen-/Ersetzen-Edits (Grundlage für Agent-Tools in M3)
//! - [`diff`] – Unified Diffs
//! - [`change`] – Änderungsvorschläge erzeugen und nach Freigabe anwenden
//!
//! CLI-Ausführung mit Freigabe folgt in Meilenstein 3.

pub mod change;
pub mod diff;
pub mod edit;
pub mod ops;
pub mod sandbox;
pub mod tree;

use std::io;

use thiserror::Error;

pub use change::{apply_change, propose_edit, propose_write};
pub use diff::{DiffStats, change_diff, diff_stats, unified_diff};
pub use edit::{Edit, apply_edits};
pub use ops::{MAX_TEXT_BYTES, WriteMode, read_text, read_text_opt, write_text};
pub use sandbox::{Sandbox, is_sensitive};
pub use tree::{FileNode, list_dir};

pub type Result<T> = std::result::Result<T, FsError>;

#[derive(Debug, Error)]
pub enum FsError {
    #[error("Pfad liegt außerhalb des Projektordners: {0}")]
    OutsideRoot(String),
    #[error("ungültiger Pfad: {0}")]
    InvalidPath(String),
    #[error("geschützter Pfad (nicht beschreibbar): {0}")]
    Protected(String),
    #[error("Datei nicht gefunden: {0}")]
    NotFound(String),
    #[error("Datei existiert bereits: {0}")]
    AlreadyExists(String),
    #[error("Datei ist zu groß ({size} Bytes, maximal {max})")]
    TooLarge { size: u64, max: u64 },
    #[error("keine Textdatei (binär oder kein UTF-8): {0}")]
    NotText(String),
    #[error("Datei wurde seit dem Vorschlag verändert: {0}")]
    Conflict(String),
    #[error("{0}")]
    Edit(String),
    #[error("E/A-Fehler bei {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
}

pub(crate) fn io_err(path: &std::path::Path) -> impl FnOnce(io::Error) -> FsError + '_ {
    move |source| {
        if source.kind() == io::ErrorKind::NotFound {
            FsError::NotFound(path.display().to_string())
        } else {
            FsError::Io {
                path: path.display().to_string(),
                source,
            }
        }
    }
}
