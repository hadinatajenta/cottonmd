use cottonmd_markdown::{extract_footnotes, parse_note, strip_markdown_comments};
use eframe::egui::{self, Align, Layout, RichText, Ui, Vec2};

mod blocks;
mod containers;
mod emphasis;
pub mod highlight;
mod inline;
mod math;
mod mermaid;
mod table;
mod tokens;

use crate::theme::Palette;
use crate::ui_kit::{card_frame, empty_state, section_label};

#[cfg(test)]
const MAX_CONTENT_WIDTH: f32 = 760.0;
const BODY_SIZE: f32 = 14.5;
const BODY_LINE_HEIGHT: f32 = 23.0;

pub enum PreviewAction {
    OpenLink(String),
    OpenRelativeLink(String),
    FilterTag(String),
    ToggleTask(usize),
}

pub type NoteResolver<'a> = &'a dyn Fn(&str, Option<&str>) -> Option<(String, String)>;
pub type ImageResolver<'a> = &'a dyn Fn(&str) -> Option<(egui::TextureId, Vec2)>;
pub type HoverPreviewResolver<'a> = &'a dyn Fn(&str) -> Option<String>;

pub struct RenderContext<'a> {
    pub pal: Palette,
    pub resolve_exists: &'a dyn Fn(&str) -> bool,
    pub resolve_note: Option<NoteResolver<'a>>,
    pub resolve_image: Option<ImageResolver<'a>>,
    pub hover_preview: Option<HoverPreviewResolver<'a>>,
    pub embed_depth: usize,
    pub embed_visited: Vec<String>,
}

struct BlockOutcome {
    next_line: usize,
    action: Option<PreviewAction>,
}

impl BlockOutcome {
    fn consumed(next_line: usize, action: Option<PreviewAction>) -> Self {
        Self { next_line, action }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_preview_with_services(
    ui: &mut Ui,
    markdown: &str,
    pal: Palette,
    resolve_exists: &dyn Fn(&str) -> bool,
    resolve_note: Option<NoteResolver<'_>>,
    resolve_image: Option<ImageResolver<'_>>,
    hover_preview: Option<HoverPreviewResolver<'_>>,
    max_width: f32,
) -> Option<PreviewAction> {
    let context = RenderContext {
        pal,
        resolve_exists,
        resolve_note,
        resolve_image,
        hover_preview,
        embed_depth: 0,
        embed_visited: Vec::new(),
    };
    let content_width = readable_width_capped(ui.available_width(), max_width);
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(content_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(content_width);
                action = render_document(ui, markdown, &context);
            },
        );
    });
    action
}

fn readable_width_capped(available_width: f32, max_width: f32) -> f32 {
    if available_width.is_finite() {
        available_width.clamp(0.0, max_width.max(200.0))
    } else {
        max_width
    }
}

#[cfg(test)]
fn readable_width(available_width: f32) -> f32 {
    readable_width_capped(available_width, MAX_CONTENT_WIDTH)
}

pub(crate) fn render_document(
    ui: &mut Ui,
    markdown: &str,
    context: &RenderContext,
) -> Option<PreviewAction> {
    let pal = context.pal;
    if markdown.trim().is_empty() {
        empty_state(
            ui,
            pal,
            egui_phosphor::regular::FILE_TEXT,
            "This note is empty.",
        );
        return None;
    }
    if context.embed_depth == 0 {
        show_properties(ui, pal, markdown);
    }
    let cleaned = strip_markdown_comments(markdown);
    let footnotes = extract_footnotes(&cleaned);
    let lines: Vec<&str> = cleaned.lines().collect();
    let mut index = frontmatter_end(&lines);
    let mut action = None;
    while index < lines.len() {
        if lines[index].trim_start().starts_with("[^") && lines[index].contains("]:") {
            index += 1;
            continue;
        }
        let outcome = render_block(ui, context, &lines, index);
        index = outcome.next_line.max(index + 1);
        if outcome.action.is_some() {
            action = outcome.action;
        }
    }
    if !footnotes.is_empty() {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(6.0);
        section_label(ui, pal, "Footnotes");
        ui.add_space(4.0);
        for (id, body) in footnotes {
            ui.label(
                RichText::new(format!("[^{id}] {body}"))
                    .size(12.0)
                    .color(pal.text_muted),
            );
        }
    }
    action
}

fn show_properties(ui: &mut Ui, pal: Palette, markdown: &str) {
    let parsed = parse_note(markdown);
    if parsed.properties.is_empty() {
        return;
    }
    card_frame(pal).show(ui, |ui| {
        let total_w = ui.available_width();
        ui.set_min_width(total_w);
        section_label(ui, pal, "Properties");
        ui.add_space(8.0);
        let _ = render_properties_rows(ui, pal, &parsed.properties);
    });
    ui.add_space(14.0);
}

fn render_properties_rows(
    ui: &mut Ui,
    pal: Palette,
    properties: &std::collections::BTreeMap<String, String>,
) -> Vec<(egui::Rect, egui::Rect, f32)> {
    const COL_GAP: f32 = 16.0;
    let total_w = ui.available_width();
    let max_key_w = properties
        .iter()
        .map(|(key, _)| {
            ui.painter()
                .layout_no_wrap(
                    key.clone(),
                    egui::FontId::monospace(12.5),
                    pal.text_muted,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let key_col_w = (max_key_w + 8.0).clamp(96.0, (total_w * 0.34).max(96.0));
    let val_col_w = (total_w - key_col_w - COL_GAP).max(120.0);

    let mut row_rects = Vec::with_capacity(properties.len());
    for (idx, (key, value)) in properties.iter().enumerate() {
        let mut key_rect = egui::Rect::NOTHING;
        let mut val_rect = egui::Rect::NOTHING;
        ui.horizontal_top(|row| {
            row.spacing_mut().item_spacing.x = COL_GAP;
            key_rect = row
                .allocate_ui_with_layout(
                    egui::vec2(key_col_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |col| {
                        col.set_width(key_col_w);
                        col.add(
                            egui::Label::new(
                                RichText::new(key)
                                    .monospace()
                                    .size(12.5)
                                    .color(pal.text_muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(key);
                    },
                )
                .response
                .rect;
            val_rect = row
                .allocate_ui_with_layout(
                    egui::vec2(val_col_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |col| {
                        col.set_width(val_col_w);
                        render_property_value(col, pal, value);
                    },
                )
                .response
                .rect;
        });
        row_rects.push((key_rect, val_rect, val_col_w));
        if idx + 1 < properties.len() {
            ui.add_space(6.0);
        }
    }
    row_rects
}

fn parse_bracket_list(value: &str) -> Option<Vec<&str>> {
    let trimmed = value.trim();
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return None;
    }
    let items: Vec<&str> = inner
        .split(',')
        .map(|item| {
            let s = item.trim();
            s.strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(s)
                .trim()
        })
        .filter(|item| !item.is_empty())
        .collect();
    (!items.is_empty()).then_some(items)
}

fn render_property_value(ui: &mut Ui, pal: Palette, value: &str) {
    if let Some(items) = parse_bracket_list(value) {
        ui.horizontal_wrapped(|wrap| {
            wrap.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            for item in items {
                let galley = wrap.painter().layout_no_wrap(
                    item.to_owned(),
                    egui::FontId::proportional(12.0),
                    pal.text_primary,
                );
                let size = galley.size() + egui::vec2(10.0, 2.0);
                let (rect, _) = wrap.allocate_exact_size(size, egui::Sense::hover());
                wrap.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(crate::theme::RADIUS_BADGE),
                    pal.badge_bg,
                );
                wrap.painter().galley(
                    rect.center() - galley.size() / 2.0,
                    galley,
                    pal.text_primary,
                );
            }
        });
    } else {
        ui.add(
            egui::Label::new(RichText::new(value).size(13.0).color(pal.text_primary)).wrap(),
        );
    }
}

fn frontmatter_end(lines: &[&str]) -> usize {
    if lines.first().map(|line| line.trim()) != Some("---") {
        return 0;
    }
    lines
        .iter()
        .skip(1)
        .position(|line| matches!(line.trim(), "---" | "..."))
        .map_or(lines.len(), |closing| closing + 2)
}

fn render_block(
    ui: &mut Ui,
    context: &RenderContext,
    lines: &[&str],
    index: usize,
) -> BlockOutcome {
    if let Some(outcome) = containers::fenced_code(ui, context, lines, index) {
        return outcome;
    }
    if let Some(outcome) = containers::display_math_block(ui, context, lines, index) {
        return outcome;
    }
    if let Some(outcome) = containers::embed_block(ui, context, lines[index], index) {
        return outcome;
    }
    if let Some(outcome) = blocks::spacing_or_rule(ui, lines[index], index) {
        return outcome;
    }
    if let Some(outcome) = blocks::heading(ui, context, lines[index], index) {
        return outcome;
    }
    if let Some(outcome) = containers::callout(ui, context, lines, index) {
        return outcome;
    }
    if let Some(outcome) = containers::quote(ui, context, lines, index) {
        return outcome;
    }
    if let Some(outcome) = table::table_block(ui, context, lines, index) {
        return outcome;
    }
    if let Some(outcome) = blocks::task_item(ui, context, lines[index], index) {
        return outcome;
    }
    if let Some(outcome) = blocks::bullet_item(ui, context, lines[index], index) {
        return outcome;
    }
    let action = inline::render_inline_line(ui, context, lines[index]);
    BlockOutcome::consumed(index + 1, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_width_is_capped_and_safe() {
        assert_eq!(readable_width(2000.0), MAX_CONTENT_WIDTH);
        assert_eq!(readable_width(300.0), 300.0);
        assert_eq!(readable_width(-5.0), 0.0);
        assert_eq!(readable_width(f32::INFINITY), MAX_CONTENT_WIDTH);
    }

    #[test]
    fn frontmatter_end_skips_closed_block_only() {
        assert_eq!(frontmatter_end(&["# Heading", "body"]), 0);
        assert_eq!(frontmatter_end(&["---", "title: x", "---", "# Heading"]), 3);
        assert_eq!(frontmatter_end(&["---", "title: x", "unclosed"]), 3);
    }

    #[test]
    fn properties_rows_align_keys_and_values_without_overlap() {
        let props: std::collections::BTreeMap<String, String> = [
            ("has_codegraph", "true"),
            ("name", "cottondata"),
            ("path", "/Users/erendt/Code/cottondata"),
            ("repo", "https://github.com/hadinatajenta/cottondata"),
            ("stack", "[rust, egui, eframe, glow]"),
            ("status", "released-v0.12.1"),
            (
                "tags",
                "[project, rust, cotton-family, database-client, desktop]",
            ),
            ("type", "project"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(720.0, 500.0),
            )),
            ..Default::default()
        };
        let pal = Palette::dark();
        let mut measured = Vec::new();
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                card_frame(pal).show(ui, |ui| {
                    let total_w = ui.available_width();
                    ui.set_min_width(total_w);
                    measured = render_properties_rows(ui, pal, &props);
                });
            });
        });

        assert_eq!(measured.len(), props.len());
        for (idx, (key_rect, val_rect, val_col_w)) in measured.iter().enumerate() {
            assert!(
                *val_col_w > 350.0,
                "row {idx}: expected full card value column width > 350.0, got {val_col_w}"
            );
            assert!(
                (key_rect.min.y - val_rect.min.y).abs() <= 1.0,
                "row {idx}: key top {} != value top {}",
                key_rect.min.y,
                val_rect.min.y
            );
            if idx > 0 {
                let prev_bottom = measured[idx - 1].0.max.y.max(measured[idx - 1].1.max.y);
                let cur_top = key_rect.min.y.min(val_rect.min.y);
                assert!(
                    cur_top >= prev_bottom,
                    "row {idx}: top {cur_top} overlaps previous row bottom {prev_bottom}"
                );
            }
        }
    }
}
