//! Linke Seitenleiste: Projekte und Sessions.

use aiapp_core::{ProjectId, SessionId};
use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::app::AiApp;
use crate::windows::RenameTarget;

enum Action {
    Select(usize, Option<usize>),
    NewSession(usize),
    NewProject,
    Import,
    PickFolder(usize),
    Rename(RenameTarget, String),
    ExportProject(ProjectId),
    ExportSession(SessionId),
    DeleteProject(ProjectId, String, usize),
    DeleteSession(SessionId, String),
}

pub fn show(app: &mut AiApp, ui: &mut Ui) {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.heading("Projekte");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("+").on_hover_text("Neues Projekt").clicked() {
                action = Some(Action::NewProject);
            }
            if ui
                .button("⤓")
                .on_hover_text("Projekt oder Session importieren (JSON)")
                .clicked()
            {
                action = Some(Action::Import);
            }
        });
    });
    ui.separator();

    let ws = &app.workspace;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if ws.projects.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Noch keine Projekte – lege mit „+“ eins an oder importiere eins.",
                    )
                    .weak(),
                );
            }
            for (pi, project) in ws.projects.iter().enumerate() {
                let is_selected = ws.selected_project == pi;
                let title = RichText::new(format!("📁 {}", project.name)).strong();
                let response = ui.selectable_label(is_selected, title);
                if response.clicked() {
                    action = Some(Action::Select(pi, None));
                }
                if let Some(path) = &project.path {
                    response.clone().on_hover_text(path.display().to_string());
                }
                response.context_menu(|ui| {
                    if ui.button("Umbenennen …").clicked() {
                        action = Some(Action::Rename(
                            RenameTarget::Project(project.id),
                            project.name.clone(),
                        ));
                        ui.close();
                    }
                    if ui.button("Ordner zuordnen …").clicked() {
                        action = Some(Action::PickFolder(pi));
                        ui.close();
                    }
                    if ui.button("Neue Session").clicked() {
                        action = Some(Action::NewSession(pi));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exportieren (JSON) …").clicked() {
                        action = Some(Action::ExportProject(project.id));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Löschen …").clicked() {
                        action = Some(Action::DeleteProject(
                            project.id,
                            project.name.clone(),
                            project.sessions.len(),
                        ));
                        ui.close();
                    }
                });

                if !is_selected {
                    continue;
                }
                ui.indent(("sessions", pi), |ui| {
                    for (si, session) in project.sessions.iter().enumerate() {
                        let selected = ws.selected_session == Some(si);
                        let response =
                            ui.selectable_label(selected, format!("💬 {}", session.title));
                        if response.clicked() {
                            action = Some(Action::Select(pi, Some(si)));
                        }
                        response.context_menu(|ui| {
                            if ui.button("Umbenennen …").clicked() {
                                action = Some(Action::Rename(
                                    RenameTarget::Session(session.id),
                                    session.title.clone(),
                                ));
                                ui.close();
                            }
                            if ui.button("Exportieren (JSON) …").clicked() {
                                action = Some(Action::ExportSession(session.id));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Löschen …").clicked() {
                                action =
                                    Some(Action::DeleteSession(session.id, session.title.clone()));
                                ui.close();
                            }
                        });
                    }
                    if ui.small_button("+ Neue Session").clicked() {
                        action = Some(Action::NewSession(pi));
                    }
                });
                ui.add_space(4.0);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new("Rechtsklick für weitere Aktionen")
                    .small()
                    .weak(),
            );
        });

    match action {
        Some(Action::Select(p, s)) => app.select(p, s),
        Some(Action::NewSession(p)) => app.add_session(p),
        Some(Action::NewProject) => app.add_project(),
        Some(Action::Import) => app.import_dialog(),
        Some(Action::PickFolder(p)) => app.pick_project_folder(p),
        Some(Action::Rename(target, current)) => app.windows.start_rename(target, &current),
        Some(Action::ExportProject(id)) => app.export_project(id),
        Some(Action::ExportSession(id)) => app.export_session(id),
        Some(Action::DeleteProject(id, name, sessions)) => {
            app.windows.confirm_delete_project(id, &name, sessions)
        }
        Some(Action::DeleteSession(id, title)) => app.windows.confirm_delete_session(id, &title),
        None => {}
    }
}
