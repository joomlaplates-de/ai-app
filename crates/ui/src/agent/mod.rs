//! Agent: Modell-Anfragen, Werkzeugaufrufe und Freigaben.
//!
//! Netzwerk und Prozesse laufen auf einer Tokio-Runtime im Hintergrund und
//! melden sich über einen Kanal ([`AgentEvent`]) bei der UI. Die eigentliche
//! Ablaufsteuerung (wann der nächste Schritt startet) passiert im UI-Thread
//! in [`run`], damit Zustand und Datenbank nur an einer Stelle geändert werden.
//!
//! Ablauf je Nutzer-Nachricht:
//! 1. Anfrage mit Verlauf und Werkzeugen streamen → Text erscheint live.
//! 2. Antwort speichern; je Werkzeugaufruf eine Tool-Nachricht anlegen.
//!    Lesende Werkzeuge laufen sofort, alles andere wartet auf Freigabe.
//! 3. Sind alle Aufrufe abgeschlossen, startet der nächste Schritt –
//!    bis das Modell ohne Werkzeugaufruf antwortet oder das Schrittlimit greift.

pub mod history;
pub mod run;
pub mod tools;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use aiapp_api::{ModelInfo, StreamResult};
use aiapp_core::{MessageId, ModelRef, SessionId, ToolState};
use eframe::egui;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

/// Meldungen aus Hintergrund-Tasks an die UI.
pub enum AgentEvent {
    Delta {
        run: u64,
        text: String,
    },
    ToolCallStarted {
        run: u64,
        name: String,
    },
    StepDone {
        run: u64,
        result: Result<StreamResult, String>,
    },
    ToolDone {
        session: SessionId,
        message: MessageId,
        state: ToolState,
        /// Ergebnis für das Modell (wird auch im Chat angezeigt).
        result: String,
    },
    Models {
        provider_id: String,
        result: Result<Vec<ModelInfo>, String>,
    },
    /// Spracheingabe (Transkription, Engine-Prüfung).
    Speech(crate::speech::SpeechEvent),
    /// Browser-Aktionen (Panel und Agent).
    Browser(crate::browser_panel::BrowserEvent),
}

pub enum ModelList {
    Loading,
    Ready(Vec<ModelInfo>),
    Failed(String),
}

/// Ein laufender Agent-Durchgang (eine Nutzer-Nachricht mit Folgeschritten).
pub struct ActiveRun {
    pub id: u64,
    pub session: SessionId,
    pub model: ModelRef,
    pub steps: u32,
    /// Eine Modell-Anfrage läuft gerade.
    pub streaming: bool,
    /// Bisher empfangener Text des laufenden Schritts.
    pub draft: String,
    /// Name des Werkzeugs, das das Modell gerade formuliert.
    pub tool_hint: Option<String>,
    pub started: Instant,
    task: Option<JoinHandle<()>>,
}

pub struct Agent {
    runtime: Option<Runtime>,
    tx: Sender<AgentEvent>,
    rx: Receiver<AgentEvent>,
    ctx: egui::Context,
    pub run: Option<ActiveRun>,
    next_run_id: u64,
    /// Laufende Werkzeug-Tasks (Befehle, Suchen) je Tool-Nachricht.
    tool_tasks: HashMap<MessageId, JoinHandle<()>>,
    pub models: HashMap<String, ModelList>,
}

impl Agent {
    pub fn new(ctx: &egui::Context) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ai-app-agent")
            .enable_all()
            .build()
            .map_err(|e| log::error!("Tokio-Runtime: {e}"))
            .ok();
        let (tx, rx) = channel();
        Self {
            runtime,
            tx,
            rx,
            ctx: ctx.clone(),
            run: None,
            next_run_id: 1,
            tool_tasks: HashMap::new(),
            models: HashMap::new(),
        }
    }

    /// Startet eine Hintergrundaufgabe, die genau ein Ereignis liefert.
    pub(crate) fn spawn<F>(&self, fut: F) -> Option<JoinHandle<()>>
    where
        F: std::future::Future<Output = AgentEvent> + Send + 'static,
    {
        let rt = self.runtime.as_ref()?;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        Some(rt.spawn(async move {
            let event = fut.await;
            let _ = tx.send(event);
            ctx.request_repaint();
        }))
    }

    /// Sender + Repaint für Zwischenmeldungen (Streaming).
    pub(crate) fn notifier(&self) -> impl Fn(AgentEvent) + Send + Sync + 'static {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        move |event| {
            let _ = tx.send(event);
            ctx.request_repaint();
        }
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    /// Führt ein Future auf der Runtime aus und wartet darauf (nur beim Beenden).
    pub fn block_on<F: std::future::Future>(&self, fut: F) -> Option<F::Output> {
        self.runtime.as_ref().map(|rt| rt.block_on(fut))
    }

    pub fn try_recv(&self) -> Option<AgentEvent> {
        self.rx.try_recv().ok()
    }

    pub fn is_running_in(&self, session: SessionId) -> bool {
        self.run.as_ref().is_some_and(|r| r.session == session)
    }

    pub fn tool_running(&self, message: MessageId) -> bool {
        self.tool_tasks.contains_key(&message)
    }

    fn abort_tool(&mut self, message: MessageId) {
        if let Some(task) = self.tool_tasks.remove(&message) {
            task.abort();
        }
    }

    /// Beendet alle Hintergrundaufgaben (laufende Befehle werden abgebrochen).
    pub fn shutdown(&mut self) {
        if let Some(run) = self.run.as_mut()
            && let Some(task) = run.task.take()
        {
            task.abort();
        }
        for (_, task) in self.tool_tasks.drain() {
            task.abort();
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

impl ModelList {
    pub fn find(&self, id: &str) -> Option<&ModelInfo> {
        match self {
            ModelList::Ready(models) => models.iter().find(|m| m.id == id),
            _ => None,
        }
    }
}
