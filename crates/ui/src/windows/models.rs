//! Einstellungen → Modelle: Modelle aller Anbieter durchsuchen und Favoriten
//! verwalten. Favoriten erscheinen oben in der Modellauswahl des Composers.

use aiapp_api::ModelInfo;
use aiapp_core::ModelRef;
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Spinner, TextEdit, Ui};

use crate::agent::ModelList;
use crate::app::AiApp;

/// Höchstzahl angezeigter Suchtreffer (über alle Anbieter).
const MAX_RESULTS: usize = 300;

/// Zustand des Tabs (Suche, Filter, manuelles Hinzufügen).
#[derive(Default)]
pub struct ModelsTab {
    pub query: String,
    /// `None` = alle aktiven Anbieter.
    pub provider: Option<String>,
    pub only_vision: bool,
    pub only_tools: bool,
    pub manual_provider: Option<String>,
    pub manual_id: String,
}

/// Passt ein Modell zum Suchtext? Mehrere Wörter müssen alle vorkommen;
/// „vision“ findet auch Modelle mit Bildeingabe.
pub fn matches(m: &ModelInfo, filter: &str) -> bool {
    let id = m.id.to_lowercase();
    let name = m.name.to_lowercase();
    filter.split_whitespace().all(|word| {
        id.contains(word)
            || name.contains(word)
            || (word == "vision" && m.supports_images == Some(true))
    })
}

/// Kurze Hinweise hinter dem Modellnamen.
pub fn badges(m: &ModelInfo) -> String {
    let mut text = String::new();
    if m.supports_images == Some(true) {
        text.push_str("  🖼");
    }
    if m.supports_tools == Some(false) {
        text.push_str("  (ohne Werkzeuge)");
    }
    text
}

/// Tooltip mit Name und Kontextlänge.
pub fn hover(m: &ModelInfo) -> String {
    let mut text = m.name.clone();
    if let Some(ctx) = m.context_length {
        text.push_str(&format!("\nKontext: {} Tokens", format_tokens(ctx)));
    }
    text
}

pub fn format_tokens(n: u64) -> String {
    if n >= 1_000_000 && n.is_multiple_of(1_000_000) {
        format!("{}M", n / 1_000_000)
    } else if n >= 1_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}

/// Öffnet die Einstellungen direkt auf diesem Tab.
pub fn open(app: &mut AiApp) {
    app.windows.settings_open = true;
    app.windows.settings_tab = super::SettingsTab::Models;
}

enum Action {
    Use(ModelRef),
    Toggle(ModelRef),
    Move(usize, isize),
    RefreshAll,
}

pub fn show(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    let providers: Vec<(String, String)> = app
        .settings
        .providers
        .iter()
        .filter(|p| p.enabled)
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();
    for (pid, _) in &providers {
        app.ensure_models(pid);
    }
    let provider_name = |id: &str| {
        providers
            .iter()
            .find(|(pid, _)| pid == id)
            .map(|(_, name)| name.clone())
    };
    let mut action: Option<Action> = None;

    // ------------------------------------------------------------------
    // Favoriten
    // ------------------------------------------------------------------
    ui.heading("⭐ Favoriten");
    ui.label(
        RichText::new(
            "Erscheinen oben in der Modellauswahl unter dem Eingabefeld – in dieser Reihenfolge.",
        )
        .small()
        .color(pal.text_secondary),
    );
    ui.add_space(4.0);
    let favorites = app.settings.favorite_models.clone();
    if favorites.is_empty() {
        ui.label(RichText::new("Noch keine Favoriten – unten in der Suche auf ☆ klicken.").weak());
    }
    let count = favorites.len();
    for (i, fav) in favorites.iter().enumerate() {
        let info = app.model_info(fav).cloned();
        let active = app.settings.model.as_ref() == Some(fav);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(i > 0, Button::new("▲").small())
                .on_hover_text("Nach oben")
                .clicked()
            {
                action = Some(Action::Move(i, -1));
            }
            if ui
                .add_enabled(i + 1 < count, Button::new("▼").small())
                .on_hover_text("Nach unten")
                .clicked()
            {
                action = Some(Action::Move(i, 1));
            }
            if ui
                .add(Button::new(RichText::new("★").color(pal.warning)).small())
                .on_hover_text("Aus den Favoriten entfernen")
                .clicked()
            {
                action = Some(Action::Toggle(fav.clone()));
            }
            let mut label = RichText::new(&fav.model_id);
            if active {
                label = label.strong();
            }
            let response = ui.label(label);
            if let Some(info) = &info {
                response.on_hover_text(hover(info));
                ui.label(RichText::new(badges(info)).small());
            }
            match provider_name(&fav.provider_id) {
                Some(name) => ui.label(RichText::new(format!("· {name}")).small().weak()),
                None => ui.label(
                    RichText::new(format!("· {} (Anbieter inaktiv)", fav.provider_id))
                        .small()
                        .color(pal.warning),
                ),
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if active {
                    ui.label(RichText::new("✔ aktiv").small().color(pal.success));
                } else if ui.small_button("Verwenden").clicked() {
                    action = Some(Action::Use(fav.clone()));
                }
            });
        });
    }

    ui.add_space(8.0);
    ui.separator();

    // ------------------------------------------------------------------
    // Suche
    // ------------------------------------------------------------------
    ui.heading("🔍 Modelle suchen");
    ui.add_space(4.0);
    let tab = &mut app.windows.models;
    if tab
        .provider
        .as_ref()
        .is_some_and(|p| !providers.iter().any(|(id, _)| id == p))
    {
        tab.provider = None;
    }
    ui.horizontal(|ui| {
        let selected = tab
            .provider
            .as_deref()
            .and_then(provider_name)
            .unwrap_or_else(|| "Alle Anbieter".into());
        egui::ComboBox::from_id_salt("models_provider")
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut tab.provider, None, "Alle Anbieter");
                for (pid, name) in &providers {
                    ui.selectable_value(&mut tab.provider, Some(pid.clone()), name);
                }
            });
        ui.add(
            TextEdit::singleline(&mut tab.query)
                .hint_text("z. B. claude, gpt-5, gemini flash, vision …")
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut tab.only_vision, "nur mit Bildeingabe 🖼");
        ui.checkbox(&mut tab.only_tools, "nur mit Werkzeugen");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .small_button("↻ Listen neu laden")
                .on_hover_text("Modelllisten der Anbieter neu abrufen")
                .clicked()
            {
                action = Some(Action::RefreshAll);
            }
        });
    });

    let filter = tab.query.trim().to_lowercase();
    let (only_vision, only_tools) = (tab.only_vision, tab.only_tools);
    let provider_filter = tab.provider.clone();
    let mut refreshes = Vec::new();
    let mut shown = 0usize;
    let mut total = 0usize;

    ScrollArea::vertical()
        .id_salt("models_results")
        .max_height(340.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if providers.is_empty() {
                ui.label(
                    RichText::new("Kein Anbieter aktiv – Tab „API-Anbieter“").color(pal.warning),
                );
            }
            for (pid, name) in &providers {
                if provider_filter.as_ref().is_some_and(|p| p != pid) {
                    continue;
                }
                ui.add_space(4.0);
                ui.label(RichText::new(name).strong());
                match app.agent.models.get(pid) {
                    None | Some(ModelList::Loading) => {
                        ui.horizontal(|ui| {
                            ui.add(Spinner::new().size(12.0));
                            ui.label(RichText::new("lädt …").weak());
                        });
                    }
                    Some(ModelList::Failed(e)) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(e).small().color(pal.error));
                            if ui.small_button("Erneut").clicked() {
                                refreshes.push(pid.clone());
                            }
                        });
                    }
                    Some(ModelList::Ready(list)) => {
                        let hits: Vec<&ModelInfo> = list
                            .iter()
                            .filter(|m| filter.is_empty() || matches(m, &filter))
                            .filter(|m| !only_vision || m.supports_images == Some(true))
                            .filter(|m| !only_tools || m.supports_tools != Some(false))
                            .collect();
                        total += hits.len();
                        if hits.is_empty() {
                            ui.label(RichText::new("Keine Treffer").small().weak());
                        }
                        for m in hits {
                            if shown >= MAX_RESULTS {
                                break;
                            }
                            shown += 1;
                            let model = ModelRef {
                                provider_id: pid.clone(),
                                model_id: m.id.clone(),
                            };
                            let is_fav = app.settings.is_favorite(&model);
                            ui.horizontal(|ui| {
                                let star = if is_fav {
                                    RichText::new("★").color(pal.warning)
                                } else {
                                    RichText::new("☆").color(pal.muted)
                                };
                                if ui
                                    .add(Button::new(star).small().frame(false))
                                    .on_hover_text(if is_fav {
                                        "Aus den Favoriten entfernen"
                                    } else {
                                        "Zu den Favoriten hinzufügen"
                                    })
                                    .clicked()
                                {
                                    action = Some(Action::Toggle(model.clone()));
                                }
                                ui.label(format!("{}{}", m.id, badges(m)))
                                    .on_hover_text(hover(m));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(ctx) = m.context_length {
                                        ui.label(RichText::new(format_tokens(ctx)).small().weak());
                                    }
                                });
                            });
                        }
                    }
                }
            }
        });
    if total > shown {
        ui.label(
            RichText::new(format!(
                "{shown} von {total} Treffern angezeigt – Suche verfeinern."
            ))
            .small()
            .weak(),
        );
    } else if total > 0 {
        ui.label(RichText::new(format!("{total} Treffer")).small().weak());
    }

    // ------------------------------------------------------------------
    // Manuell hinzufügen
    // ------------------------------------------------------------------
    ui.add_space(6.0);
    egui::CollapsingHeader::new("Modell-ID manuell hinzufügen")
        .id_salt("models_manual")
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Für Modelle, die ein Anbieter nicht in seiner Liste führt \
                     (z. B. lokale Server).",
                )
                .small()
                .color(pal.text_secondary),
            );
            let tab = &mut app.windows.models;
            if tab.manual_provider.is_none() {
                tab.manual_provider = providers.first().map(|(id, _)| id.clone());
            }
            ui.horizontal(|ui| {
                let selected = tab
                    .manual_provider
                    .as_deref()
                    .and_then(provider_name)
                    .unwrap_or_else(|| "Anbieter".into());
                egui::ComboBox::from_id_salt("models_manual_provider")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (pid, name) in &providers {
                            ui.selectable_value(&mut tab.manual_provider, Some(pid.clone()), name);
                        }
                    });
                ui.add(
                    TextEdit::singleline(&mut tab.manual_id)
                        .hint_text("Modell-ID, z. B. anthropic/claude-sonnet-4")
                        .desired_width(260.0),
                );
                let id = tab.manual_id.trim().to_owned();
                let ready = !id.is_empty() && tab.manual_provider.is_some();
                if ui.add_enabled(ready, Button::new("★ Hinzufügen")).clicked()
                    && let Some(pid) = tab.manual_provider.clone()
                {
                    let model = ModelRef {
                        provider_id: pid,
                        model_id: id,
                    };
                    if !app.settings.is_favorite(&model) {
                        action = Some(Action::Toggle(model));
                    }
                    tab.manual_id.clear();
                }
            });
        });

    for pid in refreshes {
        app.refresh_models(&pid);
    }
    match action {
        Some(Action::Use(model)) => app.settings.model = Some(model),
        Some(Action::Toggle(model)) => {
            app.settings.toggle_favorite(&model);
        }
        Some(Action::Move(i, delta)) => app.settings.move_favorite(i, delta),
        Some(Action::RefreshAll) => {
            let ids: Vec<String> = providers
                .iter()
                .map(|(id, _)| id.clone())
                .filter(|id| provider_filter.as_ref().is_none_or(|p| p == id))
                .collect();
            for id in ids {
                app.refresh_models(&id);
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: &str, name: &str, images: Option<bool>) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            name: name.into(),
            context_length: Some(200_000),
            supports_images: images,
            supports_tools: Some(false),
        }
    }

    /// Zeichnet den Tab ohne Fenster (ohne Netzwerk: alle Listen sind vorbelegt).
    #[test]
    fn renders_tab_with_favorites() {
        let dir = tempfile::tempdir().unwrap();
        let paths = aiapp_storage::AppPaths::under(dir.path());
        let secrets = aiapp_storage::SecretStore::file_only(dir.path().join("secrets.json"));
        let ctx = egui::Context::default();
        let mut app = AiApp::with_paths(&ctx, Some(paths), Some(secrets));
        for p in app.settings.providers.clone() {
            let list = vec![
                info("anthropic/claude-sonnet-4", "Claude Sonnet 4", Some(true)),
                info("openai/gpt-5", "GPT-5", None),
            ];
            app.agent.models.insert(p.id, ModelList::Ready(list));
        }
        let pid = app.settings.providers[0].id.clone();
        let fav = ModelRef {
            provider_id: pid,
            model_id: "openai/gpt-5".into(),
        };
        app.settings.toggle_favorite(&fav);
        app.settings.toggle_favorite(&ModelRef {
            provider_id: "geloescht".into(),
            model_id: "x".into(),
        });
        app.windows.models.query = "claude".into();
        app.windows.models.only_vision = true;
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| show(&mut app, ui));
            output.textures_delta.clear();
        }
        assert_eq!(app.settings.favorite_models.len(), 2);
        assert!(
            app.agent
                .models
                .values()
                .all(|l| matches!(l, ModelList::Ready(_)))
        );
    }

    #[test]
    fn filters_and_formats_models() {
        let m = info("anthropic/claude-sonnet-4", "Claude Sonnet 4", Some(true));
        assert!(matches(&m, "claude"));
        assert!(matches(&m, "sonnet anthropic"));
        assert!(matches(&m, "vision"));
        assert!(!matches(&m, "claude gpt"));
        assert!(!matches(&info("x/y", "Y", None), "vision"));
        assert_eq!(badges(&m), "  🖼  (ohne Werkzeuge)");
        assert!(hover(&m).contains("200k"));
        assert_eq!(format_tokens(1_000_000), "1M");
        assert_eq!(format_tokens(1_048_576), "1048k");
        assert_eq!(format_tokens(512), "512");
    }
}
