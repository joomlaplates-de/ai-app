//! Schwebende Fenster und Dialoge.

pub mod dialogs;
pub mod file_editor;
pub mod models;
pub mod settings;
pub mod theme_editor;

use std::collections::HashMap;

use aiapp_core::{ProjectId, SessionId};
use eframe::egui;

pub use dialogs::{Confirm, ConfirmAction, Rename, RenameTarget};
pub use file_editor::FileEditor;
pub use settings::SettingsTab;
pub use theme_editor::ThemeEditor;

use crate::app::AiApp;

#[derive(Default)]
pub struct Windows {
    pub settings_open: bool,
    pub settings_tab: SettingsTab,
    /// Zustand des Tabs „Modelle“.
    pub models: models::ModelsTab,
    pub theme_editor: Option<ThemeEditor>,
    pub confirm: Option<Confirm>,
    pub rename: Option<Rename>,
    pub file_editor: Option<FileEditor>,
    /// Eingabefelder für API-Keys (werden nach dem Speichern geleert).
    pub key_inputs: HashMap<String, String>,
    /// Ob für einen Anbieter ein Key hinterlegt ist (gecacht, um den
    /// Keyring nicht in jedem Frame abzufragen).
    pub key_status: Option<HashMap<String, bool>>,
}

impl Windows {
    pub fn start_rename(&mut self, target: RenameTarget, current: &str) {
        self.rename = Some(Rename::new(target, current));
    }

    pub fn confirm_delete_project(&mut self, id: ProjectId, name: &str, sessions: usize) {
        self.confirm = Some(Confirm {
            title: "Projekt löschen?".into(),
            text: format!(
                "„{name}“ mit {sessions} Session(s) wird aus ai-app gelöscht. \
                 Das kann nicht rückgängig gemacht werden.\n\n\
                 Dateien im Projektordner bleiben unberührt."
            ),
            action: ConfirmAction::DeleteProject(id),
        });
    }

    pub fn confirm_delete_session(&mut self, id: SessionId, title: &str) {
        self.confirm = Some(Confirm {
            title: "Session löschen?".into(),
            text: format!(
                "„{title}“ wird mit allen Nachrichten gelöscht. \
                 Das kann nicht rückgängig gemacht werden."
            ),
            action: ConfirmAction::DeleteSession(id),
        });
    }
}

pub fn show_all(app: &mut AiApp, ctx: &egui::Context) {
    settings::show(app, ctx);
    theme_editor::show(app, ctx);
    file_editor::show(app, ctx);
    dialogs::show_rename(app, ctx);
    dialogs::show_confirm(app, ctx);
}
