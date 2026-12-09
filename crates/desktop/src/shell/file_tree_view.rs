use cottonmd_vault::EntryKind;
use eframe::egui::{self, Ui};
use egui_phosphor::regular as icons;

use crate::file_tree::{
    file_display_name, filter_files, flatten_tree, kind_label, parent_folder, TreeEntryKind,
};
use crate::shell::widgets::muted_text;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui_kit::{icon_button, search_field, tree_row, TreeRow};

enum FileAction {
    Open(String),
    OpenNewTab(String),
    NewNoteIn(String),
    NewFolderIn(String),
    Rename(String),
    Move(String),
    Duplicate(String),
    Delete(String),
}

pub fn draw_files_tab(ui: &mut Ui, state: &mut AppState, pal: Palette) -> Option<String> {
    draw_actions_toolbar(ui, state, pal);
    ui.add_space(6.0);
    draw_filter_row(ui, state, pal);
    ui.add_space(8.0);
    let mut action: Option<FileAction> = None;
    egui::ScrollArea::vertical()
        .id_salt("files_tree_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            action = if state.file_filter.trim().is_empty() {
                draw_tree(ui, state, pal)
            } else {
                draw_filtered_files(ui, state, pal)
            };
        });

    match action {
        Some(FileAction::Open(path)) => return Some(path),
        Some(FileAction::OpenNewTab(path)) => state.open_file_in_new_tab(&path),
        Some(FileAction::NewNoteIn(folder)) => state.open_new_note_dialog(Some(&folder)),
        Some(FileAction::NewFolderIn(folder)) => state.open_new_folder_dialog(&folder),
        Some(FileAction::Rename(path)) => state.open_rename_dialog(&path),
        Some(FileAction::Move(path)) => state.open_move_dialog(&path),
        Some(FileAction::Duplicate(path)) => state.duplicate_entry(&path),
        Some(FileAction::Delete(path)) => state.open_delete_dialog(&path),
        None => {}
    }
    None
}

fn draw_actions_toolbar(ui: &mut Ui, state: &mut AppState, pal: Palette) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 4.0);
        if icon_button(ui, pal, icons::NOTE_PENCIL, "New note").clicked() {
            state.open_new_note_dialog(None);
        }
        if icon_button(ui, pal, icons::FOLDER_PLUS, "New folder").clicked() {
            state.open_new_folder_dialog("");
        }
        if icon_button(ui, pal, icons::ARROWS_IN_SIMPLE, "Collapse all folders").clicked() {
            for entry in flatten_tree(&state.folder_tree, &Default::default()) {
                if let TreeEntryKind::Folder { path, .. } = entry.kind {
                    state.collapsed_folders.insert(path);
                }
            }
        }
        if icon_button(ui, pal, icons::ARROWS_OUT_SIMPLE, "Expand all folders").clicked() {
            state.collapsed_folders.clear();
        }
        if icon_button(ui, pal, icons::ARROWS_CLOCKWISE, "Reload vault").clicked() {
            state.reindex_vault();
        }
    });
}

fn draw_filter_row(ui: &mut Ui, state: &mut AppState, pal: Palette) {
    let field_response = search_field(ui, pal, &mut state.file_filter, "Filter files...", "/");
    if state.should_focus_file_filter {
        field_response.request_focus();
        state.should_focus_file_filter = false;
    }
}

fn draw_tree(ui: &mut Ui, state: &mut AppState, pal: Palette) -> Option<FileAction> {
    if state.folder_tree.file_count() == 0 {
        muted_text(ui, pal, "This vault has no files yet.");
        return None;
    }
    let mut action: Option<FileAction> = None;
    let mut toggled_folder = None;
    for entry in flatten_tree(&state.folder_tree, &state.collapsed_folders) {
        match &entry.kind {
            TreeEntryKind::Folder {
                path,
                is_expanded,
                file_count,
            } => {
                let file_count_text = file_count.to_string();
                let row = TreeRow {
                    depth: entry.depth,
                    icon: if *is_expanded {
                        icons::FOLDER_OPEN
                    } else {
                        icons::FOLDER
                    },
                    label: &entry.name,
                    meta: &file_count_text,
                    is_expanded: Some(*is_expanded),
                    is_selected: false,
                    is_accented: false,
                };
                let resp = tree_row(ui, pal, &row);
                if resp.clicked() {
                    toggled_folder = Some(path.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("New note here").clicked() {
                        action = Some(FileAction::NewNoteIn(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("New folder here").clicked() {
                        action = Some(FileAction::NewFolderIn(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Rename folder").clicked() {
                        action = Some(FileAction::Rename(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Move folder to trash").clicked() {
                        action = Some(FileAction::Delete(path.clone()));
                        ui.close_menu();
                    }
                });
            }
            TreeEntryKind::File { relative_path } => {
                let resp = draw_file_row(ui, state, pal, relative_path, &entry.name, entry.depth);
                if resp.clicked() {
                    action = Some(FileAction::Open(relative_path.clone()));
                }
                attach_file_context_menu(&resp, relative_path, &mut action);
            }
        }
    }
    if let Some(folder_path) = toggled_folder {
        state.toggle_folder(&folder_path);
    }
    action
}

fn draw_filtered_files(ui: &mut Ui, state: &AppState, pal: Palette) -> Option<FileAction> {
    let matches = filter_files(&state.files, &state.file_filter);
    if matches.is_empty() {
        muted_text(ui, pal, "No files match this filter.");
        return None;
    }
    let mut action: Option<FileAction> = None;
    for file in matches {
        let parent = parent_folder(&file.relative_path);
        let label = file_display_name(&file.relative_path);
        let row = file_tree_row(state, &file.relative_path, &label, parent, 0);
        let resp = tree_row(ui, pal, &row);
        if resp.clicked() {
            action = Some(FileAction::Open(file.relative_path.clone()));
        }
        attach_file_context_menu(&resp, &file.relative_path, &mut action);
    }
    action
}

fn attach_file_context_menu(
    resp: &egui::Response,
    relative_path: &str,
    action: &mut Option<FileAction>,
) {
    resp.context_menu(|ui| {
        if ui.button("Open in new tab").clicked() {
            *action = Some(FileAction::OpenNewTab(relative_path.to_string()));
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Rename (update links)").clicked() {
            *action = Some(FileAction::Rename(relative_path.to_string()));
            ui.close_menu();
        }
        if ui.button("Move to...").clicked() {
            *action = Some(FileAction::Move(relative_path.to_string()));
            ui.close_menu();
        }
        if ui.button("Duplicate").clicked() {
            *action = Some(FileAction::Duplicate(relative_path.to_string()));
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Move to trash").clicked() {
            *action = Some(FileAction::Delete(relative_path.to_string()));
            ui.close_menu();
        }
    });
}

pub fn draw_file_row(
    ui: &mut Ui,
    state: &AppState,
    pal: Palette,
    relative_path: &str,
    label: &str,
    depth: usize,
) -> egui::Response {
    let meta = state
        .file_map
        .get(relative_path)
        .map_or("", |file| kind_label(file.kind));
    let row = file_tree_row(state, relative_path, label, meta, depth);
    tree_row(ui, pal, &row)
}

fn file_tree_row<'a>(
    state: &AppState,
    relative_path: &str,
    label: &'a str,
    meta: &'a str,
    depth: usize,
) -> TreeRow<'a> {
    let kind = state
        .file_map
        .get(relative_path)
        .map_or(EntryKind::Markdown, |file| file.kind);
    TreeRow {
        depth,
        icon: file_icon(kind),
        label,
        meta,
        is_expanded: None,
        is_selected: state.active_path() == Some(relative_path),
        is_accented: matches!(kind, EntryKind::Canvas | EntryKind::Base),
    }
}

fn file_icon(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Markdown => icons::FILE_TEXT,
        EntryKind::Canvas => icons::SQUARES_FOUR,
        EntryKind::Base => icons::TABLE,
        EntryKind::Pdf => icons::FILE_PDF,
        EntryKind::Attachment => icons::PAPERCLIP,
    }
}
