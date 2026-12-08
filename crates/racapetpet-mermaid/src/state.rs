//! Mermaid state diagram (`stateDiagram` / `stateDiagram-v2`) → IR.

use std::collections::{HashMap, HashSet};

use racapetpet_ir::{
    Arrow, CustomShape, Diagram, DiagramKind, Edge, LineStyle, Node, NodeId, Semantics, Shape,
    Style, kinds,
};
use serde::Deserialize;

use crate::props::{self, Rest};
use crate::render::{self, Rendering};
use crate::snapshot::{GraphLayout, LayoutNode, Snapshot};
use crate::{Conversion, Error, css, label};

#[derive(Debug, Deserialize)]
struct Semantic {
    #[serde(default)]
    nodes: Vec<SemNode>,
    #[serde(default)]
    edges: Vec<SemEdge>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SemNode {
    id: String,
    shape: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    description: Option<Vec<String>>,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    css_styles: Vec<String>,
    #[serde(default)]
    css_compiled_styles: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
struct SemEdge {
    id: String,
    start: String,
    end: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(flatten)]
    rest: Rest,
}

/// State shape → IR kind.
fn kind_of(shape: &str) -> &'static str {
    match shape {
        "stateStart" => kinds::STATE_START,
        "stateEnd" => kinds::STATE_END,
        "choice" => kinds::STATE_CHOICE,
        "fork" => kinds::STATE_FORK,
        "join" => kinds::STATE_JOIN,
        "note" => kinds::NOTE,
        "roundedWithTitle" => kinds::STATE_COMPOSITE,
        "divider" => kinds::STATE_REGION,
        _ => kinds::STATE,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear pass over the snapshot reads best in one place"
)]
pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let semantic: Semantic = snapshot.semantic()?;
    let layout: GraphLayout = snapshot.layout("StateDiagramV2")?;
    let geometry: HashMap<&str, &LayoutNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut warnings = Vec::new();
    let mut diagram = Diagram::new(DiagramKind::State);
    diagram.properties =
        props::extend(Semantics::new(kinds::GROUP), &semantic.rest, &["type"]).properties;
    let rendering = Rendering::of(snapshot, render::node_key("state-")).unwrap_or_else(|e| {
        warnings.push(format!("appearance: SVG unavailable ({e})"));
        Rendering::empty()
    });

    // A note and its state are wrapped in a `noteGroup` cluster: not drawn, its children are
    // lifted to its parent.
    let note_groups: HashMap<&str, Option<&str>> = semantic
        .nodes
        .iter()
        .filter(|n| n.shape == "noteGroup")
        .map(|n| (n.id.as_str(), n.parent_id.as_deref()))
        .collect();
    let parent_of = |node: &SemNode| -> Option<NodeId> {
        let mut parent = node.parent_id.as_deref();
        while let Some(group) = parent.and_then(|p| note_groups.get(p)) {
            parent = *group;
        }
        parent.map(Into::into)
    };

    for sem in semantic.nodes.iter().filter(|n| n.shape != "noteGroup") {
        let Some(layout_node) = geometry.get(sem.id.as_str()) else {
            warnings.push(format!(
                "state `{}` is not laid out and was dropped",
                sem.id
            ));
            continue;
        };
        let text = || {
            let mut text = label::plain(sem.label.as_deref().unwrap_or(&sem.id), false);
            for line in sem.description.iter().flatten() {
                text.push('\n');
                text.push_str(&label::plain(line, false));
            }
            text
        };
        let (shape, text) = match sem.shape.as_str() {
            "stateStart" => (Shape::FilledCircle, String::new()),
            "stateEnd" => (Shape::FinalState, String::new()),
            "choice" => (Shape::Diamond, String::new()),
            "fork" | "join" => (Shape::ForkBar, String::new()),
            "note" => (Shape::Note, text()),
            "roundedWithTitle" => (Shape::Container, text()),
            // Concurrent region of a composite state.
            "divider" => (Shape::Container, String::new()),
            "rect" | "rectWithTitle" => (Shape::RoundedRectangle, text()),
            other => {
                // Drawn from merman's SVG, as in flowcharts.
                let mut custom = CustomShape::named(other);
                let bounds = layout_node.bounds();
                custom.outline = rendering
                    .drawing(&sem.id)
                    .map(|d| d.centered(bounds.width, bounds.height));
                if custom.outline.is_none() {
                    warnings.push(format!(
                        "state `{}`: shape `{other}` has no drawing, drawn as a rectangle",
                        sem.id
                    ));
                }
                (Shape::Custom(custom), text())
            }
        };
        let mut node = Node::new(sem.id.as_str(), shape, text, layout_node.bounds());
        node.parent = parent_of(sem);
        let mut style = Style::default();
        let declarations = sem.css_compiled_styles.iter().chain(&sem.css_styles);
        for ignored in css::apply(&mut style, declarations.map(String::as_str)) {
            warnings.push(format!("state `{}`: style `{ignored}` ignored", sem.id));
        }
        if sem.shape == "divider" {
            style.dashed = true;
        }
        node.style = style;
        let semantics = Semantics::new(kind_of(&sem.shape))
            .with("shape", sem.shape.as_str())
            .with_opt("description", sem.description.clone());
        node.semantics = props::extend(semantics, &sem.rest, &[]);
        if let Some(element) = rendering.node(&sem.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    let routes: HashMap<&str, _> = layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let semantic_ids: HashSet<&str> = semantic.edges.iter().map(|e| e.id.as_str()).collect();
    for sem in &semantic.edges {
        let mut edge = Edge::new(sem.id.as_str(), sem.start.as_str(), sem.end.as_str())
            .with_arrows(Arrow::None, Arrow::Open)
            .curved(true);
        edge.label = sem
            .label
            .as_deref()
            .filter(|l| !l.trim().is_empty())
            .map(|l| label::plain(l, false));
        if let Some(route) = routes.get(sem.id.as_str()) {
            route.place(&mut edge);
        }
        render::apply_edge(&mut edge, rendering.node(&sem.id), rendering.label(&sem.id));
        edge.semantics = props::extend(Semantics::new(kinds::STATE_TRANSITION), &sem.rest, &[]);
        diagram.edges.push(edge);
    }
    // Note links exist only in the layout.
    for route in layout
        .edges
        .iter()
        .filter(|e| !semantic_ids.contains(e.id.as_str()))
    {
        let (Some(from), Some(to)) = (&route.from, &route.to) else {
            continue;
        };
        let drawn = |id: &str| diagram.nodes.iter().any(|n| n.id.as_str() == id);
        if drawn(from) && drawn(to) {
            let mut edge = Edge::new(route.id.as_str(), from.as_str(), to.as_str())
                .with_arrows(Arrow::None, Arrow::None)
                .with_line(LineStyle::Dashed)
                .with_semantics(Semantics::new(kinds::NOTE_LINK));
            route.place(&mut edge);
            render::apply_edge(&mut edge, rendering.get(&route.id), None);
            diagram.edges.push(edge);
        }
    }

    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
}
