use std::collections::HashMap;

use cottonmd_canvas::{CanvasDocument, CanvasNode, CanvasNodeKind, EdgeSide};
use eframe::egui::{
    self, vec2, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText,
    Sense, Stroke, Ui, UiBuilder, Vec2,
};
use egui_phosphor::regular as icons;

mod edges;
mod node_card;
mod node_content;
pub mod viewport;

use edges::{draw_edge, EdgeGeometry};
use node_card::{draw_node_card, resolve_canvas_color, NodeVisual};
use node_content::{describe_node, is_group};
use viewport::{sanitize_pan, sanitize_zoom, zoom_after_scroll, Viewport};

use crate::theme::{Palette, RADIUS_CARD, RADIUS_CONTROL};
use crate::ui_kit::{
    compact_accent_button, compact_button, compact_text_input, empty_state, icon_button,
    paint_dot_grid, pill_badge, section_label,
};

const DEFAULT_ZOOM: f32 = 0.85;
const MIN_ZOOM: f32 = 0.2;
const MAX_ZOOM: f32 = 3.0;
const MAX_UNDO: usize = 30;

#[derive(Default)]
pub struct CanvasOutcome {
    pub open_file: Option<String>,
    pub mutated: bool,
    pub save_requested: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Pan,
    MoveNode,
    ResizeNode,
}

pub struct CanvasViewState {
    pub pan: Vec2,
    pub zoom: f32,
    selected_node_id: Option<String>,
    connect_from_id: Option<String>,
    connect_mode: bool,
    drag_mode: Option<DragMode>,
    undo_stack: Vec<CanvasDocument>,
    last_inspector_undo_node: Option<String>,
}

impl Default for CanvasViewState {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: DEFAULT_ZOOM,
            selected_node_id: None,
            connect_from_id: None,
            connect_mode: false,
            drag_mode: None,
            undo_stack: Vec::new(),
            last_inspector_undo_node: None,
        }
    }
}

struct SceneFrame<'a> {
    viewport: Viewport,
    visible_rect: Rect,
    node_rects: HashMap<&'a str, Rect>,
}

impl CanvasViewState {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        doc: Option<&mut CanvasDocument>,
        is_dirty: bool,
        pal: Palette,
    ) -> CanvasOutcome {
        self.zoom = sanitize_zoom(self.zoom, MIN_ZOOM, MAX_ZOOM, DEFAULT_ZOOM);
        self.pan = sanitize_pan(self.pan);

        let mut outcome = CanvasOutcome::default();
        let Some(doc) = doc else {
            self.show_header_readonly(ui, pal);
            ui.add_space(8.0);
            empty_state(
                ui,
                pal,
                icons::SQUARES_FOUR,
                "Select a .canvas file from the Files sidebar to edit it here.",
            );
            return outcome;
        };

        self.show_toolbar(ui, pal, doc, is_dirty, &mut outcome);
        if self.selected_node_id.is_some() {
            ui.add_space(6.0);
            self.show_inspector_strip(ui, pal, doc, &mut outcome);
        }
        ui.add_space(8.0);
        self.show_surface(ui, doc, pal, &mut outcome);
        outcome
    }

    fn push_undo(&mut self, doc: &CanvasDocument) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(doc.clone());
    }

    fn show_header_readonly(&mut self, ui: &mut Ui, pal: Palette) {
        ui.horizontal(|ui| {
            section_label(ui, pal, "Canvas");
        });
    }

    fn show_toolbar(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        doc: &mut CanvasDocument,
        is_dirty: bool,
        outcome: &mut CanvasOutcome,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            section_label(ui, pal, "Canvas");
            pill_badge(ui, pal, &format!("{} nodes", doc.nodes.len()));
            pill_badge(ui, pal, &format!("{} edges", doc.edges.len()));
            ui.separator();

            if ui.add(compact_button(pal, "+ Text")).clicked() {
                self.push_undo(doc);
                let (x, y) = self.spawn_coords(doc);
                let id = doc.add_text_node(x, y, "New note card".into());
                self.selected_node_id = Some(id);
                outcome.mutated = true;
            }
            if ui.add(compact_button(pal, "+ File")).clicked() {
                self.push_undo(doc);
                let (x, y) = self.spawn_coords(doc);
                let id = doc.add_file_node(x, y, "Start here.md".into());
                self.selected_node_id = Some(id);
                outcome.mutated = true;
            }
            if ui.add(compact_button(pal, "+ Link")).clicked() {
                self.push_undo(doc);
                let (x, y) = self.spawn_coords(doc);
                let id = doc.add_link_node(x, y, "https://obsidian.md".into());
                self.selected_node_id = Some(id);
                outcome.mutated = true;
            }
            if ui.add(compact_button(pal, "+ Group")).clicked() {
                self.push_undo(doc);
                let (x, y) = self.spawn_coords(doc);
                let id = doc.add_group_node(x, y, "Group".into());
                self.selected_node_id = Some(id);
                outcome.mutated = true;
            }

            let connect_label = if self.connect_mode {
                if self.connect_from_id.is_some() {
                    "Connect: pick target..."
                } else {
                    "Connect: pick source..."
                }
            } else {
                "Connect"
            };
            if ui
                .selectable_label(self.connect_mode, connect_label)
                .clicked()
            {
                self.connect_mode = !self.connect_mode;
                self.connect_from_id = None;
            }

            if let Some(selected_id) = self.selected_node_id.clone() {
                ui.separator();
                for code in ["1", "2", "3", "4", "5", "6"] {
                    let color = resolve_canvas_color(Some(code), pal).unwrap_or(pal.accent);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 6.5, color);
                    if resp.on_hover_text("Set node color").clicked() {
                        self.push_undo(doc);
                        doc.set_node_color(&selected_id, Some(code.to_string()));
                        outcome.mutated = true;
                    }
                }
                if ui.add(compact_button(pal, "Clear color")).clicked() {
                    self.push_undo(doc);
                    doc.set_node_color(&selected_id, None);
                    outcome.mutated = true;
                }
                if ui.add(compact_button(pal, "Delete")).clicked() {
                    self.push_undo(doc);
                    doc.remove_node(&selected_id);
                    self.selected_node_id = None;
                    outcome.mutated = true;
                }
            }

            ui.separator();
            let save_btn = if is_dirty {
                compact_accent_button(pal, "Save *")
            } else {
                compact_button(pal, "Save")
            };
            if ui.add_enabled(is_dirty, save_btn).clicked() {
                outcome.save_requested = true;
            }
            if ui
                .add_enabled(!self.undo_stack.is_empty(), compact_button(pal, "Undo"))
                .clicked()
            {
                if let Some(prev) = self.undo_stack.pop() {
                    *doc = prev;
                    self.selected_node_id = None;
                    outcome.mutated = true;
                }
            }
            if icon_button(ui, pal, icons::CROSSHAIR, "Reset view").clicked() {
                self.pan = Vec2::ZERO;
                self.zoom = DEFAULT_ZOOM;
            }
        });
    }

    fn show_inspector_strip(
        &mut self,
        ui: &mut Ui,
        pal: Palette,
        doc: &mut CanvasDocument,
        outcome: &mut CanvasOutcome,
    ) {
        let Some(selected_id) = self.selected_node_id.clone() else {
            self.last_inspector_undo_node = None;
            return;
        };
        let edge_ids: Vec<(String, String)> = doc
            .edges
            .iter()
            .filter(|e| e.from_node == selected_id || e.to_node == selected_id)
            .map(|e| (e.id.clone(), format!("{} -> {}", e.from_node, e.to_node)))
            .collect();
        let before_doc = doc.clone();
        let Some(node) = doc.node_mut(&selected_id) else {
            self.selected_node_id = None;
            self.last_inspector_undo_node = None;
            return;
        };
        let mut field_mutated = false;
        let mut remove_edge_id: Option<String> = None;
        Frame::new()
            .fill(pal.bg_sidebar)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let input_w = (ui.available_width() - 90.0).clamp(120.0, 340.0);
                    match &mut node.kind {
                        CanvasNodeKind::Text { text } => {
                            ui.label(RichText::new("Text:").size(12.0).color(pal.text_muted));
                            if ui
                                .add(compact_text_input(text, "Node text...", input_w, pal))
                                .changed()
                            {
                                field_mutated = true;
                            }
                        }
                        CanvasNodeKind::File { file, .. } => {
                            ui.label(RichText::new("File path:").size(12.0).color(pal.text_muted));
                            if ui
                                .add(compact_text_input(file, "Notes/File.md", input_w, pal))
                                .changed()
                            {
                                field_mutated = true;
                            }
                            if ui.add(compact_button(pal, "Open note")).clicked() {
                                outcome.open_file = Some(file.clone());
                            }
                        }
                        CanvasNodeKind::Link { url } => {
                            ui.label(RichText::new("URL:").size(12.0).color(pal.text_muted));
                            if ui
                                .add(compact_text_input(url, "https://...", input_w, pal))
                                .changed()
                            {
                                field_mutated = true;
                            }
                        }
                        CanvasNodeKind::Group { label } => {
                            ui.label(RichText::new("Group label:").size(12.0).color(pal.text_muted));
                            let mut val = label.clone().unwrap_or_default();
                            if ui
                                .add(compact_text_input(&mut val, "Group...", input_w, pal))
                                .changed()
                            {
                                *label = (!val.is_empty()).then_some(val);
                                field_mutated = true;
                            }
                        }
                    }

                    if !edge_ids.is_empty() {
                        ui.separator();
                        for (eid, label) in edge_ids {
                            if ui.add(compact_button(pal, &format!("× {label}"))).clicked() {
                                remove_edge_id = Some(eid);
                            }
                        }
                    }
                });
            });
        if field_mutated {
            if self.last_inspector_undo_node.as_deref() != Some(selected_id.as_str()) {
                self.push_undo(&before_doc);
                self.last_inspector_undo_node = Some(selected_id.clone());
            }
            outcome.mutated = true;
        }
        if let Some(eid) = remove_edge_id {
            self.push_undo(&before_doc);
            doc.remove_edge(&eid);
            outcome.mutated = true;
        }
    }

    fn spawn_coords(&self, doc: &CanvasDocument) -> (f64, f64) {
        let offset = (doc.nodes.len() as f64 % 8.0) * 28.0;
        ((-self.pan.x as f64) / self.zoom as f64 + offset, (-self.pan.y as f64) / self.zoom as f64 + offset)
    }

    fn show_surface(
        &mut self,
        ui: &mut Ui,
        doc: &mut CanvasDocument,
        pal: Palette,
        outcome: &mut CanvasOutcome,
    ) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let viewport = Viewport::new(rect, self.pan, self.zoom);
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CARD),
            pal.canvas,
            Stroke::new(1.0, pal.border),
            egui::StrokeKind::Inside,
        );
        paint_dot_grid(ui, pal, rect, viewport.grid_offset(rect));
        if doc.nodes.is_empty() {
            self.apply_pan_zoom(ui, &response);
            let mut empty_ui = ui.new_child(UiBuilder::new().max_rect(rect));
            empty_state(
                &mut empty_ui,
                pal,
                icons::SQUARES_FOUR,
                "This canvas is empty. Use + Text / + File / + Link / + Group above.",
            );
            return;
        }

        let ordered_ids: Vec<String> = nodes_in_draw_order(doc)
            .into_iter()
            .map(|n| n.id.clone())
            .collect();
        let hovered_id = {
            let scene = build_scene(doc, viewport, rect);
            let ordered_refs: Vec<&CanvasNode> =
                ordered_ids.iter().filter_map(|id| doc.node(id)).collect();
            hovered_node_id(&response, &ordered_refs, &scene).map(str::to_string)
        };

        self.handle_interactions(ui, doc, &response, viewport, rect, hovered_id.as_deref(), outcome);

        let scene = build_scene(doc, Viewport::new(rect, self.pan, self.zoom), rect);
        let mut surface = ui.new_child(UiBuilder::new().max_rect(rect));
        surface.set_clip_rect(rect.intersect(ui.clip_rect()));
        self.draw_edges(&surface, pal, doc, &scene);
        let ordered_refs: Vec<&CanvasNode> =
            ordered_ids.iter().filter_map(|id| doc.node(id)).collect();
        self.draw_nodes(&mut surface, pal, &ordered_refs, &scene, hovered_id.as_deref());
    }

    fn apply_pan_zoom(&mut self, ui: &Ui, response: &Response) {
        if response.dragged() {
            self.pan = sanitize_pan(self.pan + response.drag_delta());
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll.abs() > 0.01 {
                self.zoom = zoom_after_scroll(self.zoom, scroll, MIN_ZOOM, MAX_ZOOM);
            }
        }
    }

    fn handle_interactions(
        &mut self,
        ui: &Ui,
        doc: &mut CanvasDocument,
        response: &Response,
        viewport: Viewport,
        rect: Rect,
        hovered_id: Option<&str>,
        outcome: &mut CanvasOutcome,
    ) {
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll.abs() > 0.01 {
                self.zoom = zoom_after_scroll(self.zoom, scroll, MIN_ZOOM, MAX_ZOOM);
            }
        }

        if response.drag_started() {
            let pointer = response.interact_pointer_pos();
            let mut mode = DragMode::Pan;
            if let (Some(pos), Some(sel_id)) = (pointer, self.selected_node_id.clone()) {
                if let Some(node) = doc.node(&sel_id) {
                    let screen = node_screen_rect(&viewport, node);
                    let grip = Rect::from_min_size(screen.max - Vec2::splat(16.0), Vec2::splat(18.0));
                    if grip.contains(pos) {
                        mode = DragMode::ResizeNode;
                    } else if hovered_id == Some(sel_id.as_str()) {
                        mode = DragMode::MoveNode;
                    }
                }
            }
            if mode == DragMode::Pan {
                if let Some(hid) = hovered_id {
                    self.selected_node_id = Some(hid.to_string());
                    mode = DragMode::MoveNode;
                }
            }
            if mode != DragMode::Pan {
                self.push_undo(doc);
            }
            self.drag_mode = Some(mode);
        }

        if response.dragged() {
            let delta = response.drag_delta();
            if delta != Vec2::ZERO {
                match self.drag_mode {
                    Some(DragMode::MoveNode) => {
                        if let Some(ref sel_id) = self.selected_node_id {
                            doc.move_node(
                                sel_id,
                                f64::from(delta.x / self.zoom),
                                f64::from(delta.y / self.zoom),
                            );
                            outcome.mutated = true;
                        }
                    }
                    Some(DragMode::ResizeNode) => {
                        if let Some(ref sel_id) = self.selected_node_id {
                            if let Some(node) = doc.node(sel_id) {
                                let w = node.bounds.width + f64::from(delta.x / self.zoom);
                                let h = node.bounds.height + f64::from(delta.y / self.zoom);
                                doc.resize_node(sel_id, w, h);
                                outcome.mutated = true;
                            }
                        }
                    }
                    _ => {
                        self.pan = sanitize_pan(self.pan + delta);
                    }
                }
            }
        }

        if response.drag_stopped() {
            self.drag_mode = None;
        }

        if response.double_clicked() {
            if let Some(hid) = hovered_id {
                if let Some(node) = doc.node(hid) {
                    if let Some(file) = describe_node(&node.kind).linked_file {
                        outcome.open_file = Some(file);
                        return;
                    }
                }
            }
        }

        if response.clicked() {
            if self.connect_mode {
                if let Some(hid) = hovered_id {
                    match self.connect_from_id.take() {
                        None => self.connect_from_id = Some(hid.to_string()),
                        Some(from_id) => {
                            if from_id != hid {
                                self.push_undo(doc);
                                doc.connect_nodes(
                                    &from_id,
                                    Some(EdgeSide::Right),
                                    hid,
                                    Some(EdgeSide::Left),
                                    None,
                                );
                                outcome.mutated = true;
                            }
                            self.connect_mode = false;
                        }
                    }
                } else {
                    self.connect_mode = false;
                    self.connect_from_id = None;
                }
            } else {
                self.selected_node_id = hovered_id.map(str::to_string);
            }
        }

        if let Some(hid) = hovered_id {
            if doc
                .node(hid)
                .and_then(|n| describe_node(&n.kind).linked_file)
                .is_some()
                && response.hovered()
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let _ = rect;
    }

    fn draw_edges(&self, surface: &Ui, pal: Palette, doc: &CanvasDocument, scene: &SceneFrame) {
        let painter = surface.painter();
        for edge in &doc.edges {
            let (Some(&from_rect), Some(&to_rect)) = (
                scene.node_rects.get(edge.from_node.as_str()),
                scene.node_rects.get(edge.to_node.as_str()),
            ) else {
                continue;
            };
            let geometry = EdgeGeometry::between(from_rect, to_rect, edge);
            if !geometry.is_finite() || !geometry.bounds().intersects(scene.visible_rect) {
                continue;
            }
            let is_highlighted = self
                .selected_node_id
                .as_deref()
                .is_some_and(|selected| selected == edge.from_node || selected == edge.to_node);
            draw_edge(painter, pal, edge, &geometry, is_highlighted);
        }
    }

    fn draw_nodes(
        &self,
        surface: &mut Ui,
        pal: Palette,
        ordered_nodes: &[&CanvasNode],
        scene: &SceneFrame,
        hovered_id: Option<&str>,
    ) {
        for node in ordered_nodes {
            let Some(&node_rect) = scene.node_rects.get(node.id.as_str()) else {
                continue;
            };
            if !node_rect.intersects(scene.visible_rect) {
                continue;
            }
            let visual = NodeVisual {
                is_selected: self.selected_node_id.as_deref() == Some(node.id.as_str())
                    || self.connect_from_id.as_deref() == Some(node.id.as_str()),
                is_hovered: hovered_id == Some(node.id.as_str()),
                zoom: scene.viewport.zoom,
            };
            draw_node_card(surface, pal, node_rect, node, visual);
        }
    }
}

fn build_scene(doc: &CanvasDocument, viewport: Viewport, visible_rect: Rect) -> SceneFrame<'_> {
    let node_rects = doc
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node_screen_rect(&viewport, node)))
        .filter(|(_, rect)| rect.is_finite() && rect.is_positive())
        .collect();
    SceneFrame {
        viewport,
        visible_rect,
        node_rects,
    }
}

fn node_screen_rect(viewport: &Viewport, node: &CanvasNode) -> Rect {
    let min: Pos2 = viewport.to_screen(vec2(node.bounds.x as f32, node.bounds.y as f32));
    let size = vec2(node.bounds.width as f32, node.bounds.height as f32) * viewport.zoom;
    Rect::from_min_size(min, size)
}

fn nodes_in_draw_order(doc: &CanvasDocument) -> Vec<&CanvasNode> {
    let (groups, others): (Vec<_>, Vec<_>) =
        doc.nodes.iter().partition(|node| is_group(&node.kind));
    groups.into_iter().chain(others).collect()
}

fn hovered_node_id<'a>(
    response: &Response,
    ordered_nodes: &[&'a CanvasNode],
    scene: &SceneFrame,
) -> Option<&'a str> {
    let pointer = response.hover_pos()?;
    ordered_nodes
        .iter()
        .rev()
        .find(|node| {
            scene
                .node_rects
                .get(node.id.as_str())
                .is_some_and(|rect| rect.contains(pointer))
        })
        .map(|node| node.id.as_str())
}
