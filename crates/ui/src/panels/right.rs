//! Rechte Seitenleiste: Dateibaum und Browser-Platzhalter.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, CollapsingHeader, FontId, Frame, Margin, RichText, Sense, Stroke, StrokeKind,
    TextEdit, Ui,
};

use crate::app::{AiApp, FileTree, RightTab};
use crate::windows::FileEditor;

pub fn show(app: &mut AiApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.right_tab, RightTab::Files, "📂 Dateien");
        ui.selectable_value(&mut app.right_tab, RightTab::Browser, "🌐 Browser");
    });
    ui.separator();
    match app.right_tab {
        RightTab::Files => files(app, ui),
        RightTab::Browser => browser_placeholder(app, ui),
    }
}

/// Aktionen aus dem Dateibaum (werden nach dem Zeichnen ausgeführt).
enum TreeAction {
    Open(PathBuf),
    NewFileIn(PathBuf),
    CopyPath(String),
}

fn files(app: &mut AiApp, ui: &mut Ui) {
    let root = app.workspace.project().and_then(|p| p.path.clone());
    let mut action = None;

    ui.horizontal(|ui| {
        if ui.button("Ordner wählen …").clicked() {
            app.pick_project_folder(app.workspace.selected_project);
        }
        if let Some(root) = &root {
            if ui
                .button("+ Datei")
                .on_hover_text("Neue Datei anlegen")
                .clicked()
            {
                action = Some(TreeAction::NewFileIn(root.clone()));
            }
            if ui.button("⟳").on_hover_text("Neu laden").clicked() {
                app.files.reload();
            }
        }
    });

    let Some(root) = root else {
        ui.add_space(8.0);
        ui.label(RichText::new("Diesem Projekt ist noch kein Ordner zugeordnet.").weak());
        return;
    };

    ui.label(RichText::new(root.display().to_string()).small().weak())
        .on_hover_text("Klick öffnet eine Datei, Rechtsklick zeigt weitere Aktionen");
    ui.add_space(4.0);

    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            dir_children(ui, &mut app.files, &root, &mut action)
        });

    match action {
        Some(TreeAction::Open(path)) => app.open_file(&path),
        Some(TreeAction::NewFileIn(dir)) => {
            let rel = app.files.relative(&dir).unwrap_or_default();
            app.windows.file_editor = Some(FileEditor::new_file(&rel));
        }
        Some(TreeAction::CopyPath(rel)) => ui.ctx().copy_text(rel),
        None => {}
    }
}

fn dir_children(ui: &mut Ui, tree: &mut FileTree, dir: &Path, action: &mut Option<TreeAction>) {
    let nodes = match tree.children(dir) {
        Ok(nodes) => nodes,
        Err(err) => {
            ui.colored_label(ui.visuals().error_fg_color, format!("⚠ {err}"));
            return;
        }
    };
    if nodes.is_empty() {
        ui.label(RichText::new("(leer)").small().weak());
    }
    for node in nodes.iter() {
        let rel = tree.relative(&node.path).unwrap_or_default();
        if node.is_dir {
            let response = CollapsingHeader::new(format!("📁 {}", node.name))
                .id_salt(&node.path)
                .show(ui, |ui| dir_children(ui, tree, &node.path, action));
            response.header_response.context_menu(|ui| {
                if ui.button("Neue Datei hier …").clicked() {
                    *action = Some(TreeAction::NewFileIn(node.path.clone()));
                    ui.close();
                }
                if ui.button("Pfad kopieren").clicked() {
                    *action = Some(TreeAction::CopyPath(rel.clone()));
                    ui.close();
                }
            });
        } else {
            let is_selected = tree.selected.as_ref() == Some(&node.path);
            let response = ui.selectable_label(is_selected, format!("📄 {}", node.name));
            if response.clicked() {
                tree.selected = Some(node.path.clone());
                *action = Some(TreeAction::Open(node.path.clone()));
            }
            response.context_menu(|ui| {
                if ui.button("Öffnen").clicked() {
                    *action = Some(TreeAction::Open(node.path.clone()));
                    ui.close();
                }
                if ui.button("Pfad kopieren").clicked() {
                    *action = Some(TreeAction::CopyPath(rel.clone()));
                    ui.close();
                }
            });
        }
    }
}

fn browser_placeholder(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;

    ui.add_enabled_ui(false, |ui| {
        ui.horizontal(|ui| {
            let _ = ui.button("◀");
            let _ = ui.button("▶");
            let _ = ui.button("⟳");
            ui.add(TextEdit::singleline(&mut app.browser_url).desired_width(f32::INFINITY));
        });
    })
    .response
    .on_disabled_hover_text("Browser-Use (CDP) folgt in Meilenstein 5");

    ui.horizontal(|ui| {
        ui.label(RichText::new("●").color(pal.muted));
        ui.label(RichText::new("Nicht verbunden").small().weak());
    });
    ui.add_space(4.0);

    // Platzhalter für die Screenshot-Vorschau.
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, width * 0.62), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, pal.code_bg);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Screenshot-Vorschau\n(Meilenstein 5)",
        FontId::proportional(app.settings.fonts.ui_font_size),
        pal.muted,
    );

    ui.add_space(8.0);
    ui.label(RichText::new("Log").small().weak());
    Frame::new()
        .fill(pal.code_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("[M5] Browser-Use ist noch nicht aktiv.")
                    .font(FontId::monospace(app.settings.fonts.terminal_font_size))
                    .color(pal.text_secondary),
            );
        });
}
