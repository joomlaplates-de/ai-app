//! Datei ansehen, bearbeiten oder neu anlegen.
//!
//! Gespeichert wird hier nichts: „Änderung prüfen“ erzeugt einen
//! Vorschlag mit Diff im Chat, der dort freigegeben werden muss.

use std::path::Path;

use eframe::egui::{self, Button, FontId, Label, RichText, ScrollArea, TextEdit, TextStyle};

use crate::app::AiApp;
use crate::highlight;

/// Ab dieser Größe wird in der Ansicht auf Highlighting verzichtet.
const HIGHLIGHT_LIMIT: usize = 256 * 1024;

pub struct FileEditor {
    pub rel_path: String,
    pub is_new: bool,
    original: String,
    pub content: String,
    pub editing: bool,
    pub sensitive: bool,
    pub error: Option<String>,
}

impl FileEditor {
    pub fn existing(rel_path: String, content: String, sensitive: bool) -> Self {
        Self {
            rel_path,
            is_new: false,
            original: content.clone(),
            content,
            editing: false,
            sensitive,
            error: None,
        }
    }

    /// Neue Datei in einem Ordner (relativ zum Projekt, leer = Projektordner).
    pub fn new_file(dir_rel: &str) -> Self {
        let rel_path = if dir_rel.is_empty() {
            "neue-datei.txt".to_owned()
        } else {
            format!("{dir_rel}/neue-datei.txt")
        };
        Self {
            rel_path,
            is_new: true,
            original: String::new(),
            content: String::new(),
            editing: true,
            sensitive: false,
            error: None,
        }
    }

    fn language(&self) -> String {
        Path::new(&self.rel_path)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

pub fn show(app: &mut AiApp, ctx: &egui::Context) {
    let Some(editor) = app.windows.file_editor.as_mut() else {
        return;
    };
    let pal = app.pal;
    let code_font = FontId::monospace(app.settings.fonts.code_font_size);
    let mut open = true;
    let mut propose = false;
    let title = if editor.is_new {
        "Neue Datei".to_owned()
    } else {
        format!("Datei · {}", editor.rel_path)
    };

    egui::Window::new(title)
        .id(egui::Id::unique("file_editor"))
        .open(&mut open)
        .default_size([760.0, 580.0])
        .resizable(true)
        .show(ctx, |ui| {
            if editor.is_new {
                ui.horizontal(|ui| {
                    ui.label("Pfad im Projekt:");
                    ui.add(
                        TextEdit::singleline(&mut editor.rel_path)
                            .desired_width(f32::INFINITY)
                            .font(TextStyle::Monospace),
                    );
                });
            } else if editor.sensitive {
                ui.colored_label(
                    pal.warning,
                    "⚠ Diese Datei enthält möglicherweise vertrauliche Daten (Schlüssel, Passwörter).",
                );
            }
            ui.separator();

            let reserved = 64.0;
            let height = (ui.available_height() - reserved).max(120.0);
            if editor.editing {
                ScrollArea::vertical()
                    .id_salt("file_edit_scroll")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut editor.content)
                                .code_editor()
                                .font(code_font.clone())
                                .desired_width(f32::INFINITY)
                                .desired_rows(24),
                        );
                    });
            } else {
                ScrollArea::both()
                    .id_salt("file_view_scroll")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if editor.content.len() <= HIGHLIGHT_LIMIT {
                            let spans = app.highlighter.spans(&editor.content, &editor.language());
                            let job = highlight::layout_job(&editor.content, &spans, &code_font);
                            ui.add(Label::new(job).extend());
                        } else {
                            ui.add(
                                Label::new(RichText::new(&editor.content).font(code_font.clone()))
                                    .extend(),
                            );
                        }
                    });
            }

            ui.separator();
            ui.horizontal(|ui| {
                if editor.editing {
                    let changed = editor.is_new || editor.content != editor.original;
                    if ui
                        .add_enabled(changed, Button::new("Änderung prüfen (Diff im Chat)"))
                        .clicked()
                    {
                        propose = true;
                    }
                    if !editor.is_new && ui.button("Zurücksetzen").clicked() {
                        editor.content = editor.original.clone();
                    }
                } else if ui.button("✏ Bearbeiten").clicked() {
                    editor.editing = true;
                }
                if let Some(err) = &editor.error {
                    ui.colored_label(pal.error, err);
                }
            });
            ui.label(
                RichText::new("Es wird nichts geschrieben, bevor du den Vorschlag im Chat freigibst.")
                    .small()
                    .weak(),
            );
        });

    if !open {
        app.windows.file_editor = None;
        return;
    }
    if propose {
        let rel = editor.rel_path.trim().to_owned();
        let content = editor.content.clone();
        match app.propose_file_write(&rel, &content) {
            Ok(()) => app.windows.file_editor = None,
            Err(e) => {
                if let Some(editor) = app.windows.file_editor.as_mut() {
                    editor.error = Some(e);
                }
            }
        }
    }
}
