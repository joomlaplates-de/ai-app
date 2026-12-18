//! Projekte, Sessions, Nachrichten und Dateiänderungen.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Aktuelle Zeit in Millisekunden seit 1970 (UTC).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

macro_rules! uuid_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            pub fn parse(s: &str) -> Option<Self> {
                Uuid::parse_str(s).ok().map(Self)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

uuid_id!(ProjectId);
uuid_id!(SessionId);
uuid_id!(MessageId);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    /// Projektordner; `None`, solange noch keiner gewählt wurde.
    pub path: Option<PathBuf>,
    pub created_at: i64,
    pub updated_at: i64,
    pub sessions: Vec<Session>,
}

impl Project {
    pub fn new(name: impl Into<String>, path: Option<PathBuf>) -> Self {
        let now = now_ms();
        Self {
            id: ProjectId::new(),
            name: name.into(),
            path,
            created_at: now,
            updated_at: now,
            sessions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub messages: Vec<Message>,
}

impl Session {
    pub fn new(title: impl Into<String>) -> Self {
        let now = now_ms();
        Self {
            id: SessionId::new(),
            title: title.into(),
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    /// Ausgabe eines Werkzeugs (z. B. Terminal-Befehl oder Dateiänderung).
    Tool,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "system" => Role::System,
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub role: Role,
    pub content: String,
    pub created_at: i64,
    /// Vorgeschlagene Dateiänderung mit Diff-Vorschau und Freigabe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_change: Option<FileChange>,
    /// Werkzeugaufrufe, Anhänge und Modell (ab Meilenstein 3).
    #[serde(default, skip_serializing_if = "MessageMeta::is_empty")]
    pub meta: MessageMeta,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            id: MessageId::new(),
            role,
            content: content.into(),
            created_at: now_ms(),
            file_change: None,
            meta: MessageMeta::default(),
        }
    }

    pub fn with_file_change(mut self, change: FileChange) -> Self {
        self.file_change = Some(change);
        self
    }

    pub fn with_meta(mut self, meta: MessageMeta) -> Self {
        self.meta = meta;
        self
    }
}

/// Zusatzdaten einer Nachricht (in der Datenbank als JSON gespeichert).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageMeta {
    /// Vom Modell angeforderte Werkzeugaufrufe (nur bei Assistent-Nachrichten).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallRecord>,
    /// Ausführung eines Werkzeugaufrufs (nur bei Tool-Nachrichten).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<ToolRun>,
    /// Angehängte Bilder und Textdateien (nur bei Nutzer-Nachrichten).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// Modell, das die Antwort erzeugt hat (`anbieter/modell`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl MessageMeta {
    pub fn is_empty(&self) -> bool {
        self.tool_calls.is_empty()
            && self.tool.is_none()
            && self.attachments.is_empty()
            && self.model.is_none()
    }
}

/// Ein Werkzeugaufruf, wie ihn das Modell geliefert hat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    /// JSON-kodierte Argumente.
    pub arguments: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    /// Wartet auf Freigabe durch den Nutzer.
    AwaitingApproval,
    Running,
    Done,
    Failed,
    /// Vom Nutzer abgelehnt.
    Rejected,
    /// Durch Abbruch, Neustart oder Import nicht ausgeführt.
    Cancelled,
}

impl ToolState {
    /// Endzustand – das Ergebnis kann an das Modell zurückgehen.
    pub fn is_final(self) -> bool {
        !matches!(self, ToolState::AwaitingApproval | ToolState::Running)
    }
}

/// Ausführung eines Werkzeugaufrufs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRun {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
    pub state: ToolState,
    /// Ergebnis für das Modell; gesetzt, sobald der Zustand final ist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

impl ToolRun {
    pub fn new(call: &ToolCallRecord, state: ToolState) -> Self {
        Self {
            call_id: call.id.clone(),
            name: call.name.clone(),
            arguments: call.arguments.clone(),
            state,
            result: None,
        }
    }

    pub fn finish(&mut self, state: ToolState, result: impl Into<String>) {
        self.state = state;
        self.result = Some(result.into());
    }

    /// Setzt einen nicht abgeschlossenen Aufruf auf „abgebrochen“.
    /// Liefert `true`, wenn sich etwas geändert hat.
    pub fn cancel_if_open(&mut self, reason: &str) -> bool {
        if self.state.is_final() {
            return false;
        }
        self.finish(ToolState::Cancelled, reason);
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Text,
}

/// Anhang einer Nutzer-Nachricht.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub kind: AttachmentKind,
    /// MIME-Typ, z. B. `image/png` oder `text/plain`.
    pub mime: String,
    /// Bilder: Base64; Text: der Dateiinhalt.
    pub data: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Create,
    Modify,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "state", content = "reason")]
pub enum ChangeStatus {
    /// Wartet auf Freigabe durch den Nutzer.
    Pending,
    Applied,
    Rejected,
    Failed(String),
    /// Nicht mehr anwendbar (z. B. aus einem Import stammend).
    Expired,
}

/// Eine vorgeschlagene Änderung an einer Datei im Projektordner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileChange {
    /// Pfad relativ zum Projektordner, mit `/` getrennt.
    pub path: String,
    pub kind: ChangeKind,
    /// Inhalt beim Erstellen des Vorschlags (`None` = Datei existierte nicht).
    /// Dient beim Anwenden zur Konflikterkennung.
    pub old_content: Option<String>,
    pub new_content: String,
    pub status: ChangeStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_is_omitted_when_empty_and_roundtrips() {
        let plain = Message::new(Role::User, "Hallo");
        let json = serde_json::to_value(&plain).unwrap();
        assert!(json.get("meta").is_none());

        let call = ToolCallRecord {
            id: "c1".into(),
            name: "read_file".into(),
            arguments: "{}".into(),
        };
        let mut run = ToolRun::new(&call, ToolState::AwaitingApproval);
        assert!(run.cancel_if_open("abgebrochen"));
        assert!(!run.cancel_if_open("nochmal"));
        assert_eq!(run.state, ToolState::Cancelled);

        let msg = Message::new(Role::Tool, "").with_meta(MessageMeta {
            tool: Some(run),
            ..MessageMeta::default()
        });
        let back: Message = serde_json::from_str(&serde_json::to_string(&msg).unwrap()).unwrap();
        assert_eq!(back, msg);
        // Alte Daten ohne `meta` bleiben lesbar.
        let old: Message = serde_json::from_value(json).unwrap();
        assert!(old.meta.is_empty());
    }
}
