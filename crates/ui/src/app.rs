//! Zentraler App-Zustand und Frame-Aufbau.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use aiapp_core::{AppSettings, FontSizes, Message, Project, Role, Session};
use aiapp_fs_tools::FileNode;
use aiapp_storage::AppPaths;
use aiapp_theme::{Theme, is_builtin_id};
use eframe::egui;

use crate::highlight::Highlighter;
use crate::mock;
use crate::panels;
use crate::style::{self, Palette};
use crate::windows::{self, ThemeEditor};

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
// Workspace (Mock-Projekte)
// ---------------------------------------------------------------------------

pub struct Workspace {
    pub projects: Vec<Project>,
    pub selected_project: usize,
    pub selected_session: Option<usize>,
}

impl Workspace {
    pub fn project(&self) -> Option<&Project> {
        self.projects.get(self.selected_project)
    }

    pub fn project_mut(&mut self) -> Option<&mut Project> {
        self.projects.get_mut(self.selected_project)
    }

    pub fn session(&self) -> Option<&Session> {
        self.project()?.sessions.get(self.selected_session?)
    }

    pub fn select(&mut self, project: usize, session: Option<usize>) {
        if project < self.projects.len() {
            if project != self.selected_project {
                self.selected_session = None;
            }
            self.selected_project = project;
            if session.is_some() {
                self.selected_session = session;
            }
            if self.selected_session.is_none() && !self.projects[project].sessions.is_empty() {
                self.selected_session = Some(0);
            }
        }
    }

    pub fn add_project(&mut self) {
        let name = format!("Neues Projekt {}", self.projects.len() + 1);
        let mut project = Project::new(name, None);
        project.sessions.push(Session::new("Neue Session"));
        self.projects.push(project);
        self.select(self.projects.len() - 1, Some(0));
    }

    pub fn add_session(&mut self, project: usize) {
        if let Some(p) = self.projects.get_mut(project) {
            p.sessions
                .push(Session::new(format!("Session {}", p.sessions.len() + 1)));
            let idx = p.sessions.len() - 1;
            self.select(project, Some(idx));
        }
    }
}

// ---------------------------------------------------------------------------
// Composer, Dateibaum, Fenster, Status
// ---------------------------------------------------------------------------

pub struct Composer {
    pub text: String,
    pub model: String,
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Files,
    Browser,
}

#[derive(Default)]
pub struct Windows {
    pub settings_open: bool,
    pub theme_editor: Option<ThemeEditor>,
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
    pub settings: AppSettings,
    pub themes: ThemeLibrary,
    pub workspace: Workspace,
    pub composer: Composer,
    pub files: FileTree,
    pub right_tab: RightTab,
    pub browser_url: String,
    pub highlighter: Highlighter,
    pub windows: Windows,
    pub status: Option<Status>,
    pub pal: Palette,
    applied: Option<(Theme, FontSizes)>,
}

impl AiApp {
    pub fn new(ctx: &egui::Context) -> Self {
        crate::fonts::install(ctx);

        let paths = AppPaths::discover();
        if paths.is_none() {
            log::warn!(
                "Kein Home-Verzeichnis gefunden – eigene Themes können nicht gespeichert werden"
            );
        }
        let (themes, errors) = ThemeLibrary::load(paths.as_ref());
        for e in &errors {
            log::warn!("{e}");
        }
        let status = (!errors.is_empty()).then(|| Status {
            kind: StatusKind::Error,
            text: format!("{} Theme-Datei(en) ungültig – Details im Log", errors.len()),
        });

        let settings = AppSettings::default();
        let pal = Palette::from_theme(themes.get_or_default(&settings.theme_id));

        let mut app = Self {
            paths,
            settings,
            themes,
            workspace: Workspace {
                projects: mock::sample_projects(),
                selected_project: 0,
                selected_session: Some(0),
            },
            composer: Composer {
                text: String::new(),
                model: mock::MOCK_MODELS[0].to_owned(),
            },
            files: FileTree::default(),
            right_tab: RightTab::Files,
            browser_url: "https://example.org".into(),
            highlighter: Highlighter::new(),
            windows: Windows::default(),
            status,
            pal,
            applied: None,
        };
        app.apply_style(ctx);
        app
    }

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

    pub fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = Some(Status {
            kind,
            text: text.into(),
        });
    }

    pub fn send_mock_message(&mut self) {
        let text = self.composer.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let model = self.composer.model.clone();
        let pi = self.workspace.selected_project;
        let Some(project) = self.workspace.project_mut() else {
            return;
        };
        if project.sessions.is_empty() {
            project.sessions.push(Session::new("Neue Session"));
        }
        let si = self
            .workspace
            .selected_session
            .unwrap_or(0)
            .min(self.workspace.projects[pi].sessions.len() - 1);
        let session = &mut self.workspace.projects[pi].sessions[si];
        if session.messages.is_empty() {
            session.title = text.chars().take(40).collect();
        }
        session.messages.push(Message::new(Role::User, text));
        session
            .messages
            .push(Message::new(Role::Assistant, mock::mock_reply(&model)));
        self.workspace.selected_session = Some(si);
        self.composer.text.clear();
    }

    /// Öffnet einen Ordnerdialog und ordnet den Ordner dem aktiven Projekt zu.
    pub fn pick_project_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Projektordner wählen")
            .pick_folder()
        else {
            return;
        };
        if let Some(project) = self.workspace.project_mut() {
            if project.name.starts_with("Neues Projekt")
                && let Some(name) = dir.file_name()
            {
                project.name = name.to_string_lossy().into_owned();
            }
            project.path = Some(dir.clone());
        }
        self.files.reload();
        self.set_status(
            StatusKind::Info,
            format!("Projektordner: {}", dir.display()),
        );
    }
}

impl eframe::App for AiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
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
            .default_size(250.0)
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

        windows::settings::show(self, &ctx);
        windows::theme_editor::show(self, &ctx);
    }
}
