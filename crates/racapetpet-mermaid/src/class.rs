//! Mermaid class diagram → IR.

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
    classes: BTreeMap<String, Class>,
    #[serde(default)]
    relations: Vec<Relation>,
    #[serde(default)]
    namespaces: BTreeMap<String, Namespace>,
    #[serde(default)]
    notes: Vec<Note>,
    #[serde(default)]
    interfaces: Vec<Interface>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
struct Class {
    id: String,
    /// Display name, HTML-escaped, generics resolved (`Square&lt;Shape&gt;`).
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    annotations: Vec<String>,
    #[serde(default)]
    members: Vec<Member>,
    #[serde(default)]
    methods: Vec<Member>,
    /// Inline styles, with `classDef` styles already merged in.
    #[serde(default)]
    styles: Vec<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    display_text: String,
    #[serde(default)]
    classifier: String,
    #[serde(flatten)]
    rest: Rest,
}

impl Member {
    /// Everything merman knows about the member (visibility, type, parameters…).
    fn value(&self) -> Value {
        let mut map = BTreeMap::new();
        map.insert("text".to_owned(), Value::from(self.display_text.as_str()));
        if !self.classifier.is_empty() {
            map.insert(
                "classifier".to_owned(),
                Value::from(self.classifier.as_str()),
            );
        }
        for (key, json) in &self.rest {
            if key != "cssStyle"
                && let Some(value) = props::value(json)
            {
                map.insert(key.clone(), value);
            }
        }
        Value::Map(map)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Relation {
    id: String,
    id1: String,
    id2: String,
    relation: RelationKind,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    relation_title1: Option<String>,
    #[serde(default)]
    relation_title2: Option<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RelationKind {
    type1: i32,
    type2: i32,
    line_type: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Namespace {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    class_ids: Vec<String>,
    #[serde(default)]
    parent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Note {
    id: String,
    #[serde(default)]
    class: Option<String>,
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interface {
    id: String,
    label: String,
}

/// Name of a Mermaid `relationType` end.
fn end_name(kind: i32) -> &'static str {
    match kind {
        0 => "aggregation",
        1 => "extension",
        2 => "composition",
        3 => "dependency",
        4 => "lollipop",
        _ => "none",
    }
}

/// UML name of a relation, from both ends and the line.
fn relation_name(kind: &RelationKind) -> &'static str {
    let ends = [kind.type1, kind.type2];
    let dashed = kind.line_type == 1;
    if ends.contains(&1) {
        if dashed {
            "realization"
        } else {
            "generalization"
        }
    } else if ends.contains(&2) {
        "composition"
    } else if ends.contains(&0) {
        "aggregation"
    } else if ends.contains(&4) {
        "lollipop"
    } else if ends.contains(&3) || dashed {
        "dependency"
    } else {
        "association"
    }
}

/// Mermaid `relationType`: aggregation 0, extension 1, composition 2, dependency 3,
/// lollipop 4, none -1.
fn marker(kind: i32) -> Arrow {
    match kind {
        0 => Arrow::DiamondHollow,
        1 => Arrow::BlockHollow,
        2 => Arrow::Diamond,
        3 => Arrow::Open,
        _ => Arrow::None,
    }
}

fn title(text: Option<&str>) -> Option<String> {
    text.filter(|t| !t.is_empty() && *t != "none")
        .map(|t| label::plain(t, false))
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear pass over the snapshot reads best in one place"
)]
pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let semantic: Semantic = snapshot.semantic()?;
    let layout: GraphLayout = snapshot.layout("ClassDiagramV2")?;
    let geometry: HashMap<&str, &LayoutNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut warnings = Vec::new();
    let rendering = Rendering::of(snapshot, render::node_key("classId-")).unwrap_or_else(|e| {
        warnings.push(format!("appearance: SVG unavailable ({e})"));
        Rendering::empty()
    });
    let bounds = |id: &str| {
        geometry
            .get(id)
            .map(|n| n.bounds())
            .ok_or_else(|| Error::Snapshot(format!("no layout for `{id}`")))
    };
    let mut diagram = Diagram::new(DiagramKind::Class);
    diagram.properties = props::extend(
        Semantics::new(kinds::GROUP),
        &semantic.rest,
        &[
            "classes",
            "relations",
            "namespaces",
            "notes",
            "interfaces",
            "type",
        ],
    )
    .properties;

    let mut parents: HashMap<&str, &str> = HashMap::new();
    for namespace in semantic.namespaces.values() {
        for class in &namespace.class_ids {
            parents.insert(class, &namespace.id);
        }
    }
    for namespace in semantic.namespaces.values() {
        let mut node = Node::new(
            namespace.id.as_str(),
            Shape::Container,
            label::plain(namespace.label.as_deref().unwrap_or(&namespace.id), false),
            bounds(&namespace.id)?,
        );
        node.parent = namespace.parent.as_deref().map(Into::into);
        node.semantics = Semantics::new(kinds::UML_NAMESPACE);
        if let Some(element) = rendering.node(&namespace.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    for class in semantic.classes.values() {
        let line = |m: &Member| TextLine {
            text: label::plain(&m.display_text, false),
            italic: m.classifier == "*",
            underline: m.classifier == "$",
            bold: false,
        };
        let stereotype = (!class.annotations.is_empty()).then(|| class.annotations.join(", "));
        let node_bounds = bounds(&class.id)?;
        let sections: Vec<Vec<TextLine>> = vec![
            class.members.iter().map(line).collect(),
            class.methods.iter().map(line).collect(),
        ];
        let layout = rendering.node(&class.id).and_then(|element| {
            compartment_layout(element, node_bounds, &sections, stereotype.is_some())
        });
        let mut node = Node::new(
            class.id.as_str(),
            Shape::Compartments,
            label::plain(class.text.as_deref().unwrap_or(&class.id), false),
            node_bounds,
        )
        .with_detail(Detail::Compartments {
            stereotype,
            sections,
            layout,
        });
        node.parent = parents.get(class.id.as_str()).map(|p| (*p).into());
        node.style = styled(&class.styles, &mut warnings, &class.id);
        let mut semantics = Semantics::new(kinds::UML_CLASS)
            .with(
                "attributes",
                class.members.iter().map(Member::value).collect::<Vec<_>>(),
            )
            .with(
                "methods",
                class.methods.iter().map(Member::value).collect::<Vec<_>>(),
            );
        semantics.stereotypes.clone_from(&class.annotations);
        node.semantics = props::extend(semantics, &class.rest, &["label", "parent", "text"]);
        if let Some(element) = rendering.node(&class.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    // Lollipop interfaces are small circles linked to their class.
    for interface in &semantic.interfaces {
        let mut node = Node::new(
            interface.id.as_str(),
            Shape::Ellipse,
            label::plain(&interface.label, false),
            bounds(&interface.id)?,
        )
        .with_semantics(Semantics::new(kinds::UML_INTERFACE));
        if let Some(element) = rendering.node(&interface.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }

    let routes: HashMap<&str, _> = layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    for relation in &semantic.relations {
        let mut edge = Edge::new(
            relation.id.as_str(),
            relation.id1.as_str(),
            relation.id2.as_str(),
        )
        .with_arrows(
            marker(relation.relation.type1),
            marker(relation.relation.type2),
        );
        if relation.relation.line_type == 1 {
            edge.line = LineStyle::Dashed;
        }
        edge.label = title(relation.title.as_deref());
        edge.source_label = title(relation.relation_title1.as_deref());
        edge.target_label = title(relation.relation_title2.as_deref());
        if let Some(route) = routes.get(relation.id.as_str()) {
            route.place(&mut edge);
        }
        let nth = seen
            .entry((relation.id1.as_str(), relation.id2.as_str()))
            .or_default();
        if let Some(key) = rendering.edge_key(&relation.id1, &relation.id2, *nth) {
            render::apply_edge(&mut edge, rendering.get(&key), rendering.label(&key));
        }
        *nth += 1;
        let kind = &relation.relation;
        let semantics = Semantics::new(kinds::UML_RELATION)
            .with("relation", relation_name(kind))
            .with("end.source", end_name(kind.type1))
            .with("end.target", end_name(kind.type2))
            .with(
                "line",
                if kind.line_type == 1 {
                    "dashed"
                } else {
                    "solid"
                },
            )
            .with_opt("multiplicity.source", edge.source_label.clone())
            .with_opt("multiplicity.target", edge.target_label.clone());
        edge.semantics = props::extend(semantics, &relation.rest, &[]);
        diagram.edges.push(edge);
    }

    for (index, note) in semantic.notes.iter().enumerate() {
        let mut node = Node::new(
            note.id.as_str(),
            Shape::Note,
            label::plain(&note.text, false),
            bounds(&note.id)?,
        )
        .with_semantics(Semantics::new(kinds::NOTE));
        if let Some(element) = rendering.node(&note.id) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
        if let Some(class) = &note.class {
            let id = format!("edgeNote{index}");
            let mut edge = Edge::new(id.as_str(), note.id.as_str(), class.as_str())
                .with_arrows(Arrow::None, Arrow::None)
                .with_line(LineStyle::Dashed)
                .with_semantics(Semantics::new(kinds::NOTE_LINK));
            if let Some(route) = routes.get(id.as_str()) {
                route.place(&mut edge);
            }
            render::apply_edge(&mut edge, rendering.get(&id), rendering.label(&id));
            diagram.edges.push(edge);
        }
    }

    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
}

/// Dividers and row text boxes as merman drew them, relative to the box; `None` when the
/// drawing does not line up with the sections.
fn compartment_layout(
    element: &Element,
    bounds: Rect,
    sections: &[Vec<TextLine>],
    stereotype: bool,
) -> Option<CompartmentLayout> {
    // The SVG is offset from the layout (viewBox padding): work from the group's own origin,
    // the box's center.
    let bounds = Rect::from_center(
        element.origin.x,
        element.origin.y,
        bounds.width,
        bounds.height,
    );
    let mut dividers: Vec<f64> = element
        .parts
        .iter()
        .filter(|p| p.is("divider"))
        .map(|p| p.bounds.y + p.bounds.height / 2.0 - bounds.y)
        .collect();
    dividers.sort_by(f64::total_cmp);
    let rows: usize = sections.iter().map(Vec::len).sum();
    // Stereotype and name come first, then one label per row.
    let header = 1 + usize::from(stereotype);
    if dividers.len() != sections.len() || element.labels.len() != header + rows {
        return None;
    }
    let mut boxes = element.labels[header..].iter().map(|label| {
        label
            .bounds
            .map(|b| Rect::new(b.x - bounds.x, b.y - bounds.y, b.width, b.height))
    });
    let rows = sections
        .iter()
        .map(|section| section.iter().map(|_| boxes.next().flatten()).collect())
        .collect::<Option<Vec<Vec<Rect>>>>()?;
    Some(CompartmentLayout { dividers, rows })
}

fn styled(styles: &[String], warnings: &mut Vec<String>, id: &str) -> Style {
    let mut style = Style::default();
    for ignored in css::apply(&mut style, styles.iter().map(String::as_str)) {
        warnings.push(format!("class `{id}`: style `{ignored}` ignored"));
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relation_markers() {
        assert_eq!(marker(0), Arrow::DiamondHollow);
        assert_eq!(marker(1), Arrow::BlockHollow);
        assert_eq!(marker(2), Arrow::Diamond);
        assert_eq!(marker(3), Arrow::Open);
        assert_eq!(marker(4), Arrow::None);
        assert_eq!(marker(-1), Arrow::None);
    }

    #[test]
    fn relation_names() {
        let kind = |type1, type2, line_type| RelationKind {
            type1,
            type2,
            line_type,
        };
        assert_eq!(relation_name(&kind(1, -1, 0)), "generalization");
        assert_eq!(relation_name(&kind(-1, 1, 1)), "realization");
        assert_eq!(relation_name(&kind(2, -1, 0)), "composition");
        assert_eq!(relation_name(&kind(-1, 3, 1)), "dependency");
        assert_eq!(relation_name(&kind(-1, -1, 1)), "dependency");
        assert_eq!(relation_name(&kind(-1, -1, 0)), "association");
    }

    #[test]
    fn titles() {
        assert_eq!(title(Some("none")), None);
        assert_eq!(title(Some("")), None);
        assert_eq!(title(Some("1..*")), Some("1..*".into()));
    }
}
