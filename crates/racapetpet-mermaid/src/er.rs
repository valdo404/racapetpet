//! Mermaid entity-relationship diagram → IR.

use std::collections::{BTreeMap, HashMap};

use racapetpet_ir::{
    Arrow, CompartmentLayout, Detail, Diagram, DiagramKind, Edge, LineStyle, Node, Rect, Semantics,
    Shape, Style, TextLine, Value, kinds,
};
use racapetpet_svg::Element;
use serde::Deserialize;

use crate::props::{self, Rest};
use crate::render::{self, Rendering};
use crate::snapshot::{GraphLayout, LayoutNode, Snapshot};
use crate::{Conversion, Error, css, label};

#[derive(Debug, Deserialize)]
struct Semantic {
    #[serde(default)]
    entities: BTreeMap<String, Entity>,
    #[serde(default)]
    relationships: Vec<Relationship>,
    #[serde(default)]
    subgraphs: Vec<Subgraph>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
struct Subgraph {
    id: String,
    #[serde(default)]
    title: Option<String>,
    /// Entity names and subgraph ids.
    #[serde(default)]
    nodes: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entity {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    attributes: Vec<Attribute>,
    #[serde(default)]
    css_styles: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
struct Attribute {
    #[serde(rename = "type", default)]
    kind: String,
    name: String,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default)]
    comment: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Relationship {
    entity_a: String,
    entity_b: String,
    rel_spec: RelSpec,
    #[serde(default)]
    role_a: Option<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RelSpec {
    #[serde(default)]
    card_a: String,
    #[serde(default)]
    card_b: String,
    #[serde(default)]
    rel_type: String,
}

/// Mermaid cardinality (`ONLY_ONE`, `ZERO_OR_MORE`…, layout markers add `_START`/`_END`).
fn cardinality(name: &str) -> Arrow {
    let name = name.trim_end_matches("_START").trim_end_matches("_END");
    match name {
        "ONLY_ONE" => Arrow::ErOne,
        "ZERO_OR_ONE" => Arrow::ErZeroOrOne,
        "ONE_OR_MORE" => Arrow::ErOneOrMore,
        "ZERO_OR_MORE" => Arrow::ErZeroOrMore,
        "MD_PARENT" => Arrow::BlockHollow,
        _ => Arrow::None,
    }
}

/// Attribute as a property value: `type`, `name`, `keys`, `comment`.
fn attribute_value(attribute: &Attribute) -> Value {
    let mut map = BTreeMap::new();
    map.insert("type".to_owned(), Value::from(attribute.kind.as_str()));
    map.insert("name".to_owned(), Value::from(attribute.name.as_str()));
    if !attribute.keys.is_empty() {
        map.insert("keys".to_owned(), Value::from(attribute.keys.clone()));
    }
    if !attribute.comment.is_empty() {
        map.insert(
            "comment".to_owned(),
            Value::from(attribute.comment.as_str()),
        );
    }
    Value::Map(map)
}

/// `ONLY_ONE` → `only-one`.
fn cardinality_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

fn row(attribute: &Attribute) -> TextLine {
    let mut parts = vec![attribute.kind.clone(), attribute.name.clone()];
    if !attribute.keys.is_empty() {
        parts.push(attribute.keys.join(", "));
    }
    if !attribute.comment.is_empty() {
        parts.push(format!("\"{}\"", attribute.comment));
    }
    TextLine {
        text: label::plain(parts.join(" ").trim(), false),
        underline: attribute.keys.iter().any(|k| k == "PK"),
        ..TextLine::default()
    }
}

/// Attribute rows where merman drew them (its striped row rectangles), text indented as its
/// first column; `None` when the drawing does not line up.
fn row_layout(
    element: &Element,
    bounds: Rect,
    sections: &[Vec<TextLine>],
) -> Option<CompartmentLayout> {
    let [section] = sections else {
        return None;
    };
    // The SVG is offset from the layout: work from the group's origin, the box's center.
    let top = element.origin.y - bounds.height / 2.0;
    let left = element.origin.x - bounds.width / 2.0;
    let mut rows: Vec<Rect> = element
        .parts
        .iter()
        .filter(|p| p.class.starts_with("row-rect"))
        .map(|p| p.bounds)
        .collect();
    rows.sort_by(|a, b| a.y.total_cmp(&b.y));
    if rows.len() != section.len() {
        return None;
    }
    let indent = element
        .parts
        .iter()
        .filter(|p| p.is("attribute-type"))
        .map(|p| p.bounds.x - left)
        .fold(f64::INFINITY, f64::min);
    let indent = if indent.is_finite() { indent } else { 0.0 };
    Some(CompartmentLayout {
        dividers: vec![rows[0].y - top],
        rows: vec![
            rows.iter()
                .map(|r| Rect::new(indent, r.y - top, r.width, r.height))
                .collect(),
        ],
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear pass over the snapshot reads best in one place"
)]
pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let semantic: Semantic = snapshot.semantic()?;
    let layout: GraphLayout = snapshot.layout("ErDiagram")?;
    let geometry: HashMap<&str, &LayoutNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut warnings = Vec::new();
    let rendering = Rendering::of(snapshot, render::node_key("")).unwrap_or_else(|e| {
        warnings.push(format!("appearance: SVG unavailable ({e})"));
        Rendering::empty()
    });
    let mut diagram = Diagram::new(DiagramKind::EntityRelationship);
    diagram.properties = props::extend(
        Semantics::new(kinds::GROUP),
        &semantic.rest,
        &["entities", "relationships", "type", "classes"],
    )
    .properties;

    // Subgraphs are listed innermost first, so the first one claiming a member is its parent.
    let mut parents: HashMap<&str, &str> = HashMap::new();
    for subgraph in &semantic.subgraphs {
        for member in &subgraph.nodes {
            parents
                .entry(member.as_str())
                .or_insert(subgraph.id.as_str());
        }
    }
    for subgraph in &semantic.subgraphs {
        let Some(area) = geometry.get(subgraph.id.as_str()) else {
            warnings.push(format!(
                "subgraph `{}` is not laid out and was dropped",
                subgraph.id
            ));
            continue;
        };
        let mut node = Node::new(
            subgraph.id.as_str(),
            Shape::Container,
            label::plain(subgraph.title.as_deref().unwrap_or(&subgraph.id), true),
            area.bounds(),
        );
        node.parent = parents.get(subgraph.id.as_str()).map(|p| (*p).into());
        node.semantics = Semantics::new(kinds::GROUP);
        if let Some(element) = rendering.node(&subgraph.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    for (name, entity) in &semantic.entities {
        // Mermaid also registers subgraph titles as entities; those are not laid out.
        if semantic.subgraphs.iter().any(|s| &s.id == name)
            && !geometry.contains_key(entity.id.as_str())
        {
            continue;
        }
        let bounds = geometry
            .get(entity.id.as_str())
            .map(|n| n.bounds())
            .ok_or_else(|| Error::Snapshot(format!("no layout for entity `{name}`")))?;
        let title = entity
            .alias
            .as_deref()
            .filter(|a| !a.is_empty())
            .or(entity.label.as_deref())
            .unwrap_or(name);
        let sections = if entity.attributes.is_empty() {
            Vec::new()
        } else {
            vec![entity.attributes.iter().map(row).collect()]
        };
        let layout = rendering
            .get(&entity.id)
            .and_then(|element| row_layout(element, bounds, &sections));
        let mut node = Node::new(
            entity.id.as_str(),
            Shape::Compartments,
            label::plain(title, false),
            bounds,
        )
        .with_detail(Detail::Compartments {
            stereotype: None,
            sections,
            layout,
        });
        node.parent = parents.get(name.as_str()).map(|p| (*p).into());
        let mut style = Style::default();
        for ignored in css::apply(&mut style, entity.css_styles.iter().map(String::as_str)) {
            warnings.push(format!("entity `{name}`: style `{ignored}` ignored"));
        }
        node.style = style;
        let semantics = Semantics::new(kinds::ER_ENTITY)
            .with("name", name.as_str())
            .with(
                "attributes",
                entity
                    .attributes
                    .iter()
                    .map(attribute_value)
                    .collect::<Vec<_>>(),
            );
        node.semantics = props::extend(semantics, &entity.rest, &["label"]);
        if let Some(element) = rendering.node(&entity.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    let routes: HashMap<&str, _> = layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    for (index, relationship) in semantic.relationships.iter().enumerate() {
        let id = format!("er-rel-{index}");
        // `cardA` sits at entity B's end, `cardB` at entity A's.
        let mut edge = Edge::new(
            id.as_str(),
            relationship.entity_a.as_str(),
            relationship.entity_b.as_str(),
        )
        .with_arrows(
            cardinality(&relationship.rel_spec.card_b),
            cardinality(&relationship.rel_spec.card_a),
        );
        if relationship.rel_spec.rel_type == "NON_IDENTIFYING" {
            edge.line = LineStyle::Dashed;
        }
        edge.label = relationship
            .role_a
            .as_deref()
            .filter(|r| !r.trim().is_empty())
            .map(|r| label::plain(r, false));
        let spec = &relationship.rel_spec;
        let semantics = Semantics::new(kinds::ER_RELATIONSHIP)
            .with("cardinality.source", cardinality_name(&spec.card_b))
            .with("cardinality.target", cardinality_name(&spec.card_a))
            .with("identifying", spec.rel_type != "NON_IDENTIFYING")
            .with_opt("role", edge.label.clone());
        edge.semantics = props::extend(semantics, &relationship.rest, &[]);
        if let Some(route) = routes.get(id.as_str()) {
            route.place(&mut edge);
            // The layout knows which marker ends up where, even for self-relationships.
            if let Some(start) = &route.start_marker {
                edge.tail = cardinality(start);
            }
            if let Some(end) = &route.end_marker {
                edge.head = cardinality(end);
            }
        }
        let pair = (
            relationship.entity_a.as_str(),
            relationship.entity_b.as_str(),
        );
        let nth = seen.entry(pair).or_default();
        if let Some(key) = rendering.edge_key(pair.0, pair.1, *nth) {
            render::apply_edge(&mut edge, rendering.get(&key), rendering.label(&key));
        }
        *nth += 1;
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
    fn cardinalities() {
        assert_eq!(cardinality("ONLY_ONE_START"), Arrow::ErOne);
        assert_eq!(cardinality("ZERO_OR_MORE_END"), Arrow::ErZeroOrMore);
        assert_eq!(cardinality("ZERO_OR_ONE"), Arrow::ErZeroOrOne);
        assert_eq!(cardinality("ONE_OR_MORE"), Arrow::ErOneOrMore);
    }

    #[test]
    fn attribute_rows() {
        let line = row(&Attribute {
            kind: "string".into(),
            name: "email".into(),
            keys: vec!["PK".into(), "UK".into()],
            comment: "contact".into(),
        });
        assert_eq!(line.text, "string email PK, UK \"contact\"");
        assert!(line.underline);
    }
}
