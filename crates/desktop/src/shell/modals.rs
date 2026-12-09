use cottonmd_vault::VaultFile;
use eframe::egui::{self, Align2, Key, Margin, Modifiers, Ui};
use egui_phosphor::regular as icons;

use crate::file_tree::file_display_name;
use crate::shell::widgets::{accent_button, muted_text, pick_vault_folder};
use crate::shell::{command_palette, file_dialogs, settings_modal};
use crate::state::{move_selection, AppState};
use crate::theme::Palette;
use crate::ui_kit::{
    card_frame, search_field, secondary_button, section_label, text_input, tree_row, TreeRow,
};

const QUICK_SWITCHER_WIDTH: f32 = 640.0;
const QUICK_SWITCHER_MAX_LIST_HEIGHT: f32 = 340.0;
const NEW_NOTE_WIDTH: f32 = 420.0;

pub fn show(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if state.any_modal_open() {
        let screen = ctx.screen_rect();
        let backdrop = egui::Area::new(egui::Id::new("modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(110));
                resp
            })
            .inner;
        if backdrop.clicked() {
            state.close_all_modals();
        }
    }
    draw_quick_switcher(ctx, state, pal);
    if command_palette::show(ctx, state, pal) {
        pick_vault_folder(state);
    }
    draw_new_note_dialog(ctx, state, pal);
    draw_template_picker(ctx, state, pal);
    draw_note_composer(ctx, state, pal);
    file_dialogs::show(ctx, state, pal);
    settings_modal::show(ctx, state, pal);
}

fn draw_template_picker(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if !state.show_template_picker {
        return;
    }
    let prefix = state.config.templates_folder.trim().trim_matches('/').to_ascii_lowercase();
    let templates: Vec<String> = state
        .files
        .iter()
        .filter(|f| {
            prefix.is_empty()
                || f.relative_path.to_ascii_lowercase().starts_with(&prefix)
        })
        .map(|f| f.relative_path.clone())
        .collect();

    let mut chosen: Option<String> = None;
    let mut close = false;
    let screen = ctx.screen_rect();
    let modal_w = 420.0_f32.min((screen.width() - 40.0).max(260.0));
    let list_max_h = (screen.height() - 220.0).clamp(140.0, 260.0);
    egui::Window::new("Insert Template")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modal_frame(pal))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            section_label(ui, pal, "Insert template");
            ui.add_space(6.0);
            if templates.is_empty() {
                muted_text(ui, pal, &format!("No files found in '{prefix}'."));
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("template_picker_scroll")
                    .max_height(list_max_h)
                    .show(ui, |ui| {
                        for path in &templates {
                            let label = file_display_name(path);
                            let row = TreeRow {
                                depth: 0,
                                icon: icons::FILE_TEXT,
                                label: &label,
                                meta: path,
                                is_expanded: None,
                                is_selected: false,
                                is_accented: false,
                            };
                            if tree_row(ui, pal, &row).clicked() {
                                chosen = Some(path.clone());
                            }
                        }
                    });
            }
            ui.add_space(10.0);
            if ui.add(secondary_button(pal, "Cancel")).clicked() {
                close = true;
            }
        });

    if let Some(tpl) = chosen {
        state.insert_template_by_path(&tpl);
        state.show_template_picker = false;
    } else if close {
        state.show_template_picker = false;
    }
}

fn draw_note_composer(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if !state.show_note_composer {
        return;
    }
    let mut merge = false;
    let mut extract = false;
    let mut close = false;
    let modal_w = 440.0_f32.min((ctx.screen_rect().width() - 40.0).max(260.0));
    egui::Window::new("Note Composer")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modal_frame(pal))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            section_label(ui, pal, "Note Composer — Merge");
            ui.add_space(4.0);
            muted_text(ui, pal, "Append active note into target vault path:");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(text_input(
                    &mut state.composer_merge_target,
                    "Notes/Target.md",
                    280.0,
                    pal,
                ));
                if ui.add(accent_button(pal, "Merge")).clicked() {
                    merge = true;
                }
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(12.0);
            section_label(ui, pal, "Note Composer — Extract Lines");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                muted_text(ui, pal, "Lines:");
                ui.add(text_input(&mut state.composer_start_line, "1", 56.0, pal));
                muted_text(ui, pal, "to");
                ui.add(text_input(&mut state.composer_end_line, "1", 56.0, pal));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(text_input(
                    &mut state.composer_extract_title,
                    "Extracted Note Title",
                    260.0,
                    pal,
                ));
                if ui.add(accent_button(pal, "Extract")).clicked() {
                    extract = true;
                }
            });
            ui.add_space(12.0);
            if ui.add(secondary_button(pal, "Close")).clicked() {
                close = true;
            }
        });

    if merge {
        let target = state.composer_merge_target.clone();
        state.merge_active_note_into(&target);
        state.show_note_composer = false;
    } else if extract {
        let start = state.composer_start_line.trim().parse::<usize>().unwrap_or(1);
        let end = state.composer_end_line.trim().parse::<usize>().unwrap_or(start);
        let title = state.composer_extract_title.clone();
        state.extract_lines_to_new_note(start, end, &title);
        state.show_note_composer = false;
    } else if close {
        state.show_note_composer = false;
    }
}

fn modal_frame(pal: Palette) -> egui::Frame {
    card_frame(pal).inner_margin(Margin::same(14))
}

fn consume_navigation_step(ctx: &egui::Context) -> isize {
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
            1
        } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
            -1
        } else {
            0
        }
    })
}

fn draw_quick_switcher(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if !state.show_quick_switcher {
        return;
    }
    let matches: Vec<VaultFile> = state.quick_switcher_matches().into_iter().cloned().collect();
    let navigation_step = consume_navigation_step(ctx);
    state.quick_switcher_selected =
        move_selection(state.quick_switcher_selected, navigation_step, matches.len());
    let mut chosen_path = None;
    let screen = ctx.screen_rect();
    let modal_w = QUICK_SWITCHER_WIDTH.min((screen.width() - 40.0).max(280.0));
    let list_max_h = (screen.height() - 220.0).clamp(140.0, QUICK_SWITCHER_MAX_LIST_HEIGHT);
    egui::Window::new("Quick Switcher")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, [0.0, 90.0])
        .frame(modal_frame(pal))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            chosen_path = draw_quick_switcher_body(ui, state, pal, &matches, list_max_h, navigation_step != 0);
        });
    if let Some(relative_path) = chosen_path {
        state.open_file(&relative_path);
        state.show_quick_switcher = false;
    }
}

fn draw_quick_switcher_body(
    ui: &mut Ui,
    state: &mut AppState,
    pal: Palette,
    matches: &[VaultFile],
    list_max_h: f32,
    should_scroll_to_selection: bool,
) -> Option<String> {
    let field_response = search_field(
        ui,
        pal,
        &mut state.quick_switcher_query,
        "Type a note name or path...",
        "",
    );
    if state.quick_switcher_focus_needed {
        field_response.request_focus();
        state.quick_switcher_focus_needed = false;
    }
    if field_response.changed() {
        state.quick_switcher_selected = 0;
    }
    ui.add_space(10.0);
    section_label(ui, pal, "Notes");
    ui.add_space(4.0);
    let mut chosen_path = draw_match_list(ui, state, pal, matches, list_max_h, should_scroll_to_selection);
    if ui.ctx().input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
        chosen_path = matches
            .get(state.quick_switcher_selected)
            .map(|file| file.relative_path.clone());
    }
    ui.add_space(8.0);
    muted_text(ui, pal, "Up/Down to navigate    Enter to open    Esc to close");
    chosen_path
}

fn draw_match_list(
    ui: &mut Ui,
    state: &AppState,
    pal: Palette,
    matches: &[VaultFile],
    list_max_h: f32,
    should_scroll_to_selection: bool,
) -> Option<String> {
    if matches.is_empty() {
        muted_text(ui, pal, "No matching notes.");
        return None;
    }
    let mut chosen_path = None;
    egui::ScrollArea::vertical()
        .id_salt("quick_switcher_scroll")
        .max_height(list_max_h)
        .show(ui, |ui| {
            for (index, file) in matches.iter().enumerate() {
                let is_selected = index == state.quick_switcher_selected;
                let row = TreeRow {
                    depth: 0,
                    icon: icons::FILE_TEXT,
                    label: &file.stem,
                    meta: &file.relative_path,
                    is_expanded: None,
                    is_selected,
                    is_accented: false,
                };
                let response = tree_row(ui, pal, &row);
                if is_selected && should_scroll_to_selection {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    chosen_path = Some(file.relative_path.clone());
                }
            }
        });
    chosen_path
}

pub fn initial_note_content(note_name: &str) -> String {
    format!("# {}\n\n", file_display_name(note_name))
}

fn draw_new_note_dialog(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if !state.show_new_note_dialog {
        return;
    }
    let mut should_create = false;
    let mut should_close = false;
    let modal_w = NEW_NOTE_WIDTH.min((ctx.screen_rect().width() - 40.0).max(260.0));
    egui::Window::new("Create New Note")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modal_frame(pal))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            section_label(ui, pal, "New note");
            ui.add_space(6.0);
            muted_text(ui, pal, "Note path relative to vault (e.g. Notes/Ideas.md)");
            ui.add_space(6.0);
            let field_response = ui.add(text_input(
                &mut state.new_note_name,
                "Untitled.md",
                ui.available_width(),
                pal,
            ));
            if state.new_note_focus_needed {
                field_response.request_focus();
                state.new_note_focus_needed = false;
            }
            should_create = field_response.lost_focus()
                && ui.input(|input| input.key_pressed(Key::Enter));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                should_create |= ui.add(accent_button(pal, "Create")).clicked();
                should_close = ui.add(secondary_button(pal, "Cancel")).clicked();
            });
        });
    if should_create {
        let note_name = state.new_note_name.clone();
        state.create_and_open_note(&note_name, &initial_note_content(&note_name));
        state.show_new_note_dialog = false;
    } else if should_close {
        state.show_new_note_dialog = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_content_uses_file_name_without_extension_as_title() {
        assert_eq!(initial_note_content("Notes/Ideas.md"), "# Ideas\n\n");
        assert_eq!(initial_note_content("Plain"), "# Plain\n\n");
    }
}
