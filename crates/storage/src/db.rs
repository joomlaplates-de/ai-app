//! SQLite-Datenbank für Projekte, Sessions und Nachrichten.
//!
//! Projekte und Sessions werden beim Start komplett geladen, Nachrichten
//! erst beim Öffnen einer Session ([`Database::load_messages`]).

use std::path::{Path, PathBuf};

use aiapp_core::{
    FileChange, Message, MessageId, MessageMeta, Project, ProjectId, Role, Session, SessionId,
    now_ms,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{Result, StorageError, io_err};

/// Aktuelle Schema-Version (PRAGMA user_version).
const SCHEMA_VERSION: i32 = 2;

const MIGRATION_V1: &str = "
CREATE TABLE projects (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    path        TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE sessions (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title       TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_sessions_project ON sessions(project_id, created_at);
CREATE TABLE messages (
    id           TEXT PRIMARY KEY,
    session_id   TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq          INTEGER NOT NULL,
    role         TEXT NOT NULL,
    content      TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    file_change  TEXT
);
CREATE INDEX idx_messages_session ON messages(session_id, seq);
";

/// v2: Zusatzdaten je Nachricht (Werkzeugaufrufe, Anhänge, Modell) als JSON.
const MIGRATION_V2: &str = "ALTER TABLE messages ADD COLUMN meta TEXT;";

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mut db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StorageError::Invalid(format!(
                "Datenbank stammt aus einer neueren App-Version (Schema {version}, unterstützt {SCHEMA_VERSION})"
            )));
        }
        if version < 1 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V1)?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        if version < 2 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V2)?;
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Lesen
    // ------------------------------------------------------------------

    /// Alle Projekte mit ihren Sessions (Nachrichten noch leer).
    pub fn load_projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, created_at, updated_at FROM projects
             ORDER BY sort_order, created_at",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut projects = Vec::new();
        for row in rows {
            let (id, name, path, created_at, updated_at) = row?;
            let id = parse_id(&id, ProjectId::parse)?;
            projects.push(Project {
                id,
                name,
                path: path.map(PathBuf::from),
                created_at,
                updated_at,
                sessions: self.load_sessions(id)?,
            });
        }
        Ok(projects)
    }

    fn load_sessions(&self, project: ProjectId) -> Result<Vec<Session>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, created_at, updated_at FROM sessions
             WHERE project_id = ?1 ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map([project.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut sessions = Vec::new();
        for row in rows {
            let (id, title, created_at, updated_at) = row?;
            sessions.push(Session {
                id: parse_id(&id, SessionId::parse)?,
                title,
                created_at,
                updated_at,
                messages: Vec::new(),
            });
        }
        Ok(sessions)
    }

    pub fn load_messages(&self, session: SessionId) -> Result<Vec<Message>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, role, content, created_at, file_change, meta FROM messages
             WHERE session_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map([session.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, role, content, created_at, file_change, meta) = row?;
            let role = Role::parse(&role)
                .ok_or_else(|| StorageError::Invalid(format!("unbekannte Rolle {role:?}")))?;
            let file_change = file_change
                .map(|json| serde_json::from_str::<FileChange>(&json))
                .transpose()?;
            let meta = meta
                .map(|json| serde_json::from_str::<MessageMeta>(&json))
                .transpose()?
                .unwrap_or_default();
            messages.push(Message {
                id: parse_id(&id, MessageId::parse)?,
                role,
                content,
                created_at,
                file_change,
                meta,
            });
        }
        Ok(messages)
    }

    pub fn project_count(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    // ------------------------------------------------------------------
    // Schreiben
    // ------------------------------------------------------------------

    /// Legt ein Projekt samt Sessions und Nachrichten an (eine Transaktion).
    pub fn insert_project(&mut self, project: &Project) -> Result<()> {
        let tx = self.conn.transaction()?;
        let sort_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM projects",
            [],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, path, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                project.id.to_string(),
                project.name,
                path_to_db(project.path.as_deref()),
                sort_order,
                project.created_at,
                project.updated_at
            ],
        )?;
        for session in &project.sessions {
            insert_session_tx(&tx, project.id, session)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn update_project(&self, project: &Project) -> Result<()> {
        self.conn.execute(
            "UPDATE projects SET name = ?2, path = ?3, updated_at = ?4 WHERE id = ?1",
            params![
                project.id.to_string(),
                project.name,
                path_to_db(project.path.as_deref()),
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Löscht ein Projekt mit allen Sessions und Nachrichten
    /// (nur aus der Datenbank – Dateien im Projektordner bleiben unberührt).
    pub fn delete_project(&self, id: ProjectId) -> Result<()> {
        self.conn
            .execute("DELETE FROM projects WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    /// Legt eine Session samt Nachrichten an.
    pub fn insert_session(&mut self, project: ProjectId, session: &Session) -> Result<()> {
        let tx = self.conn.transaction()?;
        insert_session_tx(&tx, project, session)?;
        tx.commit()?;
        Ok(())
    }

    pub fn rename_session(&self, id: SessionId, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![id.to_string(), title, now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, id: SessionId) -> Result<()> {
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    /// Hängt eine Nachricht an das Ende einer Session an.
    pub fn append_message(&mut self, session: SessionId, message: &Message) -> Result<()> {
        let tx = self.conn.transaction()?;
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = ?1",
            [session.to_string()],
            |r| r.get(0),
        )?;
        insert_message_tx(&tx, session, seq, message)?;
        tx.execute(
            "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
            params![session.to_string(), now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Aktualisiert den Status einer Dateiänderung (z. B. nach Freigabe).
    pub fn update_file_change(&self, message: MessageId, change: &FileChange) -> Result<()> {
        let json = serde_json::to_string(change)?;
        let updated = self.conn.execute(
            "UPDATE messages SET file_change = ?2 WHERE id = ?1",
            params![message.to_string(), json],
        )?;
        if updated == 0 {
            return Err(StorageError::Invalid(format!(
                "Nachricht {message} nicht gefunden"
            )));
        }
        Ok(())
    }

    /// Speichert Inhalt, Dateiänderung und Zusatzdaten einer vorhandenen Nachricht.
    pub fn update_message(&self, message: &Message) -> Result<()> {
        let (file_change, meta) = message_json(message)?;
        let updated = self.conn.execute(
            "UPDATE messages SET content = ?2, file_change = ?3, meta = ?4 WHERE id = ?1",
            params![message.id.to_string(), message.content, file_change, meta],
        )?;
        if updated == 0 {
            return Err(StorageError::Invalid(format!(
                "Nachricht {} nicht gefunden",
                message.id
            )));
        }
        Ok(())
    }

    /// Setzt beim Start alle offenen „läuft“-Werkzeugaufrufe auf abgebrochen
    /// (der Prozess dazu existiert nach einem Neustart nicht mehr).
    /// Liefert die Anzahl geänderter Nachrichten.
    pub fn cancel_stale_tool_runs(&self) -> Result<usize> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, meta FROM messages WHERE meta LIKE '%\"state\":\"running\"%'")?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut changed = 0;
        for (id, json) in rows {
            let mut meta: MessageMeta = serde_json::from_str(&json)?;
            if let Some(run) = meta.tool.as_mut()
                && run.state == aiapp_core::ToolState::Running
            {
                run.finish(
                    aiapp_core::ToolState::Cancelled,
                    "Abgebrochen: Die App wurde während der Ausführung beendet.",
                );
                self.conn.execute(
                    "UPDATE messages SET meta = ?2 WHERE id = ?1",
                    params![id, serde_json::to_string(&meta)?],
                )?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Prüft, ob eine Session existiert (z. B. für die zuletzt geöffnete).
    pub fn session_exists(&self, id: SessionId) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM sessions WHERE id = ?1",
                [id.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

fn insert_session_tx(tx: &Transaction<'_>, project: ProjectId, session: &Session) -> Result<()> {
    tx.execute(
        "INSERT INTO sessions (id, project_id, title, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            session.id.to_string(),
            project.to_string(),
            session.title,
            session.created_at,
            session.updated_at
        ],
    )?;
    for (i, message) in session.messages.iter().enumerate() {
        insert_message_tx(tx, session.id, i as i64 + 1, message)?;
    }
    Ok(())
}

fn insert_message_tx(
    tx: &Transaction<'_>,
    session: SessionId,
    seq: i64,
    m: &Message,
) -> Result<()> {
    let (file_change, meta) = message_json(m)?;
    tx.execute(
        "INSERT INTO messages (id, session_id, seq, role, content, created_at, file_change, meta)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            m.id.to_string(),
            session.to_string(),
            seq,
            m.role.as_str(),
            m.content,
            m.created_at,
            file_change,
            meta
        ],
    )?;
    Ok(())
}

fn message_json(m: &Message) -> Result<(Option<String>, Option<String>)> {
    let file_change = m
        .file_change
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let meta = if m.meta.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&m.meta)?)
    };
    Ok((file_change, meta))
}

fn path_to_db(path: Option<&Path>) -> Option<String> {
    path.map(|p| p.to_string_lossy().into_owned())
}

fn parse_id<T>(s: &str, parse: fn(&str) -> Option<T>) -> Result<T> {
    parse(s).ok_or_else(|| StorageError::Invalid(format!("ungültige ID {s:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiapp_core::{ChangeKind, ChangeStatus};

    fn sample() -> Project {
        let mut p = Project::new("Demo", Some(PathBuf::from("/tmp/demo")));
        let mut s = Session::new("Erste Session");
        s.messages.push(Message::new(Role::User, "Hallo"));
        s.messages.push(Message::new(Role::Assistant, "Hi **du**"));
        p.sessions.push(s);
        p
    }

    #[test]
    fn insert_and_load_roundtrip() {
        let mut db = Database::open_in_memory().unwrap();
        let p = sample();
        db.insert_project(&p).unwrap();

        let loaded = db.load_projects().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Demo");
        assert_eq!(loaded[0].path, p.path);
        assert_eq!(loaded[0].sessions.len(), 1);
        assert!(
            loaded[0].sessions[0].messages.is_empty(),
            "Nachrichten lazy"
        );

        let messages = db.load_messages(p.sessions[0].id).unwrap();
        assert_eq!(messages, p.sessions[0].messages);
    }

    #[test]
    fn append_update_and_cascade_delete() {
        let mut db = Database::open_in_memory().unwrap();
        let p = sample();
        db.insert_project(&p).unwrap();
        let sid = p.sessions[0].id;

        let change = FileChange {
            path: "src/x.rs".into(),
            kind: ChangeKind::Create,
            old_content: None,
            new_content: "neu".into(),
            status: ChangeStatus::Pending,
        };
        let msg = Message::new(Role::Tool, "Änderung").with_file_change(change.clone());
        db.append_message(sid, &msg).unwrap();

        let applied = FileChange {
            status: ChangeStatus::Failed("Konflikt".into()),
            ..change
        };
        db.update_file_change(msg.id, &applied).unwrap();
        let messages = db.load_messages(sid).unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2].file_change.as_ref(), Some(&applied));

        db.rename_session(sid, "Umbenannt").unwrap();
        assert_eq!(
            db.load_projects().unwrap()[0].sessions[0].title,
            "Umbenannt"
        );

        db.delete_project(p.id).unwrap();
        assert_eq!(db.project_count().unwrap(), 0);
        assert!(db.load_messages(sid).unwrap().is_empty());
        assert!(!db.session_exists(sid).unwrap());
    }

    #[test]
    fn migrates_v1_and_updates_meta() {
        use aiapp_core::{ToolCallRecord, ToolRun, ToolState};
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATION_V1).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        let mut db = Database::init(conn).unwrap();
        let p = sample();
        db.insert_project(&p).unwrap();
        let sid = p.sessions[0].id;

        let call = ToolCallRecord {
            id: "c1".into(),
            name: "run_command".into(),
            arguments: "{\"command\":\"ls\"}".into(),
        };
        let mut msg = Message::new(Role::Tool, "").with_meta(MessageMeta {
            tool: Some(ToolRun::new(&call, ToolState::Running)),
            ..MessageMeta::default()
        });
        db.append_message(sid, &msg).unwrap();
        assert_eq!(db.cancel_stale_tool_runs().unwrap(), 1);
        let loaded = db.load_messages(sid).unwrap();
        assert_eq!(
            loaded[2].meta.tool.as_ref().unwrap().state,
            ToolState::Cancelled
        );

        msg.content = "fertig".into();
        msg.meta
            .tool
            .as_mut()
            .unwrap()
            .finish(ToolState::Done, "ok");
        db.update_message(&msg).unwrap();
        assert_eq!(db.load_messages(sid).unwrap()[2], msg);
        assert_eq!(db.cancel_stale_tool_runs().unwrap(), 0);
    }

    #[test]
    fn file_database_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/ai-app.db");
        let p = sample();
        {
            let mut db = Database::open(&path).unwrap();
            db.insert_project(&p).unwrap();
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(db.project_count().unwrap(), 1);
        assert!(db.session_exists(p.sessions[0].id).unwrap());
    }
}
