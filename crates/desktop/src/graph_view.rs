use std::time::{Duration, Instant};

use cottonmd_graph::LocalGraphOptions;
use eframe::egui::{
    self, vec2, Color32, CornerRadius, Frame, Margin, Pos2, Response, RichText, Sense, Stroke,
    Ui, Vec2,
};
use egui_phosphor::regular as icons;

mod paint;
mod simulation;

use paint::{show_legend, GraphPaint, GROUP_SWATCHES};
use simulation::{
    advance_alpha, build_graph_scoped, hit_radius, matches_filter, step_physics_with_alpha,
    warmup_layout, EdgeList, PhysicsParams, SimNode, ALPHA_MIN, DRAG_ALPHA,
};

use crate::canvas_view::viewport::{sanitize_pan, sanitize_zoom, zoom_after_scroll, Viewport};
use crate::state::AppState;
use crate::theme::{Palette, RADIUS_CARD, RADIUS_CONTROL};
use crate::ui_kit::{
    compact_button, compact_text_input, empty_state, icon_button, paint_dot_grid, search_field,
    section_label,
};

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 3.5;
const FIXED_STEP_SECS: f32 = 1.0 / 60.0;
const MAX_STEPS_PER_FRAME: usize = 2;
const SEARCH_WIDTH: f32 = 200.0;
const CONTROLS_WIDTH: f32 = 230.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphScope {
    Global,
    Local,
}

#[derive(Debug, Clone)]
pub struct ColorGroup {
    pub query: String,
    pub color_idx: usize,
}

pub struct GraphViewState {
    revision: u64,
    last_active_path: Option<String>,
    nodes: Vec<SimNode>,
    edges: EdgeList,
    pan: Vec2,
    zoom: f32,
    dragging_node: Option<usize>,
    alpha: f32,
    alpha_target: f32,
    last_step_at: Option<Instant>,
    step_accum_secs: f32,
    filter: String,
    scope: GraphScope,
    local_opts: LocalGraphOptions,
    show_orphans: bool,
    show_controls: bool,
    color_groups: Vec<ColorGroup>,
    physics: PhysicsParams,
    dirty_graph: bool,
}

impl Default for GraphViewState {
    fn default() -> Self {
        Self {
            revision: u64::MAX,
            last_active_path: None,
            nodes: Vec::new(),
            edges: Vec::new(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            dragging_node: None,
            alpha: 0.0,
            alpha_target: 0.0,
            last_step_at: None,
            step_accum_secs: 0.0,
            filter: String::new(),
            scope: GraphScope::Global,
            local_opts: LocalGraphOptions::default(),
            show_orphans: true,
            show_controls: false,
            color_groups: Vec::new(),
            physics: PhysicsParams::default(),
            dirty_graph: false,
        }
    }
}

impl GraphViewState {
    fn sync_from_state(&mut self, state: &AppState) {
        let active_now = state.local_graph_target().map(str::to_string);
        let active_changed =
            self.scope == GraphScope::Local && active_now != self.last_active_path;
        if self.revision == state.graph_revision && !self.dirty_graph && !active_changed {
            return;
        }
        self.revision = state.graph_revision;
        self.last_active_path = active_now.clone();
        self.dirty_graph = false;

        let allowed = match (self.scope, active_now.as_deref()) {
            (GraphScope::Local, Some(center)) => {
                Some(state.graph.local_subgraph(center, self.local_opts))
            }
            (GraphScope::Local, None) => Some(std::collections::BTreeSet::new()),
            _ => None,
        };
        let was_empty = self.nodes.is_empty();
        let (nodes, edges) =
            build_graph_scoped(state, &self.nodes, allowed.as_ref(), self.show_orphans);
        self.nodes = nodes;
        self.edges = edges;
        self.dragging_node = None;
        self.alpha_target = 0.0;
        self.last_step_at = None;
        self.step_accum_secs = 0.0;
        self.alpha = if was_empty && !self.nodes.is_empty() {
            warmup_layout(&mut self.nodes, &self.edges, self.physics, 60)
        } else {
            0.85
        };
    }

    fn tick_physics(&mut self, ctx: &egui::Context) {
        if self.alpha <= ALPHA_MIN && self.alpha_target <= ALPHA_MIN {
            self.alpha = 0.0;
            self.last_step_at = None;
            self.step_accum_secs = 0.0;
            return;
        }
        let now = Instant::now();
        let dt = self
            .last_step_at
            .map_or(FIXED_STEP_SECS, |prev| now.duration_since(prev).as_secs_f32())
            .min(0.05);
        self.last_step_at = Some(now);
        self.step_accum_secs += dt;

        let mut steps = 0;
        while self.step_accum_secs >= FIXED_STEP_SECS && steps < MAX_STEPS_PER_FRAME {
            self.step_accum_secs -= FIXED_STEP_SECS;
            steps += 1;
            self.alpha = advance_alpha(self.alpha, self.alpha_target);
            if self.alpha <= ALPHA_MIN && self.alpha_target <= ALPHA_MIN {
                self.alpha = 0.0;
                break;
            }
            step_physics_with_alpha(
                &mut self.nodes,
                &self.edges,
                self.dragging_node,
                self.physics,
                self.alpha,
            );
        }
        if self.alpha > ALPHA_MIN || self.alpha_target > ALPHA_MIN {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, state: &AppState, pal: Palette) -> Option<String> {
        self.sync_from_state(state);
        self.zoom = sanitize_zoom(self.zoom, MIN_ZOOM, MAX_ZOOM, 1.0);
        self.pan = sanitize_pan(self.pan);
        self.show_toolbar(ui, pal);
        ui.add_space(8.0);
        if self.nodes.is_empty() {
            empty_state(
                ui,
                pal,
                icons::GRAPH,
                if self.scope == GraphScope::Local && state.local_graph_target().is_none() {
                    "Open a note to view its Local Graph."
                } else {
                    "No markdown notes to graph. Open a vault or create a note."
                },
            );
            return None;
        }

        let mut clicked = None;
        if self.show_controls {
            let avail_w = ui.available_width();
            if avail_w < 440.0 {
                self.show_controls_panel(ui, pal);
                ui.add_space(6.0);
                clicked = self.show_canvas(ui, state, pal);
            } else {
                let controls_w = CONTROLS_WIDTH.min((avail_w * 0.45).max(160.0));
                ui.horizontal_top(|ui| {
                    let canvas_width = (avail_w - controls_w - 10.0).max(200.0);
                    let avail_height = ui.available_height();
                    ui.allocate_ui(vec2(canvas_width, avail_height), |ui| {
                        clicked = self.show_canvas(ui, state, pal);
                    });
                    ui.add_space(6.0);
                    self.show_controls_panel(ui, pal);
                });
            }
        } else {
            clicked = self.show_canvas(ui, state, pal);
        }
        clicked
    }

    fn show_toolbar(&mut self, ui: &mut Ui, pal: Palette) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let search_w = SEARCH_WIDTH.min((ui.available_width() - 40.0).max(120.0));
            ui.allocate_ui(vec2(search_w, 32.0), |ui| {
                search_field(ui, pal, &mut self.filter, "Filter nodes...", "");
            });
            ui.separator();
            if ui
                .selectable_label(self.scope == GraphScope::Global, "Global")
                .clicked()
            {
                self.scope = GraphScope::Global;
                self.dirty_graph = true;
            }
            if ui
                .selectable_label(self.scope == GraphScope::Local, "Local")
                .clicked()
            {
                self.scope = GraphScope::Local;
                self.dirty_graph = true;
            }
            ui.separator();
            if ui
                .selectable_label(self.show_controls, format!("{} Controls", icons::SLIDERS_HORIZONTAL))
                .clicked()
            {
                self.show_controls = !self.show_controls;
            }
            if icon_button(ui, pal, icons::ARROWS_CLOCKWISE, "Re-layout").clicked() {
                for node in &mut self.nodes {
                    node.vel = Vec2::ZERO;
                }
                self.alpha = 1.0;
                self.alpha_target = 0.0;
            }
            if icon_button(ui, pal, icons::CROSSHAIR, "Reset view").clicked() {
                self.pan = Vec2::ZERO;
                self.zoom = 1.0;
            }
        });
    }

    fn show_controls_panel(&mut self, ui: &mut Ui, pal: Palette) {
        Frame::new()
            .fill(pal.bg_sidebar)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(CONTROLS_WIDTH - 24.0);
                    egui::ScrollArea::vertical()
                        .id_salt("graph_controls_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                section_label(ui, pal, "Filters");
                                ui.add_space(4.0);
                                if ui.checkbox(&mut self.show_orphans, "Show orphans").changed() {
                                    self.dirty_graph = true;
                                }
                                if self.scope == GraphScope::Local {
                                    ui.add_space(6.0);
                                    ui.label(RichText::new("Local depth").size(12.0).color(pal.text_muted));
                                    if ui
                                        .add(egui::Slider::new(&mut self.local_opts.depth, 1..=3))
                                        .changed()
                                    {
                                        self.dirty_graph = true;
                                    }
                                    if ui
                                        .checkbox(&mut self.local_opts.include_incoming, "Incoming links")
                                        .changed()
                                    {
                                        self.dirty_graph = true;
                                    }
                                    if ui
                                        .checkbox(&mut self.local_opts.include_outgoing, "Outgoing links")
                                        .changed()
                                    {
                                        self.dirty_graph = true;
                                    }
                                }

                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    section_label(ui, pal, "Groups");
                                    if ui.add(compact_button(pal, "+ Add")).clicked() {
                                        let idx = self.color_groups.len() % GROUP_SWATCHES.len();
                                        self.color_groups.push(ColorGroup {
                                            query: "#".into(),
                                            color_idx: idx,
                                        });
                                    }
                                });
                                ui.add_space(4.0);
                                let mut remove_idx = None;
                                for (idx, group) in self.color_groups.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        let swatch = GROUP_SWATCHES[group.color_idx % GROUP_SWATCHES.len()];
                                        let (rect, resp) =
                                            ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                                        ui.painter().circle_filled(rect.center(), 6.0, swatch);
                                        if resp.on_hover_text("Cycle color").clicked() {
                                            group.color_idx = (group.color_idx + 1) % GROUP_SWATCHES.len();
                                        }
                                        ui.add(compact_text_input(
                                            &mut group.query,
                                            "#tag or folder/",
                                            114.0,
                                            pal,
                                        ));
                                        if ui.add(compact_button(pal, "×")).clicked() {
                                            remove_idx = Some(idx);
                                        }
                                    });
                                }
                                if let Some(idx) = remove_idx {
                                    self.color_groups.remove(idx);
                                }

                                ui.add_space(12.0);
                                section_label(ui, pal, "Forces");
                                ui.add_space(4.0);
                                ui.label(RichText::new("Center force").size(11.5).color(pal.text_muted));
                                if ui
                                    .add(egui::Slider::new(&mut self.physics.center_strength, 0.0..=0.5))
                                    .changed()
                                {
                                    self.alpha = self.alpha.max(0.6);
                                }
                                ui.label(RichText::new("Repel force").size(11.5).color(pal.text_muted));
                                if ui
                                    .add(egui::Slider::new(&mut self.physics.repel_strength, 20.0..=800.0))
                                    .changed()
                                {
                                    self.alpha = self.alpha.max(0.6);
                                }
                                ui.label(RichText::new("Link force").size(11.5).color(pal.text_muted));
                                if ui
                                    .add(egui::Slider::new(&mut self.physics.link_strength, 0.0..=1.5))
                                    .changed()
                                {
                                    self.alpha = self.alpha.max(0.6);
                                }
                                ui.label(RichText::new("Link distance").size(11.5).color(pal.text_muted));
                                if ui
                                    .add(egui::Slider::new(&mut self.physics.link_distance, 40.0..=300.0))
                                    .changed()
                                {
                                    self.alpha = self.alpha.max(0.6);
                                }
                            });
                        });
                });
            });
    }

    fn compute_node_colors(&self, state: &AppState) -> Vec<Option<Color32>> {
        self.nodes
            .iter()
            .map(|node| {
                for group in &self.color_groups {
                    let q = group.query.trim().to_ascii_lowercase();
                    if q.is_empty() || q == "#" {
                        continue;
                    }
                    let matched = if let Some(tag) = q.strip_prefix('#') {
                        state
                            .parsed_notes
                            .get(&node.path)
                            .is_some_and(|p| p.tags.iter().any(|t| t.to_ascii_lowercase() == tag))
                    } else {
                        matches_filter(node, &q)
                    };
                    if matched {
                        return Some(GROUP_SWATCHES[group.color_idx % GROUP_SWATCHES.len()]);
                    }
                }
                None
            })
            .collect()
    }

    fn show_canvas(&mut self, ui: &mut Ui, state: &AppState, pal: Palette) -> Option<String> {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.apply_scroll_zoom(ui, &response);
        let viewport = Viewport::new(rect, self.pan, self.zoom);
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CARD),
            pal.canvas,
            Stroke::new(1.0, pal.border),
            egui::StrokeKind::Inside,
        );
        paint_dot_grid(ui, pal, rect, viewport.grid_offset(rect));
        let hovered_index = self.hovered_node_index(&response, &viewport);
        let clicked_path = self.apply_pointer(&response, &viewport, hovered_index);
        self.tick_physics(ui.ctx());
        let focus_index = self.dragging_node.or(hovered_index);
        let lowercase_filter = self.filter.trim().to_ascii_lowercase();
        let node_colors = self.compute_node_colors(state);
        let graph_paint = GraphPaint {
            painter: ui.painter_at(rect),
            pal,
            viewport,
            rect,
            active_path: state.active_path(),
            focus_index,
            lowercase_filter: &lowercase_filter,
            node_colors: &node_colors,
        };
        graph_paint.draw_edges(&self.nodes, &self.edges);
        graph_paint.draw_nodes_and_labels(&self.nodes, &self.edges);
        if self.dragging_node.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if hovered_index.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        show_legend(
            ui,
            pal,
            rect,
            self.nodes.len(),
            self.edges.len(),
            focus_index.map(|index| &self.nodes[index]),
        );
        clicked_path
    }

    fn apply_scroll_zoom(&mut self, ui: &Ui, response: &Response) {
        if !response.hovered() {
            return;
        }
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.01 {
            self.zoom = zoom_after_scroll(self.zoom, scroll, MIN_ZOOM, MAX_ZOOM);
        }
    }

    fn node_at_pos(&self, pos: Pos2, viewport: &Viewport) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(index, node)| {
                let dist = viewport.to_screen(node.pos).distance(pos);
                (dist <= hit_radius(node.degree, viewport.zoom)).then_some((index, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    fn hovered_node_index(&self, response: &Response, viewport: &Viewport) -> Option<usize> {
        let pointer = response.hover_pos()?;
        self.node_at_pos(pointer, viewport)
    }

    fn apply_pointer(
        &mut self,
        response: &Response,
        viewport: &Viewport,
        hovered_index: Option<usize>,
    ) -> Option<String> {
        if response.drag_started() {
            self.dragging_node = response
                .interact_pointer_pos()
                .or_else(|| response.hover_pos())
                .and_then(|pos| self.node_at_pos(pos, viewport));
            if let Some(index) = self.dragging_node {
                self.nodes[index].vel = Vec2::ZERO;
                self.alpha = self.alpha.max(DRAG_ALPHA);
                self.alpha_target = DRAG_ALPHA;
            }
        }
        if response.dragged() {
            self.drag_selection(response, viewport);
        }
        if response.drag_stopped() && self.dragging_node.is_some() {
            self.dragging_node = None;
            self.alpha_target = 0.0;
        }
        if response.clicked() {
            return hovered_index.map(|index| self.nodes[index].path.clone());
        }
        None
    }

    fn drag_selection(&mut self, response: &Response, viewport: &Viewport) {
        let Some(index) = self.dragging_node else {
            self.pan = sanitize_pan(self.pan + response.drag_delta());
            return;
        };
        if let Some(pointer) = response.interact_pointer_pos() {
            self.nodes[index].pos = viewport.to_world(pointer);
            self.nodes[index].vel = Vec2::ZERO;
            self.alpha = self.alpha.max(DRAG_ALPHA);
            self.alpha_target = DRAG_ALPHA;
        }
    }
}
