//! Syntax-Highlighting für Code-Blöcke mit den Syntax-Farben des aktiven Themes.
//!
//! Die Farben kommen nicht aus einem syntect-Theme, sondern werden aus
//! `colors.syntax` des App-Themes erzeugt – so passt der Code immer zum UI.
//! Diffs (`diff`/`patch`) werden zeilenweise mit den Diff-Farben eingefärbt.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::str::FromStr;
use std::sync::Arc;

use aiapp_theme::{SyntaxColors, Theme};
use eframe::egui::{Color32, FontId, TextFormat, text::LayoutJob};
use syntect::easy::HighlightLines;
use syntect::highlighting::{
    Color, ScopeSelectors, StyleModifier, Theme as SynTheme, ThemeItem, ThemeSettings,
};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

use crate::style::c;

/// Ein eingefärbter Abschnitt eines Code-Strings.
#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub color: Color32,
    pub background: Color32,
}

/// Obergrenze für den Cache, damit lange Sitzungen nicht unbegrenzt wachsen.
const MAX_CACHE_ENTRIES: usize = 512;

pub struct Highlighter {
    syntaxes: SyntaxSet,
    theme: SynTheme,
    colors: Option<(SyntaxColors, Color32)>,
    diff: DiffColors,
    cache: HashMap<u64, Arc<Vec<Span>>>,
}

#[derive(Clone, Copy)]
struct DiffColors {
    text: Color32,
    add: Color32,
    add_bg: Color32,
    remove: Color32,
    remove_bg: Color32,
    hunk: Color32,
}

impl Highlighter {
    pub fn new() -> Self {
        Self {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            theme: SynTheme::default(),
            colors: None,
            diff: DiffColors {
                text: Color32::GRAY,
                add: Color32::GREEN,
                add_bg: Color32::TRANSPARENT,
                remove: Color32::RED,
                remove_bg: Color32::TRANSPARENT,
                hunk: Color32::LIGHT_BLUE,
            },
            cache: HashMap::new(),
        }
    }

    /// Übernimmt die Syntax-Farben des Themes (nur bei Änderung).
    pub fn set_theme(&mut self, theme: &Theme) {
        let text = c(theme.colors.text.primary);
        let sx = &theme.colors.syntax;
        if self
            .colors
            .as_ref()
            .is_some_and(|(old, old_text)| old == sx && *old_text == text)
        {
            return;
        }
        self.theme = build_syntect_theme(sx, text);
        self.diff = DiffColors {
            text,
            add: c(sx.diff_add),
            add_bg: c(sx.diff_add_bg),
            remove: c(sx.diff_remove),
            remove_bg: c(sx.diff_remove_bg),
            hunk: c(sx.function),
        };
        self.colors = Some((sx.clone(), text));
        self.cache.clear();
    }

    /// Liefert die eingefärbten Abschnitte (gecacht nach Sprache + Code).
    pub fn spans(&mut self, code: &str, lang: &str) -> Arc<Vec<Span>> {
        let mut hasher = DefaultHasher::new();
        lang.hash(&mut hasher);
        code.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(spans) = self.cache.get(&key) {
            return Arc::clone(spans);
        }
        let spans = Arc::new(if is_diff(lang) {
            self.diff_spans(code)
        } else {
            self.syntax_spans(code, lang)
        });
        if self.cache.len() >= MAX_CACHE_ENTRIES {
            self.cache.clear();
        }
        self.cache.insert(key, Arc::clone(&spans));
        spans
    }

    fn syntax_spans(&self, code: &str, lang: &str) -> Vec<Span> {
        let syntax = self
            .syntaxes
            .find_syntax_by_token(lang)
            .unwrap_or_else(|| self.syntaxes.find_syntax_plain_text());
        let mut hl = HighlightLines::new(syntax, &self.theme);
        let mut spans = Vec::new();
        let mut offset = 0;
        for line in LinesWithEndings::from(code) {
            match hl.highlight_line(line, &self.syntaxes) {
                Ok(regions) => {
                    for (style, text) in regions {
                        let fg = style.foreground;
                        spans.push(Span {
                            range: offset..offset + text.len(),
                            color: Color32::from_rgb(fg.r, fg.g, fg.b),
                            background: Color32::TRANSPARENT,
                        });
                        offset += text.len();
                    }
                }
                Err(_) => {
                    spans.push(Span {
                        range: offset..offset + line.len(),
                        color: self.diff.text,
                        background: Color32::TRANSPARENT,
                    });
                    offset += line.len();
                }
            }
        }
        spans
    }

    fn diff_spans(&self, code: &str) -> Vec<Span> {
        let d = self.diff;
        let mut spans = Vec::new();
        let mut offset = 0;
        for line in LinesWithEndings::from(code) {
            let (color, background) = if line.starts_with("+++") || line.starts_with("---") {
                (d.text, Color32::TRANSPARENT)
            } else if line.starts_with('+') {
                (d.add, d.add_bg)
            } else if line.starts_with('-') {
                (d.remove, d.remove_bg)
            } else if line.starts_with("@@") {
                (d.hunk, Color32::TRANSPARENT)
            } else {
                (d.text, Color32::TRANSPARENT)
            };
            spans.push(Span {
                range: offset..offset + line.len(),
                color,
                background,
            });
            offset += line.len();
        }
        spans
    }
}

fn is_diff(lang: &str) -> bool {
    matches!(lang.to_ascii_lowercase().as_str(), "diff" | "patch")
}

/// Baut aus den Spans einen nicht umbrechenden `LayoutJob`.
pub fn layout_job(code: &str, spans: &[Span], font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        if let Some(text) = code.get(span.range.clone()) {
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: span.color,
                    background: span.background,
                    ..Default::default()
                },
            );
        }
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

fn build_syntect_theme(sx: &SyntaxColors, text: Color32) -> SynTheme {
    let col = |c: Color32| Color {
        r: c.r(),
        g: c.g(),
        b: c.b(),
        a: 0xFF,
    };
    let item = |selector: &str, color: aiapp_theme::HexColor| -> Option<ThemeItem> {
        Some(ThemeItem {
            scope: ScopeSelectors::from_str(selector).ok()?,
            style: StyleModifier {
                foreground: Some(col(c(color))),
                background: None,
                font_style: None,
            },
        })
    };
    let scopes = [
        item("comment, punctuation.definition.comment", sx.comment),
        item(
            "string, constant.character, punctuation.definition.string",
            sx.string,
        ),
        item("constant.numeric, constant.language", sx.number),
        item(
            "keyword, storage, keyword.operator.word, variable.language",
            sx.keyword,
        ),
        item(
            "entity.name.function, support.function, variable.function, meta.function-call",
            sx.function,
        ),
        item(
            "entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, \
             entity.name.trait, entity.other.inherited-class, support.type, support.class, \
             storage.type.primitive",
            sx.type_,
        ),
        item("entity.name.tag", sx.keyword),
        item("entity.other.attribute-name", sx.function),
        item("markup.inserted", sx.diff_add),
        item("markup.deleted", sx.diff_remove),
    ]
    .into_iter()
    .flatten()
    .collect();

    SynTheme {
        name: Some("ai-app".into()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(col(text)),
            ..Default::default()
        },
        scopes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlighter() -> Highlighter {
        let mut h = Highlighter::new();
        h.set_theme(&aiapp_theme::builtin_themes().remove(0));
        h
    }

    #[test]
    fn spans_cover_whole_code() {
        let mut h = highlighter();
        let code = "fn main() {\n    let x = 42; // Kommentar\n}\n";
        let spans = h.spans(code, "rust");
        let joined: String = spans.iter().map(|s| &code[s.range.clone()]).collect();
        assert_eq!(joined, code);
        assert!(
            spans.len() > 3,
            "Rust-Code sollte mehrere Farbabschnitte haben"
        );
    }

    #[test]
    fn diff_lines_get_diff_colors() {
        let mut h = highlighter();
        let theme = aiapp_theme::builtin_themes().remove(0);
        let code = "@@ -1 +1 @@\n-alt\n+neu\n";
        let spans = h.spans(code, "diff");
        assert_eq!(spans[1].color, c(theme.colors.syntax.diff_remove));
        assert_eq!(spans[2].background, c(theme.colors.syntax.diff_add_bg));
    }

    #[test]
    fn unknown_language_falls_back_to_plain_text() {
        let mut h = highlighter();
        let code = "irgendwas";
        let spans = h.spans(code, "gibt-es-nicht");
        assert_eq!(spans.len(), 1);
    }
}
