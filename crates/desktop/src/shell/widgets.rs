use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, Ui, Vec2};

use crate::state::AppState;
use crate::theme::{contrast_text_on, semibold, Palette, RADIUS_CONTROL};
use crate::ui_kit::{pill_badge, section_label, CONTROL_HEIGHT};

pub fn muted_text(ui: &mut Ui, pal: Palette, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(pal.text_muted));
}

pub fn setting_heading(ui: &mut Ui, pal: Palette, title: &str) {
    ui.label(RichText::new(title).font(semibold(14.0)).color(pal.text_primary));
}

pub fn field_label(ui: &mut Ui, pal: Palette, label: &str) {
    ui.label(RichText::new(label).size(12.5).color(pal.text_muted));
}

pub fn section_header(ui: &mut Ui, pal: Palette, title: &str, count: Option<usize>) {
    ui.horizontal(|ui| {
        section_label(ui, pal, title);
        if let Some(count) = count {
            pill_badge(ui, pal, &count.to_string());
        }
    });
}

pub fn vertical_divider(ui: &mut Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.border_strong);
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn accent_button(pal: Palette, label: &str) -> egui::Button<'static> {
    let fg = contrast_text_on(pal.accent_fill);
    egui::Button::new(RichText::new(label.to_owned()).font(semibold(13.0)).color(fg))
        .fill(pal.accent_fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(Vec2::new(0.0, CONTROL_HEIGHT))
}

pub fn pick_vault_folder(state: &mut AppState) {
    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
        state.open_vault(&folder);
    }
}
