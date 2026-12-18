//! Mittlerer Bereich: Chat-Verlauf und Composer.

use std::rc::Rc;

use aiapp_core::{
    AttachmentKind, ChangeKind, ChangeStatus, FileChange, Message, MessageId, ModelRef, Role,
    ToolRun, ToolState,
};
use aiapp_fs_tools::{CommandRisk, change_diff};
use eframe::egui::{
    self, Align, Button, Frame, Key, Layout, Margin, PopupCloseBehavior, RichText, Spinner, Stroke,
    TextEdit, Ui,
};

use crate::agent::ModelList;
use crate::agent::tools::ToolCall;
use crate::app::AiApp;
use crate::markdown::{self, MdContext};
use crate::style::{Palette, chat_text_style};

/// Höchstzahl angezeigter Modelle je Anbieter (Rest über den Filter).
const MAX_LISTED_MODELS: usize = 150;

enum ChatAction {
    FileChange(MessageId, bool),
    Tool(MessageId, bool),
}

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

    let run = app.agent.run.as_ref().filter(|r| r.session == session.id);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&session.title).heading());
        ui.label(RichText::new(format!("· {project_name}")).weak());
        if let Some(run) = run {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "Schritt {} · {} s",
                        run.steps,
                        run.started.elapsed().as_secs()
                    ))
                    .small()
                    .weak(),
                );
                ui.add(Spinner::new().size(12.0));
            });
        }
    });
    ui.separator();

    let session_id = ui.make_persistent_id(session.id);
    let mut action: Option<ChatAction> = None;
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
                                attachment_list(ui, msg, &pal);
                            });
                    }
                    Role::Assistant => {
                        Frame::new()
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Assistent").small().color(pal.accent));
                                    if let Some(model) = &msg.meta.model {
                                        ui.label(RichText::new(model).small().weak());
                                    }
                                });
                                if !msg.content.trim().is_empty() {
                                    markdown::render(ui, &msg.content, &mut cx);
                                }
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
                            action = Some(ChatAction::FileChange(msg.id, approve));
                        }
                    }
                    Role::Tool if msg.meta.tool.is_some() => {
                        let busy = app.agent.tool_running(msg.id);
                        if let Some(run) = &msg.meta.tool
                            && let Some(approve) = tool_card(
                                ui,
                                &msg.content,
                                run,
                                busy,
                                &mut cx,
                                fonts.terminal_font_size,
                            )
                        {
                            action = Some(ChatAction::Tool(msg.id, approve));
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
                        ui.label(
                            RichText::new(format!("ℹ {}", msg.content))
                                .small()
                                .italics()
                                .color(pal.muted),
                        );
                    }
                }
                ui.add_space(10.0);
            }

            // Laufende Antwort (Streaming)
            if let Some(run) = run.filter(|r| r.streaming) {
                let mut cx = MdContext {
                    pal: &pal,
                    body_size: fonts.chat_font_size,
                    code_size: fonts.code_font_size,
                    highlighter: &mut app.highlighter,
                    id: session_id.with("draft"),
                };
                Frame::new()
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Assistent").small().color(pal.accent));
                            ui.add(Spinner::new().size(12.0));
                            let hint = match &run.tool_hint {
                                Some(tool) => format!("bereitet {tool} vor …"),
                                None if run.draft.is_empty() => "denkt nach …".to_owned(),
                                None => "schreibt …".to_owned(),
                            };
                            ui.label(RichText::new(hint).small().weak());
                        });
                        if !run.draft.is_empty() {
                            markdown::render(ui, &run.draft, &mut cx);
                        }
                    });
            }
        });

    match action {
        Some(ChatAction::FileChange(message, approve)) => app.resolve_file_change(message, approve),
        Some(ChatAction::Tool(message, approve)) => app.approve_tool(message, approve),
        None => {}
    }
}

fn attachment_list(ui: &mut Ui, msg: &Message, pal: &Palette) {
    if msg.meta.attachments.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for a in &msg.meta.attachments {
            let icon = match a.kind {
                AttachmentKind::Image => "🖼",
                AttachmentKind::Text => "📎",
            };
            ui.label(
                RichText::new(format!("{icon} {}", a.name))
                    .small()
                    .color(pal.text_secondary),
            );
        }
    });
}

/// Karte für einen Werkzeugaufruf. Liefert `Some(true)` für „Ausführen“,
/// `Some(false)` für „Ablehnen“.
fn tool_card(
    ui: &mut Ui,
    text: &str,
    run: &ToolRun,
    busy: bool,
    cx: &mut MdContext<'_>,
    terminal_size: f32,
) -> Option<bool> {
    let pal = *cx.pal;
    let mut decision = None;
    let is_command = run.name == "run_command";
    let border = if run.state == ToolState::AwaitingApproval {
        pal.warning
    } else {
        pal.border
    };
    Frame::new()
        .stroke(Stroke::new(1.0, border))
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let icon = match run.name.as_str() {
                    "read_file" => "📄",
                    "list_files" => "📁",
                    "search" => "🔍",
                    "run_command" => "⌨",
                    name if name.starts_with("browser_") => "🌐",
                    _ => "🔧",
                };
                ui.label(
                    RichText::new(format!("{icon} {}", run.name))
                        .small()
                        .color(pal.accent),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (label, color) = match run.state {
                        ToolState::AwaitingApproval => ("wartet auf Freigabe", pal.warning),
                        ToolState::Running => ("läuft …", pal.info),
                        ToolState::Done => ("✔ fertig", pal.success),
                        ToolState::Failed => ("⚠ Fehler", pal.error),
                        ToolState::Rejected => ("✖ abgelehnt", pal.muted),
                        ToolState::Cancelled => ("⏹ abgebrochen", pal.muted),
                    };
                    ui.label(RichText::new(label).small().color(color));
                    if run.state == ToolState::Running && busy {
                        ui.add(Spinner::new().size(12.0));
                    }
                });
            });
            markdown::render(ui, text, cx);

            if run.state == ToolState::AwaitingApproval {
                if is_command
                    && let Ok(ToolCall::RunCommand { command, .. }) =
                        ToolCall::parse(&run.name, &run.arguments)
                {
                    match aiapp_fs_tools::classify(&command) {
                        CommandRisk::ReadOnly => {
                            ui.label(
                                RichText::new("Rein lesender Befehl")
                                    .small()
                                    .color(pal.success),
                            );
                        }
                        CommandRisk::Critical(reasons) => {
                            for reason in reasons {
                                ui.label(
                                    RichText::new(format!("⚠ {reason}"))
                                        .small()
                                        .color(pal.warning),
                                );
                            }
                        }
                    }
                }
                ui.horizontal(|ui| {
                    let run_button = Button::new(RichText::new("▶ Ausführen").color(pal.on_accent))
                        .fill(pal.accent);
                    if ui.add(run_button).clicked() {
                        decision = Some(true);
                    }
                    if ui.button("✖ Ablehnen").clicked() {
                        decision = Some(false);
                    }
                });
            }

            if let Some(result) = &run.result {
                if is_command {
                    markdown::terminal_block(
                        ui,
                        "Ausgabe",
                        result,
                        &pal,
                        terminal_size,
                        cx.id.with("out"),
                    );
                } else {
                    egui::CollapsingHeader::new(RichText::new("Ergebnis").small())
                        .id_salt(cx.id.with("result"))
                        .default_open(run.state != ToolState::Done)
                        .show(ui, |ui| {
                            markdown::terminal_block(
                                ui,
                                &run.name,
                                result,
                                &pal,
                                terminal_size,
                                cx.id.with("res"),
                            );
                        });
                }
            }
        });
    decision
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
    let mut stop = false;
    let mut pick: Option<bool> = None;
    let mut remove: Option<usize> = None;
    let mut mic = false;
    let mut mic_cancel = false;
    let running = app.agent.run.is_some();
    let recording = app.speech.recording_state();
    if recording.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(60));
    }

    Frame::new()
        .fill(pal.input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(10)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            if !app.composer.attachments.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (i, a) in app.composer.attachments.iter().enumerate() {
                        let icon = match a.kind {
                            AttachmentKind::Image => "🖼",
                            AttachmentKind::Text => "📎",
                        };
                        Frame::new()
                            .fill(pal.panel)
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(format!("{icon} {}", a.name)).small());
                                if ui.small_button("✖").on_hover_text("Entfernen").clicked() {
                                    remove = Some(i);
                                }
                            });
                    }
                });
                ui.add_space(4.0);
            }

            let hint = if app.settings.model.is_none() {
                "Erst unten ein Modell wählen …"
            } else {
                "Nachricht schreiben …  (Strg+Enter sendet)"
            };
            let edit = TextEdit::multiline(&mut app.composer.text)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .frame(Frame::new())
                .font(chat_text_style())
                .hint_text(hint);
            let response = ui.add(edit);
            if response.has_focus()
                && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))
            {
                send = true;
            }

            ui.horizontal(|ui| {
                model_picker(app, ui);

                if ui
                    .button("🖼 Bild")
                    .on_hover_text("Bilder anhängen (nur für Vision-Modelle)")
                    .clicked()
                {
                    pick = Some(true);
                }
                if ui
                    .button("📎 Datei")
                    .on_hover_text("Textdateien anhängen")
                    .clicked()
                {
                    pick = Some(false);
                }
                if let Some((level, elapsed, full)) = recording {
                    let secs = elapsed.as_secs();
                    let button = Button::new(
                        RichText::new(format!("⏺ {}:{:02}", secs / 60, secs % 60))
                            .color(pal.on_accent),
                    )
                    .fill(pal.error);
                    if ui
                        .add(button)
                        .on_hover_text("Aufnahme beenden und transkribieren")
                        .clicked()
                        || full
                    {
                        mic = true;
                    }
                    ui.add(
                        egui::ProgressBar::new((level * 4.0).clamp(0.0, 1.0))
                            .desired_width(60.0)
                            .desired_height(6.0),
                    );
                    if ui.small_button("✖").on_hover_text("Aufnahme verwerfen").clicked() {
                        mic_cancel = true;
                    }
                } else if app.speech.transcribing {
                    ui.add(Spinner::new().size(14.0));
                    ui.label(RichText::new("transkribiere …").small().weak());
                } else {
                    let engine = app.settings.speech.engine.label();
                    if ui
                        .button("🎤")
                        .on_hover_text(format!(
                            "Spracheingabe – {engine}\nDer Text landet im Eingabefeld und wird nicht automatisch gesendet."
                        ))
                        .clicked()
                    {
                        mic = true;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        let button = Button::new(RichText::new("⏹ Stopp").color(pal.on_accent))
                            .fill(pal.error);
                        if ui
                            .add(button)
                            .on_hover_text(
                                "Anfrage, laufende Befehle und offene Freigaben abbrechen",
                            )
                            .clicked()
                        {
                            stop = true;
                        }
                    } else {
                        let can_send = !app.composer.text.trim().is_empty()
                            || !app.composer.attachments.is_empty();
                        let button = Button::new(RichText::new("Senden").color(pal.on_accent))
                            .fill(pal.accent);
                        if ui.add_enabled(can_send, button).clicked() {
                            send = true;
                        }
                    }
                });
            });
        });

    if let Some(i) = remove
        && i < app.composer.attachments.len()
    {
        app.composer.attachments.remove(i);
    }
    if let Some(images) = pick {
        app.pick_attachments(images);
    }
    if mic_cancel {
        app.cancel_recording();
    } else if mic {
        app.toggle_recording();
    }
    if stop {
        app.cancel_run();
    } else if send {
        app.send_message();
    }
}

/// Modellauswahl: alle aktiven Anbieter mit ihren (live geladenen) Modellen.
fn model_picker(app: &mut AiApp, ui: &mut Ui) {
    let pal = app.pal;
    let label = app
        .settings
        .model
        .as_ref()
        .map(|m| m.model_id.clone())
        .unwrap_or_else(|| "Modell wählen …".into());
    let short: String = if label.chars().count() > 36 {
        format!("{}…", label.chars().take(35).collect::<String>())
    } else {
        label
    };
    let providers: Vec<(String, String)> = app
        .settings
        .providers
        .iter()
        .filter(|p| p.enabled)
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();

    let mut chosen: Option<ModelRef> = None;
    let mut refresh: Option<String> = None;
    let models = &app.agent.models;
    let current = &app.settings.model;
    let filter_text = &mut app.composer.model_filter;

    let response = egui::ComboBox::from_id_salt("model_select")
        .selected_text(short)
        .width(240.0)
        .height(440.0)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(380.0);
            ui.add(
                TextEdit::singleline(filter_text)
                    .hint_text("Filtern, z. B. claude, gpt, vision …")
                    .desired_width(f32::INFINITY),
            );
            let filter = filter_text.trim().to_lowercase();
            if providers.is_empty() {
                ui.label(
                    RichText::new("Kein Anbieter aktiv – Einstellungen → API-Anbieter")
                        .color(pal.warning),
                );
            }
            for (pid, name) in &providers {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).strong());
                    if ui
                        .small_button("↻")
                        .on_hover_text("Liste neu laden")
                        .clicked()
                    {
                        refresh = Some(pid.clone());
                    }
                });
                match models.get(pid) {
                    None | Some(ModelList::Loading) => {
                        ui.horizontal(|ui| {
                            ui.add(Spinner::new().size(12.0));
                            ui.label(RichText::new("lädt …").weak());
                        });
                    }
                    Some(ModelList::Failed(e)) => {
                        ui.label(RichText::new(e).small().color(pal.error));
                    }
                    Some(ModelList::Ready(list)) => {
                        let mut shown = 0;
                        for m in list.iter().filter(|m| {
                            filter.is_empty()
                                || m.id.to_lowercase().contains(&filter)
                                || m.name.to_lowercase().contains(&filter)
                                || (filter == "vision" && m.supports_images == Some(true))
                        }) {
                            if shown >= MAX_LISTED_MODELS {
                                ui.label(
                                    RichText::new("… weitere – Filter verwenden").small().weak(),
                                );
                                break;
                            }
                            shown += 1;
                            let selected = current
                                .as_ref()
                                .is_some_and(|c| c.provider_id == *pid && c.model_id == m.id);
                            let mut text = m.id.clone();
                            if m.supports_images == Some(true) {
                                text.push_str("  🖼");
                            }
                            if m.supports_tools == Some(false) {
                                text.push_str("  (ohne Werkzeuge)");
                            }
                            let mut hover = m.name.clone();
                            if let Some(ctx) = m.context_length {
                                hover.push_str(&format!("\nKontext: {} Tokens", ctx));
                            }
                            if ui
                                .selectable_label(selected, text)
                                .on_hover_text(hover)
                                .clicked()
                            {
                                chosen = Some(ModelRef {
                                    provider_id: pid.clone(),
                                    model_id: m.id.clone(),
                                });
                                ui.close();
                            }
                        }
                        if shown == 0 {
                            ui.label(RichText::new("Keine Treffer").small().weak());
                        }
                    }
                }
                ui.separator();
            }
        });

    if response.inner.is_some() {
        for (pid, _) in &providers {
            app.ensure_models(pid);
        }
    }
    if let Some(pid) = refresh {
        app.refresh_models(&pid);
    }
    if let Some(model) = chosen {
        app.settings.model = Some(model);
        app.composer.model_filter.clear();
    }
}
