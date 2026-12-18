//! Schriften: egui-Standardschriften plus (falls vorhanden) eine fette
//! Systemschrift für Markdown-Fettdruck und Überschriften.

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

const BOLD: &str = "bold";

/// Statische Schriftdateien (keine variablen Fonts – die würden in normaler
/// Stärke gerendert). Die erste gefundene Datei wird verwendet.
const BOLD_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
    "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
];

/// Schriftfamilie für fetten Text. Fällt auf die normale Schrift zurück,
/// wenn keine fette Systemschrift gefunden wurde.
pub fn bold_family() -> FontFamily {
    FontFamily::Name(BOLD.into())
}

pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut bold_list = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let found = BOLD_CANDIDATES
        .iter()
        .find_map(|path| std::fs::read(path).ok().map(|bytes| (*path, bytes)));
    match found {
        Some((path, bytes)) => {
            log::info!("Fette Schrift: {path}");
            defs.font_data
                .insert(BOLD.into(), Arc::new(FontData::from_owned(bytes)));
            bold_list.insert(0, BOLD.into());
        }
        None => {
            log::info!("Keine fette Systemschrift gefunden – Fettdruck nutzt die Standardschrift")
        }
    }

    defs.families.insert(bold_family(), bold_list);
    ctx.set_fonts(defs);
}
