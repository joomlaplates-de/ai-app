//! Linke Seitenleiste: Projekte und Sessions.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::app::AiApp;

enum Action {
    Select(usize, Option<usize>),
    NewSession(usize),
    NewProject,
}

pub fn show(app: &mut AiApp, ui: &mut Ui) {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.heading("Projekte");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("+")
                .on_hover_text("Neues Projekt (Mock – Speicherung folgt in M2)")
                .clicked()
            {
                action = Some(Action::NewProject);
            }
        });
    });
    ui.separator();

    let ws = &app.workspace;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (pi, project) in ws.projects.iter().enumerate() {
                let is_selected = ws.selected_project == pi;
                let title = RichText::new(format!("📁 {}", project.name)).strong();
                if ui.selectable_label(is_selected, title).clicked() {
                    action = Some(Action::Select(pi, None));
                }
                if !is_selected {
                    continue;
                }
                ui.indent(("sessions", pi), |ui| {
                    for (si, session) in project.sessions.iter().enumerate() {
                        let selected = ws.selected_session == Some(si);
                        if ui
                            .selectable_label(selected, format!("💬 {}", session.title))
                            .clicked()
                        {
                            action = Some(Action::Select(pi, Some(si)));
                        }
                    }
                    if ui.small_button("+ Neue Session").clicked() {
                        action = Some(Action::NewSession(pi));
                    }
                });
                ui.add_space(4.0);
            }
        });

    match action {
        Some(Action::Select(p, s)) => app.workspace.select(p, s),
        Some(Action::NewSession(p)) => app.workspace.add_session(p),
        Some(Action::NewProject) => app.workspace.add_project(),
        None => {}
    }
}
