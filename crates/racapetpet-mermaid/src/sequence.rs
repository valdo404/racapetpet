//! Mermaid sequence diagram → IR.
//!
//! Participants become draw.io life lines (header and dashed line down to the bottom), with
//! their activation bars as children. Messages are edges between life lines; one bend point
//! at the message's height makes draw.io's life-line perimeter attach them horizontally there.
//! Fragments are frames drawn behind, with dashed separators between operands.

use std::collections::{BTreeMap, HashMap};

use racapetpet_ir::{
    Arrow, Diagram, DiagramKind, Edge, LifelineKind, LineStyle, Node, Point, Rect, Semantics,
    Shape, Style, TextAlign, kinds,
};
use racapetpet_svg::Element;
use racapetpet_svg::roxmltree::Node as XmlNode;
use serde::Deserialize;

use crate::props::{self, Rest};
use crate::render::{self, Rendering, at};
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
    #[serde(default)]
    created_actors: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    destroyed_actors: BTreeMap<String, serde_json::Value>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Debug, Deserialize)]
struct Actor {
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(flatten)]
    rest: Rest,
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
    #[serde(flatten)]
    rest: Rest,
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
const RECT_START: i32 = 22;

/// Mermaid `LINETYPE` name, lower case (`solid`, `dotted_open`, `alt_start`…).
fn linetype_name(kind: i32) -> String {
    let name = match kind {
        0 => "SOLID",
        1 => "DOTTED",
        2 => "NOTE",
        3 => "SOLID_CROSS",
        4 => "DOTTED_CROSS",
        5 => "SOLID_OPEN",
        6 => "DOTTED_OPEN",
        24 => "SOLID_POINT",
        25 => "DOTTED_POINT",
        33 => "BIDIRECTIONAL_SOLID",
        34 => "BIDIRECTIONAL_DOTTED",
        41 => "SOLID_TOP",
        42 => "SOLID_BOTTOM",
        43 => "STICK_TOP",
        44 => "STICK_BOTTOM",
        45 => "SOLID_ARROW_TOP_REVERSE",
        46 => "SOLID_ARROW_BOTTOM_REVERSE",
        47 => "STICK_ARROW_TOP_REVERSE",
        48 => "STICK_ARROW_BOTTOM_REVERSE",
        51 => "SOLID_TOP_DOTTED",
        52 => "SOLID_BOTTOM_DOTTED",
        53 => "STICK_TOP_DOTTED",
        54 => "STICK_BOTTOM_DOTTED",
        55 => "SOLID_ARROW_TOP_REVERSE_DOTTED",
        56 => "SOLID_ARROW_BOTTOM_REVERSE_DOTTED",
        57 => "STICK_ARROW_TOP_REVERSE_DOTTED",
        58 => "STICK_ARROW_BOTTOM_REVERSE_DOTTED",
        59 => "CENTRAL_CONNECTION",
        60 => "CENTRAL_CONNECTION_REVERSE",
        61 => "CENTRAL_CONNECTION_DUAL",
        other => return format!("type_{other}"),
    };
    name.to_ascii_lowercase()
}

/// Fragment operator opened by a control message.
fn fragment_start(kind: i32) -> Option<&'static str> {
    Some(match kind {
        10 => "loop",
        12 => "alt",
        15 => "opt",
        19 | 32 => "par",
        RECT_START => "rect",
        27 => "critical",
        30 => "break",
        _ => return None,
    })
}

/// `else` / `and` / `option`: a new operand of the current fragment.
fn is_operand(kind: i32) -> bool {
    matches!(kind, 13 | 20 | 28)
}

fn is_fragment_end(kind: i32) -> bool {
    matches!(kind, 11 | 14 | 16 | 21 | 23 | 29 | 31)
}

/// Combined fragment, rebuilt from the ordered message stream.
#[derive(Debug, Clone, PartialEq)]
struct Fragment {
    operator: &'static str,
    /// Guard of each operand, in order.
    conditions: Vec<String>,
    /// Enclosing fragment.
    parent: Option<String>,
    /// Position of the opening message in the stream.
    order: usize,
}

/// Where a message sits: innermost fragment and operand index.
type Scope = (String, usize);

/// Fragments keyed by opening message id, and the scope of every message.
fn fragments(messages: &[Message]) -> (BTreeMap<String, Fragment>, HashMap<String, Scope>) {
    let mut found: BTreeMap<String, Fragment> = BTreeMap::new();
    let mut scopes = HashMap::new();
    let mut stack: Vec<String> = Vec::new();
    for (order, message) in messages.iter().enumerate() {
        let text = message.message.as_str().unwrap_or_default().to_owned();
        if let Some(operator) = fragment_start(message.kind) {
            if let Some(scope) = current_scope(&stack, &found) {
                scopes.insert(message.id.clone(), scope);
            }
            found.insert(
                message.id.clone(),
                Fragment {
                    operator,
                    conditions: vec![text],
                    parent: stack.last().cloned(),
                    order,
                },
            );
            stack.push(message.id.clone());
        } else if is_operand(message.kind) {
            if let Some(fragment) = stack.last().and_then(|id| found.get_mut(id)) {
                fragment.conditions.push(text);
            }
        } else if is_fragment_end(message.kind) {
            stack.pop();
        } else if let Some(scope) = current_scope(&stack, &found) {
            scopes.insert(message.id.clone(), scope);
        }
    }
    (found, scopes)
}

fn current_scope(stack: &[String], found: &BTreeMap<String, Fragment>) -> Option<Scope> {
    let id = stack.last()?;
    let operand = found
        .get(id)
        .map_or(0, |f| f.conditions.len().saturating_sub(1));
    Some((id.clone(), operand))
}

/// Adds `fragment` / `operand` when the element is inside a fragment.
fn scoped(semantics: Semantics, scope: Option<&Scope>) -> Semantics {
    match scope {
        Some((fragment, operand)) => semantics
            .with("fragment", fragment.as_str())
            .with("operand", *operand),
        None => semantics,
    }
}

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
    let rendering = Rendering::of(snapshot, svg_key).unwrap_or_else(|e| {
        warnings.push(format!("appearance: SVG unavailable ({e})"));
        Rendering::empty()
    });
    let mut diagram = Diagram::new(DiagramKind::Sequence);
    diagram.properties = props::extend(
        Semantics::new(kinds::GROUP),
        &semantic.rest,
        &["type", "notes"],
    )
    .properties;
    if semantic.messages.iter().any(|m| m.kind == AUTONUMBER) {
        diagram
            .properties
            .insert("autonumber".to_owned(), true.into());
    }
    let order: HashMap<&str, usize> = semantic
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id.as_str(), i))
        .collect();
    let (fragments, scopes) = fragments(&semantic.messages);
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
        node.semantics = Semantics::new(kinds::SEQ_BOX)
            .with("participants", actor_box.actor_keys.clone())
            .with_opt("color", actor_box.fill.clone());
        diagram.nodes.push(node);
    }
    for message in semantic.messages.iter().filter(|m| m.kind == RECT_START) {
        let id = format!("rect-{}", message.id);
        if let Some(area) = nodes.get(id.as_str()) {
            let mut node = Node::new(id.as_str(), Shape::Rectangle, "", area.bounds());
            node.style.fill = message.message.as_str().and_then(css::parse_color);
            let semantics = Semantics::new(kinds::SEQ_HIGHLIGHT)
                .with_opt("color", message.message.as_str())
                .with_opt("order", order.get(message.id.as_str()).copied());
            node.semantics = scoped(semantics, scopes.get(&message.id));
            diagram.nodes.push(node);
        }
    }
    for frame in &layout.frames {
        let semantics = match fragments.get(&frame.id) {
            Some(fragment) => scoped(
                Semantics::new(kinds::SEQ_FRAGMENT)
                    .with("operator", fragment.operator)
                    .with("conditions", fragment.conditions.clone())
                    .with("order", fragment.order),
                scopes.get(&frame.id),
            ),
            None => Semantics::new(kinds::SEQ_FRAGMENT).with("operator", frame.kind.as_str()),
        };
        lower_frame(frame, semantics, &mut diagram, &rendering);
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
        let position = semantic.actor_order.iter().position(|a| a == id);
        let semantics = Semantics::new(kinds::SEQ_PARTICIPANT)
            .with("type", actor.map_or("participant", |a| a.kind.as_str()))
            .with_opt("order", position)
            .with_opt(
                "created",
                semantic.created_actors.get(id).and_then(props::value),
            )
            .with_opt(
                "destroyed",
                semantic.destroyed_actors.get(id).and_then(props::value),
            );
        let semantics = match actor {
            Some(actor) => props::extend(semantics, &actor.rest, &["description"]),
            None => semantics,
        };
        let mut node = Node::new(
            id.as_str(),
            Shape::Lifeline { kind, header },
            label::plain(text, false),
            *bounds,
        )
        .with_semantics(semantics);
        if let Some(element) = rendering.get(&format!("participant:{id}")) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
    }
    for (index, activation) in layout.activations.iter().enumerate() {
        if !lifelines.contains_key(activation.actor.as_str()) {
            continue;
        }
        let mut node = Node::new(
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
        .in_container(activation.actor.as_str())
        .with_semantics(
            Semantics::new(kinds::SEQ_ACTIVATION).with("participant", activation.actor.as_str()),
        );
        if let Some(element) = rendering.get(&at("activation", activation.x, activation.y)) {
            render::apply_node(&mut node, element);
        }
        diagram.nodes.push(node);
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
        let position = order.get(message.id.as_str()).copied();
        if message.kind == NOTE {
            if let Some(area) = nodes.get(format!("note-{}", message.id).as_str()) {
                let participants: Vec<&str> = [message.from.as_deref(), message.to.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect();
                let mut participants = participants;
                participants.dedup();
                let semantics = Semantics::new(kinds::NOTE)
                    .with(
                        "participants",
                        participants
                            .into_iter()
                            .map(String::from)
                            .collect::<Vec<_>>(),
                    )
                    .with_opt("order", position);
                let semantics = props::extend(semantics, &message.rest, &["activate"]);
                let semantics = with_placement(semantics);
                let mut node = Node::new(
                    format!("note-{}", message.id),
                    Shape::Note,
                    text,
                    area.bounds(),
                )
                .with_semantics(scoped(semantics, scopes.get(&message.id)));
                if let Some(element) = rendering.get(&format!("i{}", message.id)) {
                    render::apply_node(&mut node, element);
                }
                diagram.nodes.push(node);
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
        let mut semantics = Semantics::new(kinds::SEQ_MESSAGE)
            .with("type", linetype_name(message.kind))
            .with_opt("order", position)
            .with_opt("text", (!text.is_empty()).then(|| text.clone()));
        let text = match number.as_mut() {
            Some(n) => {
                semantics = semantics.with("number", *n);
                let numbered = format!("{n}. {text}");
                *n += 1;
                numbered
            }
            None => text,
        };
        edge.semantics = scoped(
            props::extend(semantics, &message.rest, &[]),
            scopes.get(&message.id),
        );
        edge.label = (!text.is_empty()).then_some(text);
        if let Some((start, end)) = route.ends() {
            edge.source_point = Some(start);
            edge.target_point = Some(end);
        }
        edge.waypoints = message_waypoints(from == to, &route.points);
        let key = format!("i{}", message.id);
        let label_key = format!("{}{key}", render::LABEL);
        render::apply_edge(&mut edge, rendering.get(&key), rendering.get(&label_key));
        if edge.label.is_some() {
            edge.label_position = rendering
                .get(&label_key)
                .and_then(|e| e.label()?.anchor)
                .or_else(|| route.label.map(|b| Point::new(b.x, b.y + b.height / 2.0)));
        }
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

/// Rendered elements by what they draw: `participant:<id>`, `i<message id>` (messages and
/// notes), `label:i<id>` (message text), `frame@x,y` and `activation@x,y` (no ids in the SVG).
fn svg_key(node: XmlNode<'_, '_>) -> Option<String> {
    let class = node.attribute("class").unwrap_or_default();
    match node.attribute("data-et") {
        Some("participant") => Some(format!("participant:{}", node.attribute("data-id")?)),
        Some("message" | "note") => node.attribute("data-id").map(str::to_owned),
        Some("control-structure") => frame_key(node),
        _ if node.parent_element().and_then(|p| p.attribute("data-et"))
            == Some("control-structure") =>
        {
            let frame = frame_key(node.parent_element()?)?;
            let name = node.tag_name().name();
            let index = |same: &dyn Fn(XmlNode<'_, '_>) -> bool| {
                node.prev_sibling_element()
                    .into_iter()
                    .flat_map(|n| std::iter::successors(Some(n), XmlNode::prev_sibling_element))
                    .filter(|n| same(*n))
                    .count()
            };
            let has_class = |n: XmlNode<'_, '_>, c: &str| {
                n.attribute("class")
                    .is_some_and(|v| v.split_whitespace().any(|x| x == c))
            };
            let dashed = |n: XmlNode<'_, '_>| {
                n.tag_name().name() == "line"
                    && n.attribute("style")
                        .is_some_and(|s| s.contains("dasharray"))
            };
            if name == "polygon" && has_class(node, "labelBox") {
                Some(format!("{frame}/tab"))
            } else if name == "text" && has_class(node, "loopText") {
                Some(format!(
                    "{frame}/text{}",
                    index(&|n| has_class(n, "loopText"))
                ))
            } else if name == "text" && has_class(node, "sectionTitle") {
                Some(format!(
                    "{frame}/section{}",
                    index(&|n| has_class(n, "sectionTitle"))
                ))
            } else if dashed(node) {
                Some(format!("{frame}/sep{}", index(&dashed)))
            } else {
                None
            }
        }
        _ if node.tag_name().name() == "text"
            && class.split_whitespace().any(|c| c == "messageText") =>
        {
            let message = node.next_sibling_element()?;
            (message.attribute("data-et") == Some("message")).then(|| {
                format!(
                    "{}{}",
                    render::LABEL,
                    message.attribute("data-id").unwrap_or_default()
                )
            })
        }
        _ if node.tag_name().name() == "rect" && class.starts_with("activation") => {
            let n = |k: &str| node.attribute(k)?.parse::<f64>().ok();
            Some(at("activation", n("x")?, n("y")?))
        }
        _ => None,
    }
}

/// `frame@x,y`, from a control structure's first line.
fn frame_key(node: XmlNode<'_, '_>) -> Option<String> {
    let line = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "line")?;
    let n = |k: &str| line.attribute(k)?.parse::<f64>().ok();
    Some(at("frame", n("x1")?, n("y1")?))
}

/// Mermaid note `placement` number → name.
fn with_placement(mut semantics: Semantics) -> Semantics {
    let name = match semantics
        .get("placement")
        .and_then(racapetpet_ir::Value::as_number)
    {
        Some(0.0) => "left-of",
        Some(1.0) => "right-of",
        Some(2.0) => "over",
        _ => return semantics,
    };
    semantics
        .properties
        .insert("placement".to_owned(), name.into());
    semantics
}

fn lower_frame(frame: &Frame, semantics: Semantics, diagram: &mut Diagram, rendering: &Rendering) {
    let id = format!("frame-{}", frame.id);
    let key = at("frame", frame.x, frame.y);
    let bounds = Rect::new(frame.x, frame.y, frame.width, frame.height);
    let mut node = Node::new(id.as_str(), Shape::Frame, frame.kind.as_str(), bounds);
    node.style = Style::default();
    node.semantics = semantics;
    if let Some(element) = rendering.get(&key) {
        render::apply_frame(&mut node, element);
    }
    // The tab as drawn: its size goes to draw.io's `width`/`height`.
    let tab = rendering
        .get(&format!("{key}/tab"))
        .and_then(|e| e.drawing.bounds());
    if let Some(tab) = tab {
        let extra = node.style.extra.entry("drawio".to_owned()).or_default();
        extra.insert("width".to_owned(), fmt(tab.width));
        extra.insert("height".to_owned(), fmt(tab.height));
    }
    let tab_width = tab.map_or_else(|| default_tab(&frame.kind), |t| t.width);
    diagram.nodes.push(node);
    // Conditions are the frame's texts in order: the first operand's, then each section's.
    let condition_text = |n: usize| rendering.get(&format!("{key}/text{n}"));
    if let Some(condition) = frame.label.as_deref().filter(|l| !l.trim().is_empty()) {
        let mut area = Rect::new(
            frame.x + tab_width + 5.0,
            frame.y,
            (frame.width - tab_width - 10.0).max(20.0),
            20.0,
        );
        let element = condition_text(0);
        if let Some(anchor) = element.and_then(|e| e.label()?.anchor) {
            area = centered_text(anchor, &bounds, tab_width);
        }
        let mut node = Node::new(
            format!("{id}-condition"),
            Shape::Text,
            format!("[{}]", label::plain(condition, false)),
            area,
        )
        .with_semantics(
            Semantics::new(kinds::SEQ_OPERAND)
                .with("fragment", frame.id.as_str())
                .with("operand", 0usize)
                .with("condition", condition),
        );
        if let Some(label) = element.and_then(Element::label) {
            render::apply_font(&mut node.style, &label.font);
            node.style.text_align = Some(TextAlign::Center);
        }
        diagram.nodes.push(node);
    }
    // Only labelled sections have a title in the SVG.
    let mut titles = 0;
    for (index, section) in frame.sections.iter().enumerate() {
        let text = section
            .label
            .as_deref()
            .filter(|l| !l.trim().is_empty())
            .map(|l| format!("[{}]", label::plain(l, false)))
            .unwrap_or_default();
        let mut node = Node::new(
            format!("{id}-section-{}", section.id),
            Shape::Separator,
            text.as_str(),
            Rect::new(frame.x, section.y - 1.0, frame.width, 2.0),
        )
        .with_semantics(
            Semantics::new(kinds::SEQ_OPERAND)
                .with("fragment", frame.id.as_str())
                .with("operand", index + 1)
                .with_opt("condition", section.label.clone()),
        );
        if let Some(paint) = rendering
            .get(&format!("{key}/sep{index}"))
            .and_then(|e| e.paint.as_ref())
        {
            render::apply_paint(&mut node.style, paint, false);
        }
        let title = (!text.is_empty()).then(|| {
            titles += 1;
            rendering.get(&format!("{key}/section{}", titles - 1))
        });
        if let Some(label) = title.flatten().and_then(Element::label) {
            render::apply_font(&mut node.style, &label.font);
            if let Some(anchor) = label.anchor {
                // The separator's label hangs below its line, centered on where it was drawn.
                let below = anchor.y - section.y;
                let extra = node.style.extra.entry("drawio".to_owned()).or_default();
                extra.insert("align".to_owned(), "center".to_owned());
                extra.insert(
                    "spacingLeft".to_owned(),
                    fmt(2.0 * (anchor.x - frame.x) - frame.width),
                );
                extra.insert("spacingTop".to_owned(), fmt((below - 10.0).max(0.0)));
            }
        }
        diagram.nodes.push(node);
    }
}

/// Tab width for an operator, sized to its text, when the SVG does not say.
fn default_tab(operator: &str) -> f64 {
    f64::from(u32::try_from(operator.chars().count()).unwrap_or(u32::MAX))
        .mul_add(7.0, 20.0)
        .max(50.0)
}

/// A one-line text box centered on `anchor`, kept clear of the frame's tab.
fn centered_text(anchor: Point, frame: &Rect, tab: f64) -> Rect {
    let half = (anchor.x - (frame.x + tab))
        .min(frame.right() - anchor.x)
        .max(10.0);
    Rect::from_center(anchor.x, anchor.y, 2.0 * half, 20.0)
}

fn fmt(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded.fract() == 0.0 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded}")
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
    fn fragments_from_the_message_stream() {
        let message = |id: &str, kind, text: &str| Message {
            id: id.to_owned(),
            kind,
            from: None,
            to: None,
            message: serde_json::Value::String(text.to_owned()),
            rest: Rest::new(),
        };
        let messages = [
            message("0", 0, "hi"),
            message("1", 12, "sick"),
            message("2", 0, "bad"),
            message("3", 13, "well"),
            message("4", 10, "every day"),
            message("5", 0, "fine"),
            message("6", 11, ""),
            message("7", 14, ""),
        ];
        let (found, scopes) = fragments(&messages);
        assert_eq!(found["1"].operator, "alt");
        assert_eq!(found["1"].conditions, ["sick", "well"]);
        assert_eq!(found["4"].parent.as_deref(), Some("1"));
        assert_eq!(scopes.get("0"), None);
        assert_eq!(scopes["2"], ("1".to_owned(), 0));
        assert_eq!(scopes["4"], ("1".to_owned(), 1));
        assert_eq!(scopes["5"], ("4".to_owned(), 0));
        assert_eq!(linetype_name(25), "dotted_point");
        assert_eq!(linetype_name(99), "type_99");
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
