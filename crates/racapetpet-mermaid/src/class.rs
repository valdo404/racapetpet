//! Mermaid class diagram → IR.

use std::collections::{BTreeMap, HashMap};

use racapetpet_ir::{
    Arrow, Detail, Diagram, DiagramKind, Edge, LineStyle, Node, Shape, Style, TextLine,
};
use serde::Deserialize;

use crate::snapshot::{GraphLayout, LayoutNode, Snapshot, inner_points};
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
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    display_text: String,
    #[serde(default)]
    classifier: String,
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
    let bounds = |id: &str| {
        geometry
            .get(id)
            .map(|n| n.bounds())
            .ok_or_else(|| Error::Snapshot(format!("no layout for `{id}`")))
    };
    let mut warnings = Vec::new();
    let mut diagram = Diagram::new(DiagramKind::Class);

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
        let mut node = Node::new(
            class.id.as_str(),
            Shape::Compartments,
            label::plain(class.text.as_deref().unwrap_or(&class.id), false),
            bounds(&class.id)?,
        )
        .with_detail(Detail::Compartments {
            stereotype,
            sections: vec![
                class.members.iter().map(line).collect(),
                class.methods.iter().map(line).collect(),
            ],
        });
        node.parent = parents.get(class.id.as_str()).map(|p| (*p).into());
        node.style = styled(&class.styles, &mut warnings, &class.id);
        diagram.nodes.push(node);
    }

    // Lollipop interfaces are small circles linked to their class.
    for interface in &semantic.interfaces {
        diagram.nodes.push(Node::new(
            interface.id.as_str(),
            Shape::Ellipse,
            label::plain(&interface.label, false),
            bounds(&interface.id)?,
        ));
    }

    let routes: HashMap<&str, _> = layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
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
            edge.waypoints = inner_points(&route.points);
        }
        diagram.edges.push(edge);
    }

    for (index, note) in semantic.notes.iter().enumerate() {
        diagram.nodes.push(Node::new(
            note.id.as_str(),
            Shape::Note,
            label::plain(&note.text, false),
            bounds(&note.id)?,
        ));
        if let Some(class) = &note.class {
            let id = format!("edgeNote{index}");
            let mut edge = Edge::new(id.as_str(), note.id.as_str(), class.as_str())
                .with_arrows(Arrow::None, Arrow::None)
                .with_line(LineStyle::Dashed);
            if let Some(route) = routes.get(id.as_str()) {
                edge.waypoints = inner_points(&route.points);
            }
            diagram.edges.push(edge);
        }
    }

    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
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
    fn titles() {
        assert_eq!(title(Some("none")), None);
        assert_eq!(title(Some("")), None);
        assert_eq!(title(Some("1..*")), Some("1..*".into()));
    }
}
