//! Mittlerer Bereich: Chat-Verlauf und Composer.

use aiapp_core::Role;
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
