//! Einstellungsfenster: getrennte Schriftgrößen.

use aiapp_core::FontSizes;
use eframe::egui::{self, FontId, Grid, RichText, Slider};

use crate::app::AiApp;

pub fn show(app: &mut AiApp, ctx: &egui::Context) {
    let mut open = app.windows.settings_open;
    egui::Window::new("Einstellungen")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .show(ctx, |ui| {
            ui.heading("Schriftgrößen");
            ui.add_space(4.0);

            let fonts = &mut app.settings.fonts;
            let range = FontSizes::MIN..=FontSizes::MAX;
            Grid::new("font_sizes")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, label: &str, key: &str, value: &mut f32| {
                        ui.label(label).on_hover_text(key);
                        ui.add(Slider::new(value, range.clone()).step_by(0.5).suffix(" pt"));
                        ui.end_row();
                    };
                    row(ui, "Oberfläche", "ui_font_size", &mut fonts.ui_font_size);
                    row(ui, "Chat-Text", "chat_font_size", &mut fonts.chat_font_size);
                    row(ui, "Code", "code_font_size", &mut fonts.code_font_size);
                    row(
                        ui,
                        "Terminal",
                        "terminal_font_size",
                        &mut fonts.terminal_font_size,
                    );
                });

            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Vorschau").small().weak());
            let f = *fonts;
            ui.label(
                RichText::new("Chat: Der schnelle braune Fuchs.")
                    .font(FontId::proportional(f.chat_font_size)),
            );
            ui.label(
                RichText::new("Code: fn main() { println!(\"ai-app\"); }")
                    .font(FontId::monospace(f.code_font_size)),
            );
            ui.label(
                RichText::new("Terminal: $ cargo check")
                    .font(FontId::monospace(f.terminal_font_size)),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Standard wiederherstellen").clicked() {
                    *fonts = FontSizes::default();
                }
            });
            ui.label(
                RichText::new("Einstellungen werden ab Meilenstein 2 dauerhaft gespeichert.")
                    .small()
                    .weak(),
            );
        });
    app.windows.settings_open = open;
}
