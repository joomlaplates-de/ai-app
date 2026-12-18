//! Speech-to-Text über das austauschbare [`SpeechToTextProvider`]-Trait.
//!
//! - [`audio`] – Mikrofon-Aufnahme (cpal), 16-kHz-Mono, WAV-Kodierung
//! - [`providers`] – Cloud (OpenAI-kompatibel `/audio/transcriptions`),
//!   lokal über whisper.cpp oder faster-whisper sowie ein frei
//!   konfigurierbarer Befehl (z. B. Blitztext)
//!
//! Lokale Engines werden nur aufgerufen, nie mitgeliefert. Fehlen sie,
//! liefert [`SpeechToTextProvider::check`] einen Hinweis zur Einrichtung.

pub mod audio;
pub mod providers;

use std::future::Future;
use std::pin::Pin;

use thiserror::Error;

pub use audio::{AudioClip, MAX_RECORDING, Recorder, TARGET_RATE};
pub use providers::{CloudProvider, CommandProvider, FasterWhisperProvider, WhisperCppProvider};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Error)]
pub enum SttError {
    #[error("Audio: {0}")]
    Audio(String),
    #[error("Nicht eingerichtet: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Engine(String),
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("Netzwerkfehler: {0}")]
    Network(String),
    #[error("{0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, SttError>;

/// Einsatzbereitschaft eines Providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Ready,
    /// Nicht nutzbar – mit Hinweis, was fehlt.
    Missing(String),
}

/// Eine Speech-to-Text-Engine.
pub trait SpeechToTextProvider: Send + Sync {
    /// Anzeigename.
    fn name(&self) -> &str;

    /// Prüft, ob die Engine nutzbar ist (Programm, Modell, Python-Paket …).
    /// Kann lokale Programme kurz starten, aber nie Audio senden.
    fn check(&self) -> BoxFuture<'_, Availability>;

    /// Transkribiert einen Clip. `language` ist ein ISO-Code wie `de`;
    /// `None` oder `auto` bedeutet automatische Erkennung.
    fn transcribe<'a>(
        &'a self,
        clip: &'a AudioClip,
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String>>;
}
