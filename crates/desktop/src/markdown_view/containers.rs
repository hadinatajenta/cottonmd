use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, Rect, RichText, Stroke, Ui, Vec2,
};

use super::highlight::highlight_code_job;
use super::inline::render_inline_line;
use super::math::render_math_block;
use super::mermaid::render_mermaid;
use super::{render_document, BlockOutcome, PreviewAction, RenderContext};
use crate::theme::{semibold, Palette, RADIUS_CONTROL};
use crate::ui_kit::pill_badge;

const ACCENT_BAR_WIDTH: f32 = 3.0;
const CODE_FONT_SIZE: f32 = 12.5;

pub fn fenced_code(
    ui: &mut Ui,
    context: &RenderContext,
    lines: &[&str],
    index: usize,
) -> Option<BlockOutcome> {
    let trimmed = lines[index].trim_start();
    let fence = if trimmed.starts_with("```") {
        "```"
    } else if trimmed.starts_with("~~~") {
        "~~~"
    } else {
        return None;
    };
    let language = trimmed.trim_start_matches(fence).trim();
    let body_start = index + 1;
    let body_length = lines[body_start..]
        .iter()
        .position(|line| line.trim_start().starts_with(fence))
        .unwrap_or(lines.len() - body_start);
    let code = lines[body_start..body_start + body_length].join("\n");
    if language.eq_ignore_ascii_case("mermaid") {
        render_mermaid(ui, context.pal, &code, index);
        ui.add_space(10.0);
    } else {
        show_code_block(ui, context.pal, language, &code, index);
    }
    let next_line = (body_start + body_length + 1).min(lines.len());
    Some(BlockOutcome::consumed(next_line, None))
}

fn show_code_block(ui: &mut Ui, pal: Palette, language: &str, code: &str, index: usize) {
    Frame::new()
        .fill(pal.bg_code)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if !language.is_empty() {
                    pill_badge(ui, pal, language);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(crate::ui_kit::compact_button(pal, "Copy")).clicked() {
                        ui.ctx().copy_text(code.to_string());
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::horizontal()
                .id_salt(("code_block", index))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let job = highlight_code_job(pal, language, code, CODE_FONT_SIZE);
                    ui.add(egui::Label::new(job).extend());
                });
        });
    ui.add_space(10.0);
}

pub fn display_math_block(
    ui: &mut Ui,
    context: &RenderContext,
    lines: &[&str],
    index: usize,
) -> Option<BlockOutcome> {
    let trimmed = lines[index].trim();
    if !trimmed.starts_with("$$") {
        return None;
    }
    if trimmed.len() > 4 && trimmed.ends_with("$$") {
        let inner = &trimmed[2..trimmed.len() - 2];
        render_math_block(ui, context.pal, inner);
        return Some(BlockOutcome::consumed(index + 1, None));
    }
    let body_start = index + 1;
    let body_len = lines[body_start..]
        .iter()
        .position(|l| l.trim().ends_with("$$"))
        .unwrap_or(lines.len() - body_start);
    let inner = lines[body_start..body_start + body_len].join("\n");
    render_math_block(ui, context.pal, &inner);
    let next_line = (body_start + body_len + 1).min(lines.len());
    Some(BlockOutcome::consumed(next_line, None))
}

pub fn embed_block(
    ui: &mut Ui,
    context: &RenderContext,
    line: &str,
    index: usize,
) -> Option<BlockOutcome> {
    let trimmed = line.trim();
    let (target, subpath) = if let Some(inner) = trimmed.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")) {
        let link_part = inner.split('|').next().unwrap_or(inner).trim();
        match link_part.split_once('#') {
            Some((t, sub)) => (t.trim(), Some(sub.trim())),
            None => (link_part, None),
        }
    } else if let Some(span) = cottonmd_markdown::parse_markdown_link_span(trimmed, 1)
        .filter(|_| trimmed.starts_with("!["))
    {
        (span.href.trim(), None)
    } else {
        return None;
    };

    if is_image_target(target) {
        if let Some(loader) = context.resolve_image {
            if let Some((tex_id, size)) = loader(target) {
                let max_w = ui.available_width().clamp(80.0, 680.0);
                let scale = (max_w / size.x.max(1.0)).min(1.0);
                let draw_size = size * scale;
                ui.image(egui::load::SizedTexture::new(tex_id, draw_size));
                ui.add_space(6.0);
                return Some(BlockOutcome::consumed(index + 1, None));
            }
        }
    }

    if let Some(note_resolver) = context.resolve_note {
        if context.embed_depth < 3 {
            if let Some((resolved_path, body)) = note_resolver(target, subpath) {
                if !context.embed_visited.iter().any(|p| p == &resolved_path) {
                    let mut child_visited = context.embed_visited.clone();
                    child_visited.push(resolved_path.clone());
                    let child_ctx = RenderContext {
                        pal: context.pal,
                        resolve_exists: context.resolve_exists,
                        resolve_note: context.resolve_note,
                        resolve_image: context.resolve_image,
                        hover_preview: context.hover_preview,
                        embed_depth: context.embed_depth + 1,
                        embed_visited: child_visited,
                    };
                    let mut open_clicked = false;
                    Frame::new()
                        .fill(context.pal.bg_sidebar)
                        .stroke(Stroke::new(1.0, context.pal.border))
                        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let label_w = (ui.available_width() - 60.0).max(80.0);
                                ui.allocate_ui(egui::vec2(label_w, 24.0), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("Embedded: {resolved_path}"))
                                                .font(semibold(11.5))
                                                .color(context.pal.accent),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.add(crate::ui_kit::compact_button(context.pal, "Open")).clicked() {
                                        open_clicked = true;
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            let _ = render_document(ui, &body, &child_ctx);
                        });
                    ui.add_space(8.0);
                    let action = open_clicked.then(|| PreviewAction::OpenLink(target.to_string()));
                    return Some(BlockOutcome::consumed(index + 1, action));
                }
            }
        }
    }

    None
}

fn is_image_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_callout_header(trimmed: &str) -> bool {
    trimmed.starts_with("> [!")
}

fn collect_quote_body<'a>(
    lines: &[&'a str],
    start: usize,
    should_stop_at_callout: bool,
) -> (Vec<&'a str>, usize) {
    let mut body = Vec::new();
    let mut cursor = start;
    while cursor < lines.len() {
        let trimmed = lines[cursor].trim_start();
        if !trimmed.starts_with('>') || (should_stop_at_callout && is_callout_header(trimmed)) {
            break;
        }
        body.push(trimmed.trim_start_matches('>').trim_start());
        cursor += 1;
    }
    (body, cursor)
}

pub fn callout_title(header: &str) -> String {
    header
        .strip_prefix("[!")
        .and_then(|rest| rest.split_once(']'))
        .map(|(kind, rest)| {
            if rest.trim().is_empty() {
                capitalize(kind)
            } else {
                format!("{}: {}", capitalize(kind), rest.trim())
            }
        })
        .unwrap_or_else(|| header.to_string())
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub fn callout(
    ui: &mut Ui,
    context: &RenderContext,
    lines: &[&str],
    index: usize,
) -> Option<BlockOutcome> {
    let trimmed = lines[index].trim_start();
    if !is_callout_header(trimmed) {
        return None;
    }
    let pal = context.pal;
    let title = callout_title(trimmed.trim_start_matches('>').trim());
    let (body, next_line) = collect_quote_body(lines, index + 1, false);
    let action = bar_container(ui, pal.accent_soft, pal.accent, |ui| {
        ui.label(
            RichText::new(format!("{}  {title}", egui_phosphor::regular::INFO))
                .font(semibold(13.5))
                .color(pal.accent),
        );
        ui.add_space(4.0);
        render_body_lines(ui, context, &body)
    });
    ui.add_space(10.0);
    Some(BlockOutcome::consumed(next_line, action))
}

pub fn quote(
    ui: &mut Ui,
    context: &RenderContext,
    lines: &[&str],
    index: usize,
) -> Option<BlockOutcome> {
    if !lines[index].trim_start().starts_with('>') {
        return None;
    }
    let pal = context.pal;
    let (body, next_line) = collect_quote_body(lines, index, true);
    let action = bar_container(ui, Color32::TRANSPARENT, pal.border_strong, |ui| {
        render_body_lines(ui, context, &body)
    });
    ui.add_space(10.0);
    Some(BlockOutcome::consumed(next_line, action))
}

fn render_body_lines(ui: &mut Ui, context: &RenderContext, body: &[&str]) -> Option<PreviewAction> {
    let mut action = None;
    for body_line in body {
        if let Some(line_action) = render_inline_line(ui, context, body_line) {
            action = Some(line_action);
        }
    }
    action
}

fn bar_container(
    ui: &mut Ui,
    fill: Color32,
    bar_color: Color32,
    add_contents: impl FnOnce(&mut Ui) -> Option<PreviewAction>,
) -> Option<PreviewAction> {
    let frame_response = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin {
            left: 16,
            right: 12,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        });
    let frame_rect = frame_response.response.rect;
    let bar_rect = Rect::from_min_size(
        frame_rect.min + Vec2::new(0.0, 4.0),
        Vec2::new(ACCENT_BAR_WIDTH, (frame_rect.height() - 8.0).max(0.0)),
    );
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(2), bar_color);
    frame_response.inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callout_title_combines_kind_and_custom_title() {
        assert_eq!(callout_title("[!note]"), "Note");
        assert_eq!(
            callout_title("[!warning] Careful now"),
            "Warning: Careful now"
        );
        assert_eq!(callout_title("[broken"), "[broken");
    }

    #[test]
    fn quote_body_stops_before_next_callout_when_requested() {
        let lines = ["> one", "> two", "> [!note]", "> three"];
        let (body, next) = collect_quote_body(&lines, 0, true);
        assert_eq!(body, vec!["one", "two"]);
        assert_eq!(next, 2);
        let (all_body, all_next) = collect_quote_body(&lines, 0, false);
        assert_eq!(all_body.len(), 4);
        assert_eq!(all_next, 4);
    }
}
