//! Ablaufsteuerung des Agenten (läuft im UI-Thread).

use std::path::Path;
use std::time::{Duration, Instant};

use aiapp_api::{ApiClient, ChatRequest, ModelInfo, StreamEvent};
use aiapp_browser::Action;
use aiapp_core::{
    Attachment, AttachmentKind, ChangeStatus, Message, MessageId, MessageMeta, ModelRef,
    ProviderConfig, ProviderKind, Role, SessionId, ToolCallRecord, ToolRun, ToolState,
};
use aiapp_fs_tools::Sandbox;
use base64::Engine;

use super::history::{self, PromptContext};
use super::tools::{self, ToolCall};
use super::{ActiveRun, AgentEvent, ModelList};
use crate::app::{AiApp, StatusKind};

const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_TEXT_ATTACHMENT_BYTES: u64 = 512 * 1024;
const MAX_ATTACHMENTS: usize = 10;

impl AiApp {
    // ------------------------------------------------------------------
    // Modelle
    // ------------------------------------------------------------------

    pub fn provider(&self, id: &str) -> Option<&ProviderConfig> {
        self.settings.providers.iter().find(|p| p.id == id)
    }

    fn api_key(&mut self, provider_id: &str) -> Option<String> {
        let store = self.secrets()?;
        match store.get(provider_id) {
            Ok(key) => key,
            Err(e) => {
                log::warn!("API-Key für {provider_id} nicht lesbar: {e}");
                None
            }
        }
    }

    fn client_for(&mut self, provider: &ProviderConfig) -> Result<ApiClient, String> {
        let key = self.api_key(&provider.id);
        if key.is_none() && provider.kind == ProviderKind::OpenRouter {
            return Err(format!(
                "Kein API-Key für {} hinterlegt (Einstellungen → API-Anbieter)",
                provider.name
            ));
        }
        ApiClient::new(
            &provider.base_url,
            key,
            provider.kind == ProviderKind::OpenRouter,
        )
        .map_err(|e| e.to_string())
    }

    /// Lädt die Modellliste eines Anbieters (neu).
    pub fn refresh_models(&mut self, provider_id: &str) {
        let Some(provider) = self.provider(provider_id).cloned() else {
            return;
        };
        let client = match self.client_for(&provider) {
            Ok(client) => client,
            Err(e) => {
                self.agent
                    .models
                    .insert(provider.id.clone(), ModelList::Failed(e));
                return;
            }
        };
        self.agent
            .models
            .insert(provider.id.clone(), ModelList::Loading);
        let provider_id = provider.id.clone();
        self.agent.spawn(async move {
            let result = client.list_models().await.map_err(|e| e.to_string());
            AgentEvent::Models {
                provider_id,
                result,
            }
        });
    }

    /// Lädt die Modellliste nur, wenn sie noch nicht vorhanden ist.
    pub fn ensure_models(&mut self, provider_id: &str) {
        if !self.agent.models.contains_key(provider_id) {
            self.refresh_models(provider_id);
        }
    }

    pub fn model_info(&self, model: &ModelRef) -> Option<&ModelInfo> {
        self.agent
            .models
            .get(&model.provider_id)?
            .find(&model.model_id)
    }

    // ------------------------------------------------------------------
    // Anhänge
    // ------------------------------------------------------------------

    pub fn pick_attachments(&mut self, images: bool) {
        let mut dialog = rfd::FileDialog::new();
        dialog = if images {
            dialog
                .set_title("Bilder anhängen")
                .add_filter("Bilder", &["png", "jpg", "jpeg", "webp", "gif"])
        } else {
            dialog.set_title("Textdateien anhängen")
        };
        if let Some(dir) = self.workspace.project().and_then(|p| p.path.clone()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(paths) = dialog.pick_files() else {
            return;
        };
        for path in paths {
            if self.composer.attachments.len() >= MAX_ATTACHMENTS {
                self.set_status(
                    StatusKind::Error,
                    format!("Höchstens {MAX_ATTACHMENTS} Anhänge pro Nachricht"),
                );
                break;
            }
            match load_attachment(&path, images) {
                Ok(a) => self.composer.attachments.push(a),
                Err(e) => self.set_status(StatusKind::Error, e),
            }
        }
    }

    // ------------------------------------------------------------------
    // Senden & Schritte
    // ------------------------------------------------------------------

    pub fn send_message(&mut self) {
        if self.agent.run.is_some() {
            self.set_status(StatusKind::Info, "Der Agent arbeitet noch – erst stoppen");
            return;
        }
        let text = self.composer.text.trim().to_owned();
        if text.is_empty() && self.composer.attachments.is_empty() {
            return;
        }
        let Some(model) = self.settings.model.clone() else {
            self.set_status(StatusKind::Error, "Bitte zuerst ein Modell wählen");
            return;
        };
        match self.provider(&model.provider_id) {
            Some(p) if p.enabled => {}
            Some(p) => {
                let name = p.name.clone();
                self.set_status(
                    StatusKind::Error,
                    format!("Anbieter {name} ist deaktiviert (Einstellungen → API-Anbieter)"),
                );
                return;
            }
            None => {
                self.set_status(
                    StatusKind::Error,
                    "Anbieter des Modells existiert nicht mehr",
                );
                return;
            }
        }
        let has_images = self
            .composer
            .attachments
            .iter()
            .any(|a| a.kind == AttachmentKind::Image);
        if has_images && self.model_info(&model).and_then(|m| m.supports_images) == Some(false) {
            self.set_status(
                StatusKind::Error,
                "Das gewählte Modell verarbeitet keine Bilder – bitte ein Vision-Modell wählen",
            );
            return;
        }

        let Some((pi, si)) = self.writable_session() else {
            return;
        };
        let sid = self.workspace.projects[pi].sessions[si].id;
        self.cancel_open_tools(sid, "Skipped: the user sent a new message.");

        let attachments = std::mem::take(&mut self.composer.attachments);
        let message = Message::new(Role::User, text.clone()).with_meta(MessageMeta {
            attachments,
            ..MessageMeta::default()
        });
        self.append_message(sid, message);
        self.composer.text.clear();
        self.title_from_first_message(sid, &text);
        self.start_run(sid, model);
    }

    /// Erste Nachricht einer frischen Session wird zum Titel.
    fn title_from_first_message(&mut self, sid: SessionId, text: &str) {
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        let session = &self.workspace.projects[pi].sessions[si];
        let fresh = session.title.starts_with("Session ") || session.title == "Neue Session";
        let first = session
            .messages
            .iter()
            .filter(|m| m.role == Role::User)
            .count()
            == 1;
        if fresh && first {
            let title: String = text.lines().next().unwrap_or("").chars().take(40).collect();
            if !title.trim().is_empty() {
                self.rename(crate::windows::RenameTarget::Session(sid), &title);
            }
        }
    }

    fn start_run(&mut self, session: SessionId, model: ModelRef) {
        let id = self.agent.next_run_id;
        self.agent.next_run_id += 1;
        self.agent.run = Some(ActiveRun {
            id,
            session,
            model,
            steps: 0,
            streaming: false,
            draft: String::new(),
            tool_hint: None,
            started: Instant::now(),
            task: None,
        });
        self.start_step();
    }

    fn start_step(&mut self) {
        let Some(run) = self.agent.run.as_ref() else {
            return;
        };
        let (run_id, sid, model, steps) = (run.id, run.session, run.model.clone(), run.steps);
        let max = self.settings.agent.max_steps;
        if steps >= max {
            self.finish_run(Some((
                StatusKind::Info,
                format!(
                    "Schrittlimit erreicht ({max} Anfragen) – schreibe „weiter“, um fortzufahren."
                ),
            )));
            return;
        }
        self.load_session_messages(sid);
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            self.finish_run(None);
            return;
        };
        let Some(provider) = self.provider(&model.provider_id).cloned() else {
            self.finish_run(Some((StatusKind::Error, "Anbieter nicht gefunden".into())));
            return;
        };
        let client = match self.client_for(&provider) {
            Ok(client) => client,
            Err(e) => {
                self.finish_run(Some((StatusKind::Error, e)));
                return;
            }
        };

        let supports_tools = self.model_info(&model).and_then(|m| m.supports_tools);
        let project = &self.workspace.projects[pi];
        let folder = project.path.as_ref().filter(|p| p.is_dir());
        let tools_enabled = folder.is_some() && supports_tools != Some(false);
        let browser_tools = self.settings.browser.agent_tools && supports_tools != Some(false);
        let folder_text = folder.map(|p| p.display().to_string());
        let system = history::system_prompt(&PromptContext {
            project_name: &project.name,
            project_path: folder_text.as_deref(),
            tools_enabled,
            browser_tools,
            extra_instructions: &self.settings.agent.extra_instructions,
        });
        let mut tool_definitions = Vec::new();
        if tools_enabled {
            tool_definitions.extend(tools::definitions());
        }
        if browser_tools {
            tool_definitions.extend(tools::browser_definitions());
        }
        let request = ChatRequest {
            model: model.model_id.clone(),
            messages: history::build_messages(system, &project.sessions[si].messages),
            tools: tool_definitions,
            stream: true,
            temperature: None,
        };

        let notify = self.agent.notifier();
        let task = self.agent.spawn(async move {
            let result = client
                .chat_stream(&request, |event| match event {
                    StreamEvent::Text(text) => notify(AgentEvent::Delta { run: run_id, text }),
                    StreamEvent::ToolCallStarted { name } => {
                        notify(AgentEvent::ToolCallStarted { run: run_id, name });
                    }
                })
                .await
                .map_err(|e| e.to_string());
            AgentEvent::StepDone {
                run: run_id,
                result,
            }
        });
        let Some(task) = task else {
            self.finish_run(Some((
                StatusKind::Error,
                "Hintergrund-Runtime nicht verfügbar".into(),
            )));
            return;
        };
        if let Some(run) = self.agent.run.as_mut() {
            run.steps += 1;
            run.streaming = true;
            run.draft.clear();
            run.tool_hint = None;
            run.task = Some(task);
        }
    }

    /// Verarbeitet alle eingegangenen Hintergrund-Meldungen (einmal pro Frame).
    pub fn poll_agent(&mut self) {
        while let Some(event) = self.agent.try_recv() {
            match event {
                AgentEvent::Delta { run, text } => {
                    if let Some(r) = self.agent.run.as_mut().filter(|r| r.id == run) {
                        r.draft.push_str(&text);
                    }
                }
                AgentEvent::ToolCallStarted { run, name } => {
                    if let Some(r) = self.agent.run.as_mut().filter(|r| r.id == run) {
                        r.tool_hint = Some(name);
                    }
                }
                AgentEvent::StepDone { run, result } => {
                    if self.agent.run.as_ref().is_some_and(|r| r.id == run) {
                        self.step_done(result);
                    }
                }
                AgentEvent::ToolDone {
                    session,
                    message,
                    state,
                    result,
                } => self.tool_done(session, message, state, result),
                AgentEvent::Models {
                    provider_id,
                    result,
                } => {
                    let list = match result {
                        Ok(models) => ModelList::Ready(models),
                        Err(e) => {
                            self.set_status(StatusKind::Error, format!("Modellliste: {e}"));
                            ModelList::Failed(e)
                        }
                    };
                    self.agent.models.insert(provider_id, list);
                }
                AgentEvent::Speech(event) => self.handle_speech_event(event),
                AgentEvent::Browser(event) => self.handle_browser_event(event),
            }
        }
    }

    fn step_done(&mut self, result: Result<aiapp_api::StreamResult, String>) {
        let Some(run) = self.agent.run.as_mut() else {
            return;
        };
        run.streaming = false;
        run.task = None;
        run.tool_hint = None;
        let draft = std::mem::take(&mut run.draft);
        let (sid, model) = (run.session, run.model.label());

        let response = match result {
            Ok(response) => response,
            Err(e) => {
                if !draft.trim().is_empty() {
                    self.append_message(sid, assistant_message(draft, Vec::new(), &model));
                }
                self.finish_run(Some((
                    StatusKind::Error,
                    format!("Anfrage fehlgeschlagen: {e}"),
                )));
                return;
            }
        };

        let calls: Vec<ToolCallRecord> = response
            .tool_calls
            .iter()
            .map(|c| ToolCallRecord {
                id: c.id.clone(),
                name: c.function.name.clone(),
                arguments: c.function.arguments.clone(),
            })
            .collect();
        if response.text.trim().is_empty() && calls.is_empty() {
            self.finish_run(Some((
                StatusKind::Error,
                "Das Modell hat eine leere Antwort geliefert.".into(),
            )));
            return;
        }
        self.append_message(sid, assistant_message(response.text, calls.clone(), &model));

        if calls.is_empty() {
            let notice = (response.finish_reason.as_deref() == Some("length")).then(|| {
                (
                    StatusKind::Info,
                    "Antwort wurde wegen des Token-Limits abgeschnitten.".to_owned(),
                )
            });
            self.finish_run(notice);
            return;
        }
        for call in &calls {
            self.begin_tool(sid, call);
        }
        self.check_continue(sid);
    }

    /// Beendet den aktuellen Durchgang; ein Hinweis erscheint im Chat und in der Statuszeile.
    fn finish_run(&mut self, notice: Option<(StatusKind, String)>) {
        let run = self.agent.run.take();
        if let Some((kind, text)) = notice {
            if let Some(run) = &run {
                self.append_message(run.session, Message::new(Role::System, text.clone()));
            }
            self.set_status(kind, text);
        }
    }

    /// Stoppt den Agenten: laufende Anfrage, Befehle und offene Freigaben.
    pub fn cancel_run(&mut self) {
        let Some(mut run) = self.agent.run.take() else {
            return;
        };
        if let Some(task) = run.task.take() {
            task.abort();
        }
        if !run.draft.trim().is_empty() {
            let text = format!("{}\n\n*(abgebrochen)*", run.draft.trim_end());
            self.append_message(
                run.session,
                assistant_message(text, Vec::new(), &run.model.label()),
            );
        }
        self.cancel_open_tools(run.session, "Cancelled by the user.");
        self.set_status(StatusKind::Info, "Agent gestoppt");
    }

    /// Bricht beim Löschen einer Session alles ab, was zu ihr gehört.
    pub fn abort_session_work(&mut self, sid: SessionId) {
        if self.agent.is_running_in(sid)
            && let Some(mut run) = self.agent.run.take()
            && let Some(task) = run.task.take()
        {
            task.abort();
        }
        if let Some((pi, si)) = self.workspace.find_session(sid) {
            let ids: Vec<MessageId> = self.workspace.projects[pi].sessions[si]
                .messages
                .iter()
                .map(|m| m.id)
                .collect();
            for id in ids {
                self.agent.abort_tool(id);
            }
        }
    }

    // ------------------------------------------------------------------
    // Werkzeuge
    // ------------------------------------------------------------------

    fn sandbox_for_session(&self, sid: SessionId) -> Result<Sandbox, String> {
        let (pi, _) = self
            .workspace
            .find_session(sid)
            .ok_or_else(|| "Session nicht gefunden".to_owned())?;
        let path = self.workspace.projects[pi]
            .path
            .clone()
            .ok_or_else(|| "Diesem Projekt ist kein Ordner zugeordnet".to_owned())?;
        Sandbox::new(&path).map_err(|e| e.to_string())
    }

    /// Legt für einen Werkzeugaufruf die Tool-Nachricht an und startet ihn,
    /// sofern keine Freigabe nötig ist.
    fn begin_tool(&mut self, sid: SessionId, call: &ToolCallRecord) {
        let mut run = ToolRun::new(call, ToolState::AwaitingApproval);
        let mut message = Message::new(Role::Tool, String::new());
        let mut execute_now = None;
        let parsed = ToolCall::parse(&call.name, &call.arguments);

        if let Ok(ToolCall::Browser(action)) = &parsed {
            message.content = ToolCall::Browser(action.clone()).summary();
            if !self.settings.browser.agent_tools {
                run.finish(
                    ToolState::Failed,
                    "Browser tools are disabled in the settings.",
                );
            } else {
                match action {
                    Action::Read | Action::Scroll { .. } | Action::Back => {
                        run.state = ToolState::Running;
                        execute_now = Some(ToolCall::Browser(action.clone()));
                    }
                    Action::Open(_) if self.settings.browser.auto_navigate => {
                        run.state = ToolState::Running;
                        execute_now = Some(ToolCall::Browser(action.clone()));
                    }
                    Action::Click(i) | Action::Type { element: i, .. } => {
                        match self.browser_element_label(*i) {
                            Some(label) => {
                                message.content.push_str(&format!("\n\nElement [{i}]: {label}"))
                            }
                            None => message.content.push_str(&format!(
                                "\n\n⚠ Element [{i}] ist aus dem letzten „Seite lesen“ nicht bekannt."
                            )),
                        }
                    }
                    _ => {}
                }
            }
            message.meta.tool = Some(run);
            let mid = message.id;
            self.append_message(sid, message);
            if let Some(tool) = execute_now {
                self.execute_tool(sid, mid, tool);
            }
            return;
        }

        match (parsed, self.sandbox_for_session(sid)) {
            (Err(e), _) => {
                message.content = e.clone();
                run.finish(ToolState::Failed, e);
            }
            (Ok(tool), Err(e)) => {
                message.content = tool.summary();
                run.finish(ToolState::Failed, format!("Not executed: {e}"));
            }
            (Ok(tool), Ok(sb)) => {
                message.content = tool.summary();
                match &tool {
                    ToolCall::ReadFile { path, .. }
                        if aiapp_fs_tools::is_sensitive(Path::new(path)) =>
                    {
                        message.content.push_str(
                            "\n\n⚠ Sensible Datei – der Inhalt geht erst nach deiner Freigabe an das Modell.",
                        );
                    }
                    ToolCall::ReadFile { .. }
                    | ToolCall::ListFiles { .. }
                    | ToolCall::Search { .. } => {
                        run.state = ToolState::Running;
                        execute_now = Some(tool.clone());
                    }
                    ToolCall::WriteFile { path, content } => {
                        match aiapp_fs_tools::propose_write(&sb, path, content) {
                            Ok(change) => message.file_change = Some(change),
                            Err(e) => run.finish(ToolState::Failed, e.to_string()),
                        }
                    }
                    ToolCall::EditFile { path, edits } => {
                        match aiapp_fs_tools::propose_edit(&sb, path, edits) {
                            Ok(change) => message.file_change = Some(change),
                            Err(e) => run.finish(ToolState::Failed, e.to_string()),
                        }
                    }
                    ToolCall::RunCommand { command, .. } => {
                        if self.settings.agent.auto_run_read_only_commands
                            && aiapp_fs_tools::classify(command).is_read_only()
                        {
                            run.state = ToolState::Running;
                            execute_now = Some(tool.clone());
                        }
                    }
                    ToolCall::Browser(_) => {} // oben behandelt
                }
            }
        }

        message.meta.tool = Some(run);
        let mid = message.id;
        self.append_message(sid, message);
        if let Some(tool) = execute_now {
            self.execute_tool(sid, mid, tool);
        }
    }

    /// Führt ein Werkzeug im Hintergrund aus; das Ergebnis kommt als [`AgentEvent::ToolDone`].
    fn execute_tool(&mut self, sid: SessionId, mid: MessageId, tool: ToolCall) {
        if let ToolCall::Browser(action) = tool {
            self.mark_tool_running(sid, mid);
            match self.spawn_agent_browser(sid, mid, action) {
                Some(task) => {
                    self.agent.tool_tasks.insert(mid, task);
                }
                None => self.tool_done(
                    sid,
                    mid,
                    ToolState::Failed,
                    "Hintergrund-Runtime nicht verfügbar".into(),
                ),
            }
            return;
        }
        let sb = match self.sandbox_for_session(sid) {
            Ok(sb) => sb,
            Err(e) => {
                self.tool_done(sid, mid, ToolState::Failed, e);
                return;
            }
        };
        self.mark_tool_running(sid, mid);
        let max_secs = self.settings.agent.command_timeout_secs;
        let task = self.agent.spawn(async move {
            let (state, result) = match tool {
                ToolCall::RunCommand {
                    command,
                    timeout_secs,
                } => {
                    let secs = timeout_secs.unwrap_or(max_secs).clamp(1, max_secs);
                    match aiapp_fs_tools::run_command(&sb, &command, Duration::from_secs(secs))
                        .await
                    {
                        Ok(out) => {
                            let state = if out.success() {
                                ToolState::Done
                            } else {
                                ToolState::Failed
                            };
                            (state, out.render())
                        }
                        Err(e) => (
                            ToolState::Failed,
                            format!("Befehl konnte nicht gestartet werden: {e}"),
                        ),
                    }
                }
                other => {
                    match tokio::task::spawn_blocking(move || other.execute_read_only(&sb)).await {
                        Ok(Ok(text)) => (ToolState::Done, text),
                        Ok(Err(e)) => (ToolState::Failed, e),
                        Err(e) => (ToolState::Failed, format!("Abgebrochen: {e}")),
                    }
                }
            };
            AgentEvent::ToolDone {
                session: sid,
                message: mid,
                state,
                result: tools::truncate(result),
            }
        });
        match task {
            Some(task) => {
                self.agent.tool_tasks.insert(mid, task);
            }
            None => self.tool_done(
                sid,
                mid,
                ToolState::Failed,
                "Hintergrund-Runtime nicht verfügbar".into(),
            ),
        }
    }

    fn mark_tool_running(&mut self, sid: SessionId, mid: MessageId) {
        self.update_message(sid, mid, |m| match m.meta.tool.as_mut() {
            Some(run) if run.state == ToolState::AwaitingApproval => {
                run.state = ToolState::Running;
                true
            }
            _ => false,
        });
    }

    pub(crate) fn tool_done(
        &mut self,
        sid: SessionId,
        mid: MessageId,
        state: ToolState,
        result: String,
    ) {
        self.agent.tool_tasks.remove(&mid);
        let changed = self.update_message(sid, mid, |m| match m.meta.tool.as_mut() {
            Some(run) if !run.state.is_final() => {
                run.finish(state, result);
                true
            }
            _ => false,
        });
        if changed {
            self.files.reload();
            self.check_continue(sid);
        }
    }

    /// Freigabe oder Ablehnung eines wartenden Werkzeugaufrufs (außer Dateiänderungen).
    pub fn approve_tool(&mut self, mid: MessageId, approve: bool) {
        let Some(sid) = self.workspace.session().map(|s| s.id) else {
            return;
        };
        let Some(message) = self
            .workspace
            .session()
            .and_then(|s| s.messages.iter().find(|m| m.id == mid))
            .cloned()
        else {
            return;
        };
        let Some(run) = message.meta.tool.as_ref() else {
            return;
        };
        if run.state != ToolState::AwaitingApproval {
            return;
        }
        if message.file_change.is_some() {
            self.resolve_file_change(mid, approve);
            return;
        }
        if !approve {
            self.tool_done(
                sid,
                mid,
                ToolState::Rejected,
                "The user rejected this action. Do not retry it; ask or choose another way.".into(),
            );
            return;
        }
        match ToolCall::parse(&run.name, &run.arguments) {
            Ok(tool) => self.execute_tool(sid, mid, tool),
            Err(e) => self.tool_done(sid, mid, ToolState::Failed, e),
        }
    }

    /// Nach einer Dateiänderung: Ergebnis des zugehörigen Werkzeugaufrufs setzen.
    pub(crate) fn finish_file_tool(
        &mut self,
        sid: SessionId,
        mid: MessageId,
        status: &ChangeStatus,
        path: &str,
    ) {
        let (state, result) = match status {
            ChangeStatus::Applied => (
                ToolState::Done,
                format!("The user approved the change; {path} was written."),
            ),
            ChangeStatus::Rejected => (
                ToolState::Rejected,
                format!("The user rejected the change to {path}. Do not retry it unchanged."),
            ),
            ChangeStatus::Failed(e) => (ToolState::Failed, format!("Could not write {path}: {e}")),
            ChangeStatus::Pending | ChangeStatus::Expired => return,
        };
        self.tool_done(sid, mid, state, result);
    }

    /// Setzt alle offenen Werkzeugaufrufe einer Session auf „abgebrochen“.
    fn cancel_open_tools(&mut self, sid: SessionId, reason: &str) {
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        let open: Vec<MessageId> = self.workspace.projects[pi].sessions[si]
            .messages
            .iter()
            .filter(|m| m.meta.tool.as_ref().is_some_and(|t| !t.state.is_final()))
            .map(|m| m.id)
            .collect();
        for mid in open {
            self.agent.abort_tool(mid);
            self.update_message(sid, mid, |m| {
                if let Some(change) = m.file_change.as_mut()
                    && change.status == ChangeStatus::Pending
                {
                    change.status = ChangeStatus::Rejected;
                }
                m.meta
                    .tool
                    .as_mut()
                    .is_some_and(|t| t.cancel_if_open(reason))
            });
        }
    }

    /// Startet den nächsten Schritt, sobald alle Aufrufe der letzten Antwort fertig sind.
    fn check_continue(&mut self, sid: SessionId) {
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        let messages = &self.workspace.projects[pi].sessions[si].messages;
        let Some(last) = messages.iter().rposition(|m| m.role == Role::Assistant) else {
            return;
        };
        if messages[last].meta.tool_calls.is_empty() {
            return;
        }
        let after = &messages[last + 1..];
        if after.iter().any(|m| m.role == Role::User) {
            return;
        }
        let runs: Vec<&ToolRun> = after.iter().filter_map(|m| m.meta.tool.as_ref()).collect();
        if runs.iter().any(|t| !t.state.is_final()) {
            return;
        }
        // Vom Nutzer gestoppt → nicht von selbst weitermachen.
        if runs.iter().any(|t| t.state == ToolState::Cancelled) {
            return;
        }
        match &self.agent.run {
            Some(run) if run.session == sid => {
                if !run.streaming {
                    self.start_step();
                }
            }
            Some(_) => self.set_status(
                StatusKind::Info,
                "Ein anderer Agent-Durchgang läuft – diese Session wird nicht automatisch fortgesetzt",
            ),
            None => {
                // Freigabe nach Neustart oder Abbruch: mit dem gewählten Modell fortsetzen.
                match self.settings.model.clone() {
                    Some(model) => self.start_run(sid, model),
                    None => self.set_status(StatusKind::Error, "Bitte zuerst ein Modell wählen"),
                }
            }
        }
    }
}

fn assistant_message(text: String, tool_calls: Vec<ToolCallRecord>, model: &str) -> Message {
    Message::new(Role::Assistant, text).with_meta(MessageMeta {
        tool_calls,
        model: Some(model.to_owned()),
        ..MessageMeta::default()
    })
}

/// Liest eine Datei als Anhang (Bild → Base64, sonst UTF-8-Text).
fn load_attachment(path: &Path, image: bool) -> Result<Attachment, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "datei".into());
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{name}: {e}"))?
        .len();
    let max = if image {
        MAX_IMAGE_BYTES
    } else {
        MAX_TEXT_ATTACHMENT_BYTES
    };
    if size > max {
        return Err(format!(
            "{name} ist zu groß ({} KiB, maximal {} KiB)",
            size / 1024,
            max / 1024
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    if image {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            _ => return Err(format!("{name}: nicht unterstütztes Bildformat")),
        };
        Ok(Attachment {
            name,
            kind: AttachmentKind::Image,
            mime: mime.into(),
            data: base64::engine::general_purpose::STANDARD.encode(&bytes),
        })
    } else {
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return Err(format!("{name} ist keine Textdatei"));
        }
        let text = String::from_utf8(bytes).map_err(|_| format!("{name} ist kein UTF-8-Text"))?;
        Ok(Attachment {
            name,
            kind: AttachmentKind::Text,
            mime: "text/plain".into(),
            data: text,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_attachments() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("a.PNG");
        std::fs::write(&png, [137u8, 80, 78, 71]).unwrap();
        let a = load_attachment(&png, true).unwrap();
        assert_eq!(a.mime, "image/png");
        assert_eq!(a.data, "iVBORw==");

        let txt = dir.path().join("n.txt");
        std::fs::write(&txt, "Grüße").unwrap();
        assert_eq!(load_attachment(&txt, false).unwrap().data, "Grüße");

        let bin = dir.path().join("b.bin");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        assert!(load_attachment(&bin, false).is_err());
        assert!(load_attachment(&txt, true).is_err());
    }
}
