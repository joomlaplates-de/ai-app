//! JSON-Export und -Import von Projekten und Sessions.
//!
//! Format (Schema-Version 2; Version 1 wird weiterhin gelesen):
//! ```json
//! { "schema_version": 2, "format": "ai-app", "kind": "project" | "session",
//!   "app_version": "0.1.0", "exported_at": 1734550000000,
//!   "project": { … } | null, "session": { … } | null }
//! ```
//!
//! Beim Import gilt:
//! - Alle IDs werden neu vergeben (keine Kollisionen mit vorhandenen Daten).
//! - Offene Dateiänderungen werden auf „abgelaufen“, offene Werkzeugaufrufe
//!   auf „abgebrochen“ gesetzt – ein Import darf nie Schreibzugriffe oder
//!   Befehle auslösen.
//! - Ein Projektordner wird nur übernommen, wenn er auf diesem Rechner existiert.

use std::fs;
use std::path::{Path, PathBuf};

use aiapp_core::{
    ChangeStatus, FileChange, Message, MessageId, MessageMeta, Project, ProjectId, Role, Session,
    SessionId,
};
use serde::{Deserialize, Serialize};

use crate::{Result, StorageError, io_err, write_atomic};

pub const EXPORT_SCHEMA_VERSION: u32 = 2;
/// Älteste Schema-Version, die noch importiert werden kann.
pub const MIN_IMPORT_SCHEMA_VERSION: u32 = 1;
const FORMAT: &str = "ai-app";
/// Obergrenze für Import-Dateien.
pub const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportKind {
    Project,
    Session,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportBundle {
    pub schema_version: u32,
    pub format: String,
    pub kind: ExportKind,
    pub app_version: String,
    pub exported_at: i64,
    #[serde(default)]
    pub project: Option<ExportProject>,
    #[serde(default)]
    pub session: Option<ExportSession>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportProject {
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub sessions: Vec<ExportSession>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSession {
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub messages: Vec<ExportMessage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportMessage {
    pub role: Role,
    pub content: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_change: Option<FileChange>,
    #[serde(default, skip_serializing_if = "MessageMeta::is_empty")]
    pub meta: MessageMeta,
}

/// Ergebnis eines Imports – für die Rückmeldung in der UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub sessions: usize,
    pub messages: usize,
    pub expired_changes: usize,
    pub notes: Vec<String>,
}

pub enum Imported {
    Project(Project, ImportReport),
    Session(Session, ImportReport),
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

fn bundle(kind: ExportKind) -> ExportBundle {
    ExportBundle {
        schema_version: EXPORT_SCHEMA_VERSION,
        format: FORMAT.into(),
        kind,
        app_version: env!("CARGO_PKG_VERSION").into(),
        exported_at: aiapp_core::now_ms(),
        project: None,
        session: None,
    }
}

/// Exportiert ein Projekt. Die Sessions müssen ihre Nachrichten enthalten.
pub fn export_project(project: &Project) -> ExportBundle {
    ExportBundle {
        project: Some(ExportProject {
            name: project.name.clone(),
            path: project
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            created_at: project.created_at,
            updated_at: project.updated_at,
            sessions: project.sessions.iter().map(export_session_data).collect(),
        }),
        ..bundle(ExportKind::Project)
    }
}

pub fn export_session(session: &Session) -> ExportBundle {
    ExportBundle {
        session: Some(export_session_data(session)),
        ..bundle(ExportKind::Session)
    }
}

fn export_session_data(session: &Session) -> ExportSession {
    ExportSession {
        title: session.title.clone(),
        created_at: session.created_at,
        updated_at: session.updated_at,
        messages: session
            .messages
            .iter()
            .map(|m| ExportMessage {
                role: m.role,
                content: m.content.clone(),
                created_at: m.created_at,
                file_change: m.file_change.clone(),
                meta: m.meta.clone(),
            })
            .collect(),
    }
}

pub fn write_file(path: &Path, bundle: &ExportBundle) -> Result<()> {
    let json = serde_json::to_string_pretty(bundle)?;
    write_atomic(path, format!("{json}\n").as_bytes(), false)
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

pub fn read_file(path: &Path) -> Result<ExportBundle> {
    let size = fs::metadata(path).map_err(io_err(path))?.len();
    if size > MAX_IMPORT_BYTES {
        return Err(StorageError::Invalid(format!(
            "Datei ist zu groß ({size} Bytes, maximal {MAX_IMPORT_BYTES})"
        )));
    }
    parse(&fs::read_to_string(path).map_err(io_err(path))?)
}

/// Parst und validiert ein Export-JSON.
pub fn parse(json: &str) -> Result<ExportBundle> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    if value.get("format").and_then(|v| v.as_str()) != Some(FORMAT) {
        return Err(StorageError::Invalid(
            "keine ai-app-Exportdatei (Feld \"format\" fehlt oder ist falsch)".into(),
        ));
    }
    match value.get("schema_version").and_then(|v| v.as_u64()) {
        Some(v)
            if (u64::from(MIN_IMPORT_SCHEMA_VERSION)..=u64::from(EXPORT_SCHEMA_VERSION))
                .contains(&v) => {}
        Some(v) => {
            return Err(StorageError::Invalid(format!(
                "schema_version {v} wird nicht unterstützt (unterstützt: {MIN_IMPORT_SCHEMA_VERSION}–{EXPORT_SCHEMA_VERSION})"
            )));
        }
        None => return Err(StorageError::Invalid("schema_version fehlt".into())),
    }
    let bundle: ExportBundle = serde_json::from_value(value)?;
    validate(&bundle)?;
    Ok(bundle)
}

fn validate(b: &ExportBundle) -> Result<()> {
    match (b.kind, &b.project, &b.session) {
        (ExportKind::Project, Some(p), None) => {
            check_name("project.name", &p.name)?;
            for (i, s) in p.sessions.iter().enumerate() {
                check_session(&format!("project.sessions[{i}]"), s)?;
            }
        }
        (ExportKind::Session, None, Some(s)) => check_session("session", s)?,
        _ => {
            return Err(StorageError::Invalid(
                "\"kind\" passt nicht zu den enthaltenen Daten".into(),
            ));
        }
    }
    Ok(())
}

fn check_session(field: &str, s: &ExportSession) -> Result<()> {
    check_name(&format!("{field}.title"), &s.title)
}

fn check_name(field: &str, name: &str) -> Result<()> {
    let len = name.trim().chars().count();
    if len == 0 || len > MAX_NAME_CHARS {
        return Err(StorageError::Invalid(format!(
            "{field} muss 1–{MAX_NAME_CHARS} Zeichen lang sein"
        )));
    }
    Ok(())
}

/// Wandelt ein validiertes Bundle in neue Projekt- bzw. Session-Daten um.
pub fn into_domain(bundle: ExportBundle) -> Result<Imported> {
    let mut report = ImportReport::default();
    match (bundle.project, bundle.session) {
        (Some(p), None) => {
            let path = p.path.as_ref().map(PathBuf::from);
            let path = match path {
                Some(path) if path.is_dir() => Some(path),
                Some(path) => {
                    report.notes.push(format!(
                        "Projektordner {} existiert hier nicht – bitte neu zuordnen",
                        path.display()
                    ));
                    None
                }
                None => None,
            };
            let project = Project {
                id: ProjectId::new(),
                name: p.name.trim().to_owned(),
                path,
                created_at: p.created_at,
                updated_at: p.updated_at,
                sessions: p
                    .sessions
                    .into_iter()
                    .map(|s| session_from_export(s, &mut report))
                    .collect(),
            };
            Ok(Imported::Project(project, report))
        }
        (None, Some(s)) => {
            let session = session_from_export(s, &mut report);
            Ok(Imported::Session(session, report))
        }
        _ => Err(StorageError::Invalid("leerer Export".into())),
    }
}

fn session_from_export(s: ExportSession, report: &mut ImportReport) -> Session {
    report.sessions += 1;
    Session {
        id: SessionId::new(),
        title: s.title.trim().to_owned(),
        created_at: s.created_at,
        updated_at: s.updated_at,
        messages: s
            .messages
            .into_iter()
            .map(|m| {
                report.messages += 1;
                let file_change = m.file_change.map(|mut c| {
                    if c.status == ChangeStatus::Pending {
                        c.status = ChangeStatus::Expired;
                        report.expired_changes += 1;
                    }
                    c
                });
                let mut meta = m.meta;
                if let Some(run) = meta.tool.as_mut()
                    && run.cancel_if_open("Nicht ausgeführt (importiert).")
                {
                    report.expired_changes += 1;
                }
                Message {
                    id: MessageId::new(),
                    role: m.role,
                    content: m.content,
                    created_at: m.created_at,
                    file_change,
                    meta,
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiapp_core::ChangeKind;

    fn sample_project() -> Project {
        let mut p = Project::new("Export-Test", Some(std::env::temp_dir()));
        let mut s = Session::new("Chat");
        s.messages.push(Message::new(Role::User, "Frage"));
        s.messages.push(
            Message::new(Role::Tool, "Änderung").with_file_change(FileChange {
                path: "a.txt".into(),
                kind: ChangeKind::Create,
                old_content: None,
                new_content: "x".into(),
                status: ChangeStatus::Pending,
            }),
        );
        p.sessions.push(s);
        p
    }

    #[test]
    fn project_roundtrip_gets_new_ids_and_expires_changes() {
        let p = sample_project();
        let json = serde_json::to_string(&export_project(&p)).unwrap();
        let bundle = parse(&json).unwrap();
        let Imported::Project(imported, report) = into_domain(bundle).unwrap() else {
            panic!("Projekt erwartet");
        };
        assert_ne!(imported.id, p.id);
        assert_ne!(imported.sessions[0].id, p.sessions[0].id);
        assert_eq!(imported.name, "Export-Test");
        assert_eq!(imported.path, p.path);
        assert_eq!(imported.sessions[0].messages[0].content, "Frage");
        assert_eq!(
            imported.sessions[0].messages[1]
                .file_change
                .as_ref()
                .unwrap()
                .status,
            ChangeStatus::Expired
        );
        assert_eq!(report.sessions, 1);
        assert_eq!(report.messages, 2);
        assert_eq!(report.expired_changes, 1);
    }

    #[test]
    fn session_roundtrip_via_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chat.json");
        let p = sample_project();
        write_file(&path, &export_session(&p.sessions[0])).unwrap();
        let Imported::Session(s, _) = into_domain(read_file(&path).unwrap()).unwrap() else {
            panic!("Session erwartet");
        };
        assert_eq!(s.title, "Chat");
        assert_eq!(s.messages.len(), 2);
    }

    #[test]
    fn missing_project_dir_is_dropped_with_note() {
        let mut p = sample_project();
        p.path = Some(PathBuf::from("/gibt/es/sicher/nicht"));
        let Imported::Project(imported, report) =
            into_domain(parse(&serde_json::to_string(&export_project(&p)).unwrap()).unwrap())
                .unwrap()
        else {
            panic!()
        };
        assert_eq!(imported.path, None);
        assert_eq!(report.notes.len(), 1);
    }

    #[test]
    fn rejects_invalid_bundles() {
        let good = serde_json::to_value(export_project(&sample_project())).unwrap();

        let mut v = good.clone();
        v["schema_version"] = 99.into();
        assert!(parse(&v.to_string()).is_err());

        let mut v = good.clone();
        v["schema_version"] = 1.into();
        assert!(
            parse(&v.to_string()).is_ok(),
            "Version 1 bleibt importierbar"
        );

        let mut v = good.clone();
        v["format"] = "etwas-anderes".into();
        assert!(parse(&v.to_string()).is_err());

        let mut v = good.clone();
        v["kind"] = "session".into();
        assert!(parse(&v.to_string()).is_err());

        let mut v = good.clone();
        v["project"]["name"] = "   ".into();
        assert!(parse(&v.to_string()).is_err());

        let mut v = good.clone();
        v["project"]["sessions"][0]["messages"][0]["role"] = "hacker".into();
        assert!(parse(&v.to_string()).is_err());

        let mut v = good;
        v["unbekannt"] = true.into();
        assert!(parse(&v.to_string()).is_err());

        assert!(parse("kein json").is_err());
    }
}
