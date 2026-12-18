//! Browser-Use: Zustand, Aktionen und Darstellung im rechten Panel.
//!
//! Nutzer (Panel) und Agent (Werkzeuge) teilen sich einen [`BrowserHandle`];
//! Aktionen laufen nacheinander auf der Agent-Runtime. Jede Aktion liefert
//! eine aktualisierte Vorschau und einen Log-Eintrag.

use std::collections::VecDeque;

use aiapp_browser::{Action, BrowserConfig, BrowserHandle, Element, Outcome, PageInfo};
use eframe::egui::{
    self, Align, Align2, ColorImage, FontId, Frame, Key, Layout, Margin, RichText, ScrollArea,
    Sense, Spinner, Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui,
};
use tokio::task::JoinHandle;

use aiapp_core::{MessageId, SessionId, ToolState};

use crate::agent::{AgentEvent, tools};
use crate::app::{AiApp, StatusKind};

const MAX_LOG: usize = 200;
const VIEWPORT: (u32, u32) = (1280, 800);

pub enum BrowserEvent {
    Done {
        action: String,
        result: Result<Snapshot, String>,
        from_agent: bool,
    },
    Closed {
        was_running: bool,
    },
}

pub struct Snapshot {
    pub info: PageInfo,
    pub image: Option<ColorImage>,
    pub launched: bool,
    pub elements: Option<Vec<Element>>,
}

impl BrowserEvent {
    /// Wandelt ein Ergebnis um (PNG wird hier – im Hintergrund – dekodiert).
    pub fn from_outcome(
        action: String,
        result: &Result<Outcome, aiapp_browser::BrowserError>,
        from_agent: bool,
    ) -> Self {
        let result = match result {
            Ok(outcome) => Ok(Snapshot {
                info: outcome.info.clone(),
                image: outcome.screenshot.as_deref().and_then(decode_png),
                launched: outcome.launched,
                elements: outcome.elements.clone(),
            }),
            Err(e) => Err(e.to_string()),
        };
        BrowserEvent::Done {
            action,
            result,
            from_agent,
        }
    }
}

fn decode_png(png: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

pub struct LogEntry {
    pub ok: bool,
    pub agent: bool,
    pub text: String,
}

pub struct BrowserState {
    pub handle: BrowserHandle,
    pub url_input: String,
    pub info: Option<PageInfo>,
    /// Bedienelemente aus dem letzten „Seite lesen“ (für Freigabe-Karten).
    pub elements: Vec<Element>,
    preview: Option<(TextureHandle, [usize; 2])>,
    pub log: VecDeque<LogEntry>,
    busy: Option<(String, JoinHandle<()>)>,
}

impl BrowserState {
    pub fn new(config: BrowserConfig) -> Self {
        Self {
            handle: BrowserHandle::new(config),
            url_input: String::new(),
            info: None,
            elements: Vec::new(),
            preview: None,
            log: VecDeque::new(),
            busy: None,
        }
    }

    fn push_log(&mut self, ok: bool, agent: bool, text: String) {
        if self.log.len() >= MAX_LOG {
            self.log.pop_front();
        }
        self.log.push_back(LogEntry { ok, agent, text });
    }
}

impl AiApp {
    pub fn browser_config(&self) -> BrowserConfig {
        BrowserConfig {
            executable: self.settings.browser.executable.clone(),
            profile_dir: self
                .paths
                .as_ref()
                .map(|p| p.browser_profile_dir())
                .unwrap_or_else(|| std::env::temp_dir().join("ai-app-browser-profile")),
            headless: self.settings.browser.headless,
            width: VIEWPORT.0,
            height: VIEWPORT.1,
        }
    }

    /// Aktion aus dem Panel (vom Nutzer ausgelöst – keine Freigabe nötig).
    pub fn browser_action(&mut self, action: Action) {
        if self.browser.busy.is_some() {
            return;
        }
        self.browser.handle.set_config(self.browser_config());
        let handle = self.browser.handle.clone();
        let label = action.describe();
        let task = self.agent.spawn(async move {
            let result = handle.run(action.clone()).await;
            AgentEvent::Browser(BrowserEvent::from_outcome(
                action.describe(),
                &result,
                false,
            ))
        });
        if let Some(task) = task {
            self.browser.busy = Some((label, task));
        }
    }

    /// Beschriftung eines Elements aus dem letzten „Seite lesen“.
    pub fn browser_element_label(&self, index: usize) -> Option<String> {
        self.browser
            .elements
            .iter()
            .find(|e| e.index == index)
            .map(|e| {
                let mut text = e.kind.clone();
                if !e.label.is_empty() {
                    text.push_str(&format!(" „{}“", e.label));
                }
                if let Some(href) = &e.href {
                    text.push_str(&format!(" → {href}"));
                }
                text
            })
    }

    /// Browser-Aktion des Agenten: aktualisiert die Vorschau und liefert das
    /// Ergebnis als [`AgentEvent::ToolDone`].
    pub(crate) fn spawn_agent_browser(
        &mut self,
        sid: SessionId,
        mid: MessageId,
        action: Action,
    ) -> Option<JoinHandle<()>> {
        self.browser.handle.set_config(self.browser_config());
        let handle = self.browser.handle.clone();
        let notify = self.agent.notifier();
        self.agent.spawn(async move {
            let result = handle.run(action.clone()).await;
            notify(AgentEvent::Browser(BrowserEvent::from_outcome(
                action.describe(),
                &result,
                true,
            )));
            let (state, text) = match result {
                Ok(outcome) => (ToolState::Done, outcome.text),
                Err(e) => (ToolState::Failed, e.to_string()),
            };
            AgentEvent::ToolDone {
                session: sid,
                message: mid,
                state,
                result: tools::truncate(text),
            }
        })
    }

    /// Bricht die laufende Panel-Aktion ab.
    pub fn browser_stop(&mut self) {
        if let Some((label, task)) = self.browser.busy.take() {
            task.abort();
            self.browser
                .push_log(false, false, format!("{label}: abgebrochen"));
        }
    }

    pub fn browser_close(&mut self) {
        self.browser_stop();
        let handle = self.browser.handle.clone();
        self.agent.spawn(async move {
            let was_running = handle.close().await;
            AgentEvent::Browser(BrowserEvent::Closed { was_running })
        });
    }

    pub(crate) fn handle_browser_event(&mut self, event: BrowserEvent) {
        match event {
            BrowserEvent::Closed { was_running } => {
                self.browser.info = None;
                self.browser.elements.clear();
                self.browser.preview = None;
                if was_running {
                    self.browser.push_log(true, false, "Chrome beendet".into());
                }
            }
            BrowserEvent::Done {
                action,
                result,
                from_agent,
            } => {
                if !from_agent {
                    self.browser.busy = None;
                }
                match result {
                    Ok(snapshot) => {
                        if snapshot.launched {
                            self.browser.push_log(
                                true,
                                false,
                                "Chrome gestartet (eigenes Profil)".into(),
                            );
                        }
                        self.browser.url_input = snapshot.info.url.clone();
                        self.browser.push_log(
                            true,
                            from_agent,
                            format!("{action} → {}", short(&snapshot.info.url, 70)),
                        );
                        if let Some(image) = snapshot.image {
                            let size = image.resolution();
                            let texture = self.agent.ctx().load_texture(
                                "browser-preview",
                                image,
                                TextureOptions::LINEAR,
                            );
                            self.browser.preview = Some((texture, size));
                        }
                        if let Some(elements) = snapshot.elements {
                            self.browser.elements = elements;
                        } else if self.browser.info.as_ref().map(|i| &i.url)
                            != Some(&snapshot.info.url)
                        {
                            // Neue Seite – alte Nummern gelten nicht mehr.
                            self.browser.elements.clear();
                        }
                        self.browser.info = Some(snapshot.info);
                    }
                    Err(e) => {
                        self.browser
                            .push_log(false, from_agent, format!("{action}: {e}"));
                        if !from_agent {
                            self.set_status(StatusKind::Error, format!("Browser: {e}"));
                        }
                    }
                }
            }
        }
    }
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    } else {
        text.to_owned()
    }
}

/// Browser-Ansicht im rechten Panel.
pub fn show(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    let mut action: Option<Action> = None;
    let mut stop = false;
    let mut close = false;
    let busy = app.browser.busy.as_ref().map(|(label, _)| label.clone());
    let running = app.browser.handle.running();

    ui.horizontal(|ui| {
        ui.add_enabled_ui(busy.is_none(), |ui| {
            if ui.button("◀").on_hover_text("Zurück").clicked() {
                action = Some(Action::Back);
            }
            if ui.button("⟳").on_hover_text("Neu laden").clicked() {
                action = Some(Action::Reload);
            }
            let open = ui.button("Öffnen");
            let edit = ui.add(
                TextEdit::singleline(&mut app.browser.url_input)
                    .hint_text("https://…")
                    .desired_width(f32::INFINITY),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (open.clicked() || enter) && !app.browser.url_input.trim().is_empty() {
                action = Some(Action::Open(app.browser.url_input.trim().to_owned()));
            }
        });
    });

    ui.horizontal(|ui| {
        match (&busy, running) {
            (Some(label), _) => {
                ui.add(Spinner::new().size(12.0));
                ui.label(RichText::new(label).small());
                if ui.small_button("⏹ Stopp").clicked() {
                    stop = true;
                }
            }
            (None, Some(true)) | (None, None) => {
                ui.label(RichText::new("●").color(pal.success));
                let title = app
                    .browser
                    .info
                    .as_ref()
                    .map(|i| {
                        if i.title.is_empty() {
                            i.url.clone()
                        } else {
                            i.title.clone()
                        }
                    })
                    .unwrap_or_else(|| "Verbunden".into());
                ui.label(RichText::new(short(&title, 40)).small());
            }
            (None, Some(false)) => {
                ui.label(RichText::new("●").color(pal.muted));
                ui.label(
                    RichText::new("Nicht gestartet – startet beim ersten Öffnen")
                        .small()
                        .weak(),
                );
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if running != Some(false)
                && ui
                    .small_button("Beenden")
                    .on_hover_text("Chrome schließen")
                    .clicked()
            {
                close = true;
            }
        });
    });
    ui.add_space(4.0);

    // Vorschau (Klick wird an die Seite weitergegeben)
    let width = ui.available_width();
    match &app.browser.preview {
        Some((texture, size)) => {
            let scale = width / size[0] as f32;
            let display = egui::vec2(width, size[1] as f32 * scale);
            let response = ui
                .add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(display)
                        .sense(Sense::click()),
                )
                .on_hover_text("Klick wird an die Seite weitergegeben");
            if response.clicked()
                && busy.is_none()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let rel = (pos - response.rect.min) / scale;
                action = Some(Action::ClickAt(f64::from(rel.x), f64::from(rel.y)));
            }
            ui.horizontal(|ui| {
                ui.add_enabled_ui(busy.is_none(), |ui| {
                    if ui
                        .small_button("▲")
                        .on_hover_text("Nach oben scrollen")
                        .clicked()
                    {
                        action = Some(Action::Scroll { down: false });
                    }
                    if ui
                        .small_button("▼")
                        .on_hover_text("Nach unten scrollen")
                        .clicked()
                    {
                        action = Some(Action::Scroll { down: true });
                    }
                });
            });
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, width * 0.62), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 6.0, pal.code_bg);
            painter.rect_stroke(rect, 6.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Noch keine Seite geöffnet",
                FontId::proportional(app.settings.fonts.ui_font_size),
                pal.muted,
            );
        }
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Log").small().weak());
    Frame::new()
        .fill(pal.code_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt("browser_log")
                .max_height(180.0)
                .stick_to_bottom(true)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let font = FontId::monospace(app.settings.fonts.terminal_font_size);
                    if app.browser.log.is_empty() {
                        ui.label(RichText::new("(leer)").font(font.clone()).color(pal.muted));
                    }
                    for entry in &app.browser.log {
                        let color = if entry.ok {
                            pal.text_secondary
                        } else {
                            pal.error
                        };
                        let who = if entry.agent { "Agent" } else { "Du" };
                        ui.label(
                            RichText::new(format!("{who}: {}", entry.text))
                                .font(font.clone())
                                .color(color),
                        );
                    }
                });
        });
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Eigenes Chrome-Profil der App – deine normalen Chrome-Daten werden nicht verwendet.",
        )
        .small()
        .weak(),
    );

    if stop {
        app.browser_stop();
    }
    if close {
        app.browser_close();
    }
    if let Some(action) = action {
        app.browser_action(action);
    }
}
