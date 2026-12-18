//! Übersetzt ein `aiapp_theme::Theme` und die Schriftgrößen in einen egui-Style.

use aiapp_core::FontSizes;
use aiapp_theme::{HexColor, Theme, ThemeMode};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

/// Benannte Textstile, die zusätzlich zu den egui-Standardstilen registriert werden.
pub const CHAT_STYLE: &str = "chat";
pub const TERMINAL_STYLE: &str = "terminal";

pub fn chat_text_style() -> TextStyle {
    TextStyle::Name(CHAT_STYLE.into())
}

pub fn terminal_text_style() -> TextStyle {
    TextStyle::Name(TERMINAL_STYLE.into())
}

pub fn c(h: HexColor) -> Color32 {
    let [r, g, b] = h.0;
    Color32::from_rgb(r, g, b)
}

/// Lineare Mischung zweier Farben (t = 0 → a, t = 1 → b).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Die Theme-Farben als fertige egui-Farben – für eigenes Zeichnen
/// (Chat, Code-Blöcke, Platzhalter).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub app: Color32,
    pub panel: Color32,
    pub input: Color32,
    pub code_bg: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub muted: Color32,
    pub on_accent: Color32,
    pub border: Color32,
    pub focus: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub selection: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub info: Color32,
}

impl Palette {
    pub fn from_theme(t: &Theme) -> Self {
        let k = &t.colors;
        Self {
            app: c(k.background.app),
            panel: c(k.background.panel),
            input: c(k.background.input),
            code_bg: c(k.background.code),
            text: c(k.text.primary),
            text_secondary: c(k.text.secondary),
            muted: c(k.text.muted),
            on_accent: c(k.text.on_accent),
            border: c(k.border.default),
            focus: c(k.border.focus),
            accent: c(k.accent.primary),
            accent_hover: c(k.accent.hover),
            selection: c(k.accent.selection),
            success: c(k.status.success),
            warning: c(k.status.warning),
            error: c(k.status.error),
            info: c(k.status.info),
        }
    }
}

/// Setzt Farben und Schriftgrößen global für den ganzen egui-Kontext.
pub fn apply(ctx: &egui::Context, theme: &Theme, fonts: &FontSizes) {
    let (mode, style) = build_style(theme, fonts);
    ctx.set_style_of(mode, style);
    ctx.set_theme(mode);
}

fn build_style(theme: &Theme, fonts: &FontSizes) -> (egui::Theme, egui::Style) {
    let p = Palette::from_theme(theme);
    let fonts = fonts.clamped();
    let mode = match theme.mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    };

    let mut style = egui::Style {
        visuals: match mode {
            egui::Theme::Dark => Visuals::dark(),
            egui::Theme::Light => Visuals::light(),
        },
        ..Default::default()
    };

    // --- Schriftgrößen ---------------------------------------------------
    let ui = fonts.ui_font_size;
    style.text_styles = [
        (TextStyle::Small, FontId::proportional((ui * 0.82).round())),
        (TextStyle::Body, FontId::proportional(ui)),
        (TextStyle::Button, FontId::proportional(ui)),
        (
            TextStyle::Heading,
            FontId::new((ui * 1.35).round(), crate::fonts::bold_family()),
        ),
        (
            TextStyle::Monospace,
            FontId::monospace(fonts.code_font_size),
        ),
        (
            chat_text_style(),
            FontId::proportional(fonts.chat_font_size),
        ),
        (
            terminal_text_style(),
            FontId::new(fonts.terminal_font_size, FontFamily::Monospace),
        ),
    ]
    .into();

    // --- Abstände ----------------------------------------------------------
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);

    // --- Farben ------------------------------------------------------------
    let v = &mut style.visuals;
    let radius = CornerRadius::same(5);

    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = p.accent;
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.faint_bg_color = mix(p.panel, p.text, 0.04);
    v.extreme_bg_color = p.code_bg;
    v.text_edit_bg_color = Some(p.input);
    v.code.bg_color = p.code_bg;
    v.code.text_color = Some(p.text);
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.input;
    w.inactive.weak_bg_fill = p.input;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = radius;

    let hovered = mix(p.input, p.accent, 0.18);
    w.hovered.bg_fill = hovered;
    w.hovered.weak_bg_fill = hovered;
    w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
    w.hovered.fg_stroke = Stroke::new(1.5, p.text);
    w.hovered.corner_radius = radius;

    let active = mix(p.input, p.accent, 0.32);
    w.active.bg_fill = active;
    w.active.weak_bg_fill = active;
    w.active.bg_stroke = Stroke::new(1.0, p.focus);
    w.active.fg_stroke = Stroke::new(2.0, p.text);
    w.active.corner_radius = radius;

    let open = mix(p.input, p.accent, 0.12);
    w.open.bg_fill = open;
    w.open.weak_bg_fill = open;
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = radius;

    (mode, style)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_endpoints() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(100, 50, 25));
    }

    #[test]
    fn font_sizes_reach_text_styles() {
        let theme = aiapp_theme::builtin_themes().remove(0);
        let fonts = FontSizes {
            ui_font_size: 12.0,
            chat_font_size: 17.0,
            code_font_size: 11.0,
            terminal_font_size: 19.0,
        };
        let (_, style) = build_style(&theme, &fonts);
        assert_eq!(style.text_styles[&TextStyle::Body].size, 12.0);
        assert_eq!(style.text_styles[&chat_text_style()].size, 17.0);
        assert_eq!(style.text_styles[&TextStyle::Monospace].size, 11.0);
        assert_eq!(style.text_styles[&terminal_text_style()].size, 19.0);
    }
}
