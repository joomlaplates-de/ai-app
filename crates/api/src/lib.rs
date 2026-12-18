//! OpenAI-kompatible Chat-API inklusive OpenRouter.
//!
//! - [`types`] – Request-/Response-Typen (Chat Completions, Tools, Modelle)
//! - [`sse`] – Server-Sent-Events-Parser
//! - [`stream`] – Auswertung der Streaming-Chunks und Tool-Call-Akkumulation
//! - [`client`] – HTTP-Client: Modellliste und gestreamte Antworten
//!
//! Das Crate kennt weder UI noch Datenbank; API-Keys werden vom Aufrufer
//! übergeben und nie geloggt.

pub mod client;
pub mod sse;
pub mod stream;
pub mod types;

use thiserror::Error;

pub use client::{ApiClient, StreamResult};
pub use stream::StreamEvent;
pub use types::{
    ChatMessage, ChatRequest, ChatRole, Content, ContentPart, FunctionCall, ImageUrl, ModelInfo,
    ToolCall, ToolDefinition,
};

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("Netzwerkfehler: {0}")]
    Network(String),
    #[error("Antwort nicht lesbar: {0}")]
    Decode(String),
    #[error("Fehler vom Anbieter: {0}")]
    Provider(String),
    #[error("Konfiguration: {0}")]
    Config(String),
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        // Ohne URL ausgeben, damit nie Query-Parameter o. Ä. im Log landen.
        ApiError::Network(e.without_url().to_string())
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;
