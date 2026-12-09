use cottonmd_markdown::{infer_property_kind, ParsedNote, PropertyKind};
use eframe::egui::{self, RichText, Ui};

use crate::file_tree::file_display_name;
use crate::shell::file_tree_view::draw_file_row;
use crate::shell::widgets::{muted_text, section_header};
use crate::shell::{SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH};
use crate::state::{AppState, RightTab};
use crate::theme::Palette;
use crate::ui_kit::{compact_button, compact_text_input, underline_tabs};

const HEADING_INDENT: f32 = 12.0;

const RIGHT_TABS: [(RightTab, &str, &str); 3] = [
    (RightTab::Backlinks, "", "Links"),
    (RightTab::Outline, "", "Outline"),
    (RightTab::Properties, "", "Props"),
];

#[derive(Default)]
struct InspectorActions {
    open_path: Option<String>,
    open_wikilink: Option<String>,
    toggled_task_line: Option<usize>,
    set_property: Option<(String, String)>,
    remove_property: Option<String>,
    set_aliases: Option<Vec<String>>,
    link_mention: Option<(String, usize, String, String)>,
}

pub fn show(ctx: &egui::Context, state: &mut AppState, pal: Palette) {
    if !state.show_right_sidebar {
        return;
    }
    let mut actions = InspectorActions::default();
    egui::SidePanel::right("right_sidebar")
        .resizable(true)
        .show_separator_line(true)
        .default_width(SIDEBAR_DEFAULT_WIDTH)
        .min_width(SIDEBAR_MIN_WIDTH)
        .max_width(SIDEBAR_MAX_WIDTH)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_sidebar)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ctx, |ui| {
            actions = draw_card_contents(ui, state, pal);
        });

    let active_path = state.active_path().map(str::to_string);
    if let Some(relative_path) = actions.open_path {
        state.open_file(&relative_path);
    }
    if let Some(target) = actions.open_wikilink {
        state.open_wikilink(&target);
    }
    if let Some(line) = actions.toggled_task_line {
        state.toggle_task_line(line);
    }
    if let (Some(path), Some((k, v))) = (active_path.as_deref(), actions.set_property) {
        state.set_note_property(path, &k, &v);
    }
    if let (Some(path), Some(k)) = (active_path.as_deref(), actions.remove_property) {
        state.remove_note_property(path, &k);
    }
    if let (Some(path), Some(aliases)) = (active_path.as_deref(), actions.set_aliases) {
        state.set_note_list_property(path, "aliases", &aliases);
    }
    if let Some((source_path, line, term, target_stem)) = actions.link_mention {
        state.link_unlinked_mention(&source_path, line, &term, &target_stem);
    }
}

fn draw_card_contents(ui: &mut Ui, state: &mut AppState, pal: Palette) -> InspectorActions {
    underline_tabs(ui, pal, &mut state.right_tab, &RIGHT_TABS);
    ui.add_space(10.0);
    let mut actions = InspectorActions::default();
    let Some(active_path) = state.active_path().map(str::to_string) else {
        muted_text(ui, pal, "Select a note to inspect links, headings, and properties.");
        return actions;
    };
    egui::ScrollArea::vertical()
        .id_salt(("right_sidebar_scroll", state.right_tab))
        .auto_shrink([false, false])
        .show(ui, |ui| match state.right_tab {
            RightTab::Backlinks => draw_links_tab(ui, state, pal, &active_path, &mut actions),
            RightTab::Outline => draw_outline_tab(ui, pal, &state.active_parsed().unwrap_or_default()),
            RightTab::Properties => {
                if state.active_note_path().is_none() {
                    muted_text(ui, pal, "Properties are available for Markdown notes.");
                } else {
                    let parsed = state.active_parsed().unwrap_or_default();
                    draw_properties_tab(ui, pal, &active_path, &parsed, &mut actions);
                }
            }
        });
    actions
}

fn draw_links_tab(
    ui: &mut Ui,
    state: &AppState,
    pal: Palette,
    active_path: &str,
    actions: &mut InspectorActions,
) {
    let backlinks = state.graph.backlinks(active_path);
    section_header(ui, pal, "Backlinks", Some(backlinks.len()));
    if backlinks.is_empty() {
        muted_text(ui, pal, "No notes link to this note yet.");
    }
    actions.open_path = draw_note_rows(ui, state, pal, &backlinks);

    ui.add_space(14.0);
    let outgoing = state.graph.outgoing_links(active_path);
    section_header(ui, pal, "Outgoing links", Some(outgoing.len()));
    if outgoing.is_empty() {
        muted_text(ui, pal, "No resolved outgoing links.");
    }
    actions.open_path = draw_note_rows(ui, state, pal, &outgoing).or(actions.open_path.take());

    if let Some(missing) = state.graph.unresolved_links().get(active_path) {
        if !missing.is_empty() {
            ui.add_space(14.0);
            section_header(ui, pal, "Unresolved", Some(missing.len()));
            actions.open_wikilink = draw_unresolved_links(ui, pal, missing.iter());
        }
    }

    let mentions = state.unlinked_mentions_for_active();
    ui.add_space(14.0);
    section_header(ui, pal, "Unlinked mentions", Some(mentions.len()));
    if mentions.is_empty() {
        muted_text(ui, pal, "No unlinked mentions found.");
    } else {
        let target_stem = state
            .file_map
            .get(active_path)
            .map_or_else(|| file_display_name(active_path), |f| f.stem.clone());
        for m in mentions {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let link_w = (ui.available_width() - 52.0).max(60.0);
                ui.allocate_ui(egui::vec2(link_w, 24.0), |ui| {
                    let link = egui::Label::new(
                        RichText::new(file_display_name(&m.path))
                            .size(12.0)
                            .color(pal.accent)
                            .underline(),
                    )
                    .truncate()
                    .sense(egui::Sense::click());
                    if ui.add(link).on_hover_text(&m.path).clicked() {
                        actions.open_path = Some(m.path.clone());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(compact_button(pal, "Link")).clicked() {
                        actions.link_mention = Some((
                            m.path.clone(),
                            m.line,
                            m.matched_term.clone(),
                            target_stem.clone(),
                        ));
                    }
                });
            });
            ui.add(
                egui::Label::new(
                    RichText::new(format!("L{}: {}", m.line, m.snippet))
                        .size(11.0)
                        .color(pal.text_muted),
                )
                .wrap(),
            );
            ui.add_space(4.0);
        }
    }
}

fn draw_note_rows(ui: &mut Ui, state: &AppState, pal: Palette, paths: &[&str]) -> Option<String> {
    let mut opened_path = None;
    for path in paths {
        let label = file_display_name(path);
        if draw_file_row(ui, state, pal, path, &label, 0).clicked() {
            opened_path = Some((*path).to_string());
        }
    }
    opened_path
}

fn draw_unresolved_links<'a>(
    ui: &mut Ui,
    pal: Palette,
    targets: impl Iterator<Item = &'a String>,
) -> Option<String> {
    let mut clicked_target = None;
    for target in targets {
        let label = egui::Label::new(
            RichText::new(format!("[[{target}]]"))
                .color(pal.unresolved)
                .underline(),
        )
        .sense(egui::Sense::click());
        if ui.add(label).on_hover_text("Click to create note").clicked() {
            clicked_target = Some(target.clone());
        }
    }
    clicked_target
}

fn draw_outline_tab(ui: &mut Ui, pal: Palette, parsed: &ParsedNote) {
    section_header(ui, pal, "Headings", Some(parsed.headings.len()));
    if parsed.headings.is_empty() {
        muted_text(ui, pal, "No headings in this note.");
        return;
    }
    for heading in &parsed.headings {
        let indent = f32::from(heading.level.saturating_sub(1)) * HEADING_INDENT;
        ui.horizontal(|ui| {
            ui.add_space(indent);
            ui.add(
                egui::Label::new(RichText::new(&heading.text).size(12.5).color(pal.text_primary))
                    .truncate(),
            );
        });
    }
}

fn draw_properties_tab(
    ui: &mut Ui,
    pal: Palette,
    active_path: &str,
    parsed: &ParsedNote,
    actions: &mut InspectorActions,
) {
    section_header(ui, pal, "Aliases", Some(parsed.aliases.len()));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        for (idx, alias) in parsed.aliases.iter().enumerate() {
            if ui
                .add(compact_button(pal, &format!("{alias} ×")))
                .on_hover_text("Remove alias")
                .clicked()
            {
                let mut next = parsed.aliases.clone();
                next.remove(idx);
                actions.set_aliases = Some(next);
            }
        }
    });
    let alias_id = ui.make_persistent_id(("new_alias_input", active_path));
    let mut new_alias = ui.data_mut(|d| d.get_temp::<String>(alias_id).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let input_w = (ui.available_width() - 34.0).max(80.0);
        let resp = ui.add(compact_text_input(&mut new_alias, "Add alias...", input_w, pal));
        let add_clicked = ui.add(compact_button(pal, "+")).clicked()
            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if add_clicked && !new_alias.trim().is_empty() {
            let mut next = parsed.aliases.clone();
            next.push(new_alias.trim().to_string());
            actions.set_aliases = Some(next);
            new_alias.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(alias_id, new_alias));

    ui.add_space(12.0);
    let visible_props: Vec<(&String, &String)> = parsed
        .properties
        .iter()
        .filter(|(k, _)| {
            k.as_str() != "aliases"
                && k.as_str() != "alias"
                && k.as_str() != "tags"
                && k.as_str() != "tag"
        })
        .collect();
    section_header(ui, pal, "Properties", Some(visible_props.len()));
    if visible_props.is_empty() {
        muted_text(ui, pal, "No YAML frontmatter properties.");
    }
    for (key, value) in visible_props {
        let kind = infer_property_kind(key, value);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let avail = ui.available_width();
            let key_w = (avail * 0.36).clamp(52.0, 96.0);
            let val_w = (avail - key_w - 40.0).max(64.0);
            ui.allocate_ui_with_layout(
                egui::vec2(key_w, 28.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(key).size(11.5).color(pal.text_muted))
                            .truncate(),
                    );
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.add(compact_button(pal, "×")).on_hover_text("Remove property").clicked() {
                    actions.remove_property = Some(key.clone());
                }
                match kind {
                    PropertyKind::Checkbox => {
                        let mut checked = value.eq_ignore_ascii_case("true");
                        if ui.checkbox(&mut checked, "").changed() {
                            actions.set_property =
                                Some((key.clone(), if checked { "true" } else { "false" }.into()));
                        }
                    }
                    _ => {
                        let prop_id = ui.make_persistent_id(("prop_edit", active_path, key));
                        let mut draft = ui
                            .data_mut(|d| d.get_temp::<String>(prop_id))
                            .unwrap_or_else(|| value.clone());
                        let resp = ui.add(compact_text_input(&mut draft, "", val_w, pal));
                        if resp.lost_focus() && draft != *value {
                            actions.set_property = Some((key.clone(), draft.clone()));
                        }
                        if !resp.has_focus() && draft != *value {
                            draft = value.clone();
                        }
                        ui.data_mut(|d| d.insert_temp(prop_id, draft));
                    }
                }
            });
        });
        ui.add_space(2.0);
    }

    let add_key_id = ui.make_persistent_id(("add_prop_key", active_path));
    let add_val_id = ui.make_persistent_id(("add_prop_val", active_path));
    let mut new_key = ui.data_mut(|d| d.get_temp::<String>(add_key_id).unwrap_or_default());
    let mut new_val = ui.data_mut(|d| d.get_temp::<String>(add_val_id).unwrap_or_default());
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let avail = ui.available_width();
        let key_w = (avail * 0.32).clamp(52.0, 90.0);
        let val_w = (avail - key_w - 58.0).max(56.0);
        ui.add(compact_text_input(&mut new_key, "key", key_w, pal));
        ui.add(compact_text_input(&mut new_val, "value", val_w, pal));
        if ui.add(compact_button(pal, "Add")).clicked() && !new_key.trim().is_empty() {
            actions.set_property = Some((new_key.trim().to_string(), new_val.trim().to_string()));
            new_key.clear();
            new_val.clear();
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(add_key_id, new_key);
        d.insert_temp(add_val_id, new_val);
    });

    ui.add_space(14.0);
    section_header(ui, pal, "Tasks", Some(parsed.tasks.len()));
    if parsed.tasks.is_empty() {
        muted_text(ui, pal, "No tasks in this note.");
    }
    actions.toggled_task_line = draw_tasks(ui, pal, parsed);
}

fn draw_tasks(ui: &mut Ui, pal: Palette, parsed: &ParsedNote) -> Option<usize> {
    let mut toggled_line = None;
    for task in &parsed.tasks {
        let mut is_done = task.status.eq_ignore_ascii_case(&'x');
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui.checkbox(&mut is_done, "").changed() {
                toggled_line = Some(task.line);
            }
            let color = if is_done { pal.done } else { pal.text_primary };
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new(&task.text).size(12.0).color(color)).wrap());
            });
        });
    }
    toggled_line
}
