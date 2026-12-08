//! Mermaid sequence diagram → IR.
//!
//! Participants become draw.io life lines (header and dashed line down to the bottom), with
//! their activation bars as children. Messages are edges between life lines; one bend point
//! at the message's height makes draw.io's life-line perimeter attach them horizontally there.
//! Fragments are frames drawn behind, with dashed separators between operands.

use std::collections::{BTreeMap, HashMap};

use racapetpet_ir::{
    Arrow, Diagram, DiagramKind, Edge, LifelineKind, LineStyle, Node, Point, Rect, Shape, Style,
};
use serde::Deserialize;

use crate::snapshot::{self, Snapshot};
use crate::{Conversion, Error, css, label};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Semantic {
    #[serde(default)]
    actors: BTreeMap<String, Actor>,
    #[serde(default)]
    actor_order: Vec<String>,
    #[serde(default)]
    messages: Vec<Message>,
    #[serde(default)]
    boxes: Vec<ActorBox>,
}

#[derive(Debug, Deserialize)]
struct Actor {
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Debug, Deserialize)]
struct Message {
    id: String,
    #[serde(rename = "type")]
    kind: i32,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    /// Text, or an object for `autonumber`.
    #[serde(default)]
    message: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActorBox {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    fill: Option<String>,
    #[serde(default)]
    actor_keys: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Layout {
    nodes: Vec<snapshot::LayoutNode>,
    edges: Vec<snapshot::LayoutEdge>,
    #[serde(default)]
    activations: Vec<Activation>,
    #[serde(default)]
    frames: Vec<Frame>,
}

/// Top-left corner.
#[derive(Debug, Deserialize)]
struct Activation {
    actor: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Top-left corner.
#[derive(Debug, Deserialize)]
struct Frame {
    id: String,
    kind: String,
    #[serde(default)]
    label: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(default)]
    sections: Vec<Section>,
}

#[derive(Debug, Deserialize)]
struct Section {
    id: String,
    #[serde(default)]
    label: Option<String>,
    y: f64,
}

/// Mermaid `LINETYPE` values of messages that are drawn as arrows.
fn message_style(kind: i32) -> Option<(Arrow, Arrow, LineStyle)> {
    use Arrow::{Block, Cross, None as Plain, Open};
    use LineStyle::{Dashed, Solid};
    Some(match kind {
        0 => (Plain, Block, Solid),
        1 => (Plain, Block, Dashed),
        3 => (Plain, Cross, Solid),
        4 => (Plain, Cross, Dashed),
        5 => (Plain, Plain, Solid),
        6 => (Plain, Plain, Dashed),
        33 => (Block, Block, Solid),
        34 => (Block, Block, Dashed),
        // Half arrows (41+): approximated, odd values are solid, even dotted per pair.
        24 | 41..=48 => (Plain, Open, Solid),
        25 | 51..=58 => (Plain, Open, Dashed),
        _ => return None,
    })
}

const AUTONUMBER: i32 = 26;
const NOTE: i32 = 2;

#[expect(
    clippy::too_many_lines,
    reason = "one linear pass over the snapshot reads best in one place"
)]
pub(crate) fn lower(snapshot: &Snapshot) -> Result<Conversion, Error> {
    let semantic: Semantic = snapshot.semantic()?;
    let layout: Layout = snapshot.layout("SequenceDiagram")?;
    let nodes: HashMap<&str, &snapshot::LayoutNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let routes: HashMap<&str, &snapshot::LayoutEdge> =
        layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut warnings = Vec::new();
    let mut diagram = Diagram::new(DiagramKind::Sequence);
    let bottom = layout
        .nodes
        .iter()
        .map(|n| n.bounds().bottom())
        .fold(0.0_f64, f64::max);

    // Life lines run from the top header to the bottom header (or the diagram's bottom).
    let mut lifelines: HashMap<&str, Rect> = HashMap::new();
    for id in &semantic.actor_order {
        let Some(top) = nodes
            .get(format!("actor-top-{id}").as_str())
            .map(|n| n.bounds())
        else {
            warnings.push(format!(
                "participant `{id}` is not laid out and was dropped"
            ));
            continue;
        };
        let end = nodes
            .get(format!("actor-bottom-{id}").as_str())
            .map_or(bottom, |n| n.bounds().y);
        lifelines.insert(
            id,
            Rect::new(top.x, top.y, top.width, (end - top.y).max(top.height)),
        );
    }

    // Behind everything: participant boxes, `rect` highlights, frames.
    for (index, actor_box) in semantic.boxes.iter().enumerate() {
        let Some(area) = Rect::bounding(
            actor_box
                .actor_keys
                .iter()
                .filter_map(|k| lifelines.get(k.as_str()))
                .flat_map(|r| [Point::new(r.x, r.y), Point::new(r.right(), r.bottom())]),
        ) else {
            continue;
        };
        let mut node = Node::new(
            format!("box-{index}"),
            Shape::Container,
            label::plain(actor_box.name.as_deref().unwrap_or(""), false),
            Rect::new(
                area.x - 10.0,
                area.y - 30.0,
                area.width + 20.0,
                area.height + 40.0,
            ),
        );
        node.style.fill = actor_box.fill.as_deref().and_then(css::parse_color);
        diagram.nodes.push(node);
    }
    for message in semantic.messages.iter().filter(|m| m.kind == 22) {
        let id = format!("rect-{}", message.id);
        if let Some(area) = nodes.get(id.as_str()) {
            let mut node = Node::new(id.as_str(), Shape::Rectangle, "", area.bounds());
            node.style.fill = message.message.as_str().and_then(css::parse_color);
            diagram.nodes.push(node);
        }
    }
    for frame in &layout.frames {
        lower_frame(frame, &mut diagram);
    }

    for (id, bounds) in semantic
        .actor_order
        .iter()
        .filter_map(|id| lifelines.get(id.as_str()).map(|b| (id, b)))
    {
        let actor = &semantic.actors.get(id);
        let kind = match actor.map(|a| a.kind.as_str()) {
            Some("actor") => LifelineKind::Actor,
            Some("boundary") => LifelineKind::Boundary,
            Some("control") => LifelineKind::Control,
            Some("entity") => LifelineKind::Entity,
            _ => LifelineKind::Box,
        };
        let header = nodes
            .get(format!("actor-top-{id}").as_str())
            .map_or(40.0, |n| n.height);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "header heights are small"
        )]
        let header = header.round().max(0.0) as u32;
        let text = actor.and_then(|a| a.description.as_deref()).unwrap_or(id);
        diagram.nodes.push(Node::new(
            id.as_str(),
            Shape::Lifeline { kind, header },
            label::plain(text, false),
            *bounds,
        ));
    }
    for (index, activation) in layout.activations.iter().enumerate() {
        if !lifelines.contains_key(activation.actor.as_str()) {
            continue;
        }
        diagram.nodes.push(
            Node::new(
                format!("activation-{index}"),
                Shape::Activation,
                "",
                Rect::new(
                    activation.x,
                    activation.y,
                    activation.width,
                    activation.height,
                ),
            )
            .in_container(activation.actor.as_str()),
        );
    }

    let mut number: Option<u32> = None;
    for message in &semantic.messages {
        if message.kind == AUTONUMBER {
            number = Some(1);
            continue;
        }
        let text = message
            .message
            .as_str()
            .map(|t| label::plain(t, false))
            .unwrap_or_default();
        if message.kind == NOTE {
            if let Some(area) = nodes.get(format!("note-{}", message.id).as_str()) {
                diagram.nodes.push(Node::new(
                    format!("note-{}", message.id),
                    Shape::Note,
                    text,
                    area.bounds(),
                ));
            }
            continue;
        }
        let Some((tail, head, line)) = message_style(message.kind) else {
            continue;
        };
        let (Some(from), Some(to)) = (message.from.as_deref(), message.to.as_deref()) else {
            continue;
        };
        if !lifelines.contains_key(from) || !lifelines.contains_key(to) {
            warnings.push(format!(
                "message `{}` links a participant that is not drawn",
                message.id
            ));
            continue;
        }
        let Some(route) = routes.get(format!("msg-{}", message.id).as_str()) else {
            warnings.push(format!(
                "message `{}` is not laid out and was dropped",
                message.id
            ));
            continue;
        };
        let mut edge = Edge::new(format!("msg-{}", message.id), from, to)
            .with_arrows(tail, head)
            .with_line(line);
        edge.label_above = true;
        let text = match number.as_mut() {
            Some(n) => {
                let numbered = format!("{n}. {text}");
                *n += 1;
                numbered
            }
            None => text,
        };
        edge.label = (!text.is_empty()).then_some(text);
        edge.waypoints = message_waypoints(from == to, &route.points);
        diagram.edges.push(edge);
    }

    diagram
        .validate()
        .map_err(|errors| Error::Snapshot(format!("{errors:?}")))?;
    Ok(Conversion { diagram, warnings })
}

/// Bend points that pin a message to its height: draw.io's life-line perimeter projects each
/// end onto the life line at the height of the neighbouring point.
fn message_waypoints(self_message: bool, points: &[snapshot::Point]) -> Vec<Point> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    if self_message {
        let x = first.x.max(last.x) + 40.0;
        let y2 = if (last.y - first.y).abs() < 1.0 {
            first.y + 20.0
        } else {
            last.y
        };
        return vec![Point::new(x, first.y), Point::new(x, y2)];
    }
    if points.len() > 2 {
        return snapshot::inner_points(points);
    }
    vec![Point::new(f64::midpoint(first.x, last.x), first.y)]
}

fn lower_frame(frame: &Frame, diagram: &mut Diagram) {
    let id = format!("frame-{}", frame.id);
    let mut node = Node::new(
        id.as_str(),
        Shape::Frame,
        frame.kind.as_str(),
        Rect::new(frame.x, frame.y, frame.width, frame.height),
    );
    node.style = Style::default();
    diagram.nodes.push(node);
    let tab = f64::from(u32::try_from(frame.kind.chars().count()).unwrap_or(u32::MAX))
        .mul_add(7.0, 20.0)
        .max(50.0);
    if let Some(condition) = frame.label.as_deref().filter(|l| !l.trim().is_empty()) {
        diagram.nodes.push(Node::new(
            format!("{id}-condition"),
            Shape::Text,
            format!("[{}]", label::plain(condition, false)),
            Rect::new(
                frame.x + tab + 5.0,
                frame.y,
                (frame.width - tab - 10.0).max(20.0),
                20.0,
            ),
        ));
    }
    for section in &frame.sections {
        let text = section
            .label
            .as_deref()
            .filter(|l| !l.trim().is_empty())
            .map(|l| format!("[{}]", label::plain(l, false)))
            .unwrap_or_default();
        diagram.nodes.push(Node::new(
            format!("{id}-section-{}", section.id),
            Shape::Separator,
            text,
            Rect::new(frame.x, section.y - 1.0, frame.width, 2.0),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_kinds() {
        assert_eq!(
            message_style(0),
            Some((Arrow::None, Arrow::Block, LineStyle::Solid))
        );
        assert_eq!(
            message_style(1),
            Some((Arrow::None, Arrow::Block, LineStyle::Dashed))
        );
        assert_eq!(
            message_style(24),
            Some((Arrow::None, Arrow::Open, LineStyle::Solid))
        );
        assert_eq!(
            message_style(34),
            Some((Arrow::Block, Arrow::Block, LineStyle::Dashed))
        );
        assert_eq!(message_style(10), None);
    }

    #[test]
    fn waypoints_pin_the_height() {
        let p = |x, y| snapshot::Point { x, y };
        assert_eq!(
            message_waypoints(false, &[p(0.0, 100.0), p(200.0, 100.0)]),
            vec![Point::new(100.0, 100.0)]
        );
        assert_eq!(
            message_waypoints(true, &[p(80.0, 50.0), p(80.0, 50.0)]),
            vec![Point::new(120.0, 50.0), Point::new(120.0, 70.0)]
        );
    }
}
