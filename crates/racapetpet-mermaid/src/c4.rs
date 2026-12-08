//! Mermaid C4 diagram (`C4Context`, `C4Container`, `C4Component`, `C4Dynamic`,
//! `C4Deployment`) → IR, with draw.io's C4 shapes.

use std::collections::HashMap;

use racapetpet_ir::{
    Arrow, C4Kind, Detail, Diagram, DiagramKind, Edge, Node, Rect, Semantics, Shape, Style, kinds,
};
use serde::Deserialize;

use crate::props::{self, Rest};
use crate::snapshot::Snapshot;
use crate::{Conversion, Error, css, label};

#[derive(Debug, Deserialize)]
struct Layout {
    #[serde(default)]
    shapes: Vec<LayoutShape>,
    #[serde(default)]
    boundaries: Vec<LayoutBoundary>,
    #[serde(default)]
    rels: Vec<LayoutRel>,
}

/// Semantic side: everything the source said about each element, including style updates
/// (`UpdateElementStyle`, `UpdateRelStyle`).
#[derive(Debug, Default, Deserialize)]
struct Semantic {
    #[serde(default)]
    shapes: Vec<Rest>,
    #[serde(default)]
    boundaries: Vec<Rest>,
    #[serde(default)]
    rels: Vec<Rest>,
    #[serde(flatten)]
    rest: Rest,
}

/// Fields lowered explicitly.
const LOWERED: [&str; 10] = [
    "alias",
    "label",
    "descr",
    "techn",
    "typeC4Shape",
    "parentBoundary",
    "from",
    "to",
    "wrap",
    "type",
];

/// merman wraps C4 texts as `{"text": …}`; unwrap them, drop what is lowered explicitly.
fn c4_properties(semantics: Semantics, fields: Option<&Rest>) -> Semantics {
    let Some(fields) = fields else {
        return semantics;
    };
    let unwrapped: Rest = fields
        .iter()
        .filter(|(k, _)| !LOWERED.contains(&k.as_str()))
        .map(|(k, v)| {
            (
                k.clone(),
                v.get("text").cloned().unwrap_or_else(|| v.clone()),
            )
        })
        .collect();
    props::extend(semantics, &unwrapped, &[])
}

/// Colors set with `UpdateElementStyle` / `UpdateRelStyle`.
fn c4_style(fields: Option<&Rest>, keys: [&str; 3]) -> Style {
    let color = |key: &str| {
        fields
            .and_then(|f| f.get(key))
            .and_then(serde_json::Value::as_str)
            .and_then(css::parse_color)
    };
    Style {
        fill: color(keys[0]),
        stroke: color(keys[1]),
        font_color: color(keys[2]),
        ..Style::default()
    }
}

#[derive(Debug, Deserialize)]
struct Text {
    #[serde(default)]
    text: String,
}

fn text(value: Option<&Text>) -> Option<String> {
    value
        .map(|t| label::plain(&t.text, false))
        .filter(|t| !t.is_empty())
}

/// Top-left corner.
#[derive(Debug, Deserialize)]
struct LayoutShape {
    alias: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    type_c4_shape: String,
    #[serde(default)]
    label: Option<Text>,
    #[serde(default)]
    descr: Option<Text>,
    #[serde(default)]
    techn: Option<Text>,
    #[serde(default)]
    parent_boundary: Option<String>,
}

/// Top-left corner.
#[derive(Debug, Deserialize)]
struct LayoutBoundary {
    alias: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(default)]
    label: Option<Text>,
    #[serde(default)]
    ty: Option<Text>,
    #[serde(default)]
    descr: Option<Text>,
    #[serde(default)]
    parent_boundary: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LayoutRel {
    from: String,
    to: String,
    #[serde(default)]
    rel_type: String,
    #[serde(default)]
    label: Option<Text>,
    #[serde(default)]
    techn: Option<Text>,
}

/// The implicit outermost boundary is not drawn.
const GLOBAL: &str = "global";

fn element(kind: &str) -> Option<(C4Kind, bool, &'static str)> {
    let (external, base) = match kind.strip_prefix("external_") {
        Some(base) => (true, base),
        None => (false, kind),
    };
    let (kind, type_label) = match base {
        "person" => (C4Kind::Person, "Person"),
        "system" => (C4Kind::System, "Software System"),
        "system_db" => (C4Kind::SystemDb, "Software System"),
        "system_queue" => (C4Kind::SystemQueue, "Software System"),
        "container" => (C4Kind::Container, "Container"),
        "container_db" => (C4Kind::ContainerDb, "Container"),
        "container_queue" => (C4Kind::ContainerQueue, "Container"),
        "component" => (C4Kind::Component, "Component"),
        "component_db" => (C4Kind::ComponentDb, "Component"),
        "component_queue" => (C4Kind::ComponentQueue, "Component"),
        _ => return None,
    };
    Some((kind, external, type_label))
}

fn type_label_of(boundary: &LayoutBoundary) -> String {
    text(boundary.ty.as_ref()).map_or_else(
        || "boundary".to_owned(),
        |t| t.trim_matches(['[', ']']).to_ascii_lowercase(),
    )
}

fn parent(boundary: Option<&str>) -> Option<racapetpet_ir::NodeId> {
    boundary
        .filter(|b| !b.is_empty() && *b != GLOBAL)
        .map(Into::into)
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear pass over the snapshot reads best in one place"
)]
pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let layout: Layout = snapshot.layout("C4Diagram")?;
    let semantic: Semantic = snapshot.semantic().unwrap_or_default();
    let by_alias = |list: &'_ [Rest], alias: &str| -> Option<Rest> {
        list.iter()
            .find(|f| f.get("alias").and_then(serde_json::Value::as_str) == Some(alias))
            .cloned()
    };
    let mut warnings = Vec::new();
    let mut diagram = Diagram::new(DiagramKind::C4);
    diagram.properties = props::extend(
        Semantics::new(kinds::GROUP),
        &semantic.rest,
        &["type", "config", "wrap"],
    )
    .properties;

    for boundary in layout.boundaries.iter().filter(|b| b.alias != GLOBAL) {
        let type_label = text(boundary.ty.as_ref()).map_or_else(
            || "Boundary".to_owned(),
            |t| t.trim_matches(['[', ']']).to_owned(),
        );
        let mut node = Node::new(
            boundary.alias.as_str(),
            Shape::C4Boundary,
            text(boundary.label.as_ref()).unwrap_or_else(|| boundary.alias.clone()),
            Rect::new(boundary.x, boundary.y, boundary.width, boundary.height),
        )
        .with_detail(Detail::C4 {
            type_label,
            technology: None,
            description: text(boundary.descr.as_ref()),
        });
        node.parent = parent(boundary.parent_boundary.as_deref());
        let fields = by_alias(&semantic.boundaries, &boundary.alias);
        let semantics = Semantics::new(kinds::C4_BOUNDARY)
            .with("type", type_label_of(boundary))
            .with_opt("description", text(boundary.descr.as_ref()));
        node.semantics = c4_properties(semantics, fields.as_ref());
        let style = c4_style(fields.as_ref(), ["bgColor", "borderColor", "fontColor"]);
        node.style = style;
        diagram.nodes.push(node);
    }

    for shape in &layout.shapes {
        let (kind, external, type_label) = element(&shape.type_c4_shape).unwrap_or_else(|| {
            warnings.push(format!(
                "element `{}`: C4 type `{}` drawn as a system",
                shape.alias, shape.type_c4_shape
            ));
            (C4Kind::System, false, "Software System")
        });
        let type_label = if external {
            format!("External {type_label}")
        } else {
            type_label.to_owned()
        };
        let mut node = Node::new(
            shape.alias.as_str(),
            Shape::C4 { kind, external },
            text(shape.label.as_ref()).unwrap_or_else(|| shape.alias.clone()),
            Rect::new(shape.x, shape.y, shape.width, shape.height),
        )
        .with_detail(Detail::C4 {
            type_label,
            technology: text(shape.techn.as_ref()),
            description: text(shape.descr.as_ref()),
        });
        node.parent = parent(shape.parent_boundary.as_deref());
        let fields = by_alias(&semantic.shapes, &shape.alias);
        let base = shape.type_c4_shape.trim_start_matches("external_");
        let (element_kind, variant) = match base.split_once('_') {
            Some((element, variant)) => (element, Some(variant)),
            None => (base, None),
        };
        let semantics = Semantics::new(format!("{}{element_kind}", kinds::C4_PREFIX))
            .with("external", external)
            .with_opt("variant", variant)
            .with_opt("technology", text(shape.techn.as_ref()))
            .with_opt("description", text(shape.descr.as_ref()));
        node.semantics = c4_properties(semantics, fields.as_ref());
        node.style = c4_style(fields.as_ref(), ["bgColor", "borderColor", "fontColor"]);
        diagram.nodes.push(node);
    }

    let mut counts: HashMap<(&str, &str), usize> = HashMap::new();
    for (position, rel) in layout.rels.iter().enumerate() {
        let index = counts.entry((&rel.from, &rel.to)).or_default();
        let id = format!("rel-{}-{}-{index}", rel.from, rel.to);
        *index += 1;
        let (tail, head) = match rel.rel_type.to_ascii_lowercase().as_str() {
            "birel" => (Arrow::Block, Arrow::Block),
            "rel_back" => (Arrow::Block, Arrow::None),
            _ => (Arrow::None, Arrow::Block),
        };
        let mut edge = Edge::new(id, rel.from.as_str(), rel.to.as_str()).with_arrows(tail, head);
        let mut text_lines: Vec<String> = text(rel.label.as_ref()).into_iter().collect();
        if let Some(technology) = text(rel.techn.as_ref()) {
            text_lines.push(format!("[{technology}]"));
        }
        edge.label = (!text_lines.is_empty()).then(|| text_lines.join("\n"));
        // Semantic and layout relations are listed in the same order.
        let fields = semantic.rels.get(position);
        let semantics = Semantics::new(kinds::C4_REL)
            .with("direction", rel.rel_type.to_ascii_lowercase())
            .with_opt("label", text(rel.label.as_ref()))
            .with_opt("technology", text(rel.techn.as_ref()));
        edge.semantics = c4_properties(semantics, fields);
        let mut style = c4_style(fields, ["", "lineColor", "textColor"]);
        style.fill = None;
        edge.style = style;
        diagram.edges.push(edge);
    }

    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_kinds() {
        assert_eq!(element("person"), Some((C4Kind::Person, false, "Person")));
        assert_eq!(
            element("external_system_db"),
            Some((C4Kind::SystemDb, true, "Software System"))
        );
        assert_eq!(
            element("container_queue").map(|e| e.0),
            Some(C4Kind::ContainerQueue)
        );
        assert_eq!(element("unknown"), None);
    }
}
