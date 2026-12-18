//! Zentraler App-Zustand, Persistenz und Frame-Aufbau.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use aiapp_core::{
    AppSettings, Attachment, ChangeKind, ChangeStatus, FontSizes, Message, MessageId, Project,
    ProjectId, Role, Session, SessionId,
};
use aiapp_fs_tools::{FileNode, Sandbox};
use aiapp_storage::{AppPaths, Database, Imported, SecretStore, export};
use aiapp_theme::{Theme, is_builtin_id};
use eframe::egui;

use crate::agent::Agent;
use crate::browser_panel::BrowserState;
use crate::highlight::Highlighter;
use crate::mock;
use crate::panels;
use crate::speech::Speech;
use crate::style::{self, Palette};
use crate::windows::{self, Windows};

const SETTINGS_SAVE_DELAY: Duration = Duration::from_millis(800);
const MAX_TITLE_CHARS: usize = 200;

// ---------------------------------------------------------------------------
// Themes
// ---------------------------------------------------------------------------

pub struct ThemeLibrary {
    builtin: Vec<Theme>,
    user: Vec<Theme>,
}

impl ThemeLibrary {
    fn load(paths: Option<&AppPaths>) -> (Self, Vec<String>) {
        let builtin = aiapp_theme::builtin_themes();
        let mut errors = Vec::new();
        let mut user = Vec::new();
        if let Some(paths) = paths {
            let (themes, load_errors) = aiapp_theme::load_dir(&paths.themes_dir());
            for (path, err) in load_errors {
                errors.push(format!("{}: {err}", path.display()));
            }
            for theme in themes {
                if is_builtin_id(&theme.id) {
                    errors.push(format!(
                        "Theme-ID {:?} ist für ein mitgeliefertes Theme reserviert und wurde übersprungen",
                        theme.id
                    ));
                } else {
                    user.push(theme);
                }
            }
        }
        (Self { builtin, user }, errors)
    }

    pub fn all(&self) -> impl Iterator<Item = (&Theme, bool)> {
        self.builtin
            .iter()
            .map(|t| (t, true))
            .chain(self.user.iter().map(|t| (t, false)))
    }

    /// Theme nach ID; fällt auf das erste Preset zurück.
    pub fn get_or_default(&self, id: &str) -> &Theme {
        self.all()
            .map(|(t, _)| t)
            .find(|t| t.id == id)
            .unwrap_or(&self.builtin[0])
    }

    pub fn upsert_user(&mut self, theme: Theme) {
        match self.user.iter_mut().find(|t| t.id == theme.id) {
            Some(existing) => *existing = theme,
            None => {
                self.user.push(theme);
                self.user.sort_by_key(|t| t.name.to_lowercase());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Workspace (Projekte + Auswahl)
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Workspace {
    pub projects: Vec<Project>,
    pub selected_project: usize,
    pub selected_session: Option<usize>,
}

impl Workspace {
    pub fn project(&self) -> Option<&Project> {
        self.projects.get(self.selected_project)
    }

    pub fn session(&self) -> Option<&Session> {
        self.project()?.sessions.get(self.selected_session?)
    }

    pub fn find_project(&self, id: ProjectId) -> Option<usize> {
        self.projects.iter().position(|p| p.id == id)
    }

    pub fn find_session(&self, id: SessionId) -> Option<(usize, usize)> {
        self.projects.iter().enumerate().find_map(|(pi, p)| {
            p.sessions
                .iter()
                .position(|s| s.id == id)
                .map(|si| (pi, si))
        })
    }

    fn select(&mut self, project: usize, session: Option<usize>) {
        if project >= self.projects.len() {
            self.selected_project = 0;
            self.selected_session = None;
            return;
        }
        if project != self.selected_project {
            self.selected_session = None;
        }
        self.selected_project = project;
        let count = self.projects[project].sessions.len();
        self.selected_session = match session.or(self.selected_session) {
            Some(s) if s < count => Some(s),
            _ if count > 0 => Some(0),
            _ => None,
        };
    }
}

// ---------------------------------------------------------------------------
// Composer, Dateibaum, Status
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Composer {
    pub text: String,
    pub attachments: Vec<Attachment>,
    /// Suchfeld in der Modellauswahl.
    pub model_filter: String,
}

#[derive(Default)]
pub struct FileTree {
    root: Option<PathBuf>,
    cache: HashMap<PathBuf, Result<Rc<Vec<FileNode>>, String>>,
    pub selected: Option<PathBuf>,
}

impl FileTree {
    /// Setzt den Wurzelordner; leert den Cache, wenn er sich geändert hat.
    pub fn set_root(&mut self, root: Option<&Path>) {
        if self.root.as_deref() != root {
            self.root = root.map(Path::to_path_buf);
            self.reload();
            self.selected = None;
        }
    }

    pub fn reload(&mut self) {
        self.cache.clear();
    }

    /// Kinder eines Ordners – wird erst beim Aufklappen geladen (lazy).
    pub fn children(&mut self, dir: &Path) -> Result<Rc<Vec<FileNode>>, String> {
        self.cache
            .entry(dir.to_path_buf())
            .or_insert_with(|| {
                aiapp_fs_tools::list_dir(dir)
                    .map(Rc::new)
                    .map_err(|e| e.to_string())
            })
            .clone()
    }

    /// Pfad relativ zum Projektordner (mit `/`).
    pub fn relative(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(self.root.as_ref()?).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        Some(parts.join("/"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Files,
    Browser,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

pub struct Status {
    pub kind: StatusKind,
    pub text: String,
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct AiApp {
    pub paths: Option<AppPaths>,
    db: Database,
    pub db_persistent: bool,
    secrets: Option<SecretStore>,
    pub settings: AppSettings,
    saved_settings: AppSettings,
    settings_dirty_since: Option<Instant>,
    pub themes: ThemeLibrary,
    pub workspace: Workspace,
    loaded_sessions: HashSet<SessionId>,
    pub composer: Composer,
    pub agent: Agent,
    pub speech: Speech,
    pub files: FileTree,
    pub right_tab: RightTab,
    pub browser: BrowserState,
    pub highlighter: Highlighter,
    pub diff_cache: HashMap<MessageId, Rc<String>>,
    pub windows: Windows,
    pub status: Option<Status>,
    pub pal: Palette,
    applied: Option<(Theme, FontSizes)>,
}

impl AiApp {
    pub fn new(ctx: &egui::Context) -> Self {
        crate::fonts::install(ctx);
        Self::with_paths(ctx, AppPaths::discover(), None)
    }

    /// Baut die App mit festen Pfaden (Tests: temporäre Ordner, Secrets nur als Datei).
    pub(crate) fn with_paths(
        ctx: &egui::Context,
        paths: Option<AppPaths>,
        secrets: Option<SecretStore>,
    ) -> Self {
        let mut notices: Vec<(StatusKind, String)> = Vec::new();

        if paths.is_none() {
            notices.push((
                StatusKind::Error,
                "Kein Home-Verzeichnis gefunden – Daten werden nicht gespeichert".into(),
            ));
        }

        // Einstellungen
        let settings = match &paths {
            Some(p) => load_settings(&p.settings_file(), &mut notices),
            None => AppSettings::default(),
        };

        // Datenbank
        let (db, db_persistent) = match paths.as_ref().map(|p| Database::open(&p.database_file())) {
            Some(Ok(db)) => (db, true),
            other => {
                if let Some(Err(e)) = other {
                    log::error!("Datenbank konnte nicht geöffnet werden: {e}");
                    notices.push((
                        StatusKind::Error,
                        format!("Datenbank nicht verfügbar ({e}) – Änderungen gehen beim Beenden verloren"),
                    ));
                }
                let db = Database::open_in_memory().expect("SQLite im Arbeitsspeicher");
                (db, false)
            }
        };

        // Befehle, die beim letzten Beenden noch liefen, gibt es nicht mehr.
        match db.cancel_stale_tool_runs() {
            Ok(0) => {}
            Ok(n) => log::info!("{n} unterbrochene Werkzeugaufrufe als abgebrochen markiert"),
            Err(e) => log::warn!("Unterbrochene Werkzeugaufrufe: {e}"),
        }

        // Themes
        let (themes, theme_errors) = ThemeLibrary::load(paths.as_ref());
        for e in &theme_errors {
            log::warn!("{e}");
        }
        if !theme_errors.is_empty() {
            notices.push((
                StatusKind::Error,
                format!(
                    "{} Theme-Datei(en) ungültig – Details im Log",
                    theme_errors.len()
                ),
            ));
        }

        let pal = Palette::from_theme(themes.get_or_default(&settings.theme_id));
        let mut app = Self {
            paths,
            db,
            db_persistent,
            secrets,
            saved_settings: settings.clone(),
            settings,
            settings_dirty_since: None,
            themes,
            workspace: Workspace::default(),
            loaded_sessions: HashSet::new(),
            composer: Composer::default(),
            agent: Agent::new(ctx),
            speech: Speech::default(),
            files: FileTree::default(),
            right_tab: RightTab::Files,
            browser: BrowserState::new(aiapp_browser::BrowserConfig {
                executable: String::new(),
                profile_dir: std::env::temp_dir().join("ai-app-browser-profile"),
                headless: true,
                width: 1280,
                height: 800,
            }),
            highlighter: Highlighter::new(),
            diff_cache: HashMap::new(),
            windows: Windows::default(),
            status: None,
            pal,
            applied: None,
        };

        app.load_workspace();
        if let Some((kind, text)) = notices.into_iter().next() {
            app.set_status(kind, text);
        }
        app.apply_style(ctx);
        app
    }

    /// Lädt Projekte aus der Datenbank (legt beim ersten Start Beispiele an)
    /// und stellt die zuletzt geöffnete Session wieder her.
    fn load_workspace(&mut self) {
        if !self.settings.sample_data_created {
            let empty = self.db_do("Datenbank lesen", |db| db.project_count()) == Some(0);
            if empty {
                for project in mock::sample_projects() {
                    self.db_do("Beispielprojekt anlegen", |db| db.insert_project(&project));
                }
            }
            self.settings.sample_data_created = true;
        }

        self.workspace.projects = self
            .db_do("Projekte laden", |db| db.load_projects())
            .unwrap_or_default();

        let restored = self
            .settings
            .last_session
            .and_then(|sid| self.workspace.find_session(sid))
            .map(|(p, s)| (p, Some(s)))
            .or_else(|| {
                self.settings
                    .last_project
                    .and_then(|pid| self.workspace.find_project(pid))
                    .map(|p| (p, None))
            });
        let (p, s) = restored.unwrap_or((0, None));
        self.select(p, s);
    }

    // ------------------------------------------------------------------
    // Hilfsfunktionen
    // ------------------------------------------------------------------

    /// Führt eine Datenbankoperation aus; Fehler landen in Log und Statuszeile.
    pub(crate) fn db_do<T>(
        &mut self,
        what: &str,
        f: impl FnOnce(&mut Database) -> aiapp_storage::Result<T>,
    ) -> Option<T> {
        match f(&mut self.db) {
            Ok(value) => Some(value),
            Err(e) => {
                log::error!("{what}: {e}");
                self.set_status(StatusKind::Error, format!("{what} fehlgeschlagen: {e}"));
                None
            }
        }
    }

    pub fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = Some(Status {
            kind,
            text: text.into(),
        });
    }

    /// Secret-Store (wird erst bei Bedarf geöffnet, da die Keyring-Prüfung
    /// über D-Bus etwas dauern kann).
    pub fn secrets(&mut self) -> Option<&SecretStore> {
        if self.secrets.is_none()
            && let Some(paths) = &self.paths
        {
            self.secrets = Some(SecretStore::open(paths.secrets_file()));
        }
        self.secrets.as_ref()
    }

    pub fn secrets_if_open(&self) -> Option<&SecretStore> {
        self.secrets.as_ref()
    }

    // ------------------------------------------------------------------
    // Theme & Einstellungen
    // ------------------------------------------------------------------

    /// Das Theme, das gerade angezeigt wird (Editor-Entwurf bei Live-Vorschau).
    pub fn display_theme(&self) -> &Theme {
        if let Some(editor) = &self.windows.theme_editor
            && editor.live_preview
        {
            return &editor.draft;
        }
        self.themes.get_or_default(&self.settings.theme_id)
    }

    pub fn active_theme(&self) -> &Theme {
        self.themes.get_or_default(&self.settings.theme_id)
    }

    /// Wendet Theme und Schriftgrößen nur an, wenn sie sich geändert haben.
    fn apply_style(&mut self, ctx: &egui::Context) {
        let fonts = self.settings.fonts;
        if let Some((theme, applied_fonts)) = &self.applied
            && theme == self.display_theme()
            && *applied_fonts == fonts
        {
            return;
        }
        let theme = self.display_theme().clone();
        style::apply(ctx, &theme, &fonts);
        self.highlighter.set_theme(&theme);
        self.pal = Palette::from_theme(&theme);
        self.applied = Some((theme, fonts));
    }

    /// Speichert geänderte Einstellungen verzögert (z. B. beim Ziehen von Slidern).
    fn autosave_settings(&mut self, ctx: &egui::Context) {
        if self.settings == self.saved_settings {
            self.settings_dirty_since = None;
            return;
        }
        let since = *self.settings_dirty_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= SETTINGS_SAVE_DELAY {
            self.save_settings_now();
        } else {
            ctx.request_repaint_after(SETTINGS_SAVE_DELAY);
        }
    }

    pub fn save_settings_now(&mut self) {
        self.settings_dirty_since = None;
        if self.settings == self.saved_settings {
            return;
        }
        // Auch bei Fehlern als „gespeichert“ markieren, sonst würde jeder Frame es erneut versuchen.
        self.saved_settings = self.settings.clone();
        if let Some(paths) = &self.paths
            && let Err(e) = aiapp_storage::settings::save(&paths.settings_file(), &self.settings)
        {
            log::error!("Einstellungen speichern: {e}");
            self.set_status(
                StatusKind::Error,
                format!("Einstellungen nicht gespeichert: {e}"),
            );
        }
    }

    // ------------------------------------------------------------------
    // Projekte & Sessions
    // ------------------------------------------------------------------

    pub fn select(&mut self, project: usize, session: Option<usize>) {
        self.workspace.select(project, session);
        self.ensure_session_loaded();
        self.settings.last_project = self.workspace.project().map(|p| p.id);
        self.settings.last_session = self.workspace.session().map(|s| s.id);
    }

    fn ensure_session_loaded(&mut self) {
        let Some(sid) = self.workspace.session().map(|s| s.id) else {
            return;
        };
        self.load_session_messages(sid);
    }

    pub(crate) fn load_session_messages(&mut self, sid: SessionId) {
        if !self.loaded_sessions.insert(sid) {
            return;
        }
        if let Some(messages) = self.db_do("Nachrichten laden", |db| db.load_messages(sid))
            && let Some((p, s)) = self.workspace.find_session(sid)
        {
            self.workspace.projects[p].sessions[s].messages = messages;
        }
    }

    pub fn add_project(&mut self) {
        let mut project = Project::new(
            format!("Neues Projekt {}", self.workspace.projects.len() + 1),
            None,
        );
        project.sessions.push(Session::new("Neue Session"));
        if self
            .db_do("Projekt anlegen", |db| db.insert_project(&project))
            .is_none()
        {
            return;
        }
        let (pid, sid) = (project.id, project.sessions[0].id);
        self.loaded_sessions.insert(sid);
        self.workspace.projects.push(project);
        self.select(self.workspace.projects.len() - 1, Some(0));
        self.windows
            .start_rename(windows::RenameTarget::Project(pid), "");
    }

    pub fn add_session(&mut self, project: usize) {
        let Some(p) = self.workspace.projects.get(project) else {
            return;
        };
        let pid = p.id;
        let session = Session::new(format!("Session {}", p.sessions.len() + 1));
        if self
            .db_do("Session anlegen", |db| db.insert_session(pid, &session))
            .is_none()
        {
            return;
        }
        self.loaded_sessions.insert(session.id);
        self.workspace.projects[project].sessions.push(session);
        let idx = self.workspace.projects[project].sessions.len() - 1;
        self.select(project, Some(idx));
    }

    pub fn rename(&mut self, target: windows::RenameTarget, name: &str) {
        let name: String = name.trim().chars().take(MAX_TITLE_CHARS).collect();
        if name.is_empty() {
            return;
        }
        match target {
            windows::RenameTarget::Project(pid) => {
                let Some(pi) = self.workspace.find_project(pid) else {
                    return;
                };
                self.workspace.projects[pi].name = name;
                let project = self.workspace.projects[pi].clone();
                self.db_do("Projekt umbenennen", |db| db.update_project(&project));
            }
            windows::RenameTarget::Session(sid) => {
                let Some((pi, si)) = self.workspace.find_session(sid) else {
                    return;
                };
                self.workspace.projects[pi].sessions[si].title = name.clone();
                self.db_do("Session umbenennen", |db| db.rename_session(sid, &name));
            }
        }
    }

    /// Löscht ein Projekt aus der App (nicht die Dateien im Projektordner).
    pub fn delete_project(&mut self, pid: ProjectId) {
        let Some(pi) = self.workspace.find_project(pid) else {
            return;
        };
        let session_ids: Vec<SessionId> = self.workspace.projects[pi]
            .sessions
            .iter()
            .map(|s| s.id)
            .collect();
        for sid in session_ids {
            self.abort_session_work(sid);
        }
        if self
            .db_do("Projekt löschen", |db| db.delete_project(pid))
            .is_none()
        {
            return;
        }
        let removed = self.workspace.projects.remove(pi);
        let selected = self.workspace.selected_project;
        let next = if selected > pi || selected >= self.workspace.projects.len() {
            selected.saturating_sub(1)
        } else {
            selected
        };
        self.workspace.selected_session = None;
        self.workspace.selected_project = usize::MAX; // erzwingt Neuauswahl
        self.select(next, None);
        self.set_status(
            StatusKind::Info,
            format!("Projekt „{}“ gelöscht", removed.name),
        );
    }

    pub fn delete_session(&mut self, sid: SessionId) {
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        self.abort_session_work(sid);
        if self
            .db_do("Session löschen", |db| db.delete_session(sid))
            .is_none()
        {
            return;
        }
        let removed = self.workspace.projects[pi].sessions.remove(si);
        if pi == self.workspace.selected_project {
            let remaining = self.workspace.projects[pi].sessions.len();
            let next = match self.workspace.selected_session {
                Some(c) if c > si => Some(c - 1),
                Some(c) if c == si && remaining > 0 => Some(si.min(remaining - 1)),
                Some(c) if c == si => None,
                other => other,
            };
            self.workspace.selected_session = None;
            self.select(pi, next);
        }
        self.set_status(
            StatusKind::Info,
            format!("Session „{}“ gelöscht", removed.title),
        );
    }

    /// Öffnet einen Ordnerdialog und ordnet den Ordner einem Projekt zu.
    pub fn pick_project_folder(&mut self, project: usize) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Projektordner wählen")
            .pick_folder()
        else {
            return;
        };
        let Some(p) = self.workspace.projects.get_mut(project) else {
            return;
        };
        if p.name.starts_with("Neues Projekt")
            && let Some(name) = dir.file_name()
        {
            p.name = name.to_string_lossy().into_owned();
        }
        p.path = Some(dir.clone());
        let p = p.clone();
        self.db_do("Projekt speichern", |db| db.update_project(&p));
        self.files.reload();
        self.set_status(
            StatusKind::Info,
            format!("Projektordner: {}", dir.display()),
        );
    }

    // ------------------------------------------------------------------
    // Nachrichten
    // ------------------------------------------------------------------

    /// Index der Session, in die geschrieben wird (legt bei Bedarf eine an).
    pub(crate) fn writable_session(&mut self) -> Option<(usize, usize)> {
        let pi = self.workspace.selected_project;
        if pi >= self.workspace.projects.len() {
            self.set_status(StatusKind::Error, "Bitte zuerst ein Projekt anlegen");
            return None;
        }
        if self.workspace.selected_session.is_none() {
            self.add_session(pi);
        }
        Some((pi, self.workspace.selected_session?))
    }

    /// Hängt eine Nachricht an eine Session an (Speicher + Datenbank).
    pub(crate) fn append_message(&mut self, sid: SessionId, message: Message) {
        self.load_session_messages(sid);
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        self.db_do("Nachricht speichern", |db| db.append_message(sid, &message));
        self.workspace.projects[pi].sessions[si]
            .messages
            .push(message);
    }

    /// Ändert eine Nachricht; speichert nur, wenn `f` `true` liefert.
    pub(crate) fn update_message(
        &mut self,
        sid: SessionId,
        mid: MessageId,
        f: impl FnOnce(&mut Message) -> bool,
    ) -> bool {
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return false;
        };
        let Some(message) = self.workspace.projects[pi].sessions[si]
            .messages
            .iter_mut()
            .find(|m| m.id == mid)
        else {
            return false;
        };
        if !f(message) {
            return false;
        }
        let message = message.clone();
        self.diff_cache.remove(&mid);
        self.db_do("Nachricht speichern", |db| db.update_message(&message));
        true
    }

    // ------------------------------------------------------------------
    // Dateien
    // ------------------------------------------------------------------

    pub fn project_sandbox(&self) -> Result<Sandbox, String> {
        let path = self
            .workspace
            .project()
            .and_then(|p| p.path.clone())
            .ok_or_else(|| "Diesem Projekt ist kein Ordner zugeordnet".to_owned())?;
        Sandbox::new(&path).map_err(|e| e.to_string())
    }

    pub fn open_file(&mut self, path: &Path) {
        let Some(rel) = self.files.relative(path) else {
            return;
        };
        let result = self
            .project_sandbox()
            .and_then(|sb| aiapp_fs_tools::read_text(&sb, &rel).map_err(|e| e.to_string()));
        match result {
            Ok(content) => {
                let sensitive = aiapp_fs_tools::is_sensitive(path);
                self.windows.file_editor =
                    Some(windows::FileEditor::existing(rel, content, sensitive));
            }
            Err(e) => self.set_status(StatusKind::Error, e),
        }
    }

    /// Erstellt einen Änderungsvorschlag (Diff im Chat, noch nichts geschrieben).
    pub fn propose_file_write(&mut self, rel: &str, content: &str) -> Result<(), String> {
        let sb = self.project_sandbox()?;
        let change = aiapp_fs_tools::propose_write(&sb, rel, content).map_err(|e| e.to_string())?;
        let stats = aiapp_fs_tools::diff_stats(
            change.old_content.as_deref().unwrap_or(""),
            &change.new_content,
        );
        let verb = match change.kind {
            ChangeKind::Create => "Neue Datei",
            ChangeKind::Modify => "Änderung an",
        };
        let text = format!(
            "{verb} `{}` (+{} / −{}) – bitte prüfen und freigeben.",
            change.path, stats.added, stats.removed
        );
        let (pi, si) = self
            .writable_session()
            .ok_or_else(|| "Keine Session zum Speichern des Vorschlags".to_owned())?;
        let sid = self.workspace.projects[pi].sessions[si].id;
        self.append_message(sid, Message::new(Role::Tool, text).with_file_change(change));
        self.set_status(
            StatusKind::Info,
            "Änderungsvorschlag im Chat – bitte prüfen",
        );
        Ok(())
    }

    /// Wendet einen Vorschlag an (`approve`) oder verwirft ihn.
    pub fn resolve_file_change(&mut self, message: MessageId, approve: bool) {
        let Some(change) = self
            .workspace
            .session()
            .and_then(|s| s.messages.iter().find(|m| m.id == message))
            .and_then(|m| m.file_change.clone())
        else {
            return;
        };
        let status = if !approve {
            ChangeStatus::Rejected
        } else {
            match self.project_sandbox().and_then(|sb| {
                aiapp_fs_tools::apply_change(&sb, &change).map_err(|e| e.to_string())
            }) {
                Ok(()) => ChangeStatus::Applied,
                Err(e) => ChangeStatus::Failed(e),
            }
        };
        let (kind, text) = match &status {
            ChangeStatus::Applied => (StatusKind::Success, format!("Geschrieben: {}", change.path)),
            ChangeStatus::Rejected => (StatusKind::Info, format!("Verworfen: {}", change.path)),
            ChangeStatus::Failed(e) => (StatusKind::Error, format!("Nicht geschrieben: {e}")),
            _ => (StatusKind::Info, String::new()),
        };
        let path = change.path.clone();
        let updated = aiapp_core::FileChange {
            status: status.clone(),
            ..change
        };
        let Some(sid) = self.workspace.session().map(|s| s.id) else {
            return;
        };
        self.update_message(sid, message, |m| {
            m.file_change = Some(updated);
            true
        });
        self.files.reload();
        self.set_status(kind, text);
        // Gehört die Änderung zu einem Werkzeugaufruf, erfährt das Modell das Ergebnis.
        self.finish_file_tool(sid, message, &status, &path);
    }

    // ------------------------------------------------------------------
    // Export / Import
    // ------------------------------------------------------------------

    pub fn export_project(&mut self, pid: ProjectId) {
        let Some(pi) = self.workspace.find_project(pid) else {
            return;
        };
        let session_ids: Vec<SessionId> = self.workspace.projects[pi]
            .sessions
            .iter()
            .map(|s| s.id)
            .collect();
        for sid in session_ids {
            self.load_session_messages(sid);
        }
        let project = &self.workspace.projects[pi];
        let bundle = export::export_project(project);
        let name = format!("{}.ai-app.json", file_stem(&project.name));
        self.write_export(&bundle, &name, "Projekt");
    }

    pub fn export_session(&mut self, sid: SessionId) {
        self.load_session_messages(sid);
        let Some((pi, si)) = self.workspace.find_session(sid) else {
            return;
        };
        let session = &self.workspace.projects[pi].sessions[si];
        let bundle = export::export_session(session);
        let name = format!("{}.ai-app.json", file_stem(&session.title));
        self.write_export(&bundle, &name, "Session");
    }

    fn write_export(&mut self, bundle: &aiapp_storage::ExportBundle, file_name: &str, what: &str) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(format!("{what} exportieren"))
            .set_file_name(file_name)
            .add_filter("ai-app Export (JSON)", &["json"])
            .save_file()
        else {
            return;
        };
        match export::write_file(&path, bundle) {
            Ok(()) => self.set_status(
                StatusKind::Success,
                format!("{what} exportiert: {}", path.display()),
            ),
            Err(e) => self.set_status(StatusKind::Error, format!("Export fehlgeschlagen: {e}")),
        }
    }

    pub fn import_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Projekt oder Session importieren")
            .add_filter("ai-app Export (JSON)", &["json"])
            .pick_file()
        else {
            return;
        };
        let imported = export::read_file(&path).and_then(export::into_domain);
        let imported = match imported {
            Ok(imported) => imported,
            Err(e) => {
                return self.set_status(StatusKind::Error, format!("Import fehlgeschlagen: {e}"));
            }
        };
        let report = match imported {
            Imported::Project(project, report) => {
                if self
                    .db_do("Projekt importieren", |db| db.insert_project(&project))
                    .is_none()
                {
                    return;
                }
                self.loaded_sessions
                    .extend(project.sessions.iter().map(|s| s.id));
                self.workspace.projects.push(project);
                self.select(self.workspace.projects.len() - 1, Some(0));
                report
            }
            Imported::Session(session, report) => {
                if self.workspace.project().is_none() {
                    let project = Project::new("Importiert", None);
                    if self
                        .db_do("Projekt anlegen", |db| db.insert_project(&project))
                        .is_none()
                    {
                        return;
                    }
                    self.workspace.projects.push(project);
                    self.select(self.workspace.projects.len() - 1, None);
                }
                let pi = self.workspace.selected_project;
                let pid = self.workspace.projects[pi].id;
                if self
                    .db_do("Session importieren", |db| db.insert_session(pid, &session))
                    .is_none()
                {
                    return;
                }
                self.loaded_sessions.insert(session.id);
                self.workspace.projects[pi].sessions.push(session);
                let si = self.workspace.projects[pi].sessions.len() - 1;
                self.select(pi, Some(si));
                report
            }
        };
        let mut text = format!(
            "Importiert: {} Session(s), {} Nachricht(en)",
            report.sessions, report.messages
        );
        if report.expired_changes > 0 {
            text.push_str(&format!(
                ", {} offene Dateiänderung(en) deaktiviert",
                report.expired_changes
            ));
        }
        for note in &report.notes {
            text.push_str(&format!(" · {note}"));
        }
        self.set_status(StatusKind::Success, text);
    }
}

fn load_settings(path: &Path, notices: &mut Vec<(StatusKind, String)>) -> AppSettings {
    match aiapp_storage::settings::load(path) {
        Ok(settings) => settings,
        Err(e) => {
            // Kaputte Datei sichern statt sie beim nächsten Speichern zu überschreiben.
            let backup = path.with_extension("json.defekt");
            let _ = std::fs::rename(path, &backup);
            log::error!(
                "settings.json ungültig ({e}) – gesichert als {}",
                backup.display()
            );
            notices.push((
                StatusKind::Error,
                format!(
                    "Einstellungen ungültig – Standardwerte aktiv, alte Datei: {}",
                    backup.display()
                ),
            ));
            AppSettings::default()
        }
    }
}

/// Dateiname aus einem Anzeigenamen (nur unkritische Zeichen).
fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "export".into()
    } else {
        stem.chars().take(60).collect()
    }
}

impl eframe::App for AiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_agent();
        self.apply_style(&ctx);

        let root = self.workspace.project().and_then(|p| p.path.clone());
        self.files.set_root(root.as_deref());

        let pal = self.pal;
        let bar_frame = egui::Frame::new()
            .fill(pal.panel)
            .inner_margin(egui::Margin::symmetric(10, 6));
        let side_frame = egui::Frame::new()
            .fill(pal.panel)
            .inner_margin(egui::Margin::same(10));

        egui::Panel::top("top_bar")
            .frame(bar_frame)
            .show(ui, |ui| panels::top_bar(self, ui));
        egui::Panel::bottom("status_bar")
            .frame(bar_frame)
            .show(ui, |ui| panels::status_bar(self, ui));
        egui::Panel::left("projects")
            .frame(side_frame)
            .resizable(true)
            .default_size(260.0)
            .size_range(180.0..=460.0)
            .show(ui, |ui| panels::left::show(self, ui));
        egui::Panel::right("workspace")
            .frame(side_frame)
            .resizable(true)
            .default_size(330.0)
            .size_range(220.0..=700.0)
            .show(ui, |ui| panels::right::show(self, ui));
        egui::Panel::bottom("composer")
            .frame(
                egui::Frame::new()
                    .fill(pal.app)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| panels::center::composer(self, ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(pal.app)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| panels::center::chat(self, ui));

        windows::show_all(self, &ctx);
        self.autosave_settings(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings_now();
        // Chrome geordnet beenden (höchstens 3 s), danach alle Hintergrundaufgaben.
        let handle = self.browser.handle.clone();
        self.agent.block_on(async move {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), handle.close()).await;
        });
        self.agent.shutdown();
    }
}
