//! Mittlerer Bereich: Chat-Verlauf und Composer.

use std::rc::Rc;

use aiapp_core::{ChangeKind, ChangeStatus, FileChange, MessageId, Role};
use aiapp_fs_tools::change_diff;
use eframe::egui::{
    self, Align, Button, Frame, Key, Layout, Margin, RichText, Stroke, TextEdit, Ui,
};

use crate::app::AiApp;
use crate::markdown::{self, MdContext};
use crate::mock::MOCK_MODELS;
use crate::style::chat_text_style;

pub fn chat(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    let fonts = app.settings.fonts.clamped();

    let Some(session) = app.workspace.session() else {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("Keine Session ausgewählt – lege links eine neue an.").weak());
        });
        return;
    };
    let project_name = app
        .workspace
        .project()
        .map(|p| p.name.as_str())
        .unwrap_or("");

    ui.horizontal(|ui| {
        ui.label(RichText::new(&session.title).heading());
        ui.label(RichText::new(format!("· {project_name}")).weak());
    });
    ui.separator();

    let session_id = ui.make_persistent_id(session.id);
    let mut resolve: Option<(MessageId, bool)> = None;
    egui::ScrollArea::vertical()
        .id_salt(session_id)
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if session.messages.is_empty() {
                ui.add_space(24.0);
                ui.label(RichText::new("Noch keine Nachrichten.").weak());
            }
            for (i, msg) in session.messages.iter().enumerate() {
                let id = session_id.with(i);
                let mut cx = MdContext {
                    pal: &pal,
                    body_size: fonts.chat_font_size,
                    code_size: fonts.code_font_size,
                    highlighter: &mut app.highlighter,
                    id,
                };
                match msg.role {
                    Role::User => {
                        Frame::new()
                            .fill(pal.input)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(8)
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Du").small().color(pal.muted));
                                markdown::render(ui, &msg.content, &mut cx);
                            });
                    }
                    Role::Assistant => {
                        Frame::new()
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Assistent").small().color(pal.accent));
                                markdown::render(ui, &msg.content, &mut cx);
                            });
                    }
                    Role::Tool if msg.file_change.is_some() => {
                        let diff = app
                            .diff_cache
                            .entry(msg.id)
                            .or_insert_with(|| {
                                Rc::new(
                                    msg.file_change
                                        .as_ref()
                                        .map(change_diff)
                                        .unwrap_or_default(),
                                )
                            })
                            .clone();
                        if let Some(change) = &msg.file_change
                            && let Some(approve) =
                                file_change_card(ui, &msg.content, change, &diff, &mut cx)
                        {
                            resolve = Some((msg.id, approve));
                        }
                    }
                    Role::Tool => {
                        markdown::terminal_block(
                            ui,
                            "Terminal",
                            &msg.content,
                            &pal,
                            fonts.terminal_font_size,
                            id,
                        );
                    }
                    Role::System => {
                        ui.label(RichText::new(&msg.content).small().italics().weak());
                    }
                }
                ui.add_space(10.0);
            }
        });

    if let Some((message, approve)) = resolve {
        app.resolve_file_change(message, approve);
    }
}

/// Karte für eine vorgeschlagene Dateiänderung: Diff + Freigabe-Buttons.
/// Liefert `Some(true)` für „Anwenden“, `Some(false)` für „Verwerfen“.
fn file_change_card(
    ui: &mut Ui,
    text: &str,
    change: &FileChange,
    diff: &str,
    cx: &mut MdContext<'_>,
) -> Option<bool> {
    let pal = *cx.pal;
    let mut decision = None;
    Frame::new()
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let kind = match change.kind {
                    ChangeKind::Create => "Neue Datei",
                    ChangeKind::Modify => "Änderung",
                };
                ui.label(
                    RichText::new(format!("📝 {kind}"))
                        .small()
                        .color(pal.accent),
                );
                ui.label(RichText::new(&change.path).monospace());
            });
            markdown::render(ui, text, cx);
            markdown::code_block(ui, "diff", diff.trim_end_matches('\n'), cx, 0);

            ui.horizontal(|ui| match &change.status {
                ChangeStatus::Pending => {
                    let apply = Button::new(RichText::new("✔ Anwenden").color(pal.on_accent))
                        .fill(pal.accent);
                    if ui.add(apply).clicked() {
                        decision = Some(true);
                    }
                    if ui.button("✖ Verwerfen").clicked() {
                        decision = Some(false);
                    }
                    ui.label(
                        RichText::new("wartet auf Freigabe")
                            .small()
                            .color(pal.warning),
                    );
                }
                ChangeStatus::Applied => {
                    ui.label(RichText::new("✔ Angewendet").color(pal.success));
                }
                ChangeStatus::Rejected => {
                    ui.label(RichText::new("✖ Verworfen").color(pal.muted));
                }
                ChangeStatus::Failed(reason) => {
                    ui.label(RichText::new(format!("⚠ Fehlgeschlagen: {reason}")).color(pal.error));
                }
                ChangeStatus::Expired => {
                    ui.label(
                        RichText::new("Abgelaufen (importiert) – kann nicht angewendet werden")
                            .color(pal.muted),
                    );
                }
            });
        });
    decision
}

pub fn composer(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    let mut send = false;

    Frame::new()
        .fill(pal.input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(10)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let edit = TextEdit::multiline(&mut app.composer.text)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .frame(Frame::new())
                .font(chat_text_style())
                .hint_text("Nachricht schreiben …  (Strg+Enter sendet – Antworten sind in M1 noch Mock)");
            let response = ui.add(edit);
            if response.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))
            {
                send = true;
            }

            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("model_select")
                    .selected_text(&app.composer.model)
                    .show_ui(ui, |ui| {
                        for model in MOCK_MODELS {
                            ui.selectable_value(&mut app.composer.model, (*model).to_owned(), *model);
                        }
                    })
                    .response
                    .on_hover_text("Modellliste kommt ab Meilenstein 3 von OpenRouter / OpenAI-kompatiblen APIs");

                ui.add_enabled(false, Button::new("🖼 Bild"))
                    .on_disabled_hover_text("Bild-Anhänge (Vision) folgen in Meilenstein 3");
                ui.add_enabled(false, Button::new("📎 Datei"))
                    .on_disabled_hover_text("Text-/Datei-Anhänge folgen in Meilenstein 3");
                ui.add_enabled(false, Button::new("🎤"))
                    .on_disabled_hover_text("Speech-to-Text folgt in Meilenstein 4");

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_send = !app.composer.text.trim().is_empty();
                    let button = Button::new(RichText::new("Senden").color(pal.on_accent))
                        .fill(pal.accent);
                    if ui.add_enabled(can_send, button).clicked() {
                        send = true;
                    }
                });
            });
        });

    if send {
        app.send_mock_message();
    }
}
