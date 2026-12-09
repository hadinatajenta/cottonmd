use eframe::egui::{
    self, text::LayoutJob, text::TextWrapping, Align2, Color32, CornerRadius, Frame, Margin, Rect,
    Response, RichText, Sense, Shadow, Stroke, StrokeKind, TextFormat, Ui, Vec2,
};

use crate::theme::{contrast_text_on, semibold, Palette, RADIUS_BADGE, RADIUS_CARD, RADIUS_CONTROL};

const DOT_GRID_SPACING: f32 = 22.0;
const DOT_RADIUS: f32 = 1.0;
const TREE_INDENT: f32 = 16.0;
pub const CONTROL_HEIGHT: f32 = 30.0;
pub const COMPACT_HEIGHT: f32 = 24.0;

pub fn text_input<'a>(
    text: &'a mut String,
    hint: &str,
    width: f32,
    pal: Palette,
) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(RichText::new(hint).color(pal.text_faint))
        .margin(Margin::symmetric(10, 6))
        .min_size(Vec2::new(width, CONTROL_HEIGHT))
        .desired_width(width)
        .vertical_align(egui::Align::Center)
}

pub fn password_input<'a>(
    text: &'a mut String,
    hint: &str,
    width: f32,
    pal: Palette,
) -> egui::TextEdit<'a> {
    text_input(text, hint, width, pal).password(true)
}

pub fn compact_text_input<'a>(
    text: &'a mut String,
    hint: &str,
    width: f32,
    pal: Palette,
) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(RichText::new(hint).color(pal.text_faint))
        .margin(Margin::symmetric(8, 4))
        .min_size(Vec2::new(width, COMPACT_HEIGHT + 2.0))
        .desired_width(width)
        .vertical_align(egui::Align::Center)
}

pub fn secondary_button(pal: Palette, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_owned()).size(13.0).color(pal.text_primary))
        .fill(pal.bg_elevated)
        .stroke(Stroke::new(1.0, pal.border_strong))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(Vec2::new(0.0, CONTROL_HEIGHT))
}

pub fn compact_button(pal: Palette, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_owned()).size(12.0).color(pal.text_primary))
        .small()
        .fill(pal.bg_elevated)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(Vec2::new(0.0, COMPACT_HEIGHT))
}

pub fn compact_accent_button(pal: Palette, label: &str) -> egui::Button<'static> {
    let fg = contrast_text_on(pal.accent_fill);
    egui::Button::new(RichText::new(label.to_owned()).font(semibold(12.0)).color(fg))
        .small()
        .fill(pal.accent_fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(Vec2::new(0.0, COMPACT_HEIGHT))
}

pub fn card_frame(pal: Palette) -> Frame {
    Frame::new()
        .fill(pal.bg_editor)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(10))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: pal.shadow,
        })
}

pub fn underline_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    pal: Palette,
    current: &mut T,
    tabs: &[(T, &str, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if ui.available_width() < 220.0 { 11.0 } else { 16.0 };
        for (value, icon, label) in tabs {
            let is_active = *current == *value;
            let text = if icon.is_empty() {
                (*label).to_owned()
            } else {
                format!("{icon}  {label}")
            };
            let font = if is_active {
                semibold(13.5)
            } else {
                egui::FontId::proportional(13.5)
            };
            let measure = ui
                .painter()
                .layout_no_wrap(text.clone(), font.clone(), pal.text_primary);
            let size = Vec2::new(measure.size().x, measure.size().y + 12.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let text_color = if is_active || response.hovered() {
                pal.text_primary
            } else {
                pal.text_muted
            };
            let galley = ui.painter().layout_no_wrap(text, font, text_color);
            ui.painter().galley(
                egui::pos2(rect.left(), rect.top() + 4.0),
                galley,
                text_color,
            );
            if is_active {
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        egui::pos2(rect.left(), rect.bottom() - 2.0),
                        Vec2::new(rect.width(), 2.0),
                    ),
                    CornerRadius::same(1),
                    pal.text_primary,
                );
            }
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !is_active {
                *current = *value;
                changed = true;
            }
        }
    });
    changed
}

pub fn pill_badge(ui: &mut Ui, pal: Palette, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_uppercase(),
        semibold(10.5),
        pal.text_muted,
    );
    let size = galley.size() + Vec2::new(12.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_BADGE), pal.badge_bg);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        pal.text_muted,
    );
    response
}

pub fn type_chip(ui: &mut Ui, pal: Palette, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::monospace(12.0),
        pal.text_primary,
    );
    let size = galley.size() + Vec2::new(14.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_BADGE), pal.bg_elevated);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        pal.text_primary,
    );
    response
}

pub fn search_field(
    ui: &mut Ui,
    pal: Palette,
    query: &mut String,
    hint: &str,
    shortcut_hint: &str,
) -> Response {
    let width = ui.available_width();
    let height = 32.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.bg_code);
    ui.painter().text(
        rect.left_center() + Vec2::new(10.0, 0.0),
        Align2::LEFT_CENTER,
        egui_phosphor::regular::MAGNIFYING_GLASS,
        egui::FontId::proportional(15.0),
        pal.text_muted,
    );
    let hint_width = if shortcut_hint.is_empty() { 0.0 } else { 28.0 };
    let edit_rect = Rect::from_min_max(
        rect.min + Vec2::new(32.0, 2.0),
        rect.max - Vec2::new(hint_width + 6.0, 2.0),
    );
    let response = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(edit_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().interact_size.y = edit_rect.height();
                ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text(RichText::new(hint).color(pal.text_muted))
                        .frame(false)
                        .desired_width(edit_rect.width())
                        .min_size(edit_rect.size())
                        .vertical_align(egui::Align::Center),
                )
            },
        )
        .inner;
    let border_stroke = if response.has_focus() {
        Stroke::new(1.5, pal.accent)
    } else {
        Stroke::new(1.0, pal.border_strong)
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_CONTROL),
        border_stroke,
        StrokeKind::Inside,
    );
    if !shortcut_hint.is_empty() {
        let badge_rect = Rect::from_center_size(
            rect.right_center() - Vec2::new(16.0, 0.0),
            Vec2::new(20.0, 20.0),
        );
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(RADIUS_BADGE), pal.bg_elevated);
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            shortcut_hint,
            egui::FontId::proportional(12.0),
            pal.text_muted,
        );
    }
    response
}

pub fn icon_button(ui: &mut Ui, pal: Palette, icon: &str, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.bg_elevated);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(17.0),
        if response.hovered() { pal.text_primary } else { pal.text_muted },
    );
    response
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub struct TreeRow<'a> {
    pub depth: usize,
    pub icon: &'a str,
    pub label: &'a str,
    pub meta: &'a str,
    pub is_expanded: Option<bool>,
    pub is_selected: bool,
    pub is_accented: bool,
}

pub fn tree_row(ui: &mut Ui, pal: Palette, row: &TreeRow) -> Response {
    let height = 28.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let painter = ui.painter();
    if row.is_selected {
        painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.bg_elevated);
    } else if response.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            pal.bg_elevated.gamma_multiply(0.6),
        );
    }
    for level in 0..row.depth {
        let guide_x = rect.left() + 14.0 + level as f32 * TREE_INDENT;
        painter.line_segment(
            [egui::pos2(guide_x, rect.top()), egui::pos2(guide_x, rect.bottom())],
            Stroke::new(1.0, pal.border),
        );
    }
    let content_left = rect.left() + 6.0 + row.depth as f32 * TREE_INDENT;
    if let Some(is_expanded) = row.is_expanded {
        let chevron = if is_expanded {
            egui_phosphor::regular::CARET_DOWN
        } else {
            egui_phosphor::regular::CARET_RIGHT
        };
        painter.text(
            egui::pos2(content_left + 6.0, rect.center().y),
            Align2::CENTER_CENTER,
            chevron,
            egui::FontId::proportional(12.0),
            pal.text_muted,
        );
    }
    let (icon_offset, label_offset) = if row.is_expanded.is_none() && row.depth == 0 {
        (10.0, 26.0)
    } else {
        (24.0, 40.0)
    };
    let icon_color = if row.is_accented { pal.accent } else { pal.text_muted };
    painter.text(
        egui::pos2(content_left + icon_offset, rect.center().y),
        Align2::CENTER_CENTER,
        row.icon,
        egui::FontId::proportional(15.0),
        icon_color,
    );
    let label_left = content_left + label_offset;
    let meta_right = rect.right() - 8.0;
    let total_text_w = (meta_right - label_left).max(20.0);
    let min_label_w = 84.0_f32.min(total_text_w);
    let avail_for_meta = (total_text_w - min_label_w - 8.0).max(0.0);
    let show_meta = !row.meta.is_empty()
        && (avail_for_meta >= 48.0 || (avail_for_meta >= 20.0 && row.meta.chars().count() <= 5));
    let meta_galley = if show_meta {
        let max_meta_w = avail_for_meta.min(rect.width() * 0.42);
        let mut job = LayoutJob::single_section(
            row.meta.to_owned(),
            TextFormat::simple(egui::FontId::proportional(12.0), pal.text_muted),
        );
        job.wrap = TextWrapping {
            max_width: max_meta_w,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        Some(painter.layout_job(job))
    } else {
        None
    };
    let meta_left = meta_galley
        .as_ref()
        .map_or(meta_right, |g| meta_right - g.size().x - 8.0);
    let label_max_w = (meta_left - label_left).max(20.0);
    let label_font = if row.is_selected {
        semibold(13.5)
    } else {
        egui::FontId::proportional(13.5)
    };
    let mut label_job = LayoutJob::single_section(
        row.label.to_owned(),
        TextFormat::simple(label_font, pal.text_primary),
    );
    label_job.wrap = TextWrapping {
        max_width: label_max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let label_galley = painter.layout_job(label_job);
    let clipped = painter.with_clip_rect(rect);
    clipped.galley(
        egui::pos2(label_left, rect.center().y - label_galley.size().y * 0.5),
        label_galley,
        pal.text_primary,
    );
    if let Some(meta_g) = meta_galley {
        clipped.galley(
            egui::pos2(
                meta_right - meta_g.size().x,
                rect.center().y - meta_g.size().y * 0.5,
            ),
            meta_g,
            pal.text_muted,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn paint_dot_grid(ui: &Ui, pal: Palette, rect: Rect, offset: Vec2) {
    let painter = ui.painter_at(rect);
    let start_x = rect.left() + offset.x.rem_euclid(DOT_GRID_SPACING);
    let start_y = rect.top() + offset.y.rem_euclid(DOT_GRID_SPACING);
    let mut y = start_y;
    while y < rect.bottom() {
        let mut x = start_x;
        while x < rect.right() {
            painter.circle_filled(egui::pos2(x, y), DOT_RADIUS, pal.dot_grid);
            x += DOT_GRID_SPACING;
        }
        y += DOT_GRID_SPACING;
    }
}

pub fn node_card_frame(pal: Palette, is_selected: bool) -> Frame {
    let stroke = if is_selected {
        Stroke::new(2.0, pal.accent)
    } else {
        Stroke::new(1.0, pal.border_strong)
    };
    card_frame(pal).stroke(stroke).inner_margin(Margin::same(0))
}

pub fn section_label(ui: &mut Ui, pal: Palette, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(11.0))
            .color(pal.text_muted),
    );
}

pub fn empty_state(ui: &mut Ui, pal: Palette, icon: &str, message: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.3).clamp(24.0, 160.0));
        ui.label(RichText::new(icon).size(34.0).color(pal.border_strong));
        ui.add_space(8.0);
        ui.label(RichText::new(message).color(pal.text_muted));
    });
}

pub fn ribbon_button(
    ui: &mut Ui,
    pal: Palette,
    icon: &str,
    tooltip: &str,
    active: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let inverted_dark_ribbon =
        crate::theme::contrast_text_on(pal.bg_ribbon) == Color32::WHITE
            && crate::theme::contrast_text_on(pal.bg_editor) != Color32::WHITE;
    if inverted_dark_ribbon {
        if active {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.accent);
        } else if response.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(RADIUS_CONTROL),
                Color32::from_white_alpha(28),
            );
        }
    } else if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.accent_soft);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), pal.bg_elevated);
    }
    let icon_color = if inverted_dark_ribbon {
        if active || response.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(217, 226, 233)
        }
    } else if active {
        pal.accent
    } else if response.hovered() {
        pal.text_primary
    } else {
        pal.text_muted
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(18.0),
        icon_color,
    );
    response
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn hotkey_badge(ui: &mut Ui, pal: Palette, shortcut: &str) {
    if shortcut.is_empty() {
        return;
    }
    let galley = ui.painter().layout_no_wrap(
        shortcut.to_owned(),
        egui::FontId::monospace(11.0),
        pal.text_muted,
    );
    let size = galley.size() + Vec2::new(12.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_BADGE),
        pal.bg_elevated,
        Stroke::new(1.0, pal.border_strong),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        pal.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_grid_offset_wraps_into_spacing() {
        assert!((-5.0_f32).rem_euclid(DOT_GRID_SPACING) < DOT_GRID_SPACING);
        assert!((DOT_GRID_SPACING * 3.0 + 4.0).rem_euclid(DOT_GRID_SPACING) - 4.0 < 1e-3);
    }

    #[test]
    fn search_field_does_not_expand_narrow_side_panel() {
        let ctx = egui::Context::default();
        let pal = Palette::dark();
        let mut query = String::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let panel_id = egui::Id::new("test_files_panel");
        let mut panel_w = 0.0;
        // Frame 1: initial render, then shrink PanelState to 180px (simulating drag left)
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::SidePanel::left(panel_id)
                .resizable(true)
                .default_width(240.0)
                .min_width(180.0)
                .max_width(440.0)
                .show(ctx, |ui| {
                    search_field(ui, pal, &mut query, "Filter files...", "/");
                });
        });
        ctx.data_mut(|d| {
            let state = egui::containers::panel::PanelState {
                rect: Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(180.0, 600.0)),
            };
            d.insert_temp(panel_id, state);
        });
        // Frame 2: verify panel stays at 180px and does not snap back wider
        let _ = ctx.run(raw, |ctx| {
            let resp = egui::SidePanel::left(panel_id)
                .resizable(true)
                .default_width(240.0)
                .min_width(180.0)
                .max_width(440.0)
                .show(ctx, |ui| {
                    search_field(ui, pal, &mut query, "Filter files...", "/");
                });
            panel_w = resp.response.rect.width();
        });
        assert!(panel_w <= 181.0, "SidePanel snapped back to {panel_w}");
    }
}
