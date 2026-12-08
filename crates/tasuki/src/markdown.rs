//! Drawing Markdown (release notes, plan.md 6.14) in the settings theme.
//!
//! `pulldown-cmark` parses (CommonMark plus GitHub's tables, task lists
//! and strikethrough); this file turns the result into blocks and draws
//! them: headings, paragraphs, nested lists, quotes, code and rules. Links
//! open in the browser; only `http(s)` links are followed.

use crate::theme::{ACCENT, DIM, INPUT, TEXT, strong};
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// A run of text with one style.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// A block of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Level 1 to 6.
    Heading(u8, Vec<Span>),
    /// A paragraph or a list item's text. `depth` counts the lists (and
    /// quotes) it is in; `marker` is the list item's bullet or number,
    /// set on its first block only.
    Text {
        spans: Vec<Span>,
        depth: usize,
        marker: Option<String>,
        quote: bool,
    },
    Code(String),
    Rule,
}

/// Parses Markdown into blocks.
pub fn parse(markdown: &str) -> Vec<Block> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut builder = Builder::default();
    for event in Parser::new_ext(markdown, options) {
        builder.event(event);
    }
    builder.flush();
    builder.blocks
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    style: Span,
    /// Each open list: the next number, or `None` for bullets.
    lists: Vec<Option<u64>>,
    /// The open list item's marker, until its first block takes it.
    marker: Option<String>,
    quotes: usize,
    heading: Option<u8>,
    code: Option<String>,
}

impl Builder {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.push_str(&text);
                } else {
                    self.push(&text, false);
                }
            }
            Event::Code(text) => self.push(&text, true),
            Event::SoftBreak => self.push(" ", false),
            Event::HardBreak => self.flush(),
            Event::Rule => {
                self.flush();
                self.blocks.push(Block::Rule);
            }
            Event::TaskListMarker(done) => self.push(if done { "☑ " } else { "☐ " }, false),
            // Raw HTML, footnotes and maths are shown as their text, if any.
            Event::Html(text) | Event::InlineHtml(text) => self.push(&text, true),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
            }
            Tag::Paragraph | Tag::TableRow | Tag::TableHead => self.flush(),
            Tag::BlockQuote(_) => {
                self.flush();
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.code = Some(String::new());
            }
            Tag::List(start) => {
                self.flush();
                self.lists.push(start);
            }
            Tag::Item => {
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let text = format!("{number}.");
                        *number += 1;
                        text
                    }
                    _ => "•".to_owned(),
                };
                self.marker = Some(marker);
            }
            Tag::TableCell => self.push("  ", false),
            Tag::Emphasis => self.style.emphasis = true,
            Tag::Strong => self.style.strong = true,
            Tag::Strikethrough => self.style.strike = true,
            Tag::Link { dest_url, .. } => self.style.link = Some(dest_url.into_string()),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Heading(_)
            | TagEnd::Paragraph
            | TagEnd::Item
            | TagEnd::TableRow
            | TagEnd::TableHead => self.flush(),
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code.take() {
                    self.blocks
                        .push(Block::Code(code.trim_end_matches('\n').to_owned()));
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Emphasis => self.style.emphasis = false,
            TagEnd::Strong => self.style.strong = false,
            TagEnd::Strikethrough => self.style.strike = false,
            TagEnd::Link => self.style.link = None,
            _ => {}
        }
    }

    fn push(&mut self, text: &str, code: bool) {
        let span = Span {
            text: text.to_owned(),
            code,
            ..self.style.clone()
        };
        // Neighbours in the same style join up.
        let same_style = |a: &Span, b: &Span| {
            (a.strong, a.emphasis, a.strike, a.code, &a.link)
                == (b.strong, b.emphasis, b.strike, b.code, &b.link)
        };
        if let Some(last) = self.spans.last_mut()
            && same_style(last, &span)
        {
            last.text.push_str(text);
        } else {
            self.spans.push(span);
        }
    }

    /// Ends the current block of text, if there is one.
    fn flush(&mut self) {
        if self.spans.iter().all(|span| span.text.trim().is_empty()) {
            self.spans.clear();
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let block = match self.heading.take() {
            Some(level) => Block::Heading(level, spans),
            None => Block::Text {
                spans,
                depth: self.lists.len().saturating_sub(1) + self.quotes,
                marker: self.marker.take(),
                quote: self.quotes > 0,
            },
        };
        self.blocks.push(block);
    }
}

/// Draws the blocks.
pub fn show(ui: &mut egui::Ui, blocks: &[Block]) {
    let body = ui.text_style_height(&egui::TextStyle::Body);
    let indent = body * 1.4;
    for (index, block) in blocks.iter().enumerate() {
        let first = index == 0;
        match block {
            Block::Heading(level, spans) => {
                if !first {
                    ui.add_space(body * if *level <= 2 { 0.9 } else { 0.6 });
                }
                let size = match level {
                    1 => 1.5,
                    2 => 1.3,
                    3 => 1.12,
                    _ => 1.0,
                };
                ui.horizontal_wrapped(|ui| {
                    for span in spans {
                        let text = strong(&span.text)
                            .size(ui.style().text_styles[&egui::TextStyle::Body].size * size)
                            .color(TEXT);
                        ui.label(text);
                    }
                });
                if *level <= 2 {
                    let width = ui.available_width();
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
                    ui.painter().hline(
                        rect.x_range(),
                        rect.center().y,
                        Stroke::new(1.0, DIM.gamma_multiply(0.4)),
                    );
                }
                ui.add_space(body * 0.2);
            }
            Block::Text {
                spans,
                depth,
                marker,
                quote,
            } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(*depth as f32 * indent);
                    if *quote {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, body), egui::Sense::hover());
                        ui.painter().vline(
                            rect.left() + 2.0,
                            rect.y_range(),
                            Stroke::new(2.0, DIM),
                        );
                    }
                    if let Some(marker) = marker {
                        ui.add_sized(
                            egui::vec2(indent, body),
                            egui::Label::new(RichText::new(marker).color(DIM)),
                        );
                    } else if *depth > 0 && !quote {
                        ui.add_space(indent);
                    }
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for span in spans {
                                inline(ui, span, *quote);
                            }
                        });
                    });
                });
                ui.add_space(body * 0.25);
            }
            Block::Code(code) => {
                egui::Frame::NONE
                    .fill(INPUT)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(code).monospace().color(TEXT));
                    });
                ui.add_space(body * 0.3);
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}

fn inline(ui: &mut egui::Ui, span: &Span, quote: bool) {
    let mut text = RichText::new(&span.text).color(if quote { DIM } else { TEXT });
    if span.strong {
        text = strong(&span.text).color(TEXT);
    }
    if span.emphasis {
        text = text.italics();
    }
    if span.strike {
        text = text.strikethrough();
    }
    if span.code {
        text = text.code();
    }
    match &span.link {
        Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
            let response = ui
                .add(egui::Label::new(text.color(ACCENT).underline()).sense(egui::Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(url);
            if response.clicked() {
                crate::menu::shell_open(url.as_ref());
            }
        }
        _ => {
            ui.label(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(spans: &[Span]) -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn parses_a_changelog_section() {
        let blocks = parse(
            "### Added\n\n- Task panel **editing**:\n  - Click a `heading`.\n  - Drag.\n- [Docs](https://example.invalid/d).\n\n1. one\n2. two\n\n---\n\n```\ncode\n```\n",
        );
        assert_eq!(blocks.len(), 9, "{blocks:#?}");
        assert!(matches!(&blocks[0], Block::Heading(3, spans) if text(spans) == "Added"));
        let Block::Text {
            spans,
            depth: 0,
            marker: Some(marker),
            ..
        } = &blocks[1]
        else {
            panic!("{:?}", blocks[1]);
        };
        assert_eq!(marker, "•");
        assert_eq!(text(spans), "Task panel editing:");
        assert!(spans[1].strong);
        let Block::Text {
            spans, depth: 1, ..
        } = &blocks[2]
        else {
            panic!("{:?}", blocks[2]);
        };
        assert!(spans[1].code);
        let Block::Text { spans, .. } = &blocks[4] else {
            panic!("{:?}", blocks[4]);
        };
        assert_eq!(spans[0].link.as_deref(), Some("https://example.invalid/d"));
        assert!(matches!(&blocks[5], Block::Text { marker: Some(m), .. } if m == "1."));
        assert!(matches!(&blocks[6], Block::Text { marker: Some(m), .. } if m == "2."));
        assert_eq!(blocks[7], Block::Rule);
        assert_eq!(blocks[8], Block::Code("code".into()));
    }

    #[test]
    fn soft_breaks_join_lines() {
        let blocks = parse("One line\nand the next.");
        assert!(
            matches!(&blocks[0], Block::Text { spans, .. } if text(spans) == "One line and the next.")
        );
    }
}
