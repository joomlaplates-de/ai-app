//! Gemeinsame Domänentypen von ai-app.
//!
//! Dieses Crate hat keine Abhängigkeiten zu UI, Netzwerk oder Dateisystem,
//! damit alle anderen Crates es nutzen können.

pub mod model;
pub mod settings;

pub use model::{
    Attachment, AttachmentKind, ChangeKind, ChangeStatus, FileChange, Message, MessageId,
    MessageMeta, Project, ProjectId, Role, Session, SessionId, ToolCallRecord, ToolRun, ToolState,
    now_ms,
};
pub use settings::{
    AgentSettings, AppSettings, BrowserSettings, FontSizes, ModelRef, ProviderConfig, ProviderKind,
    SpeechSettings, SttEngine,
};
