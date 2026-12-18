//! Dateisystem-Werkzeuge von ai-app.
//!
//! Meilenstein 1: lesender Dateibaum (eine Ebene pro Aufruf, für Lazy-Loading).
//! Meilenstein 2: Pfad-Sandbox, Lesen/Schreiben/Patchen, Diff-Vorschau.
//! Meilenstein 3: CLI-Ausführung mit Freigabe.

pub mod tree;

pub use tree::{FileNode, list_dir};
