//! Gemeinsame Domänentypen von ai-app.
//!
//! Dieses Crate hat keine Abhängigkeiten zu UI, Netzwerk oder Dateisystem,
//! damit alle anderen Crates es nutzen können.

pub mod model;
pub mod settings;

pub use model::{
    ChangeKind, ChangeStatus, FileChange, Message, MessageId, Project, ProjectId, Role, Session,
    SessionId, now_ms,
};
pub use settings::{AppSettings, FontSizes, ProviderConfig, ProviderKind};
