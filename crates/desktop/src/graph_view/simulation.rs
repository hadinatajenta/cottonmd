use std::collections::{BTreeSet, HashMap};

use eframe::egui::Vec2;

use crate::state::AppState;

pub const ALPHA_MIN: f32 = 0.001;
pub const ALPHA_DECAY: f32 = 0.0228;
pub const DRAG_ALPHA: f32 = 0.3;

const VELOCITY_DECAY: f32 = 0.6;
const DISTANCE_MIN_SQ: f32 = 900.0;
const COLLIDE_STRENGTH: f32 = 0.5;
const COLLIDE_PADDING: f32 = 16.0;
const MAX_SPEED: f32 = 32.0;
const GOLDEN_ANGLE: f32 = std::f32::consts::PI * (3.0 - 2.236_068);

#[derive(Debug, Clone, Copy)]
pub struct PhysicsParams {
    pub center_strength: f32,
    pub repel_strength: f32,
    pub link_strength: f32,
    pub link_distance: f32,
}

impl Default for PhysicsParams {
    fn default() -> Self {
        Self {
            center_strength: 0.10,
            repel_strength: 240.0,
            link_strength: 1.0,
            link_distance: 125.0,
        }
    }
}

pub struct SimNode {
    pub path: String,
    pub label: String,
    pub pos: Vec2,
    pub vel: Vec2,
    pub degree: usize,
}

pub type EdgeList = Vec<(usize, usize)>;

pub fn ring_position(index: usize, _count: usize) -> Vec2 {
    let angle = index as f32 * GOLDEN_ANGLE;
    let radius = 18.0 * (0.5 + index as f32).sqrt();
    Vec2::new(angle.cos() * radius, angle.sin() * radius)
}

pub fn build_graph_scoped(
    state: &AppState,
    previous: &[SimNode],
    allowed_paths: Option<&BTreeSet<String>>,
    show_orphans: bool,
) -> (Vec<SimNode>, EdgeList) {
    let previous_positions: HashMap<&str, Vec2> = previous
        .iter()
        .map(|node| (node.path.as_str(), node.pos))
        .collect();
    let markdown_files: Vec<_> = state
        .files
        .iter()
        .filter(|file| file.kind == cottonmd_vault::EntryKind::Markdown)
        .filter(|file| allowed_paths.is_none_or(|set| set.contains(&file.relative_path)))
        .filter(|file| {
            show_orphans
                || !state.graph.outgoing_links(&file.relative_path).is_empty()
                || !state.graph.backlinks(&file.relative_path).is_empty()
        })
        .collect();
    let mut nodes: Vec<SimNode> = markdown_files
        .iter()
        .enumerate()
        .map(|(index, file)| SimNode {
            path: file.relative_path.clone(),
            label: file.stem.clone(),
            pos: previous_positions
                .get(file.relative_path.as_str())
                .copied()
                .unwrap_or_else(|| ring_position(index, markdown_files.len())),
            vel: Vec2::ZERO,
            degree: 0,
        })
        .collect();
    let edges = collect_edges(state, &nodes);
    for &(from, to) in &edges {
        nodes[from].degree += 1;
        nodes[to].degree += 1;
    }
    (nodes, edges)
}

fn collect_edges(state: &AppState, nodes: &[SimNode]) -> EdgeList {
    let index_by_path: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.path.as_str(), index))
        .collect();
    let mut edges = Vec::new();
    for (from, node) in nodes.iter().enumerate() {
        for target in state.graph.outgoing_links(&node.path) {
            match index_by_path.get(target) {
                Some(&to) if to != from => edges.push((from, to)),
                _ => {}
            }
        }
    }
    edges
}

pub fn advance_alpha(alpha: f32, alpha_target: f32) -> f32 {
    alpha + (alpha_target - alpha) * ALPHA_DECAY
}

pub fn warmup_layout(
    nodes: &mut [SimNode],
    edges: &[(usize, usize)],
    params: PhysicsParams,
    steps: usize,
) -> f32 {
    let mut alpha = 1.0_f32;
    for _ in 0..steps {
        alpha = advance_alpha(alpha, 0.0);
        if alpha <= ALPHA_MIN {
            return 0.0;
        }
        step_physics_with_alpha(nodes, edges, None, params, alpha);
    }
    alpha
}

#[cfg(test)]
pub fn step_physics(
    nodes: &mut [SimNode],
    edges: &[(usize, usize)],
    dragging: Option<usize>,
) -> f32 {
    step_physics_with_alpha(nodes, edges, dragging, PhysicsParams::default(), 1.0)
}

pub fn step_physics_with_alpha(
    nodes: &mut [SimNode],
    edges: &[(usize, usize)],
    dragging: Option<usize>,
    params: PhysicsParams,
    alpha: f32,
) -> f32 {
    if nodes.is_empty() || alpha <= 0.0 {
        return 0.0;
    }
    sanitize_nodes(nodes);
    if let Some(drag) = dragging.filter(|&i| i < nodes.len()) {
        nodes[drag].vel = Vec2::ZERO;
    }

    apply_center_force(nodes, dragging, params.center_strength * alpha);
    apply_link_forces(nodes, edges, dragging, params, alpha);
    apply_repel_forces(nodes, dragging, params.repel_strength * alpha);
    apply_collide_forces(nodes, dragging);
    integrate_all(nodes, dragging)
}

fn sanitize_nodes(nodes: &mut [SimNode]) {
    for node in nodes {
        if !node.pos.is_finite() {
            node.pos = Vec2::ZERO;
        }
        if !node.vel.is_finite() {
            node.vel = Vec2::ZERO;
        }
    }
}

fn deterministic_jitter(a: usize, b: usize) -> Vec2 {
    let seed = ((a as u32).wrapping_mul(2654435761) ^ (b as u32).wrapping_mul(2246822519)) | 1;
    let angle = (seed as f32 / u32::MAX as f32) * std::f32::consts::TAU;
    Vec2::new(angle.cos(), angle.sin()) * 1e-3
}

fn apply_center_force(nodes: &mut [SimNode], dragging: Option<usize>, strength: f32) {
    for (index, node) in nodes.iter_mut().enumerate() {
        if dragging == Some(index) {
            continue;
        }
        node.vel += -node.pos * strength;
    }
}

fn apply_link_forces(
    nodes: &mut [SimNode],
    edges: &[(usize, usize)],
    dragging: Option<usize>,
    params: PhysicsParams,
    alpha: f32,
) {
    if edges.is_empty() || params.link_strength <= 0.0 {
        return;
    }
    let mut edge_counts = vec![0usize; nodes.len()];
    for &(from, to) in edges {
        if from < nodes.len() && to < nodes.len() {
            edge_counts[from] += 1;
            edge_counts[to] += 1;
        }
    }
    for &(from, to) in edges {
        if from >= nodes.len() || to >= nodes.len() || from == to {
            continue;
        }
        let mut delta = (nodes[to].pos + nodes[to].vel) - (nodes[from].pos + nodes[from].vel);
        if delta.length_sq() < 1e-8 {
            delta = deterministic_jitter(from, to);
        }
        let dist = delta.length().max(1e-4);
        let deg_from = edge_counts[from].max(1) as f32;
        let deg_to = edge_counts[to].max(1) as f32;
        let strength = params.link_strength / deg_from.min(deg_to);
        let bias = deg_from / (deg_from + deg_to);
        let factor = ((dist - params.link_distance) / dist) * alpha * strength;
        let impulse = delta * factor;
        if dragging != Some(to) {
            nodes[to].vel -= impulse * bias;
        }
        if dragging != Some(from) {
            nodes[from].vel += impulse * (1.0 - bias);
        }
    }
}

fn apply_repel_forces(nodes: &mut [SimNode], dragging: Option<usize>, repel_alpha: f32) {
    if repel_alpha <= 0.0 {
        return;
    }
    let n = nodes.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let mut delta = nodes[j].pos - nodes[i].pos;
            let mut dist_sq = delta.length_sq();
            if dist_sq < 1e-6 {
                delta = deterministic_jitter(i, j);
                dist_sq = delta.length_sq();
            }
            if dist_sq < DISTANCE_MIN_SQ {
                dist_sq = (DISTANCE_MIN_SQ * dist_sq).sqrt().max(1.0);
            }
            let push = delta * (repel_alpha / dist_sq);
            if dragging != Some(i) {
                nodes[i].vel -= push;
            }
            if dragging != Some(j) {
                nodes[j].vel += push;
            }
        }
    }
}

fn collide_radius(degree: usize) -> f32 {
    base_radius(degree) + COLLIDE_PADDING
}

fn apply_collide_forces(nodes: &mut [SimNode], dragging: Option<usize>) {
    let n = nodes.len();
    for i in 0..n {
        let r_i = collide_radius(nodes[i].degree);
        for j in (i + 1)..n {
            let min_dist = r_i + collide_radius(nodes[j].degree);
            let mut delta = (nodes[i].pos + nodes[i].vel) - (nodes[j].pos + nodes[j].vel);
            let dist_sq = delta.length_sq();
            if dist_sq < min_dist * min_dist {
                if dist_sq < 1e-6 {
                    delta = deterministic_jitter(i, j);
                }
                let dist = delta.length().max(1e-4);
                let push = delta * (((min_dist - dist) / dist) * COLLIDE_STRENGTH * 0.5);
                if dragging != Some(i) {
                    nodes[i].vel += push;
                }
                if dragging != Some(j) {
                    nodes[j].vel -= push;
                }
            }
        }
    }
}

fn integrate_all(nodes: &mut [SimNode], dragging: Option<usize>) -> f32 {
    let mut total_speed = 0.0_f32;
    for (index, node) in nodes.iter_mut().enumerate() {
        if dragging == Some(index) {
            node.vel = Vec2::ZERO;
            continue;
        }
        node.vel *= VELOCITY_DECAY;
        let speed = node.vel.length();
        if speed > MAX_SPEED {
            node.vel = (node.vel / speed) * MAX_SPEED;
        }
        node.pos += node.vel;
        if !node.pos.is_finite() || !node.vel.is_finite() {
            node.pos = Vec2::ZERO;
            node.vel = Vec2::ZERO;
            continue;
        }
        total_speed += node.vel.length();
    }
    total_speed / nodes.len() as f32
}

fn base_radius(degree: usize) -> f32 {
    (3.5 + (degree as f32).sqrt() * 1.35).min(11.5)
}

pub fn draw_radius(degree: usize, zoom: f32) -> f32 {
    base_radius(degree) * zoom
}

pub fn hit_radius(degree: usize, zoom: f32) -> f32 {
    (draw_radius(degree, zoom) + 4.0).max(8.0)
}

pub fn matches_filter(node: &SimNode, lowercase_query: &str) -> bool {
    lowercase_query.is_empty()
        || node.label.to_ascii_lowercase().contains(lowercase_query)
        || node.path.to_ascii_lowercase().contains(lowercase_query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_at(x: f32, y: f32) -> SimNode {
        SimNode {
            path: "note.md".into(),
            label: "Note".into(),
            pos: Vec2::new(x, y),
            vel: Vec2::ZERO,
            degree: 0,
        }
    }

    #[test]
    fn empty_graph_has_zero_energy() {
        assert_eq!(step_physics(&mut [], &[], None), 0.0);
    }

    #[test]
    fn overlapping_nodes_are_pushed_apart_without_nan() {
        let mut nodes = vec![node_at(0.0, 0.0), node_at(0.0, 0.0)];
        let energy = step_physics(&mut nodes, &[], None);
        assert!(energy.is_finite());
        assert!(nodes.iter().all(|node| node.pos.is_finite()));
    }

    #[test]
    fn dragged_node_stays_in_place() {
        let mut nodes = vec![node_at(10.0, 0.0), node_at(11.0, 0.0)];
        step_physics(&mut nodes, &[(0, 1)], Some(0));
        assert_eq!(nodes[0].pos, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn non_finite_position_is_reset() {
        let mut nodes = vec![node_at(f32::NAN, 0.0)];
        step_physics(&mut nodes, &[], None);
        assert_eq!(nodes[0].pos, Vec2::ZERO);
    }

    #[test]
    fn ring_position_handles_zero_count() {
        assert!(ring_position(0, 0).is_finite());
    }

    #[test]
    fn filter_matches_label_or_path_case_insensitively() {
        let node = node_at(0.0, 0.0);
        assert!(matches_filter(&node, ""));
        assert!(matches_filter(&node, "note"));
        assert!(!matches_filter(&node, "missing"));
    }

    #[test]
    fn hit_radius_never_drops_below_tap_target() {
        assert_eq!(hit_radius(0, 0.25), 8.0);
    }

    #[test]
    fn alpha_cools_to_rest_after_release() {
        let mut alpha = DRAG_ALPHA;
        let mut steps = 0;
        while alpha > ALPHA_MIN && steps < 400 {
            alpha = advance_alpha(alpha, 0.0);
            steps += 1;
        }
        assert!(alpha <= ALPHA_MIN);
        assert!(steps < 300);
    }

    #[test]
    fn high_degree_hub_remains_damped_without_jelly_oscillation() {
        let spoke_count = 20usize;
        let mut nodes = Vec::with_capacity(spoke_count + 1);
        let mut hub = node_at(0.0, 0.0);
        hub.degree = spoke_count;
        nodes.push(hub);
        let mut edges = Vec::with_capacity(spoke_count);
        for i in 0..spoke_count {
            let pos = ring_position(i + 1, spoke_count + 1);
            let mut spoke = node_at(pos.x, pos.y);
            spoke.degree = 1;
            nodes.push(spoke);
            edges.push((0, i + 1));
        }

        let params = PhysicsParams::default();
        warmup_layout(&mut nodes, &edges, params, 60);

        nodes[0].pos += Vec2::new(120.0, 40.0);
        for _ in 0..10 {
            step_physics_with_alpha(&mut nodes, &edges, Some(0), params, DRAG_ALPHA);
        }

        let mut alpha = DRAG_ALPHA;
        let mut final_speed = 0.0;
        for _ in 0..120 {
            alpha = advance_alpha(alpha, 0.0);
            final_speed = step_physics_with_alpha(&mut nodes, &edges, None, params, alpha);
        }
        assert!(final_speed < 0.15, "expected settled speed, got {final_speed}");
        assert!(nodes.iter().all(|n| n.pos.is_finite() && n.vel.is_finite()));
    }

    #[test]
    fn coincident_nodes_separate_deterministically() {
        let mut nodes = vec![node_at(0.0, 0.0), node_at(0.0, 0.0)];
        for _ in 0..5 {
            step_physics(&mut nodes, &[], None);
        }
        let dist = (nodes[0].pos - nodes[1].pos).length();
        assert!(dist > 1.0, "expected separation > 1.0, got {dist}");
    }
}
