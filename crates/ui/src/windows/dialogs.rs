//! Kleine modale Dialoge: Umbenennen und Löschbestätigung.

use aiapp_core::{ProjectId, SessionId};
use eframe::egui::{self, Button, Key, Modal, RichText, TextEdit};

use crate::app::AiApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameTarget {
    Project(ProjectId),
    Session(SessionId),
}

pub struct Rename {
    pub target: RenameTarget,
    pub text: String,
    focused: bool,
}

impl Rename {
    pub fn new(target: RenameTarget, current: &str) -> Self {
        Self {
            target,
            text: current.to_owned(),
            focused: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteProject(ProjectId),
    DeleteSession(SessionId),
}

pub struct Confirm {
    pub title: String,
    pub text: String,
    pub action: ConfirmAction,
}

pub fn show_rename(app: &mut AiApp, ctx: &egui::Context) {
    let Some(rename) = app.windows.rename.as_mut() else {
        return;
    };
    let mut result: Option<bool> = None;
    let heading = match rename.target {
        RenameTarget::Project(_) => "Projekt benennen",
        RenameTarget::Session(_) => "Session umbenennen",
    };

    let response = Modal::new(egui::Id::unique("rename_modal")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading(heading);
        ui.add_space(6.0);
        let edit = ui.add(
            TextEdit::singleline(&mut rename.text)
                .desired_width(f32::INFINITY)
                .hint_text("Name"),
        );
        if !rename.focused {
            edit.request_focus();
            rename.focused = true;
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            result = Some(true);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let valid = !rename.text.trim().is_empty();
            if ui.add_enabled(valid, Button::new("OK")).clicked() {
                result = Some(true);
            }
            if ui.button("Abbrechen").clicked() {
                result = Some(false);
            }
        });
    });
    if result.is_none() && response.should_close() {
        result = Some(false);
    }

    match result {
        Some(true) => {
            if let Some(rename) = app.windows.rename.take() {
                app.rename(rename.target, &rename.text);
            }
        }
        Some(false) => app.windows.rename = None,
        None => {}
    }
}

pub fn show_confirm(app: &mut AiApp, ctx: &egui::Context) {
    let Some(confirm) = app.windows.confirm.as_ref() else {
        return;
    };
    let pal = app.pal;
    let mut result: Option<bool> = None;

    let response = Modal::new(egui::Id::unique("confirm_modal")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading(&confirm.title);
        ui.add_space(6.0);
        ui.label(&confirm.text);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let delete = Button::new(RichText::new("Löschen").color(pal.on_accent)).fill(pal.error);
            if ui.add(delete).clicked() {
                result = Some(true);
            }
            if ui.button("Abbrechen").clicked() {
                result = Some(false);
            }
        });
    });
    if result.is_none() && response.should_close() {
        result = Some(false);
    }

    match result {
        Some(true) => {
            if let Some(confirm) = app.windows.confirm.take() {
                match confirm.action {
                    ConfirmAction::DeleteProject(id) => app.delete_project(id),
                    ConfirmAction::DeleteSession(id) => app.delete_session(id),
                }
            }
        }
        Some(false) => app.windows.confirm = None,
        None => {}
    }
}
