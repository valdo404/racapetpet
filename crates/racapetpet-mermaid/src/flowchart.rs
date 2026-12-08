//! Mermaid flowchart (`flowchart` / `graph`) → IR.

use std::collections::{BTreeMap, HashMap, HashSet};

use racapetpet_ir::{
    Arrow, CustomShape, Diagram, DiagramKind, Edge, LineStyle, Node, NodeId, Rect, Semantics,
    Shape, Style, kinds,
};
use serde::Deserialize;

use crate::props::{self, Rest};
use crate::render::{self, Rendering};
use crate::snapshot::{GraphLayout as Layout, LayoutEdge, LayoutNode, Snapshot};
use crate::{Conversion, Error, css, label};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Semantic {
    #[serde(default)]
    nodes: Vec<SemNode>,
    #[serde(default)]
    edges: Vec<SemEdge>,
    #[serde(default)]
    subgraphs: Vec<SemSubgraph>,
    #[serde(default)]
    class_defs: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    edge_defaults: EdgeDefaults,
    #[serde(default)]
    tooltips: BTreeMap<String, String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SemNode {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    label_type: Option<String>,
    #[serde(default)]
    shape: Option<String>,
    #[serde(default)]
    layout_shape: Option<String>,
    #[serde(default)]
    classes: Vec<String>,
    #[serde(default)]
    styles: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SemEdge {
    id: String,
    from: String,
    to: String,
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    stroke: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    label_type: Option<String>,
    #[serde(default)]
    interpolate: Option<String>,
    #[serde(default)]
    classes: Vec<String>,
    #[serde(default)]
    style: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SemSubgraph {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    label_type: Option<String>,
    #[serde(default)]
    nodes: Vec<String>,
    #[serde(default)]
    classes: Vec<String>,
    #[serde(default)]
    styles: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Default, Deserialize)]
struct EdgeDefaults {
    #[serde(default)]
    interpolate: Option<String>,
    #[serde(default)]
    style: Vec<String>,
}

pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let semantic: Semantic = snapshot.semantic()?;
    let layout: Layout = snapshot.layout("FlowchartV2")?;
    let mut lowering = Lowering::new(&semantic, &layout);
    // Appearance (and shapes without a native counterpart) come from merman's own SVG.
    match Rendering::of(snapshot, render::data_id) {
        Ok(rendering) => lowering.rendering = rendering,
        Err(e) => lowering
            .warnings
            .push(format!("appearance: SVG unavailable ({e})")),
    }
    lowering.diagram.properties = props::extend(
        Semantics::new(kinds::GROUP),
        &semantic.rest,
        &["type", "vertexCalls"],
    )
    .properties;
    for subgraph in &semantic.subgraphs {
        lowering.subgraph(subgraph)?;
    }
    // Subgraphs that take part in links are also listed as vertices.
    for node in &semantic.nodes {
        if !lowering.subgraph_ids.contains(node.id.as_str()) {
            lowering.node(node)?;
        }
    }
    if let Some(cluster) = layout
        .nodes
        .iter()
        .find(|n| n.is_cluster && !lowering.subgraph_ids.contains(n.id.as_str()))
    {
        lowering
            .warnings
            .push(format!("layout cluster `{}` has no subgraph", cluster.id));
    }
    for edge in &semantic.edges {
        lowering.edge(edge);
    }
    let Lowering {
        diagram, warnings, ..
    } = lowering;
    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
}

struct Lowering<'a> {
    semantic: &'a Semantic,
    geometry: HashMap<&'a str, &'a LayoutNode>,
    routes: HashMap<&'a str, &'a LayoutEdge>,
    /// Innermost subgraph of each member.
    parents: HashMap<&'a str, &'a str>,
    subgraph_ids: HashSet<&'a str>,
    layout: &'a Layout,
    rendering: Rendering,
    diagram: Diagram,
    warnings: Vec<String>,
}

impl<'a> Lowering<'a> {
    fn new(semantic: &'a Semantic, layout: &'a Layout) -> Self {
        // Subgraphs are listed innermost first, so the first one claiming a member is its parent.
        let mut parents = HashMap::new();
        for subgraph in &semantic.subgraphs {
            for member in &subgraph.nodes {
                parents
                    .entry(member.as_str())
                    .or_insert(subgraph.id.as_str());
            }
        }
        Self {
            semantic,
            geometry: layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect(),
            routes: layout.edges.iter().map(|e| (e.id.as_str(), e)).collect(),
            parents,
            subgraph_ids: semantic.subgraphs.iter().map(|s| s.id.as_str()).collect(),
            layout,
            rendering: Rendering::empty(),
            diagram: Diagram::new(DiagramKind::Flowchart),
            warnings: Vec::new(),
        }
    }

    fn bounds(&self, id: &str) -> Result<Rect, Error> {
        let n = self
            .geometry
            .get(id)
            .ok_or_else(|| Error::Snapshot(format!("no layout for `{id}`")))?;
        Ok(Rect::from_center(n.x, n.y, n.width, n.height))
    }

    /// A collapsed subgraph is laid out as a plain node, and its members are not laid out.
    fn is_container(&self, id: &str) -> bool {
        self.subgraph_ids.contains(id) && self.geometry.get(id).is_some_and(|n| n.is_cluster)
    }

    fn parent_of(&self, id: &str) -> Option<NodeId> {
        self.parents
            .get(id)
            .filter(|p| self.is_container(p))
            .map(|p| (*p).into())
    }

    /// `classDef default`, then the classes in order, then inline declarations.
    fn style(&mut self, classes: &[String], inline: &[String], what: &str) -> Style {
        let defs = &self.semantic.class_defs;
        let declarations = defs
            .get("default")
            .into_iter()
            .chain(classes.iter().filter_map(|c| defs.get(c)))
            .flatten()
            .chain(inline)
            .map(String::as_str);
        let mut style = Style::default();
        for ignored in css::apply(&mut style, declarations) {
            self.warnings
                .push(format!("{what}: style `{ignored}` ignored"));
        }
        style
    }

    fn subgraph(&mut self, subgraph: &SemSubgraph) -> Result<(), Error> {
        let id = subgraph.id.as_str();
        if !self.geometry.contains_key(id) {
            self.warnings
                .push(format!("subgraph `{id}` is not laid out and was dropped"));
            return Ok(());
        }
        let shape = if self.is_container(id) {
            Shape::Container
        } else {
            self.warnings.push(format!(
                "subgraph `{id}` is collapsed: drawn as a single node"
            ));
            Shape::Rectangle
        };
        let title = subgraph.title.as_deref().unwrap_or(id);
        let mut node = Node::new(
            id,
            shape,
            label::plain(title, is_markdown(subgraph.label_type.as_deref())),
            self.bounds(id)?,
        );
        node.parent = self.parent_of(id);
        node.style = self.style(
            &subgraph.classes,
            &subgraph.styles,
            &format!("subgraph `{id}`"),
        );
        let semantics = Semantics::new(kinds::FLOW_GROUP)
            .with("classes", subgraph.classes.clone())
            .with("collapsed", !self.is_container(id));
        node.semantics = props::extend(semantics, &subgraph.rest, &[]);
        if let Some(element) = self.rendering.get(id) {
            render::apply_node(&mut node, element);
        }
        self.diagram.nodes.push(node);
        Ok(())
    }

    fn node(&mut self, sem: &SemNode) -> Result<(), Error> {
        let id = sem.id.as_str();
        if !self.geometry.contains_key(id) {
            self.warnings.push(format!(
                "node `{id}` is not laid out (collapsed subgraph?) and was dropped"
            ));
            return Ok(());
        }
        let shape_name = sem.shape_name();
        let bounds = self.bounds(id)?;
        let shape =
            shape_for(shape_name).unwrap_or_else(|| self.custom_shape(id, shape_name, bounds));
        let text = sem.label.as_deref().unwrap_or(id);
        let mut node = Node::new(
            id,
            shape,
            label::plain(text, is_markdown(sem.label_type.as_deref())),
            bounds,
        );
        node.parent = self.parent_of(id);
        node.style = self.style(&sem.classes, &sem.styles, &format!("node `{id}`"));
        let semantics = Semantics::new(kinds::FLOW_NODE)
            .with("shape", shape_name)
            .with("classes", sem.classes.clone())
            .with_opt("tooltip", self.semantic.tooltips.get(id).cloned());
        node.semantics = props::extend(semantics, &sem.rest, &[]);
        if let Some(geometry) = self.layout.geometry(id) {
            if matches!(node.shape, Shape::Rectangle | Shape::RoundedRectangle) {
                node.style.corner_radius = geometry.corner_radius();
            }
            node.label_bounds = geometry.label_area(bounds.center());
        }
        if let Some(element) = self.rendering.get(id) {
            render::apply_node(&mut node, element);
        }
        self.diagram.nodes.push(node);
        Ok(())
    }

    /// A shape the IR does not name: merman's drawing of it, else a rectangle.
    fn custom_shape(&mut self, id: &str, name: &str, bounds: Rect) -> Shape {
        let mut custom = CustomShape::named(name);
        match self.rendering.drawing(id) {
            Some(drawing) => custom.outline = Some(drawing.centered(bounds.width, bounds.height)),
            None => self.warnings.push(format!(
                "node `{id}`: shape `{name}` has no drawing, drawn as a rectangle"
            )),
        }
        Shape::Custom(custom)
    }

    fn edge(&mut self, sem: &SemEdge) {
        let id = sem.id.as_str();
        let drawn = |node: &str| self.diagram.nodes.iter().any(|n| n.id.as_str() == node);
        if !drawn(&sem.from) || !drawn(&sem.to) {
            self.warnings.push(format!(
                "edge `{id}` links a node that is not drawn and was dropped"
            ));
            return;
        }
        let stroke = sem.stroke.as_deref().unwrap_or("normal");
        let (tail, head) = arrows(sem.kind.as_deref().unwrap_or("arrow_point"));
        let mut edge = Edge::new(id, sem.from.as_str(), sem.to.as_str()).with_arrows(tail, head);
        if let Some(text) = sem.label.as_deref().filter(|t| !t.trim().is_empty()) {
            edge.label = Some(label::plain(text, is_markdown(sem.label_type.as_deref())));
        }
        let defaults = &self.semantic.edge_defaults;
        let inline: Vec<String> = defaults.style.iter().chain(&sem.style).cloned().collect();
        edge.style = self.style(&sem.classes, &inline, &format!("edge `{id}`"));
        edge.style.fill = None;
        match stroke {
            "thick" => edge.style.stroke_width = Some(edge.style.stroke_width.unwrap_or(3.0)),
            "dotted" => edge.line = LineStyle::Dashed,
            // Kept (it constrains the layout and carries meaning), but not drawn.
            "invisible" => {
                edge.style
                    .extra
                    .entry("drawio".to_owned())
                    .or_default()
                    .insert("strokeColor".to_owned(), "none".to_owned());
            }
            _ => {}
        }
        let semantics = Semantics::new(kinds::FLOW_LINK)
            .with("type", sem.kind.as_deref().unwrap_or("arrow_point"))
            .with("stroke", stroke)
            .with("classes", sem.classes.clone())
            .with_opt("interpolate", sem.interpolate.clone());
        edge.semantics = props::extend(semantics, &sem.rest, &[]);
        let interpolate = sem
            .interpolate
            .as_deref()
            .or(defaults.interpolate.as_deref())
            .unwrap_or("basis");
        edge.curved = !matches!(interpolate, "linear" | "step" | "stepBefore" | "stepAfter");
        match self.routes.get(id) {
            Some(route) => route.place(&mut edge),
            None => self.warnings.push(format!("edge `{id}` has no route")),
        }
        render::apply_edge(&mut edge, self.rendering.get(id), self.rendering.label(id));
        self.diagram.edges.push(edge);
    }
}

impl SemNode {
    /// `@{ shape }` name, else the shape implied by the classic syntax.
    fn shape_name(&self) -> &str {
        self.shape
            .as_deref()
            .or(self.layout_shape.as_deref())
            .unwrap_or("rect")
    }
}

fn is_markdown(label_type: Option<&str>) -> bool {
    label_type == Some("markdown")
}

/// Mermaid edge `type` → (tail, head) markers.
fn arrows(kind: &str) -> (Arrow, Arrow) {
    let marker = |name: &str| match name {
        "point" => Arrow::Block,
        "circle" => Arrow::Circle,
        "cross" => Arrow::Cross,
        _ => Arrow::None,
    };
    if let Some(name) = kind.strip_prefix("double_arrow_") {
        (marker(name), marker(name))
    } else if let Some(name) = kind.strip_prefix("arrow_") {
        (Arrow::None, marker(name))
    } else {
        (Arrow::None, Arrow::None)
    }
}

/// Mermaid shape names (classic syntax and `@{ shape: … }` names and aliases, see
/// `specs/mermaid/packages/mermaid/src/rendering-util/rendering-elements/shapes.ts`).
fn shape_for(name: &str) -> Option<Shape> {
    let name = name.to_ascii_lowercase().replace('_', "-");
    let shape = match name.as_str() {
        "square" | "squarerect" | "rect" | "proc" | "process" | "rectangle" => Shape::Rectangle,
        "round" | "rounded" | "event" => Shape::RoundedRectangle,
        "stadium" | "terminal" | "pill" => Shape::Stadium,
        "subroutine" | "fr-rect" | "subprocess" | "subproc" | "framed-rectangle" => {
            Shape::Subroutine
        }
        "cylinder"
        | "cyl"
        | "db"
        | "database"
        | "datastore"
        | "data-store"
        | "lin-cyl"
        | "disk"
        | "lined-cylinder"
        | "h-cyl"
        | "das"
        | "horizontal-cylinder" => Shape::Cylinder,
        "circle" | "circ" | "ellipse" | "sm-circ" | "small-circle" => Shape::Ellipse,
        "doublecircle" | "double-circle" | "dbl-circ" | "fr-circ" | "stop" | "framed-circle" => {
            Shape::DoubleCircle
        }
        "diamond" | "diam" | "decision" | "question" => Shape::Diamond,
        "hexagon" | "hex" | "prepare" => Shape::Hexagon,
        "lean-right" | "lean-r" | "in-out" => Shape::Parallelogram,
        "lean-left" | "lean-l" | "out-in" => Shape::ParallelogramLeft,
        "trapezoid" | "trap-b" | "priority" | "trapezoid-bottom" => Shape::Trapezoid,
        "inv-trapezoid" | "trap-t" | "manual" | "trapezoid-top" => Shape::InvertedTrapezoid,
        "odd" => Shape::Asymmetric,
        "text" => Shape::Text,
        "doc" | "document" | "lin-doc" | "lined-document" | "tag-doc" | "tagged-document" => {
            Shape::Document
        }
        "docs" | "documents" | "st-doc" | "stacked-document" => Shape::MultiDocument,
        "sl-rect" | "manual-input" | "sloped-rectangle" => Shape::ManualInput,
        "delay" | "half-rounded-rectangle" => Shape::Delay,
        "win-pane" | "internal-storage" | "window-pane" => Shape::InternalStorage,
        "tri" | "extract" | "triangle" => Shape::Triangle,
        "flip-tri" | "manual-file" | "flipped-triangle" => Shape::FlippedTriangle,
        "notch-rect" | "card" | "notched-rectangle" => Shape::Card,
        "flag" | "paper-tape" => Shape::Tape,
        "hourglass" | "collate" => Shape::Collate,
        "fork" | "join" => Shape::ForkBar,
        "f-circ" | "junction" | "filled-circle" | "start" => Shape::FilledCircle,
        "cross-circ" | "summary" | "crossed-circle" => Shape::CrossedCircle,
        "cloud" => Shape::Cloud,
        _ => return None,
    };
    Some(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_types() {
        assert_eq!(arrows("arrow_point"), (Arrow::None, Arrow::Block));
        assert_eq!(arrows("arrow_open"), (Arrow::None, Arrow::None));
        assert_eq!(
            arrows("double_arrow_circle"),
            (Arrow::Circle, Arrow::Circle)
        );
        assert_eq!(arrows("arrow_cross"), (Arrow::None, Arrow::Cross));
    }

    #[test]
    fn shape_names_and_aliases() {
        assert_eq!(shape_for("lean_right"), Some(Shape::Parallelogram));
        assert_eq!(shape_for("squareRect"), Some(Shape::Rectangle));
        assert_eq!(shape_for("inv_trapezoid"), Some(Shape::InvertedTrapezoid));
        assert_eq!(shape_for("manual-input"), Some(Shape::ManualInput));
        assert_eq!(shape_for("bolt"), None);
    }
}
