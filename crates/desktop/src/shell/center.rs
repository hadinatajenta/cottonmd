use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use cottonmd_markdown::extract_section;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke, TextStyle, Ui};

use crate::bases_view::{BasesOutcome, BasesViewState};
use crate::canvas_view::{CanvasOutcome, CanvasViewState};
use crate::editor_view::{
    draw_autocomplete_strip, draw_editor_toolbar, draw_find_bar, draw_highlighted_editor,
    draw_live_preview, EditorOutcome, EditorUiState,
};
use crate::graph_view::GraphViewState;
use crate::markdown_view::{render_markdown_preview_with_services, PreviewAction};
use crate::pdf_view::render_pdf_view;
use crate::shell::tab_bar::{self, TabBarAction};
use crate::shell::widgets::{accent_button, pick_vault_folder};
use crate::shell::MOD_KEY;
use crate::state::{resolve_link_in_files, resolve_relative_in_files, AppState, LeftTab};
use crate::theme::{Palette, RADIUS_CONTROL};
use crate::ui_kit::{hotkey_badge, secondary_button};
use crate::workspace::{NoteViewMode, TabKind};

const READABLE_MAX_WIDTH: f32 = 700.0;

#[derive(Default)]
pub struct PaneViews {
    graph: GraphViewState,
    bases: BasesViewState,
    canvases: HashMap<u64, CanvasViewState>,
    editor_ui: EditorUiState,
}

#[derive(Default)]
pub struct CenterViews {
    panes: Vec<PaneViews>,
}

#[derive(Default)]
struct PaneOutcome {
    opened_path: Option<String>,
    preview_action: Option<PreviewAction>,
    tab_action: Option<TabBarAction>,
    property_edit: Option<(String, String, String)>,
    save_tab: bool,
    note_mutated: bool,
    paste_image: bool,
    open_template_picker: bool,
    clicked_pane: bool,
}

pub fn show(ctx: &egui::Context, state: &mut AppState, views: &mut CenterViews, pal: Palette) {
    let pane_count = state.workspace.panes.len().max(1);
    while views.panes.len() < pane_count {
        views.panes.push(PaneViews::default());
    }
    views.panes.truncate(pane_count);

    if state.pending_toggle_find {
        let focused = state.workspace.focused_pane.min(views.panes.len().saturating_sub(1));
        views.panes[focused].editor_ui.show_find = !views.panes[focused].editor_ui.show_find;
        state.pending_toggle_find = false;
    }

    let open_tab_ids: HashSet<u64> = state
        .workspace
        .panes
        .iter()
        .flat_map(|p| p.tabs.iter().map(|t| t.id))
        .collect();
    for pv in &mut views.panes {
        pv.canvases.retain(|id, _| open_tab_ids.contains(id));
    }

    let mut outcomes: Vec<PaneOutcome> = Vec::with_capacity(pane_count);
    egui::CentralPanel::default()
        .frame(Frame::new().fill(pal.bg_editor).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            if pane_count == 1 {
                outcomes.push(draw_pane(ui, state, &mut views.panes[0], 0, pal));
            } else {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.columns(pane_count, |columns| {
                    for (idx, col_ui) in columns.iter_mut().enumerate() {
                        if idx > 0 {
                            let r = col_ui.max_rect();
                            col_ui.painter().line_segment(
                                [egui::pos2(r.left(), r.top()), egui::pos2(r.left(), r.bottom())],
                                Stroke::new(1.0, pal.border),
                            );
                        }
                        let out = draw_pane(col_ui, state, &mut views.panes[idx], idx, pal);
                        outcomes.push(out);
                    }
                });
            }
        });

    for (pane_idx, outcome) in outcomes.into_iter().enumerate() {
        if outcome.clicked_pane {
            state.workspace.focused_pane = pane_idx;
            state.record_active_note_if_any();
        }
        if outcome.note_mutated {
            state.workspace.focused_pane = pane_idx;
            state.record_active_note_if_any();
            state.note_edited();
        }
        if outcome.paste_image {
            state.paste_image_to_active_note();
        }
        if outcome.open_template_picker {
            state.show_template_picker = true;
        }
        if let Some(tab_action) = outcome.tab_action {
            apply_tab_action(state, tab_action);
        }
        if outcome.save_tab {
            let tab_idx = state.workspace.panes[pane_idx].active_tab;
            state.save_tab(pane_idx, tab_idx);
        }
        if let Some((path, key, val)) = outcome.property_edit {
            state.set_note_property(&path, &key, &val);
        }
        apply_content_outcome(state, pane_idx, outcome.opened_path, outcome.preview_action);
    }
}

fn draw_pane(
    ui: &mut Ui,
    state: &mut AppState,
    pane_views: &mut PaneViews,
    pane_idx: usize,
    pal: Palette,
) -> PaneOutcome {
    let mut outcome = PaneOutcome::default();
    let pane_rect = ui.available_rect_before_wrap();
    if ui.rect_contains_pointer(pane_rect) && ui.input(|i| i.pointer.any_pressed()) {
        outcome.clicked_pane = true;
    }

    outcome.tab_action = tab_bar::show(ui, state, pane_idx, pal);
    ui.add(egui::Separator::default().spacing(0.0));

    if let Some(conflict_path) = state.external_conflict_path.clone() {
        if state.workspace.panes[pane_idx].active().kind.path() == Some(conflict_path.as_str()) {
            draw_conflict_banner(ui, state, &conflict_path, pal);
        }
    }

    let max_width = if state.config.readable_line_length {
        READABLE_MAX_WIDTH
    } else {
        10_000.0
    };
    let font_size = state.config.font_size;
    let vim_enabled = state.config.vim_mode;
    let files = state.files.clone();
    let tags: Vec<String> = state.graph.tags().keys().cloned().collect();
    let active_path = state.workspace.panes[pane_idx]
        .active()
        .kind
        .path()
        .map(str::to_string);
    let vault_opt = state.vault.clone();
    let egui_ctx = ui.ctx().clone();

    let link_exists = |target: &str| {
        resolve_link_in_files(&files, target).is_some()
            || resolve_relative_in_files(&files, active_path.as_deref(), target).is_some()
    };

    let resolve_note = |target: &str, subpath: Option<&str>| -> Option<(String, String)> {
        let vault = vault_opt.as_ref()?;
        let path = resolve_link_in_files(&files, target)
            .or_else(|| resolve_relative_in_files(&files, active_path.as_deref(), target))?;
        let text = vault.read_to_string(&path).ok()?;
        let body = match subpath {
            Some(sub) => extract_section(&text, sub).unwrap_or(text),
            None => text,
        };
        Some((path, body))
    };

    let hover_preview = |target: &str| -> Option<String> {
        let vault = vault_opt.as_ref()?;
        let path = resolve_link_in_files(&files, target)
            .or_else(|| resolve_relative_in_files(&files, active_path.as_deref(), target))?;
        let text = vault.read_to_string(&path).ok()?;
        let preview: String = text.lines().take(12).collect::<Vec<_>>().join("\n");
        Some(format!("{path}\n---\n{preview}"))
    };

    let image_cache_cell = std::cell::RefCell::new(std::mem::take(&mut state.image_cache));
    let resolve_image = |target: &str| -> Option<(egui::TextureId, egui::Vec2)> {
        let vault = vault_opt.as_ref()?;
        let path = resolve_link_in_files(&files, target)
            .or_else(|| resolve_relative_in_files(&files, active_path.as_deref(), target))
            .unwrap_or_else(|| target.to_string());
        image_cache_cell
            .borrow_mut()
            .get_or_load(&egui_ctx, vault, &path)
    };

    Frame::new()
        .fill(pal.bg_editor)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let active_idx = state.workspace.panes[pane_idx]
                .active_tab
                .min(state.workspace.panes[pane_idx].tabs.len().saturating_sub(1));
            let active_tab_id = state.workspace.panes[pane_idx].tabs[active_idx].id;
            enum ViewTag {
                None,
                Graph,
                Bases,
                BaseFile(String, cottonmd_bases::BaseFileSpec, Option<String>, bool),
            }
            let view_tag = match &state.workspace.panes[pane_idx].tabs[active_idx].kind {
                TabKind::Graph => ViewTag::Graph,
                TabKind::Bases => ViewTag::Bases,
                TabKind::BaseFile {
                    path,
                    spec,
                    error,
                    dirty,
                } => ViewTag::BaseFile(path.clone(), spec.clone(), error.clone(), *dirty),
                _ => ViewTag::None,
            };

            ui.push_id(("pane_tab", pane_idx, active_tab_id), |ui| {
                match view_tag {
                    ViewTag::Graph => {
                        outcome.opened_path = pane_views.graph.ui(ui, state, pal);
                    }
                    ViewTag::Bases => {
                        let bases_out: BasesOutcome = pane_views.bases.ui(ui, state, pal);
                        outcome.opened_path = bases_out.opened_path;
                        outcome.property_edit = bases_out.property_edit;
                    }
                    ViewTag::BaseFile(base_path, mut spec_copy, error, dirty_val) => {
                        if let Some(err) = error {
                            ui.label(
                                RichText::new(format!("Base YAML parse error: {err}"))
                                    .color(pal.unresolved),
                            );
                        }
                        let bases_out = pane_views.bases.ui_base_file(
                            ui,
                            state,
                            &base_path,
                            &mut spec_copy,
                            dirty_val,
                            pal,
                        );
                        if bases_out.mutated {
                            if let TabKind::BaseFile { spec, dirty, .. } =
                                &mut state.workspace.panes[pane_idx].tabs[active_idx].kind
                            {
                                *spec = spec_copy;
                                *dirty = true;
                            }
                            outcome.note_mutated = true;
                        }
                        outcome.opened_path = bases_out.opened_path;
                        outcome.property_edit = bases_out.property_edit;
                        outcome.save_tab = bases_out.save_requested;
                    }
                    ViewTag::None => {
                        let kind = &mut state.workspace.panes[pane_idx].tabs[active_idx].kind;
                        match kind {
                            TabKind::Canvas {
                                doc, error, dirty, ..
                            } => {
                                if let Some(err) = error {
                                    ui.label(
                                        RichText::new(format!("Canvas JSON parse error: {err}"))
                                            .color(pal.unresolved),
                                    );
                                }
                                let canvas_state = pane_views.canvases.entry(active_tab_id).or_default();
                                let canvas_out: CanvasOutcome =
                                    canvas_state.ui(ui, doc.as_mut(), *dirty, pal);
                                if canvas_out.mutated {
                                    *dirty = true;
                                    outcome.note_mutated = true;
                                }
                                outcome.opened_path = canvas_out.open_file;
                                outcome.save_tab = canvas_out.save_requested;
                            }
                            TabKind::Pdf {
                                path,
                                doc,
                                current_page,
                            } => {
                                let abs: Option<PathBuf> = vault_opt
                                    .as_ref()
                                    .and_then(|v| v.resolve_checked(path).ok());
                                render_pdf_view(ui, doc, current_page, abs.as_deref(), pal);
                            }
                            TabKind::Empty => {
                                draw_welcome(ui, vault_opt.is_some(), pal);
                            }
                            TabKind::Note {
                                editor_buffer,
                                mode,
                                ..
                            } => {
                                let ed_out = draw_note_area(
                                    ui,
                                    pane_idx,
                                    active_tab_id,
                                    editor_buffer,
                                    *mode,
                                    &mut pane_views.editor_ui,
                                    vim_enabled,
                                    &files,
                                    &tags,
                                    pal,
                                    font_size,
                                    max_width,
                                    &link_exists,
                                    &resolve_note,
                                    &resolve_image,
                                    &hover_preview,
                                );
                                outcome.preview_action = ed_out.preview_action;
                                outcome.note_mutated = ed_out.mutated;
                                outcome.paste_image = ed_out.paste_image_requested;
                                outcome.open_template_picker = ed_out.open_template_picker;
                            }
                            _ => {}
                        }
                    }
                }
            });
        });

    state.image_cache = image_cache_cell.into_inner();

    if let Some(first_welcome_action) = take_welcome_action(ui) {
        match first_welcome_action {
            WelcomeAction::OpenVault => pick_vault_folder(state),
            WelcomeAction::NewNote => state.open_new_note_dialog(None),
            WelcomeAction::QuickSwitch => state.open_quick_switcher(),
        }
    }

    outcome
}

#[allow(clippy::too_many_arguments)]
fn draw_note_area(
    ui: &mut Ui,
    pane_idx: usize,
    tab_id: u64,
    editor_buffer: &mut String,
    mode: NoteViewMode,
    ed: &mut EditorUiState,
    vim_enabled: bool,
    files: &[cottonmd_vault::VaultFile],
    tags: &[String],
    pal: Palette,
    font_size: f32,
    max_width: f32,
    link_exists: &dyn Fn(&str) -> bool,
    resolve_note: &dyn Fn(&str, Option<&str>) -> Option<(String, String)>,
    resolve_image: &dyn Fn(&str) -> Option<(egui::TextureId, egui::Vec2)>,
    hover_preview: &dyn Fn(&str) -> Option<String>,
) -> EditorOutcome {
    let mut outcome = EditorOutcome::default();
    if mode != NoteViewMode::Preview {
        draw_editor_toolbar(ui, ed, vim_enabled, pal, &mut outcome);
        if draw_find_bar(ui, ed, editor_buffer, pal) {
            outcome.mutated = true;
        }
        if draw_autocomplete_strip(ui, editor_buffer, files, tags, pal) {
            outcome.mutated = true;
        }
    }

    match mode {
        NoteViewMode::Edit => {
            egui::ScrollArea::vertical()
                .id_salt(("note_edit_scroll", pane_idx, tab_id))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let w = ui.available_width().clamp(200.0, max_width);
                        ui.set_width(w);
                        if draw_highlighted_editor(
                            ui,
                            tab_id,
                            editor_buffer,
                            ed,
                            vim_enabled,
                            font_size,
                            pal,
                        ) {
                            outcome.mutated = true;
                        }
                    });
                });
        }
        NoteViewMode::Preview => {
            let content = editor_buffer.clone();
            outcome.preview_action = egui::ScrollArea::vertical()
                .id_salt(("note_preview_scroll", pane_idx, tab_id))
                .show(ui, |ui| {
                    render_markdown_preview_with_services(
                        ui,
                        &content,
                        pal,
                        link_exists,
                        Some(resolve_note),
                        Some(resolve_image),
                        Some(hover_preview),
                        max_width,
                    )
                })
                .inner;
        }
        NoteViewMode::LivePreview => {
            let (act, mut_flag) = egui::ScrollArea::vertical()
                .id_salt(("note_live_scroll", pane_idx, tab_id))
                .show(ui, |ui| {
                    draw_live_preview(
                        ui,
                        tab_id,
                        editor_buffer,
                        ed,
                        pal,
                        font_size,
                        max_width,
                        link_exists,
                        Some(resolve_note),
                        Some(resolve_image),
                        Some(hover_preview),
                    )
                })
                .inner;
            outcome.preview_action = act;
            if mut_flag {
                outcome.mutated = true;
            }
        }
        NoteViewMode::Split => {
            let content = editor_buffer.clone();
            let mut preview_action = None;
            let mut ed_mutated = false;
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.columns(2, |columns| {
                egui::ScrollArea::vertical()
                    .id_salt(("split_editor_scroll", pane_idx, tab_id))
                    .show(&mut columns[0], |ui| {
                        ed_mutated = draw_highlighted_editor(
                            ui,
                            tab_id,
                            editor_buffer,
                            ed,
                            vim_enabled,
                            font_size,
                            pal,
                        );
                    });
                let split_rect = columns[1].max_rect();
                columns[1].painter().line_segment(
                    [
                        egui::pos2(split_rect.left(), split_rect.top()),
                        egui::pos2(split_rect.left(), split_rect.bottom()),
                    ],
                    Stroke::new(1.0, pal.border),
                );
                egui::ScrollArea::vertical()
                    .id_salt(("split_preview_scroll", pane_idx, tab_id))
                    .show(&mut columns[1], |ui| {
                        ui.add_space(0.0);
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                preview_action = render_markdown_preview_with_services(
                                    ui,
                                    &content,
                                    pal,
                                    link_exists,
                                    Some(resolve_note),
                                    Some(resolve_image),
                                    Some(hover_preview),
                                    max_width,
                                );
                            });
                        });
                    });
            });
            outcome.preview_action = preview_action;
            if ed_mutated {
                outcome.mutated = true;
            }
        }
    }
    outcome
}

fn draw_conflict_banner(ui: &mut Ui, state: &mut AppState, path: &str, pal: Palette) {
    let mut reload = false;
    let mut keep = false;
    Frame::new()
        .fill(pal.accent_soft)
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{path} was modified on disk while you have unsaved edits."
                        ))
                        .size(12.5)
                        .color(pal.text_primary),
                    )
                    .wrap(),
                );
                if ui.add(accent_button(pal, "Reload from disk")).clicked() {
                    reload = true;
                }
                if ui.add(secondary_button(pal, "Keep mine")).clicked() {
                    keep = true;
                }
            });
        });
    if reload {
        state.reload_external_conflict();
    } else if keep {
        state.external_conflict_path = None;
    }
}

fn apply_tab_action(state: &mut AppState, action: TabBarAction) {
    match action {
        TabBarAction::FocusPane(p) => state.workspace.focused_pane = p,
        TabBarAction::SelectTab(p, t) => {
            if state.config.auto_save_on_switch && state.is_dirty() {
                state.save_active_file();
            }
            state.workspace.focused_pane = p;
            if let Some(pane) = state.workspace.panes.get_mut(p) {
                pane.active_tab = t.min(pane.tabs.len().saturating_sub(1));
            }
            state.record_active_note_if_any();
        }
        TabBarAction::CloseTab(p, t) => {
            state.workspace.close_tab(p, t);
            state.persist_config();
        }
        TabBarAction::CloseOthers(p, t) => {
            state.workspace.close_other_tabs(p, t);
            state.persist_config();
        }
        TabBarAction::TogglePin(p, t) => state.workspace.toggle_pin(p, t),
        TabBarAction::NewTab(p) => {
            state.workspace.focused_pane = p;
            state.workspace.new_empty_tab();
        }
        TabBarAction::NavigateBack(p) => state.navigate_back(p),
        TabBarAction::NavigateForward(p) => state.navigate_forward(p),
        TabBarAction::SetNoteMode(p, new_mode) => {
            state.workspace.focused_pane = p;
            if let Some(pane) = state.workspace.panes.get_mut(p) {
                if let TabKind::Note { mode, .. } = &mut pane.active_mut().kind {
                    *mode = new_mode;
                }
            }
        }
        TabBarAction::SaveTab(p) => {
            if let Some(pane) = state.workspace.panes.get(p) {
                let t = pane.active_tab;
                state.save_tab(p, t);
            }
        }
        TabBarAction::ToggleBookmark(path) => state.toggle_bookmark(&path),
        TabBarAction::ToggleSplit => state.workspace.toggle_split(),
        TabBarAction::ToggleRightSidebar => {
            state.show_right_sidebar = !state.show_right_sidebar;
            state.persist_config();
        }
    }
}

fn apply_content_outcome(
    state: &mut AppState,
    pane_idx: usize,
    opened_path: Option<String>,
    preview_action: Option<PreviewAction>,
) {
    if preview_action.is_some() || opened_path.is_some() {
        state.workspace.focused_pane = pane_idx;
    }
    match preview_action {
        Some(PreviewAction::OpenLink(target)) => state.open_wikilink(&target),
        Some(PreviewAction::OpenRelativeLink(href)) => state.open_relative_link(&href),
        Some(PreviewAction::FilterTag(tag)) => {
            state.show_left_sidebar = true;
            state.left_tab = LeftTab::Tags;
            state.selected_tag = Some(tag);
        }
        Some(PreviewAction::ToggleTask(line)) => state.toggle_task_line(line),
        None => {}
    }
    if let Some(relative_path) = opened_path {
        state.open_file(&relative_path);
    }
}

#[derive(Clone, Copy)]
enum WelcomeAction {
    OpenVault,
    NewNote,
    QuickSwitch,
}

fn take_welcome_action(ui: &Ui) -> Option<WelcomeAction> {
    ui.data_mut(|d| {
        let key = egui::Id::new("welcome_action");
        let val = d.get_temp::<WelcomeAction>(key);
        if val.is_some() {
            d.remove::<WelcomeAction>(key);
        }
        val
    })
}

fn draw_welcome(ui: &mut Ui, has_vault: bool, pal: Palette) {
    egui::ScrollArea::vertical()
        .id_salt("welcome_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_h = ui.available_height();
            let avail_w = ui.available_width();
            ui.vertical_centered(|ui| {
                ui.add_space((avail_h * 0.10).clamp(16.0, 68.0));
                ui.label(
                    RichText::new("CottonMD")
                        .font(TextStyle::Heading.resolve(ui.style()))
                        .size(28.0)
                        .color(pal.text_primary),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Pure-Rust local-first Markdown knowledge workspace.")
                        .color(pal.text_muted),
                );
                ui.add_space(20.0);
                if !has_vault {
                    if ui.add(accent_button(pal, "Open Vault Folder")).clicked() {
                        ui.data_mut(|d| {
                            d.insert_temp(egui::Id::new("welcome_action"), WelcomeAction::OpenVault)
                        });
                    }
                    ui.add_space(14.0);
                } else {
                    let btn_pair_w = 244.0_f32.min(avail_w);
                    ui.allocate_ui(egui::vec2(btn_pair_w, 32.0), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if ui
                                .add(
                                    accent_button(pal, "New Note")
                                        .min_size(egui::vec2(108.0, 30.0)),
                                )
                                .clicked()
                            {
                                ui.data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new("welcome_action"),
                                        WelcomeAction::NewNote,
                                    )
                                });
                            }
                            if ui
                                .add(
                                    secondary_button(pal, "Quick Switcher")
                                        .min_size(egui::vec2(126.0, 30.0)),
                                )
                                .clicked()
                            {
                                ui.data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new("welcome_action"),
                                        WelcomeAction::QuickSwitch,
                                    )
                                });
                            }
                        });
                    });
                    ui.add_space(16.0);
                }

                let card_w = 400.0_f32.min((avail_w - 32.0).max(240.0));
                Frame::new()
                    .fill(pal.bg_sidebar)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                    .inner_margin(Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width((card_w - 40.0).max(200.0));
                            ui.spacing_mut().item_spacing.y = 6.0;
                            let shortcuts = [
                                (format!("{MOD_KEY}+P / {MOD_KEY}+K"), "Quick Switcher"),
                                (format!("{MOD_KEY}+Shift+P"), "Command Palette"),
                                (format!("{MOD_KEY}+F"), "Find & Replace in Note"),
                                (format!("{MOD_KEY}+N"), "New Note"),
                                (format!("{MOD_KEY}+T / {MOD_KEY}+W"), "New / Close Tab"),
                                (format!("{MOD_KEY}+\\"), "Split Pane"),
                                (format!("{MOD_KEY}+E"), "Cycle Edit / Split / Preview"),
                                (format!("{MOD_KEY}+G / {MOD_KEY}+B"), "Graph / Bases"),
                                (format!("{MOD_KEY}+,"), "Settings"),
                            ];
                            for (shortcut, label) in shortcuts {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(label)
                                            .size(12.5)
                                            .color(pal.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            hotkey_badge(ui, pal, &shortcut);
                                        },
                                    );
                                });
                            }
                        });
                    });
                ui.add_space(20.0);
            });
        });
}
