//! Gemeinsame Domänentypen von ai-app.
//!
//! Dieses Crate hat keine Abhängigkeiten zu UI, Netzwerk oder Dateisystem,
//! damit alle anderen Crates es nutzen können.

pub mod model;
pub mod settings;

pub use model::{Message, Project, ProjectId, Role, Session, SessionId};
pub use settings::{AppSettings, FontSizes};
