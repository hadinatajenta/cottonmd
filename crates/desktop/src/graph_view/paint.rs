use eframe::egui::{
    self, Color32, FontId, Painter, Pos2, Rect, RichText, Stroke, Ui, UiBuilder, Vec2,
};

use super::simulation::{draw_radius, matches_filter, EdgeList, SimNode};
use crate::canvas_view::viewport::Viewport;
use crate::theme::{semibold, Palette};
use crate::ui_kit::{card_frame, pill_badge, section_label};

const CULL_MARGIN: f32 = 40.0;
const LEGEND_OFFSET: f32 = 12.0;
const LEGEND_WIDTH: f32 = 230.0;

pub const GROUP_SWATCHES: [Color32; 8] = [
    Color32::from_rgb(168, 130, 255), // purple
    Color32::from_rgb(68, 207, 110),  // green
    Color32::from_rgb(2, 122, 255),   // blue
    Color32::from_rgb(233, 151, 63),  // orange
    Color32::from_rgb(251, 70, 76),   // red
    Color32::from_rgb(83, 223, 221),  // cyan
    Color32::from_rgb(250, 153, 205), // pink
    Color32::from_rgb(224, 222, 113), // yellow
];

pub struct GraphPaint<'a> {
    pub painter: Painter,
    pub pal: Palette,
    pub viewport: Viewport,
    pub rect: Rect,
    pub active_path: Option<&'a str>,
    pub focus_index: Option<usize>,
    pub lowercase_filter: &'a str,
    pub node_colors: &'a [Option<Color32>],
}

impl GraphPaint<'_> {
    pub fn draw_edges(&self, nodes: &[SimNode], edges: &EdgeList) {
        let cull_rect = self.rect.expand(CULL_MARGIN);
        for &(from, to) in edges {
            let from_pos = self.viewport.to_screen(nodes[from].pos);
            let to_pos = self.viewport.to_screen(nodes[to].pos);
            if !cull_rect.intersects(Rect::from_two_pos(from_pos, to_pos)) {
                continue;
            }
            let stroke = if let Some(focus) = self.focus_index {
                if from == focus || to == focus {
                    Stroke::new(1.5, self.pal.accent)
                } else {
                    Stroke::new(1.0, self.pal.border_strong.gamma_multiply(0.18))
                }
            } else if self.is_active(from, &nodes[from]) || self.is_active(to, &nodes[to]) {
                Stroke::new(1.25, self.pal.accent.gamma_multiply(0.75))
            } else {
                Stroke::new(1.0, self.pal.border_strong.gamma_multiply(0.55))
            };
            self.painter.line_segment([from_pos, to_pos], stroke);
        }
    }

    pub fn draw_nodes_and_labels(&self, nodes: &[SimNode], edges: &EdgeList) {
        let cull_rect = self.rect.expand(CULL_MARGIN);
        let neighbors = self.focus_neighbors(nodes.len(), edges);
        let has_filter = !self.lowercase_filter.is_empty();

        let mut visible = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.iter().enumerate() {
            let center = self.viewport.to_screen(node.pos);
            if cull_rect.contains(center) {
                let is_focus = self.focus_index == Some(index);
                let is_neighbor = neighbors.get(index).copied().unwrap_or(false);
                let is_match = matches_filter(node, self.lowercase_filter);
                let dimmed = match self.focus_index {
                    Some(_) => !is_focus && !is_neighbor,
                    None => has_filter && !is_match,
                };
                visible.push((index, center, dimmed, is_focus));
            }
        }

        // Draw dimmed nodes first, normal/neighbor nodes next, focused node on top.
        visible.sort_by_key(|&(_, _, dimmed, is_focus)| {
            if is_focus {
                2u8
            } else if !dimmed {
                1u8
            } else {
                0u8
            }
        });

        for &(index, center, dimmed, is_focus) in &visible {
            self.draw_node(index, &nodes[index], center, dimmed, is_focus);
        }
        self.draw_labels(nodes, &visible, &neighbors, has_filter);
    }

    fn focus_neighbors(&self, node_count: usize, edges: &EdgeList) -> Vec<bool> {
        let mut neighbors = vec![false; node_count];
        let Some(focus) = self.focus_index else {
            return neighbors;
        };
        for &(from, to) in edges {
            if from == focus && to < node_count {
                neighbors[to] = true;
            } else if to == focus && from < node_count {
                neighbors[from] = true;
            }
        }
        neighbors
    }

    fn is_active(&self, _index: usize, node: &SimNode) -> bool {
        self.active_path == Some(node.path.as_str())
    }

    fn draw_node(&self, index: usize, node: &SimNode, center: Pos2, dimmed: bool, is_focus: bool) {
        let radius = draw_radius(node.degree, self.viewport.zoom);
        let is_active = self.is_active(index, node);

        if is_focus {
            self.painter
                .circle_filled(center, radius + 7.0, self.pal.accent_soft);
            self.painter
                .circle_stroke(center, radius + 3.0, Stroke::new(1.5, self.pal.accent));
        }

        let fill = self.node_fill(index, is_focus, dimmed);
        self.painter.circle_filled(center, radius, fill);

        if is_active && !is_focus && !dimmed {
            self.painter
                .circle_stroke(center, radius + 2.0, Stroke::new(1.5, self.pal.accent));
        }
    }

    fn node_fill(&self, index: usize, is_focus: bool, dimmed: bool) -> Color32 {
        if is_focus {
            return self.pal.accent;
        }
        let base = match self.node_colors.get(index) {
            Some(Some(group_color)) => *group_color,
            _ => blend_rgb(self.pal.canvas, self.pal.text_muted, 0.72),
        };
        if dimmed {
            blend_rgb(self.pal.canvas, base, 0.22)
        } else {
            base
        }
    }

    fn draw_labels(
        &self,
        nodes: &[SimNode],
        visible: &[(usize, Pos2, bool, bool)],
        neighbors: &[bool],
        has_filter: bool,
    ) {
        let zoom_alpha = ((self.viewport.zoom - 0.55) / 0.40).clamp(0.0, 1.0);

        struct LabelCandidate {
            index: usize,
            center: Pos2,
            tier: u8,
            degree: usize,
            alpha: f32,
        }

        let mut candidates = Vec::new();
        for &(index, center, dimmed, is_focus) in visible {
            let is_neighbor = neighbors.get(index).copied().unwrap_or(false);
            let is_active = self.is_active(index, &nodes[index]);
            let is_match = has_filter && matches_filter(&nodes[index], self.lowercase_filter);

            let (tier, alpha) = if is_focus {
                (0u8, 1.0)
            } else if is_neighbor {
                (1u8, 1.0)
            } else if is_active && !dimmed {
                (2u8, 1.0)
            } else if is_match && !dimmed {
                (3u8, 1.0)
            } else if self.focus_index.is_some() || dimmed || zoom_alpha < 0.05 {
                continue;
            } else {
                (4u8, zoom_alpha)
            };

            candidates.push(LabelCandidate {
                index,
                center,
                tier,
                degree: nodes[index].degree,
                alpha,
            });
        }

        candidates.sort_by(|a, b| {
            a.tier
                .cmp(&b.tier)
                .then_with(|| b.degree.cmp(&a.degree))
        });

        let font_size = (11.5 * self.viewport.zoom.clamp(0.8, 1.25)).min(14.0);
        let mut placed_rects: Vec<Rect> = Vec::new();

        for candidate in candidates {
            let node = &nodes[candidate.index];
            let radius = draw_radius(node.degree, self.viewport.zoom);
            let color = if candidate.tier == 0 {
                self.pal.text_primary
            } else if candidate.tier <= 3 {
                self.pal.text_primary.gamma_multiply(0.92)
            } else {
                self.pal.text_muted.gamma_multiply(0.85 * candidate.alpha)
            };
            let font = if candidate.tier == 0 {
                semibold(font_size)
            } else {
                FontId::proportional(font_size)
            };
            let galley = self
                .painter
                .layout_no_wrap(node.label.clone(), font, color);
            let size = galley.size();
            let top_center = candidate.center + Vec2::new(0.0, radius + 4.0);
            let text_rect = Rect::from_min_size(
                Pos2::new(top_center.x - size.x * 0.5, top_center.y),
                size,
            );
            let padded = text_rect.expand2(Vec2::new(6.0, 2.0));
            if candidate.tier > 0 && placed_rects.iter().any(|r| r.intersects(padded)) {
                continue;
            }
            self.painter.galley(text_rect.min, galley, color);
            placed_rects.push(padded);
        }
    }
}

fn blend_rgb(bg: Color32, fg: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgb(
        (bg.r() as f32 * inv + fg.r() as f32 * t).round() as u8,
        (bg.g() as f32 * inv + fg.g() as f32 * t).round() as u8,
        (bg.b() as f32 * inv + fg.b() as f32 * t).round() as u8,
    )
}

pub fn show_legend(
    ui: &mut Ui,
    pal: Palette,
    canvas_rect: Rect,
    note_count: usize,
    link_count: usize,
    hovered: Option<&SimNode>,
) {
    let legend_w = (canvas_rect.width() - 24.0).clamp(140.0, LEGEND_WIDTH);
    let legend_rect = Rect::from_min_size(
        canvas_rect.min + Vec2::splat(LEGEND_OFFSET),
        Vec2::new(legend_w, 0.0),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(legend_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |legend_ui| {
            card_frame(pal).show(legend_ui, |card_ui| {
                card_ui.vertical(|card_ui| {
                    card_ui.set_width((legend_w - 20.0).max(120.0));
                    card_ui.horizontal_wrapped(|row| {
                        row.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        section_label(row, pal, "Graph");
                        pill_badge(row, pal, &format!("{note_count} notes"));
                        pill_badge(row, pal, &format!("{link_count} links"));
                    });
                    if let Some(node) = hovered {
                        card_ui.add_space(4.0);
                        card_ui.add(
                            egui::Label::new(
                                RichText::new(&node.path).size(12.0).color(pal.text_primary),
                            )
                            .truncate(),
                        );
                        card_ui.label(
                            RichText::new(format!("{} connections", node.degree))
                                .size(11.5)
                                .color(pal.text_muted),
                        );
                    }
                });
            });
        },
    );
}
