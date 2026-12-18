//! Die festen Bereiche des Fensters.

pub mod center;
pub mod left;
pub mod right;

use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::app::{AiApp, StatusKind};
use crate::windows::ThemeEditor;

pub fn top_bar(app: &mut AiApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("ai-app").strong());
        ui.separator();

        ui.label("Theme:");
        let current = app.active_theme().name.clone();
        egui::ComboBox::from_id_salt("theme_select")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (theme, builtin) in app.themes.all() {
                    let label = if builtin {
                        theme.name.clone()
                    } else {
                        format!("{} (eigenes)", theme.name)
                    };
                    ui.selectable_value(&mut app.settings.theme_id, theme.id.clone(), label);
                }
            });

        if ui.button("🎨 Theme-Editor").clicked() && app.windows.theme_editor.is_none() {
            app.windows.theme_editor = Some(ThemeEditor::from_base(app.active_theme()));
        }
        if ui
            .button("⭐ Modelle")
            .on_hover_text("Modelle suchen und Favoriten festlegen")
            .clicked()
        {
            crate::windows::models::open(app);
        }
        if ui.button("⚙ Einstellungen").clicked() {
            app.windows.settings_open = !app.windows.settings_open;
        }
    });
}

pub fn status_bar(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    ui.horizontal(|ui| {
        if let Some(status) = &app.status {
            let color = match status.kind {
                StatusKind::Info => pal.info,
                StatusKind::Success => pal.success,
                StatusKind::Error => pal.error,
            };
            ui.label(RichText::new(&status.text).small().color(color));
        } else {
            ui.label(RichText::new("Bereit").small().weak());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(concat!("ai-app ", env!("CARGO_PKG_VERSION")))
                    .small()
                    .weak(),
            );
        });
    });
}
