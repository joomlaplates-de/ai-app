//! Schlanker Markdown-Renderer für Chat-Nachrichten.
//!
//! Unterstützt: Absätze, Überschriften, Fett/Kursiv/Durchgestrichen,
//! Inline-Code, Code-Blöcke (mit Highlighting + Kopieren), Listen,
//! Aufgabenlisten, Zitate, Trennlinien und Links (nur farbig).
//! Tabellen werden in M1 als Text angezeigt.

use eframe::egui::{
    self, Align, FontFamily, FontId, Frame, Label, Layout, Margin, RichText, Stroke, TextFormat,
    Ui, text::LayoutJob,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::highlight::{self, Highlighter};
use crate::style::Palette;

pub struct MdContext<'a> {
    pub pal: &'a Palette,
    /// Schriftgröße für Fließtext (chat_font_size).
    pub body_size: f32,
    /// Schriftgröße für Code (code_font_size).
    pub code_size: f32,
    pub highlighter: &'a mut Highlighter,
    /// Basis-ID, damit Scrollbereiche der Code-Blöcke eindeutig sind.
    pub id: egui::Id,
}

#[derive(Default)]
struct InlineState {
    bold: u32,
    italic: u32,
    strike: u32,
    link: u32,
    quote: u32,
    heading: Option<HeadingLevel>,
}

pub fn render(ui: &mut Ui, markdown: &str, cx: &mut MdContext<'_>) {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut job = LayoutJob::default();
    let mut st = InlineState::default();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut code: Option<(String, String)> = None; // (Sprache, Inhalt)
    let mut block_index = 0usize;

    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => flush(ui, &mut job, 4.0),

            Event::Start(Tag::Heading { level, .. }) => {
                flush(ui, &mut job, 0.0);
                ui.add_space(4.0);
                st.heading = Some(level);
            }
            Event::End(TagEnd::Heading(_)) => {
                flush(ui, &mut job, 4.0);
                st.heading = None;
            }

            Event::Start(Tag::BlockQuote(_)) => {
                flush(ui, &mut job, 0.0);
                st.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush(ui, &mut job, 0.0);
                st.quote = st.quote.saturating_sub(1);
            }

            Event::Start(Tag::CodeBlock(kind)) => {
                flush(ui, &mut job, 0.0);
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, content)) = code.take() {
                    code_block(ui, &lang, content.trim_end_matches('\n'), cx, block_index);
                    block_index += 1;
                }
            }

            Event::Start(Tag::List(start)) => {
                flush(ui, &mut job, 0.0);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                flush(ui, &mut job, 0.0);
                lists.pop();
                if lists.is_empty() {
                    ui.add_space(4.0);
                }
            }
            Event::Start(Tag::Item) => {
                flush(ui, &mut job, 0.0);
                let indent = "    ".repeat(lists.len().saturating_sub(1));
                let marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "•  ".to_owned(),
                };
                let fmt = TextFormat {
                    font_id: FontId::proportional(cx.body_size),
                    color: cx.pal.muted,
                    ..Default::default()
                };
                job.append(&format!("{indent}{marker}"), 0.0, fmt);
            }
            Event::End(TagEnd::Item) => flush(ui, &mut job, 0.0),

            Event::Start(Tag::Emphasis) => st.italic += 1,
            Event::End(TagEnd::Emphasis) => st.italic = st.italic.saturating_sub(1),
            Event::Start(Tag::Strong) => st.bold += 1,
            Event::End(TagEnd::Strong) => st.bold = st.bold.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => st.strike += 1,
            Event::End(TagEnd::Strikethrough) => st.strike = st.strike.saturating_sub(1),
            Event::Start(Tag::Link { .. }) => st.link += 1,
            Event::End(TagEnd::Link) => st.link = st.link.saturating_sub(1),
            Event::Start(Tag::Image { .. }) => push(&mut job, "[Bild: ", &st, cx),
            Event::End(TagEnd::Image) => push(&mut job, "]", &st, cx),

            Event::Text(text) => match code.as_mut() {
                Some((_, content)) => content.push_str(&text),
                None => push(&mut job, &text, &st, cx),
            },
            Event::Code(text) => {
                quote_prefix(&mut job, &st, cx);
                job.append(
                    &text,
                    0.0,
                    TextFormat {
                        font_id: FontId::monospace(cx.code_size),
                        color: cx.pal.text,
                        background: cx.pal.code_bg,
                        ..Default::default()
                    },
                );
            }
            Event::Html(text) | Event::InlineHtml(text) => push(&mut job, &text, &st, cx),
            Event::SoftBreak => push(&mut job, " ", &st, cx),
            Event::HardBreak => push(&mut job, "\n", &st, cx),
            Event::Rule => {
                flush(ui, &mut job, 0.0);
                ui.separator();
            }
            Event::TaskListMarker(done) => {
                push(&mut job, if done { "☑ " } else { "☐ " }, &st, cx);
            }
            _ => {}
        }
    }
    flush(ui, &mut job, 0.0);
}

fn quote_prefix(job: &mut LayoutJob, st: &InlineState, cx: &MdContext<'_>) {
    if st.quote > 0 && job.text.is_empty() {
        job.append(
            &"▍ ".repeat(st.quote as usize),
            0.0,
            TextFormat {
                font_id: FontId::proportional(cx.body_size),
                color: cx.pal.accent,
                ..Default::default()
            },
        );
    }
}

fn push(job: &mut LayoutJob, text: &str, st: &InlineState, cx: &MdContext<'_>) {
    quote_prefix(job, st, cx);
    let factor = match st.heading {
        Some(HeadingLevel::H1) => 1.5,
        Some(HeadingLevel::H2) => 1.3,
        Some(HeadingLevel::H3) => 1.15,
        Some(_) => 1.05,
        None => 1.0,
    };
    let bold = st.bold > 0 || st.heading.is_some();
    let family = if bold {
        crate::fonts::bold_family()
    } else {
        FontFamily::Proportional
    };
    let color = if st.link > 0 {
        cx.pal.accent
    } else if st.quote > 0 {
        cx.pal.text_secondary
    } else {
        cx.pal.text
    };
    let line = |on: bool| {
        if on {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        }
    };
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::new((cx.body_size * factor).round(), family),
            color,
            italics: st.italic > 0,
            strikethrough: line(st.strike > 0),
            underline: line(st.link > 0),
            ..Default::default()
        },
    );
}

fn flush(ui: &mut Ui, job: &mut LayoutJob, space_after: f32) {
    if job.text.is_empty() {
        return;
    }
    let done = std::mem::take(job);
    ui.add(Label::new(done).wrap());
    if space_after > 0.0 {
        ui.add_space(space_after);
    }
}

/// Code-Block mit Sprache, Kopieren-Button und Highlighting.
pub fn code_block(ui: &mut Ui, lang: &str, content: &str, cx: &mut MdContext<'_>, index: usize) {
    let pal = cx.pal;
    Frame::new()
        .fill(pal.code_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let label = if lang.is_empty() { "text" } else { lang };
                ui.label(RichText::new(label).small().color(pal.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Kopieren").clicked() {
                        ui.ctx().copy_text(content.to_owned());
                    }
                });
            });
            let spans = cx.highlighter.spans(content, lang);
            let job = highlight::layout_job(content, &spans, &FontId::monospace(cx.code_size));
            egui::ScrollArea::horizontal()
                .id_salt(cx.id.with(index))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(Label::new(job).extend());
                });
        });
    ui.add_space(6.0);
}

/// Terminal-/Werkzeugausgabe in Terminal-Schriftgröße.
pub fn terminal_block(
    ui: &mut Ui,
    title: &str,
    output: &str,
    pal: &Palette,
    size: f32,
    id: egui::Id,
) {
    Frame::new()
        .fill(pal.code_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).small().color(pal.muted));
            egui::ScrollArea::horizontal()
                .id_salt(id)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut job = LayoutJob::default();
                    for line in output.lines() {
                        let color = if line.starts_with('$') {
                            pal.accent
                        } else if line.contains("error") || line.contains("Fehler") {
                            pal.error
                        } else if line.contains("warning") {
                            pal.warning
                        } else {
                            pal.text_secondary
                        };
                        job.append(
                            &format!("{line}\n"),
                            0.0,
                            TextFormat::simple(FontId::monospace(size), color),
                        );
                    }
                    ui.add(Label::new(job).extend());
                });
        });
}
