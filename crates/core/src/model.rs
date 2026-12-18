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
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            id: MessageId::new(),
            role,
            content: content.into(),
            created_at: now_ms(),
            file_change: None,
        }
    }

    pub fn with_file_change(mut self, change: FileChange) -> Self {
        self.file_change = Some(change);
        self
    }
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
