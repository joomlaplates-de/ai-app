//! Einstellungsfenster: Darstellung, API-Anbieter und Speicherorte.

use std::collections::HashMap;

use aiapp_core::{AgentSettings, FontSizes, ProviderConfig, ProviderKind, SttEngine};
use aiapp_storage::SecretBackend;
use aiapp_stt::Availability;
use eframe::egui::{self, Button, FontId, Frame, Grid, Margin, RichText, Slider, Stroke, TextEdit};

use crate::app::{AiApp, StatusKind};
use crate::speech::CheckState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Providers,
    Models,
    Agent,
    Speech,
    Browser,
    Storage,
}

pub fn show(app: &mut AiApp, ctx: &egui::Context) {
    let mut open = app.windows.settings_open;
    egui::Window::new("Einstellungen")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(600.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let tab = &mut app.windows.settings_tab;
                ui.selectable_value(tab, SettingsTab::Appearance, "Darstellung");
                ui.selectable_value(tab, SettingsTab::Providers, "API-Anbieter");
                ui.selectable_value(tab, SettingsTab::Models, "⭐ Modelle");
                ui.selectable_value(tab, SettingsTab::Agent, "Agent");
                ui.selectable_value(tab, SettingsTab::Speech, "Sprache");
                ui.selectable_value(tab, SettingsTab::Browser, "Browser");
                ui.selectable_value(tab, SettingsTab::Storage, "Speicher");
            });
            ui.separator();
            match app.windows.settings_tab {
                SettingsTab::Appearance => appearance(app, ui),
                SettingsTab::Providers => providers(app, ui),
                SettingsTab::Models => super::models::show(app, ui),
                SettingsTab::Agent => agent(app, ui),
                SettingsTab::Speech => speech(app, ui),
                SettingsTab::Browser => browser(app, ui),
                SettingsTab::Storage => storage(app, ui),
            }
        });
    if !open {
        app.windows.key_inputs.clear();
        app.windows.key_status = None;
    }
    app.windows.settings_open = open;
}

fn appearance(app: &mut AiApp, ui: &mut egui::Ui) {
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
        RichText::new("Terminal: $ cargo check").font(FontId::monospace(f.terminal_font_size)),
    );

    ui.add_space(8.0);
    if ui.button("Standard wiederherstellen").clicked() {
        *fonts = FontSizes::default();
    }
    ui.label(
        RichText::new("Änderungen werden automatisch gespeichert.")
            .small()
            .weak(),
    );
}

enum ProviderAction {
    SaveKey(String),
    DeleteKey(String),
    Remove(usize),
    Add,
}

fn providers(app: &mut AiApp, ui: &mut egui::Ui) {
    let pal = app.pal;

    // Key-Status einmalig abfragen (nicht in jedem Frame den Keyring fragen).
    if app.windows.key_status.is_none() {
        let ids: Vec<String> = app
            .settings
            .providers
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let status: HashMap<String, bool> = match app.secrets() {
            Some(store) => ids
                .into_iter()
                .map(|id| {
                    let has = store.has(&id);
                    (id, has)
                })
                .collect(),
            None => HashMap::new(),
        };
        app.windows.key_status = Some(status);
    }

    match app.secrets_if_open().map(|s| s.backend()) {
        Some(SecretBackend::Keyring) => {
            ui.label(
                RichText::new("🔒 API-Keys liegen im System-Keyring (verschlüsselt).")
                    .color(pal.success),
            );
        }
        Some(SecretBackend::File) => {
            ui.label(
                RichText::new(
                    "⚠ Kein System-Keyring erreichbar – API-Keys liegen unverschlüsselt in \
                     ~/.config/ai-app/secrets.json (nur für deinen Benutzer lesbar, Rechte 0600).",
                )
                .color(pal.warning),
            );
        }
        None => {
            ui.colored_label(pal.error, "Kein Speicherort für API-Keys verfügbar.");
        }
    }
    ui.label(
        RichText::new(
            "Keys werden nie angezeigt und nie in settings.json oder Exporte geschrieben.",
        )
        .small()
        .weak(),
    );
    ui.add_space(6.0);

    let defaults: Vec<String> = ProviderConfig::defaults()
        .into_iter()
        .map(|p| p.id)
        .collect();
    let key_status = app.windows.key_status.clone().unwrap_or_default();
    let mut action = None;

    egui::ScrollArea::vertical()
        .max_height(420.0)
        .show(ui, |ui| {
            for (i, provider) in app.settings.providers.iter_mut().enumerate() {
                Frame::new()
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut provider.enabled, "")
                                .on_hover_text("Anbieter aktiv");
                            ui.add(TextEdit::singleline(&mut provider.name).desired_width(200.0));
                            let kind = match provider.kind {
                                ProviderKind::OpenRouter => "OpenRouter",
                                ProviderKind::OpenAiCompatible => "OpenAI-kompatibel",
                            };
                            ui.label(RichText::new(kind).small().weak());
                        });
                        Grid::new(("provider", i))
                            .num_columns(2)
                            .spacing([10.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Basis-URL");
                                ui.add(
                                    TextEdit::singleline(&mut provider.base_url)
                                        .desired_width(320.0)
                                        .font(egui::TextStyle::Monospace),
                                );
                                ui.end_row();
                                if !provider.base_url_is_valid() {
                                    ui.label("");
                                    ui.colored_label(
                                        pal.error,
                                        "Muss mit http:// oder https:// beginnen",
                                    );
                                    ui.end_row();
                                }

                                ui.label("API-Key");
                                ui.horizontal(|ui| {
                                    let has_key =
                                        key_status.get(&provider.id).copied().unwrap_or(false);
                                    let input = app
                                        .windows
                                        .key_inputs
                                        .entry(provider.id.clone())
                                        .or_default();
                                    let hint = if has_key {
                                        "neuen Key eingeben …"
                                    } else {
                                        "Key eingeben …"
                                    };
                                    ui.add(
                                        TextEdit::singleline(input)
                                            .password(true)
                                            .desired_width(200.0)
                                            .hint_text(hint),
                                    );
                                    if ui
                                        .add_enabled(
                                            !input.trim().is_empty(),
                                            Button::new("Speichern"),
                                        )
                                        .clicked()
                                    {
                                        action = Some(ProviderAction::SaveKey(provider.id.clone()));
                                    }
                                    if has_key {
                                        ui.label(RichText::new("✓ hinterlegt").color(pal.success));
                                        if ui.small_button("Entfernen").clicked() {
                                            action = Some(ProviderAction::DeleteKey(
                                                provider.id.clone(),
                                            ));
                                        }
                                    } else {
                                        ui.label(RichText::new("kein Key").weak());
                                    }
                                });
                                ui.end_row();
                            });
                        if !defaults.contains(&provider.id)
                            && ui.small_button("Anbieter entfernen").clicked()
                        {
                            action = Some(ProviderAction::Remove(i));
                        }
                    });
                ui.add_space(6.0);
            }
        });

    if ui
        .button("+ OpenAI-kompatiblen Anbieter hinzufügen")
        .clicked()
    {
        action = Some(ProviderAction::Add);
    }
    ui.label(
        RichText::new(
            "z. B. lokale Server wie Ollama oder LM Studio (Key optional). Die Modelle erscheinen in der Modellauswahl.",
        )
        .small()
        .weak(),
    );

    if let Some(action) = action {
        run_provider_action(app, action);
    }
}

fn run_provider_action(app: &mut AiApp, action: ProviderAction) {
    match action {
        ProviderAction::SaveKey(id) => {
            let secret = app.windows.key_inputs.remove(&id).unwrap_or_default();
            let result = match app.secrets() {
                Some(store) => store.set(&id, &secret).map_err(|e| e.to_string()),
                None => Err("kein Speicherort verfügbar".into()),
            };
            match result {
                Ok(()) => {
                    set_key_status(app, &id, true);
                    app.set_status(
                        StatusKind::Success,
                        format!("API-Key für „{id}“ gespeichert"),
                    );
                }
                Err(e) => {
                    app.set_status(StatusKind::Error, format!("API-Key nicht gespeichert: {e}"))
                }
            }
        }
        ProviderAction::DeleteKey(id) => {
            let result = match app.secrets() {
                Some(store) => store.delete(&id).map_err(|e| e.to_string()),
                None => Err("kein Speicherort verfügbar".into()),
            };
            match result {
                Ok(()) => {
                    set_key_status(app, &id, false);
                    app.set_status(StatusKind::Info, format!("API-Key für „{id}“ entfernt"));
                }
                Err(e) => app.set_status(StatusKind::Error, format!("API-Key nicht entfernt: {e}")),
            }
        }
        ProviderAction::Remove(index) => {
            if index < app.settings.providers.len() {
                let removed = app.settings.providers.remove(index);
                if let Some(store) = app.secrets() {
                    let _ = store.delete(&removed.id);
                }
                app.windows.key_inputs.remove(&removed.id);
                app.set_status(
                    StatusKind::Info,
                    format!("Anbieter „{}“ entfernt", removed.name),
                );
            }
        }
        ProviderAction::Add => {
            let mut n = 1;
            while app
                .settings
                .providers
                .iter()
                .any(|p| p.id == format!("custom-{n}"))
            {
                n += 1;
            }
            app.settings.providers.push(ProviderConfig {
                id: format!("custom-{n}"),
                name: format!("Eigener Anbieter {n}"),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "http://localhost:11434/v1".into(),
                enabled: true,
            });
        }
    }
}

fn set_key_status(app: &mut AiApp, id: &str, has: bool) {
    if let Some(status) = app.windows.key_status.as_mut() {
        status.insert(id.to_owned(), has);
    }
}

fn browser(app: &mut AiApp, ui: &mut egui::Ui) {
    let pal = app.pal;
    let profile = app.browser_config().profile_dir;
    let found = aiapp_browser::find_executable(&app.settings.browser.executable);
    let b = &mut app.settings.browser;
    ui.heading("Chrome / Chromium");
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Die App startet einen eigenen Browser mit separatem Profil und steuert ihn über das \
             DevTools Protocol (CDP). Deine normalen Chrome-Daten (Logins, Verlauf) werden nicht verwendet.",
        )
        .small()
        .color(pal.text_secondary),
    );
    ui.add_space(6.0);
    Grid::new("browser_settings")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("Programm");
            ui.add(
                TextEdit::singleline(&mut b.executable)
                    .hint_text("leer = automatisch (google-chrome, chromium …)")
                    .desired_width(320.0),
            );
            ui.end_row();
            ui.label("");
            match &found {
                Some(path) => ui.label(
                    RichText::new(format!("✔ {}", path.display()))
                        .small()
                        .color(pal.success),
                ),
                None => ui.label(
                    RichText::new(
                        "✖ Kein Browser gefunden – bitte Chrome oder Chromium installieren",
                    )
                    .small()
                    .color(pal.error),
                ),
            };
            ui.end_row();
            ui.label("Profilordner");
            ui.label(
                RichText::new(profile.display().to_string())
                    .small()
                    .monospace(),
            );
            ui.end_row();
        });
    ui.checkbox(
        &mut b.headless,
        "Ohne Fenster (headless) – nur Vorschau in der App",
    )
    .on_hover_text(
        "Ausgeschaltet öffnet sich ein normales Chrome-Fenster. Gilt ab dem nächsten Start.",
    );

    ui.add_space(10.0);
    ui.heading("Agent");
    ui.add_space(4.0);
    ui.checkbox(
        &mut b.agent_tools,
        "Browser-Werkzeuge für den Agenten anbieten",
    );
    ui.add_enabled_ui(b.agent_tools, |ui| {
        ui.checkbox(&mut b.auto_navigate, "Seiten ohne Rückfrage öffnen")
            .on_hover_text("Lesen und Scrollen laufen immer ohne Rückfrage.");
    });
    ui.label(
        RichText::new("Klicken und Tippen durch den Agenten brauchen immer deine Freigabe.")
            .small()
            .color(pal.text_secondary),
    );
    ui.add_space(10.0);
    if ui.button("Browser beenden").clicked() {
        app.browser_close();
    }
}

fn agent(app: &mut AiApp, ui: &mut egui::Ui) {
    let pal = app.pal;
    let agent = &mut app.settings.agent;
    ui.heading("Freigaben");
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Dateiänderungen erscheinen immer als Diff und werden erst nach deiner Freigabe geschrieben. \
             Lesen, Auflisten und Suchen im Projektordner laufen ohne Rückfrage – außer bei sensiblen \
             Dateien wie .env oder Schlüsseln.",
        )
        .small()
        .color(pal.text_secondary),
    );
    ui.add_space(6.0);
    ui.checkbox(
        &mut agent.auto_run_read_only_commands,
        "Rein lesende Befehle ohne Rückfrage ausführen",
    )
    .on_hover_text(
        "Nur Befehle wie ls, cat, grep, git status/diff/log – ohne Umleitungen oder Befehlsersetzung. \
         Alle anderen Befehle brauchen immer eine Freigabe.",
    );

    ui.add_space(10.0);
    ui.heading("Grenzen");
    ui.add_space(4.0);
    Grid::new("agent_limits")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("Zeitlimit für Befehle");
            ui.add(
                Slider::new(
                    &mut agent.command_timeout_secs,
                    AgentSettings::TIMEOUT_RANGE,
                )
                .logarithmic(true)
                .suffix(" s"),
            );
            ui.end_row();
            ui.label("Max. Anfragen pro Nachricht");
            ui.add(Slider::new(
                &mut agent.max_steps,
                AgentSettings::STEPS_RANGE,
            ));
            ui.end_row();
        });

    ui.add_space(10.0);
    ui.heading("Eigene Anweisungen");
    ui.label(
        RichText::new("Werden an jeden System-Prompt angehängt (z. B. Coding-Standards).")
            .small()
            .color(pal.text_secondary),
    );
    ui.add(
        TextEdit::multiline(&mut agent.extra_instructions)
            .desired_rows(5)
            .desired_width(f32::INFINITY)
            .hint_text("z. B. „Halte dich an die Joomla Coding Standards. Antworte auf Deutsch.“"),
    );
}

fn speech(app: &mut AiApp, ui: &mut egui::Ui) {
    let pal = app.pal;
    let mut check = false;
    let mut pick_model = false;
    let providers: Vec<(String, String)> = app
        .settings
        .providers
        .iter()
        .filter(|p| p.kind != ProviderKind::OpenRouter)
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();

    ui.heading("Engine");
    ui.add_space(4.0);
    let speech = &mut app.settings.speech;
    for engine in SttEngine::ALL {
        ui.horizontal(|ui| {
            ui.radio_value(&mut speech.engine, engine, engine.label());
            match app.speech.checks.get(&engine) {
                Some(CheckState::Running) => {
                    ui.add(egui::Spinner::new().size(12.0));
                }
                Some(CheckState::Done(Availability::Ready)) => {
                    ui.label(RichText::new("✔ bereit").small().color(pal.success));
                }
                Some(CheckState::Done(Availability::Missing(hint))) => {
                    ui.label(
                        RichText::new("✖ nicht eingerichtet")
                            .small()
                            .color(pal.error),
                    )
                    .on_hover_text(hint);
                }
                None => {}
            }
        });
    }
    if let Some(CheckState::Done(Availability::Missing(hint))) =
        app.speech.checks.get(&speech.engine)
    {
        ui.label(RichText::new(hint).small().color(pal.warning));
    }
    ui.horizontal(|ui| {
        if ui.button("Verfügbarkeit prüfen").clicked() {
            check = true;
        }
        ui.label(
            RichText::new("startet lokale Programme kurz, sendet kein Audio")
                .small()
                .weak(),
        );
    });

    ui.add_space(8.0);
    Grid::new("speech_common")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("Sprache");
            ui.add(
                TextEdit::singleline(&mut speech.language)
                    .desired_width(80.0)
                    .hint_text("de"),
            )
            .on_hover_text("ISO-Code wie de oder en; „auto“ erkennt die Sprache selbst");
            ui.end_row();
        });
    ui.checkbox(
        &mut speech.fallback_to_cloud,
        "Bei nicht eingerichteter lokaler Engine auf die Cloud ausweichen",
    )
    .on_hover_text("Aus: Audio verlässt den Rechner nur, wenn „Cloud“ gewählt ist.");

    ui.add_space(10.0);
    ui.heading("Cloud");
    ui.label(
        RichText::new(
            "Nutzt Basis-URL und Key eines API-Anbieters (Endpunkt /audio/transcriptions). \
             Die Aufnahme wird dorthin hochgeladen.",
        )
        .small()
        .color(pal.text_secondary),
    );
    Grid::new("speech_cloud")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("Anbieter");
            let selected = providers
                .iter()
                .find(|(id, _)| *id == speech.cloud_provider_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "– wählen –".into());
            egui::ComboBox::from_id_salt("stt_provider")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, name) in &providers {
                        ui.selectable_value(&mut speech.cloud_provider_id, id.clone(), name);
                    }
                });
            ui.end_row();
            ui.label("Modell");
            ui.add(
                TextEdit::singleline(&mut speech.cloud_model)
                    .hint_text("whisper-1, gpt-4o-mini-transcribe, whisper-large-v3 …"),
            );
            ui.end_row();
        });

    ui.add_space(10.0);
    ui.heading("Lokal");
    Grid::new("speech_local")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("whisper.cpp Programm");
            ui.add(TextEdit::singleline(&mut speech.whisper_cpp_binary).hint_text("whisper-cli"));
            ui.end_row();
            ui.label("whisper.cpp Modell");
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut speech.whisper_cpp_model)
                        .hint_text("~/models/ggml-base.bin")
                        .desired_width(240.0),
                );
                if ui.small_button("…").on_hover_text("Datei wählen").clicked() {
                    pick_model = true;
                }
            });
            ui.end_row();
            ui.label("faster-whisper Python");
            ui.add(
                TextEdit::singleline(&mut speech.faster_whisper_python)
                    .hint_text("python3 oder ~/venv/bin/python"),
            );
            ui.end_row();
            ui.label("faster-whisper Modell");
            ui.add(
                TextEdit::singleline(&mut speech.faster_whisper_model)
                    .hint_text("small, medium, large-v3 …"),
            )
            .on_hover_text("Wird beim ersten Einsatz von faster-whisper heruntergeladen");
            ui.end_row();
            ui.label("Eigener Befehl");
            ui.add(
                TextEdit::singleline(&mut speech.command_template)
                    .hint_text("programm --datei {file} --sprache {lang}"),
            )
            .on_hover_text(
                "Für Blitztext oder andere Tools: bekommt eine 16-kHz-WAV-Datei, \
                 gibt den Text auf stdout aus. Ohne Shell; ohne {file} wird der Pfad angehängt.",
            );
            ui.end_row();
        });

    if pick_model
        && let Some(path) = rfd::FileDialog::new()
            .set_title("whisper.cpp-Modell wählen")
            .add_filter("ggml-Modell", &["bin"])
            .pick_file()
    {
        app.settings.speech.whisper_cpp_model = path.display().to_string();
    }
    if check {
        app.check_stt_engines();
    }
}

fn storage(app: &mut AiApp, ui: &mut egui::Ui) {
    let pal = app.pal;
    let Some(paths) = app.paths.clone() else {
        ui.colored_label(
            pal.error,
            "Kein Home-Verzeichnis – es wird nichts gespeichert.",
        );
        return;
    };
    Grid::new("storage_paths")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            let row = |ui: &mut egui::Ui, label: &str, value: String| {
                ui.label(label);
                ui.add(egui::Label::new(RichText::new(value).monospace()).selectable(true));
                ui.end_row();
            };
            row(
                ui,
                "Einstellungen",
                paths.settings_file().display().to_string(),
            );
            row(ui, "Datenbank", paths.database_file().display().to_string());
            row(
                ui,
                "Eigene Themes",
                paths.themes_dir().display().to_string(),
            );
            row(
                ui,
                "Key-Fallback",
                paths.secrets_file().display().to_string(),
            );
        });
    if !app.db_persistent {
        ui.colored_label(
            pal.error,
            "Die Datenbank konnte nicht geöffnet werden – Daten liegen nur im Arbeitsspeicher.",
        );
    }
    ui.add_space(6.0);
    match app.secrets_if_open().map(|s| s.backend()) {
        Some(backend) => ui.label(format!("API-Keys: {}", backend.label())),
        None => ui.label(
            RichText::new("API-Keys: Speicherort wird beim Öffnen von „API-Anbieter“ geprüft.")
                .weak(),
        ),
    };
    ui.label(
        RichText::new("Alle Daten liegen außerhalb des Projekt-Repositories.")
            .small()
            .weak(),
    );
}
