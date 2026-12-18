//! Theme-Editor: Farben anpassen, speichern, exportieren, importieren.

use std::collections::HashMap;
use std::path::PathBuf;

use aiapp_theme::{HexColor, Theme, ThemeMode, is_builtin_id, slugify};
use eframe::egui::{self, CollapsingHeader, Grid, RichText, TextEdit, TextStyle};

use crate::app::{AiApp, StatusKind};

pub struct ThemeEditor {
    pub draft: Theme,
    pub live_preview: bool,
    /// ID automatisch aus dem Namen ableiten, bis sie von Hand geändert wird.
    auto_id: bool,
    /// Eingabepuffer der Hex-Felder (damit halbe Eingaben nicht verloren gehen).
    hex_input: HashMap<String, String>,
    message: Option<(bool, String)>,
}

enum Action {
    LoadBase(String),
    Save { activate: bool },
    Export,
    Import,
}

impl ThemeEditor {
    /// Startet den Editor mit einer Kopie von `base`. Für Presets wird
    /// automatisch eine eigene Variante mit neuer ID angelegt.
    pub fn from_base(base: &Theme) -> Self {
        let mut draft = base.clone();
        let auto_id = is_builtin_id(&base.id);
        if auto_id {
            draft.name = format!("{} (eigene Variante)", base.name);
            draft.id = slugify(&draft.name);
            draft.author = String::new();
        }
        Self {
            draft,
            live_preview: true,
            auto_id,
            hex_input: HashMap::new(),
            message: None,
        }
    }
}

pub fn show(app: &mut AiApp, ctx: &egui::Context) {
    let Some(editor) = app.windows.theme_editor.as_mut() else {
        return;
    };
    let mut open = true;
    let mut action = None;
    let base_choices: Vec<(String, String)> = app
        .themes
        .all()
        .map(|(t, _)| (t.id.clone(), t.name.clone()))
        .collect();
    let pal = app.pal;

    egui::Window::new("Theme-Editor")
        .open(&mut open)
        .default_width(470.0)
        .default_height(680.0)
        .vscroll(true)
        .show(ctx, |ui| {
            // --- Metadaten ---------------------------------------------------
            Grid::new("theme_meta")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Name");
                    if ui.text_edit_singleline(&mut editor.draft.name).changed() && editor.auto_id {
                        editor.draft.id = slugify(&editor.draft.name);
                    }
                    ui.end_row();

                    ui.label("ID")
                        .on_hover_text("Dateiname im Theme-Ordner; nur a–z, 0–9, '-' und '_'");
                    if ui
                        .add(TextEdit::singleline(&mut editor.draft.id).font(TextStyle::Monospace))
                        .changed()
                    {
                        editor.auto_id = false;
                    }
                    ui.end_row();

                    ui.label("Autor");
                    ui.text_edit_singleline(&mut editor.draft.author);
                    ui.end_row();

                    ui.label("Modus");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut editor.draft.mode, ThemeMode::Dark, "Dunkel");
                        ui.radio_value(&mut editor.draft.mode, ThemeMode::Light, "Hell");
                    });
                    ui.end_row();
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut editor.live_preview, "Live-Vorschau");
                egui::ComboBox::from_id_salt("theme_base")
                    .selected_text("Vorlage laden …")
                    .show_ui(ui, |ui| {
                        for (id, name) in &base_choices {
                            if ui.selectable_label(false, name).clicked() {
                                action = Some(Action::LoadBase(id.clone()));
                            }
                        }
                    });
            });
            ui.separator();

            // --- Farben ------------------------------------------------------
            for (group, fields) in editor.draft.colors.groups_mut() {
                CollapsingHeader::new(RichText::new(group).strong())
                    .id_salt(("color_group", group))
                    .default_open(matches!(group, "background" | "text" | "accent"))
                    .show(ui, |ui| {
                        Grid::new(("color_grid", group))
                            .num_columns(3)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for (key, color) in fields {
                                    color_row(ui, &mut editor.hex_input, group, key, color);
                                }
                            });
                    });
            }

            ui.separator();
            // --- Aktionen ----------------------------------------------------
            ui.horizontal_wrapped(|ui| {
                if ui.button("💾 Speichern").clicked() {
                    action = Some(Action::Save { activate: false });
                }
                if ui.button("Speichern & aktivieren").clicked() {
                    action = Some(Action::Save { activate: true });
                }
                if ui.button("Exportieren …").clicked() {
                    action = Some(Action::Export);
                }
                if ui.button("Importieren …").clicked() {
                    action = Some(Action::Import);
                }
            });
            if let Some((ok, text)) = &editor.message {
                let color = if *ok { pal.success } else { pal.error };
                ui.label(RichText::new(text).color(color));
            }
            ui.label(
                RichText::new("Schließen ohne Speichern verwirft die Änderungen.")
                    .small()
                    .weak(),
            );
        });

    if !open {
        app.windows.theme_editor = None;
        return;
    }
    if let Some(action) = action {
        run_action(app, action);
    }
}

fn color_row(
    ui: &mut egui::Ui,
    hex_input: &mut HashMap<String, String>,
    group: &str,
    key: &str,
    color: &mut HexColor,
) {
    ui.label(key).on_hover_text(format!("colors.{group}.{key}"));

    let mut rgb = color.0;
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        color.0 = rgb;
    }

    let buffer = hex_input
        .entry(format!("{group}.{key}"))
        .or_insert_with(|| color.to_hex());
    let valid = HexColor::parse(buffer.trim()).is_ok();
    let mut edit = TextEdit::singleline(buffer)
        .desired_width(80.0)
        .font(TextStyle::Monospace);
    if !valid {
        edit = edit.text_color(ui.visuals().error_fg_color);
    }
    let response = ui.add(edit);
    if response.changed()
        && let Ok(parsed) = HexColor::parse(buffer.trim())
    {
        *color = parsed;
    }
    if !response.has_focus() {
        // Mit dem Farbwähler synchron halten.
        *buffer = color.to_hex();
    }
    ui.end_row();
}

fn run_action(app: &mut AiApp, action: Action) {
    match action {
        Action::LoadBase(id) => {
            let base = app.themes.get_or_default(&id).clone();
            app.windows.theme_editor = Some(ThemeEditor::from_base(&base));
        }
        Action::Save { activate } => save(app, activate),
        Action::Export => export(app),
        Action::Import => import(app),
    }
}

fn set_message(app: &mut AiApp, ok: bool, text: String) {
    if let Some(editor) = app.windows.theme_editor.as_mut() {
        editor.message = Some((ok, text.clone()));
    }
    let kind = if ok {
        StatusKind::Success
    } else {
        StatusKind::Error
    };
    app.set_status(kind, text);
}

fn user_theme_path(app: &AiApp, id: &str) -> Option<PathBuf> {
    app.paths
        .as_ref()
        .map(|p| p.themes_dir().join(format!("{id}.json")))
}

fn save(app: &mut AiApp, activate: bool) {
    let Some(draft) = app.windows.theme_editor.as_ref().map(|e| e.draft.clone()) else {
        return;
    };
    if is_builtin_id(&draft.id) {
        let msg = format!(
            "Die ID {:?} gehört zu einem mitgelieferten Theme – bitte eine andere wählen.",
            draft.id
        );
        return set_message(app, false, msg);
    }
    let Some(path) = user_theme_path(app, &draft.id) else {
        return set_message(app, false, "Kein Konfigurationsordner verfügbar.".into());
    };
    match aiapp_theme::save_file(&draft, &path) {
        Ok(()) => {
            app.themes.upsert_user(draft.clone());
            if activate {
                app.settings.theme_id = draft.id.clone();
            }
            set_message(app, true, format!("Gespeichert: {}", path.display()));
        }
        Err(e) => set_message(app, false, format!("Speichern fehlgeschlagen: {e}")),
    }
}

fn export(app: &mut AiApp) {
    let Some(draft) = app.windows.theme_editor.as_ref().map(|e| e.draft.clone()) else {
        return;
    };
    if let Err(e) = draft.validate() {
        return set_message(app, false, format!("Theme ungültig: {e}"));
    }
    let Some(path) = rfd::FileDialog::new()
        .set_title("Theme exportieren")
        .set_file_name(format!("{}.json", draft.id))
        .add_filter("Theme (JSON)", &["json"])
        .save_file()
    else {
        return;
    };
    match aiapp_theme::save_file(&draft, &path) {
        Ok(()) => set_message(app, true, format!("Exportiert: {}", path.display())),
        Err(e) => set_message(app, false, format!("Export fehlgeschlagen: {e}")),
    }
}

fn import(app: &mut AiApp) {
    let Some(source) = rfd::FileDialog::new()
        .set_title("Theme importieren")
        .add_filter("Theme (JSON)", &["json"])
        .pick_file()
    else {
        return;
    };
    let mut theme = match aiapp_theme::load_file(&source) {
        Ok(theme) => theme,
        Err(e) => return set_message(app, false, format!("Import fehlgeschlagen: {e}")),
    };
    if is_builtin_id(&theme.id) {
        theme.id = format!("{}-import", theme.id);
    }
    let Some(mut target) = user_theme_path(app, &theme.id) else {
        return set_message(app, false, "Kein Konfigurationsordner verfügbar.".into());
    };
    // Vorhandene eigene Themes nie stillschweigend überschreiben.
    let base_id = theme.id.clone();
    let mut n = 2;
    while target.exists() {
        theme.id = format!("{base_id}-{n}");
        n += 1;
        match user_theme_path(app, &theme.id) {
            Some(p) => target = p,
            None => break,
        }
    }
    if let Err(e) = aiapp_theme::save_file(&theme, &target) {
        return set_message(app, false, format!("Import fehlgeschlagen: {e}"));
    }
    app.themes.upsert_user(theme.clone());
    app.windows.theme_editor = Some(ThemeEditor {
        auto_id: false,
        ..ThemeEditor::from_base(&theme)
    });
    set_message(
        app,
        true,
        format!("Importiert als {:?}: {}", theme.id, target.display()),
    );
}
