//! ai-app – native Linux-Desktop-App (eframe/egui).
//!
//! Chat mit OpenRouter / OpenAI-kompatiblen Modellen, Agent mit Datei- und
//! Shell-Werkzeugen (jeweils mit Freigabe), Browser-Use (CDP), Spracheingabe,
//! Projekte, Themes.

mod agent;
mod app;
mod browser_panel;
mod fonts;
mod highlight;
mod markdown;
mod mock;
mod panels;
mod speech;
mod style;
mod windows;

use eframe::egui;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,ai_app=info"))
        .init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ai-app")
            .with_app_id("ai-app")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "ai-app",
        options,
        Box::new(|cc| Ok(Box::new(app::AiApp::new(&cc.egui_ctx)))),
    )
}
