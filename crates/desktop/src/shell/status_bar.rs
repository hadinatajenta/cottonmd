use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};

use crate::shell::widgets::{status_dot, vertical_divider};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui_kit::pill_badge;

pub fn show(ctx: &egui::Context, state: &AppState, pal: Palette) {
    egui::TopBottomPanel::bottom("status_bar")
        .exact_height(28.0)
        .frame(
            Frame::new()
                .fill(pal.bg_sidebar)
                .inner_margin(Margin::symmetric(12, 3)),
        )
        .show_separator_line(true)
        .show(ctx, |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            ui.horizontal(|ui| draw_status_row(ui, state, pal));
        });
}

fn draw_status_row(ui: &mut Ui, state: &AppState, pal: Palette) {
    ui.spacing_mut().item_spacing.x = 10.0;
    if state.watcher.is_some() {
        status_dot(ui, pal.done);
    }
    draw_muted(ui, pal, &state.vault_name());
    vertical_divider(ui, pal);
    draw_muted(ui, pal, &format!("{} notes", state.graph.note_count()));
    if let Some(message) = &state.status_message {
        vertical_divider(ui, pal);
        let right_reserve = if state.active_path().is_some() { 220.0 } else { 12.0 };
        let msg_w = (ui.available_width() - right_reserve).max(60.0);
        ui.allocate_ui(egui::vec2(msg_w, 20.0), |ui| {
            ui.add(
                egui::Label::new(RichText::new(message).size(11.5).color(pal.text_muted))
                    .truncate(),
            );
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if let Some(active_path) = state.active_path() {
            draw_note_statistics(ui, state, pal, active_path);
        }
    });
}

fn draw_note_statistics(ui: &mut Ui, state: &AppState, pal: Palette, active_path: &str) {
    let (word_count, char_count) = state.active_note_word_count();
    draw_muted(ui, pal, &format!("{word_count} words  |  {char_count} chars"));
    pill_badge(
        ui,
        pal,
        &format!("{} backlinks", state.graph.backlinks(active_path).len()),
    );
}

fn draw_muted(ui: &mut Ui, pal: Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(pal.text_muted));
}
