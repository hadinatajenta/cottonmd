use std::collections::{BTreeMap, BTreeSet};

use cottonmd_bases::{
    export_csv, group_rows, numeric_summary, query_view_with_formulas, BaseFileSpec, BaseRow,
    BaseViewKind, BaseViewSpec, FilterPredicate,
};
use cottonmd_vault::EntryKind;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use egui_phosphor::regular as icons;

mod table;

use table::{show_header, show_row, SortRequest, ROW_HEIGHT};

use crate::state::AppState;
use crate::theme::{semibold, Palette, RADIUS_CONTROL};
use crate::ui_kit::{
    card_frame, compact_accent_button, compact_button, compact_text_input, empty_state,
    pill_badge, section_label,
};

const DEFAULT_COLUMNS: [&str; 4] = ["file.name", "file.path", "file.tags", "file.size"];

#[derive(Default)]
pub struct BasesOutcome {
    pub opened_path: Option<String>,
    pub property_edit: Option<(String, String, String)>,
    pub save_requested: bool,
    pub mutated: bool,
}

pub struct BasesViewState {
    pub folder_filter: String,
    pub tag_filter: String,
    pub prop_key_filter: String,
    pub sort_col: String,
    pub descending: bool,
    pub view_kind: BaseViewKind,
    pub group_by: String,
    pub extra_columns: Vec<String>,
    pub formula_name: String,
    pub formula_expr: String,
    pub formulas: BTreeMap<String, String>,
    pub editing_cell: Option<(String, String, String)>,
    pub export_feedback: Option<String>,
    pub loaded_base_key: Option<String>,
}

impl Default for BasesViewState {
    fn default() -> Self {
        Self {
            folder_filter: String::new(),
            tag_filter: String::new(),
            prop_key_filter: String::new(),
            sort_col: "file.name".to_string(),
            descending: false,
            view_kind: BaseViewKind::Table,
            group_by: String::new(),
            extra_columns: Vec::new(),
            formula_name: String::new(),
            formula_expr: String::new(),
            formulas: BTreeMap::new(),
            editing_cell: None,
            export_feedback: None,
            loaded_base_key: None,
        }
    }
}

impl BasesViewState {
    pub fn ui(&mut self, ui: &mut Ui, state: &AppState, pal: Palette) -> BasesOutcome {
        self.loaded_base_key = None;
        let columns = self.active_columns();
        let rows = self.query_rows(state, &columns, &self.formulas, &self.collect_filters());
        let mut outcome = BasesOutcome::default();

        self.show_toolbar(ui, pal, state, &columns, &rows, None, false, &mut outcome);
        if let Some(message) = &self.export_feedback {
            ui.label(RichText::new(message).size(11.5).color(pal.accent));
        }
        ui.add_space(8.0);
        if rows.is_empty() {
            empty_state(
                ui,
                pal,
                icons::TABLE,
                "No notes match the current Base filters. Clear a filter to show vault notes.",
            );
            return outcome;
        }
        let has_custom = !self.extra_columns.is_empty() || !self.formulas.is_empty();
        self.render_active_view(ui, pal, state, &columns, &rows, has_custom, &mut outcome);
        outcome
    }

    pub fn ui_base_file(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        base_path: &str,
        spec: &mut BaseFileSpec,
        is_dirty: bool,
        pal: Palette,
    ) -> BasesOutcome {
        let mut outcome = BasesOutcome::default();
        if spec.views.is_empty() {
            spec.views.extend(BaseFileSpec::default().views);
        }
        let view = &spec.views[0];
        if self.loaded_base_key.as_deref() != Some(base_path) {
            self.view_kind = view.kind;
            self.sort_col = view
                .sort_by
                .clone()
                .unwrap_or_else(|| "file.name".to_string());
            self.descending = view.descending;
            self.group_by = view.group_by.clone().unwrap_or_default();
            self.loaded_base_key = Some(base_path.to_string());
        }

        let columns = if view.columns.is_empty() {
            self.active_columns()
        } else {
            view.columns.clone()
        };
        let mut filters = view.filters.clone();
        if filters.is_empty() {
            filters = spec.filters.clone();
        }
        filters.extend(self.collect_filters());

        let mut active_spec = view.clone();
        active_spec.columns = columns.clone();
        active_spec.filters = filters;
        active_spec.sort_by = Some(self.sort_col.clone());
        active_spec.descending = self.descending;
        if !self.group_by.trim().is_empty() {
            active_spec.group_by = Some(self.group_by.trim().to_string());
        }

        let notes: Vec<_> = state
            .files
            .iter()
            .filter(|file| file.kind == EntryKind::Markdown)
            .filter_map(|file| {
                state
                    .parsed_notes
                    .get(&file.relative_path)
                    .map(|parsed| (file, parsed))
            })
            .collect();
        let rows = query_view_with_formulas(&active_spec, &spec.formulas, &notes);

        let prev_sort = self.sort_col.clone();
        let prev_desc = self.descending;
        let prev_group = self.group_by.clone();
        self.show_toolbar(
            ui,
            pal,
            state,
            &columns,
            &rows,
            Some(spec),
            is_dirty,
            &mut outcome,
        );
        if self.sort_col != prev_sort || self.descending != prev_desc {
            spec.views[0].sort_by = Some(self.sort_col.clone());
            spec.views[0].descending = self.descending;
            outcome.mutated = true;
        }
        if self.group_by != prev_group {
            let trimmed = self.group_by.trim();
            spec.views[0].group_by = (!trimmed.is_empty()).then(|| trimmed.to_string());
            outcome.mutated = true;
        }
        if let Some(message) = &self.export_feedback {
            ui.label(RichText::new(message).size(11.5).color(pal.accent));
        }
        ui.add_space(8.0);
        if rows.is_empty() {
            empty_state(
                ui,
                pal,
                icons::TABLE,
                "No notes match this .base query.",
            );
            return outcome;
        }
        let has_custom = !spec.formulas.is_empty()
            || !spec.views[0].columns.is_empty()
            || !self.extra_columns.is_empty()
            || !self.formulas.is_empty();
        self.render_active_view(ui, pal, state, &columns, &rows, has_custom, &mut outcome);
        outcome
    }

    fn active_columns(&self) -> Vec<String> {
        let mut cols: Vec<String> = DEFAULT_COLUMNS.iter().map(|s| (*s).to_owned()).collect();
        for c in &self.extra_columns {
            if !cols.contains(c) {
                cols.push(c.clone());
            }
        }
        for k in self.formulas.keys() {
            let fcol = format!("formula.{k}");
            if !cols.contains(&fcol) {
                cols.push(fcol);
            }
        }
        cols
    }

    fn collect_filters(&self) -> Vec<FilterPredicate> {
        let mut filters = Vec::new();
        if !self.folder_filter.trim().is_empty() {
            filters.push(FilterPredicate::FolderPrefix(
                self.folder_filter.trim().to_string(),
            ));
        }
        if !self.tag_filter.trim().is_empty() {
            filters.push(FilterPredicate::HasTag(
                self.tag_filter.trim().trim_start_matches('#').to_string(),
            ));
        }
        if !self.prop_key_filter.trim().is_empty() {
            filters.push(FilterPredicate::PropertyExists(
                self.prop_key_filter.trim().to_string(),
            ));
        }
        filters
    }

    fn query_rows(
        &self,
        state: &AppState,
        columns: &[String],
        formulas: &BTreeMap<String, String>,
        filters: &[FilterPredicate],
    ) -> Vec<BaseRow> {
        let spec = BaseViewSpec {
            name: "Vault Base".into(),
            kind: self.view_kind,
            columns: columns.to_vec(),
            filters: filters.to_vec(),
            sort_by: Some(self.sort_col.clone()),
            descending: self.descending,
            group_by: (!self.group_by.trim().is_empty()).then(|| self.group_by.trim().to_string()),
        };
        let notes: Vec<_> = state
            .files
            .iter()
            .filter(|file| file.kind == EntryKind::Markdown)
            .filter_map(|file| {
                state
                    .parsed_notes
                    .get(&file.relative_path)
                    .map(|parsed| (file, parsed))
            })
            .collect();
        query_view_with_formulas(&spec, formulas, &notes)
    }

    #[allow(clippy::too_many_arguments)]
    fn show_toolbar(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        state: &AppState,
        columns: &[String],
        rows: &[BaseRow],
        mut base_spec: Option<&mut BaseFileSpec>,
        is_dirty: bool,
        outcome: &mut BasesOutcome,
    ) {
        ui.horizontal_wrapped(|ui| {
            section_label(ui, pal, "Bases");
            pill_badge(ui, pal, &format!("{} rows", rows.len()));
            ui.separator();

            for (kind, label) in [
                (BaseViewKind::Table, "Table"),
                (BaseViewKind::Cards, "Cards"),
                (BaseViewKind::List, "List"),
                (BaseViewKind::Kanban, "Kanban"),
            ] {
                if ui.selectable_label(self.view_kind == kind, label).clicked() {
                    self.view_kind = kind;
                    if let Some(ref mut spec) = base_spec {
                        spec.views[0].kind = kind;
                        outcome.mutated = true;
                    }
                }
            }

            ui.separator();
            filter_field(ui, pal, "Folder", "Guides/", &mut self.folder_filter, 90.0);
            filter_field(ui, pal, "Tag", "project", &mut self.tag_filter, 80.0);
            filter_field(ui, pal, "Has", "status", &mut self.prop_key_filter, 75.0);
            filter_field(ui, pal, "Group", "status", &mut self.group_by, 75.0);

            if ui
                .add(compact_button(pal, &format!("{} CSV", icons::DOWNLOAD_SIMPLE)))
                .clicked()
            {
                self.export_rows(columns, rows);
            }

            if base_spec.is_some() {
                let save_btn = if is_dirty {
                    compact_accent_button(pal, "Save .base *")
                } else {
                    compact_button(pal, "Save .base")
                };
                if ui.add_enabled(is_dirty, save_btn).clicked() {
                    outcome.save_requested = true;
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let known_props = collect_known_properties(state);
            ui.label(RichText::new("Columns:").size(11.5).color(pal.text_muted));
            for prop in known_props.iter().take(8) {
                let active = if let Some(ref spec) = base_spec {
                    spec.views[0].columns.contains(prop)
                } else {
                    self.extra_columns.contains(prop)
                };
                if ui.selectable_label(active, prop).clicked() {
                    if let Some(ref mut spec) = base_spec {
                        let cols = &mut spec.views[0].columns;
                        if cols.is_empty() {
                            *cols = self.active_columns();
                        }
                        if active {
                            cols.retain(|c| c != prop);
                        } else if !cols.contains(prop) {
                            cols.push(prop.clone());
                        }
                        outcome.mutated = true;
                    } else if active {
                        self.extra_columns.retain(|c| c != prop);
                    } else {
                        self.extra_columns.push(prop.clone());
                    }
                }
            }
            ui.separator();
            ui.label(RichText::new("Formula:").size(11.5).color(pal.text_muted));
            ui.add(compact_text_input(&mut self.formula_name, "kb", 64.0, pal));
            ui.label("=");
            ui.add(compact_text_input(
                &mut self.formula_expr,
                "round(file.size / 1024)",
                170.0,
                pal,
            ));
            if ui.add(compact_button(pal, "Add formula")).clicked()
                && !self.formula_name.trim().is_empty()
                && !self.formula_expr.trim().is_empty()
            {
                let name = self.formula_name.trim().to_string();
                let expr = self.formula_expr.trim().to_string();
                self.formulas.insert(name.clone(), expr.clone());
                if let Some(ref mut spec) = base_spec {
                    let formula_col = format!("formula.{name}");
                    spec.formulas.insert(name, expr);
                    let cols = &mut spec.views[0].columns;
                    if cols.is_empty() {
                        *cols = self.active_columns();
                    }
                    if !cols.contains(&formula_col) {
                        cols.push(formula_col);
                    }
                    outcome.mutated = true;
                }
                self.formula_name.clear();
                self.formula_expr.clear();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn render_active_view(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        state: &AppState,
        columns: &[String],
        rows: &[BaseRow],
        has_custom_cols_or_formulas: bool,
        outcome: &mut BasesOutcome,
    ) {
        match self.view_kind {
            BaseViewKind::Table => {
                if !has_custom_cols_or_formulas {
                    outcome.opened_path = self.show_table(ui, pal, state, rows);
                } else {
                    self.show_dynamic_table(ui, pal, columns, rows, outcome);
                }
            }
            BaseViewKind::Cards => self.show_cards(ui, pal, columns, rows, outcome),
            BaseViewKind::List => self.show_list(ui, pal, rows, outcome),
            BaseViewKind::Kanban => self.show_kanban(ui, pal, rows, outcome),
        }
    }

    fn show_dynamic_table(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        columns: &[String],
        rows: &[BaseRow],
        outcome: &mut BasesOutcome,
    ) {
        card_frame(pal).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("bases_dynamic_grid")
                        .striped(true)
                        .min_col_width(110.0)
                        .show(ui, |ui| {
                            for col in columns {
                                let is_sorted = self.sort_col == *col;
                                let label = if is_sorted {
                                    format!("{col} {}", if self.descending { "v" } else { "^" })
                                } else {
                                    col.clone()
                                };
                                let hdr = egui::Label::new(
                                    RichText::new(label).font(semibold(11.5)).color(pal.text_muted),
                                )
                                .truncate()
                                .sense(egui::Sense::click());
                                if ui.add(hdr).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    if self.sort_col == *col {
                                        self.descending = !self.descending;
                                    } else {
                                        self.sort_col = col.clone();
                                        self.descending = false;
                                    }
                                }
                            }
                            ui.end_row();

                            for row in rows {
                                for col in columns {
                                    let val = row.values.get(col).map(String::as_str).unwrap_or("");
                                    let is_editable = !col.starts_with("file.") && !col.starts_with("formula.");
                                    if col == "file.name" {
                                        if ui.link(RichText::new(val).color(pal.accent)).clicked() {
                                            outcome.opened_path = Some(row.path.clone());
                                        }
                                    } else if is_editable {
                                        let is_editing = self
                                            .editing_cell
                                            .as_ref()
                                            .is_some_and(|(p, c, _)| p == &row.path && c == col);
                                        if is_editing {
                                            let (_, _, ref mut draft) = self.editing_cell.as_mut().unwrap();
                                            let resp = ui.add(compact_text_input(
                                                draft,
                                                "",
                                                100.0,
                                                pal,
                                            ));
                                            if resp.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                let (_, _, val_owned) = self.editing_cell.take().unwrap();
                                                outcome.property_edit =
                                                    Some((row.path.clone(), col.clone(), val_owned));
                                            }
                                        } else if ui
                                            .selectable_label(
                                                false,
                                                if val.is_empty() { "—" } else { val },
                                            )
                                            .on_hover_text("Click to edit property")
                                            .clicked()
                                        {
                                            self.editing_cell = Some((
                                                row.path.clone(),
                                                col.clone(),
                                                val.to_string(),
                                            ));
                                        }
                                    } else {
                                        ui.label(RichText::new(val).size(12.0).color(pal.text_primary));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    if let Some((count, sum, avg)) = numeric_summary(rows, "file.size") {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Summary (file.size): count {count} · sum {sum:.0} B · avg {avg:.0} B"
                            ))
                            .size(11.5)
                            .color(pal.text_muted),
                        );
                    }
                });
        });
    }

    fn show_cards(
        &self,
        ui: &mut Ui,
        pal: Palette,
        columns: &[String],
        rows: &[BaseRow],
        outcome: &mut BasesOutcome,
    ) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.with_layout(
                    egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true),
                    |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                        for row in rows {
                            Frame::new()
                                .fill(pal.bg_sidebar)
                                .stroke(Stroke::new(1.0, pal.border))
                                .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(210.0);
                                        if ui
                                            .link(RichText::new(&row.title).font(semibold(13.5)).color(pal.accent))
                                            .clicked()
                                        {
                                            outcome.opened_path = Some(row.path.clone());
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&row.path)
                                                    .size(11.0)
                                                    .color(pal.text_muted),
                                            )
                                            .truncate(),
                                        );
                                        ui.add_space(4.0);
                                        for col in columns.iter().filter(|c| *c != "file.name" && *c != "file.path") {
                                            if let Some(val) = row.values.get(col).filter(|v| !v.is_empty()) {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format!("{col}: {val}"))
                                                            .size(11.5)
                                                            .color(pal.text_primary),
                                                    )
                                                    .truncate(),
                                                );
                                            }
                                        }
                                    });
                                });
                        }
                    },
                );
            });
    }

    fn show_list(
        &self,
        ui: &mut Ui,
        pal: Palette,
        rows: &[BaseRow],
        outcome: &mut BasesOutcome,
    ) {
        let group_col = if self.group_by.trim().is_empty() {
            "file.tags"
        } else {
            self.group_by.trim()
        };
        let grouped = group_rows(rows, group_col);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (group_name, items) in grouped {
                    ui.label(
                        RichText::new(format!("{group_name} ({})", items.len()))
                            .font(semibold(12.5))
                            .color(pal.text_muted),
                    );
                    for row in items {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            if ui.link(RichText::new(&row.title).color(pal.accent)).clicked() {
                                outcome.opened_path = Some(row.path.clone());
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&row.path).size(11.5).color(pal.text_muted),
                                )
                                .truncate(),
                            );
                        });
                    }
                    ui.add_space(8.0);
                }
            });
    }

    fn show_kanban(
        &self,
        ui: &mut Ui,
        pal: Palette,
        rows: &[BaseRow],
        outcome: &mut BasesOutcome,
    ) {
        let group_col = if self.group_by.trim().is_empty() {
            "status"
        } else {
            self.group_by.trim()
        };
        let grouped = group_rows(rows, group_col);
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for (col_name, items) in grouped {
                        Frame::new()
                            .fill(pal.bg_sidebar)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(220.0);
                                    ui.horizontal(|ui| {
                                        ui.allocate_ui(egui::vec2(165.0, 22.0), |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&col_name)
                                                        .font(semibold(13.0))
                                                        .color(pal.text_primary),
                                                )
                                                .truncate(),
                                            );
                                        });
                                        pill_badge(ui, pal, &items.len().to_string());
                                    });
                                    ui.add_space(6.0);
                                    let col_max_h = (ui.available_height() - 48.0).max(160.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt(("kanban_col", &col_name))
                                        .max_height(col_max_h)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.vertical(|ui| {
                                                for row in items {
                                                    Frame::new()
                                                        .fill(pal.bg_editor)
                                                        .stroke(Stroke::new(1.0, pal.border))
                                                        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                                                        .inner_margin(Margin::same(8))
                                                        .show(ui, |ui| {
                                                            ui.vertical(|ui| {
                                                                ui.set_min_width(ui.available_width());
                                                                if ui.link(RichText::new(&row.title).color(pal.accent)).clicked() {
                                                                    outcome.opened_path = Some(row.path.clone());
                                                                }
                                                                ui.label(RichText::new(&row.path).size(11.0).color(pal.text_muted));
                                                            });
                                                        });
                                                    ui.add_space(4.0);
                                                }
                                            });
                                        });
                                });
                            });
                    }
                });
            });
    }

    fn export_rows(&mut self, columns: &[String], rows: &[BaseRow]) {
        let csv = export_csv(columns, rows);
        let Some(save_path) = rfd::FileDialog::new()
            .set_file_name("cottonmd-base.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        self.export_feedback = Some(match std::fs::write(&save_path, csv) {
            Ok(()) => format!("Exported {} rows to {}", rows.len(), save_path.display()),
            Err(error) => format!("Export failed: {error}"),
        });
    }

    fn show_table(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        state: &AppState,
        rows: &[BaseRow],
    ) -> Option<String> {
        let mut open_path = None;
        let mut sort_request = None;
        card_frame(pal).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::horizontal()
                .id_salt("bases_table_hscroll")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let min_w = ui.available_width().max(640.0);
                    ui.set_min_width(min_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    sort_request = show_header(ui, pal, &self.sort_col, self.descending);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("bases_table_vscroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, visible_range| {
                            for row in &rows[visible_range] {
                                if show_row(ui, pal, state, row) {
                                    open_path = Some(row.path.clone());
                                }
                            }
                        });
                });
        });
        if let Some(request) = sort_request {
            self.apply_sort(request);
        }
        open_path
    }

    fn apply_sort(&mut self, request: SortRequest) {
        if self.sort_col == request.column_id {
            self.descending = !self.descending;
        } else {
            self.sort_col = request.column_id.to_string();
            self.descending = false;
        }
    }
}

fn collect_known_properties(state: &AppState) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for parsed in state.parsed_notes.values() {
        for k in parsed.properties.keys() {
            keys.insert(k.clone());
        }
    }
    keys.into_iter().collect()
}

fn filter_field(
    ui: &mut Ui,
    pal: Palette,
    label: &str,
    hint: &str,
    value: &mut String,
    width: f32,
) {
    ui.label(
        RichText::new(format!("{label}:"))
            .size(12.0)
            .color(pal.text_muted),
    );
    ui.add(compact_text_input(value, hint, width, pal));
}
