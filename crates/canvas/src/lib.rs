use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasNodeKind {
    Text { text: String },
    File { file: String, subpath: Option<String> },
    Link { url: String },
    Group { label: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasNode {
    pub id: String,
    pub bounds: Rect,
    pub color: Option<String>,
    pub kind: CanvasNodeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl EdgeSide {
    fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            Some("top") => Some(Self::Top),
            Some("right") => Some(Self::Right),
            Some("bottom") => Some(Self::Bottom),
            Some("left") => Some(Self::Left),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Right => "right",
            Self::Bottom => "bottom",
            Self::Left => "left",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasEdge {
    pub id: String,
    pub from_node: String,
    pub from_side: Option<EdgeSide>,
    pub to_node: String,
    pub to_side: Option<EdgeSide>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasDocument {
    pub nodes: Vec<CanvasNode>,
    pub edges: Vec<CanvasEdge>,
}

#[derive(Deserialize, Serialize)]
struct RawCanvas {
    #[serde(default)]
    nodes: Vec<RawNode>,
    #[serde(default)]
    edges: Vec<RawEdge>,
}

#[derive(Deserialize, Serialize)]
struct RawNode {
    id: String,
    #[serde(rename = "type")]
    node_type: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default = "default_width")]
    width: f64,
    #[serde(default = "default_height")]
    height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subpath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RawEdge {
    id: String,
    from_node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    from_side: Option<String>,
    to_node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    to_side: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

fn default_width() -> f64 {
    240.0
}

fn default_height() -> f64 {
    120.0
}

impl CanvasDocument {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: RawCanvas = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let nodes = parsed
            .nodes
            .into_iter()
            .map(|n| {
                let kind = match n.node_type.as_str() {
                    "file" => CanvasNodeKind::File {
                        file: n.file.unwrap_or_default(),
                        subpath: n.subpath,
                    },
                    "link" => CanvasNodeKind::Link {
                        url: n.url.unwrap_or_default(),
                    },
                    "group" => CanvasNodeKind::Group { label: n.label },
                    _ => CanvasNodeKind::Text {
                        text: n.text.unwrap_or_default(),
                    },
                };
                CanvasNode {
                    id: n.id,
                    bounds: Rect {
                        x: n.x,
                        y: n.y,
                        width: n.width,
                        height: n.height,
                    },
                    color: n.color,
                    kind,
                }
            })
            .collect();

        let edges = parsed
            .edges
            .into_iter()
            .map(|e| CanvasEdge {
                id: e.id,
                from_node: e.from_node,
                from_side: EdgeSide::parse(e.from_side.as_deref()),
                to_node: e.to_node,
                to_side: EdgeSide::parse(e.to_side.as_deref()),
                label: e.label,
            })
            .collect();

        Ok(Self { nodes, edges })
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        let raw = RawCanvas {
            nodes: self
                .nodes
                .iter()
                .map(|n| {
                    let (node_type, text, file, subpath, url, label) = match &n.kind {
                        CanvasNodeKind::Text { text } => {
                            ("text".to_string(), Some(text.clone()), None, None, None, None)
                        }
                        CanvasNodeKind::File { file, subpath } => (
                            "file".to_string(),
                            None,
                            Some(file.clone()),
                            subpath.clone(),
                            None,
                            None,
                        ),
                        CanvasNodeKind::Link { url } => {
                            ("link".to_string(), None, None, None, Some(url.clone()), None)
                        }
                        CanvasNodeKind::Group { label } => {
                            ("group".to_string(), None, None, None, None, label.clone())
                        }
                    };
                    RawNode {
                        id: n.id.clone(),
                        node_type,
                        x: n.bounds.x.round(),
                        y: n.bounds.y.round(),
                        width: n.bounds.width.round(),
                        height: n.bounds.height.round(),
                        color: n.color.clone(),
                        text,
                        file,
                        subpath,
                        url,
                        label,
                    }
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|e| RawEdge {
                    id: e.id.clone(),
                    from_node: e.from_node.clone(),
                    from_side: e.from_side.map(|s| s.as_str().to_string()),
                    to_node: e.to_node.clone(),
                    to_side: e.to_side.map(|s| s.as_str().to_string()),
                    label: e.label.clone(),
                })
                .collect(),
        };
        serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())
    }

    pub fn next_id(&self, prefix: &str) -> String {
        let mut idx = self.nodes.len() + self.edges.len() + 1;
        loop {
            let candidate = format!("{prefix}{idx}");
            let used = self.nodes.iter().any(|n| n.id == candidate)
                || self.edges.iter().any(|e| e.id == candidate);
            if !used {
                return candidate;
            }
            idx += 1;
        }
    }

    pub fn add_node(&mut self, node: CanvasNode) {
        self.nodes.push(node);
    }

    pub fn add_edge(&mut self, edge: CanvasEdge) {
        self.edges.push(edge);
    }

    pub fn add_text_node(&mut self, x: f64, y: f64, text: String) -> String {
        let id = self.next_id("n");
        self.nodes.push(CanvasNode {
            id: id.clone(),
            bounds: Rect {
                x,
                y,
                width: default_width(),
                height: default_height(),
            },
            color: None,
            kind: CanvasNodeKind::Text { text },
        });
        id
    }

    pub fn add_file_node(&mut self, x: f64, y: f64, file: String) -> String {
        let id = self.next_id("n");
        self.nodes.push(CanvasNode {
            id: id.clone(),
            bounds: Rect {
                x,
                y,
                width: 260.0,
                height: 140.0,
            },
            color: None,
            kind: CanvasNodeKind::File {
                file,
                subpath: None,
            },
        });
        id
    }

    pub fn add_link_node(&mut self, x: f64, y: f64, url: String) -> String {
        let id = self.next_id("n");
        self.nodes.push(CanvasNode {
            id: id.clone(),
            bounds: Rect {
                x,
                y,
                width: 260.0,
                height: 100.0,
            },
            color: None,
            kind: CanvasNodeKind::Link { url },
        });
        id
    }

    pub fn add_group_node(&mut self, x: f64, y: f64, label: String) -> String {
        let id = self.next_id("g");
        self.nodes.push(CanvasNode {
            id: id.clone(),
            bounds: Rect {
                x,
                y,
                width: 420.0,
                height: 280.0,
            },
            color: None,
            kind: CanvasNodeKind::Group { label: Some(label) },
        });
        id
    }

    pub fn node(&self, id: &str) -> Option<&CanvasNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut CanvasNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn move_node(&mut self, id: &str, dx: f64, dy: f64) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        node.bounds.x += dx;
        node.bounds.y += dy;
        true
    }

    pub fn resize_node(&mut self, id: &str, width: f64, height: f64) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        node.bounds.width = width.max(120.0);
        node.bounds.height = height.max(60.0);
        true
    }

    pub fn set_node_color(&mut self, id: &str, color: Option<String>) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        node.color = color;
        true
    }

    pub fn remove_node(&mut self, id: &str) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        if self.nodes.len() == before {
            return false;
        }
        self.edges
            .retain(|e| e.from_node != id && e.to_node != id);
        true
    }

    pub fn connect_nodes(
        &mut self,
        from_node: &str,
        from_side: Option<EdgeSide>,
        to_node: &str,
        to_side: Option<EdgeSide>,
        label: Option<String>,
    ) -> Option<String> {
        if from_node == to_node || self.node(from_node).is_none() || self.node(to_node).is_none() {
            return None;
        }
        let id = self.next_id("e");
        self.edges.push(CanvasEdge {
            id: id.clone(),
            from_node: from_node.to_string(),
            from_side,
            to_node: to_node.to_string(),
            to_side,
            label,
        });
        Some(id)
    }

    pub fn remove_edge(&mut self, id: &str) -> bool {
        let before = self.edges.len();
        self.edges.retain(|e| e.id != id);
        self.edges.len() != before
    }

    pub fn dangling_edges(&self) -> Vec<&CanvasEdge> {
        self.edges
            .iter()
            .filter(|e| self.node(&e.from_node).is_none() || self.node(&e.to_node).is_none())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_dangling_edges() {
        let mut doc = CanvasDocument::default();
        doc.add_node(CanvasNode {
            id: "n1".into(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 240.0,
                height: 120.0,
            },
            color: None,
            kind: CanvasNodeKind::Text {
                text: "Idea".into(),
            },
        });
        doc.add_edge(CanvasEdge {
            id: "e1".into(),
            from_node: "n1".into(),
            from_side: Some(EdgeSide::Right),
            to_node: "n_missing".into(),
            to_side: Some(EdgeSide::Left),
            label: None,
        });
        assert_eq!(doc.dangling_edges().len(), 1);
    }

    #[test]
    fn parses_json_canvas_spec() {
        let raw = r#"{
            "nodes": [
                {"id":"a","type":"text","x":10,"y":20,"width":200,"height":100,"text":"Hello"},
                {"id":"b","type":"file","x":300,"y":20,"width":220,"height":140,"file":"Start.md"}
            ],
            "edges": [
                {"id":"e1","fromNode":"a","fromSide":"right","toNode":"b","toSide":"left","label":"links"}
            ]
        }"#;
        let doc = CanvasDocument::from_json_str(raw).expect("parse canvas");
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.edges.len(), 1);
        assert_eq!(doc.dangling_edges().len(), 0);
        assert_eq!(doc.edges[0].label.as_deref(), Some("links"));
    }

    #[test]
    fn mutates_and_round_trips_json_canvas() {
        let mut doc = CanvasDocument::default();
        let a = doc.add_text_node(10.0, 20.0, "Idea".into());
        let b = doc.add_file_node(320.0, 20.0, "Notes/Plan.md".into());
        doc.move_node(&a, 15.0, -5.0);
        doc.resize_node(&b, 80.0, 20.0);
        doc.set_node_color(&a, Some("6".into()));
        let edge = doc
            .connect_nodes(&a, Some(EdgeSide::Right), &b, Some(EdgeSide::Left), Some("next".into()))
            .expect("edge created");
        assert_eq!(doc.node(&b).unwrap().bounds.width, 120.0);
        assert_eq!(doc.node(&b).unwrap().bounds.height, 60.0);

        let serialized = doc.to_json_string().expect("serialize");
        let reparsed = CanvasDocument::from_json_str(&serialized).expect("reparse");
        assert_eq!(reparsed.nodes.len(), 2);
        assert_eq!(reparsed.edges.len(), 1);
        assert_eq!(reparsed.node(&a).unwrap().color.as_deref(), Some("6"));
        assert_eq!(reparsed.edges[0].id, edge);

        assert!(doc.remove_node(&a));
        assert!(doc.edges.is_empty());
    }
}
