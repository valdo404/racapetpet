use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use racapetpet_ir::{Diagram, Edge, Node, NodeId, Point, Rect, Semantics, Value, kinds};

use crate::content::{children, html_label, node_value};
use crate::font::{FontChain, FontFaces, FontResolver};
use crate::num::fmt_num;
use crate::{Error, codec, style};

/// Id of draw.io's mandatory root cell.
const ROOT_CELL: &str = "0";
/// Id of the default layer, parent of every top-level cell.
const LAYER_CELL: &str = "1";

/// Output settings.
#[derive(Debug, Clone)]
pub struct Options {
    /// Store each page as draw.io's compressed payload instead of plain XML.
    pub compress: bool,
    /// Translate each page so its content starts at (`margin`, `margin`); `None` keeps
    /// coordinates as they are.
    pub margin: Option<f64>,
    /// Indent the XML (ignored inside compressed payloads).
    pub pretty: bool,
    /// Keep element semantics as cell data (`<object kind="uml.class" …>`, shown by draw.io's
    /// "Edit Data"), so the diagram can be read back or converted further.
    pub semantics: bool,
    /// Picks each cell's font from its `font-family` list, and where draw.io loads it from,
    /// after the fonts the diagram declares itself ([`Diagram::fonts`]). The default keeps to
    /// system fonts; [`FontChain::web`] adds Google Fonts.
    pub fonts: Arc<dyn FontResolver>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            compress: false,
            margin: Some(20.0),
            pretty: true,
            semantics: true,
            fonts: Arc::new(FontChain::system()),
        }
    }
}

/// Writes diagrams as a draw.io document, one page per diagram.
///
/// # Errors
///
/// [`Error::Invalid`] when a diagram fails [`Diagram::validate`].
pub fn write(diagrams: &[Diagram], options: &Options) -> Result<String, Error> {
    for diagram in diagrams {
        diagram.validate().map_err(Error::Invalid)?;
    }
    let mut w = new_writer(options.pretty);
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    let mut mxfile = BytesStart::new("mxfile");
    mxfile.push_attribute(("host", "racapetpet"));
    mxfile.push_attribute(("agent", concat!("racapetpet/", env!("CARGO_PKG_VERSION"))));
    mxfile.push_attribute((
        "compressed",
        if options.compress { "true" } else { "false" },
    ));
    w.write_event(Event::Start(mxfile))?;
    for (index, diagram) in diagrams.iter().enumerate() {
        let page = index + 1;
        let mut tag = BytesStart::new("diagram");
        tag.push_attribute(("id", format!("page-{page}").as_str()));
        let name = diagram
            .title
            .clone()
            .unwrap_or_else(|| format!("Page-{page}"));
        tag.push_attribute(("name", name.as_str()));
        w.write_event(Event::Start(tag))?;
        if options.compress {
            let mut inner = new_writer(false);
            write_model(&mut inner, diagram, options)?;
            let xml = into_string(inner.into_inner())?;
            w.write_event(Event::Text(BytesText::new(&codec::compress(&xml)?)))?;
        } else {
            write_model(&mut w, diagram, options)?;
        }
        w.write_event(Event::End(BytesEnd::new("diagram")))?;
    }
    w.write_event(Event::End(BytesEnd::new("mxfile")))?;
    let mut bytes = w.into_inner();
    bytes.push(b'\n');
    into_string(bytes)
}

/// quick-xml only writes what it is given, and everything given here is `&str`.
fn into_string(bytes: Vec<u8>) -> Result<String, Error> {
    String::from_utf8(bytes)
        .map_err(|e| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
}

fn new_writer(pretty: bool) -> Writer<Vec<u8>> {
    if pretty {
        Writer::new_with_indent(Vec::new(), b' ', 2)
    } else {
        Writer::new(Vec::new())
    }
}

fn node_cell_id(id: &NodeId) -> String {
    format!("n-{id}")
}

fn edge_cell_id(edge: &Edge) -> String {
    format!("e-{}", edge.id)
}

/// Parents before children, otherwise in input order.
fn ordered_nodes(diagram: &Diagram) -> Vec<&Node> {
    let by_id: HashMap<&NodeId, &Node> = diagram.nodes.iter().map(|n| (&n.id, n)).collect();
    let depth = |node: &Node| {
        let mut depth = 0usize;
        let mut current = node.parent.as_ref();
        while let Some(id) = current {
            depth += 1;
            current = by_id.get(id).and_then(|n| n.parent.as_ref());
        }
        depth
    };
    let mut nodes: Vec<(usize, &Node)> = diagram.nodes.iter().map(|n| (depth(n), n)).collect();
    nodes.sort_by_key(|(depth, _)| *depth);
    nodes.into_iter().map(|(_, n)| n).collect()
}

/// The fonts the diagram declares (`@font-face`), then those of the options.
fn diagram_fonts<'a>(diagram: &'a Diagram, options: &'a Options) -> FontFaces<'a> {
    FontFaces {
        faces: &diagram.fonts,
        then: options.fonts.as_ref(),
    }
}

fn write_nodes<W: Write>(
    w: &mut Writer<W>,
    diagram: &Diagram,
    (dx, dy): (f64, f64),
    options: &Options,
) -> Result<(), Error> {
    let fonts = &diagram_fonts(diagram, options);
    let by_id: HashMap<&NodeId, &Node> = diagram.nodes.iter().map(|n| (&n.id, n)).collect();
    for node in ordered_nodes(diagram) {
        let (parent_cell, origin) = match node.parent.as_ref().and_then(|p| by_id.get(p)) {
            Some(parent) => (node_cell_id(&parent.id), (parent.bounds.x, parent.bounds.y)),
            None => (LAYER_CELL.to_owned(), (-dx, -dy)),
        };
        let b = node.bounds;
        let geometry =
            Geometry::Vertex(Rect::new(b.x - origin.0, b.y - origin.1, b.width, b.height));
        let id = node_cell_id(&node.id);
        data_cell(
            w,
            options.semantics.then_some(&node.semantics),
            &[
                ("id", &id),
                ("value", &node_value(node)),
                ("style", &style::node_style(node, fonts)),
                ("vertex", "1"),
                ("parent", &parent_cell),
            ],
            Some(geometry),
        )?;
        for child in children(node, fonts) {
            cell(
                w,
                &[
                    ("id", &format!("{id}-{}", child.suffix)),
                    ("value", &child.value),
                    ("style", child.style.as_str()),
                    ("vertex", "1"),
                    ("parent", &id),
                ],
                Some(Geometry::Vertex(child.bounds)),
            )?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "root, layers, nodes and edges in document order"
)]
fn write_model<W: Write>(
    w: &mut Writer<W>,
    diagram: &Diagram,
    options: &Options,
) -> Result<(), Error> {
    let bounds = diagram.bounds().unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    let (dx, dy) = match options.margin {
        Some(margin) => (margin - bounds.x, margin - bounds.y),
        None => (0.0, 0.0),
    };
    let margin = options.margin.unwrap_or(0.0);
    // Page at least A4-ish landscape, grown to fit the content.
    let page_width = (bounds.width + 2.0 * margin).max(850.0).ceil();
    let page_height = (bounds.height + 2.0 * margin).max(1100.0).ceil();

    let mut model = BytesStart::new("mxGraphModel");
    for (key, value) in [
        ("grid", "1"),
        ("gridSize", "10"),
        ("guides", "1"),
        ("tooltips", "1"),
        ("connect", "1"),
        ("arrows", "1"),
        ("fold", "1"),
        ("page", "1"),
        ("pageScale", "1"),
    ] {
        model.push_attribute((key, value));
    }
    model.push_attribute(("pageWidth", fmt_num(page_width).as_str()));
    model.push_attribute(("pageHeight", fmt_num(page_height).as_str()));
    model.push_attribute(("math", "0"));
    model.push_attribute(("shadow", "0"));
    w.write_event(Event::Start(model))?;
    w.write_event(Event::Start(BytesStart::new("root")))?;
    if options.semantics && !diagram.properties.is_empty() {
        // Diagram-wide data sits on the root cell, as draw.io's "Edit Data" of the page does.
        let mut data = Semantics::new(kinds::GROUP);
        data.properties.clone_from(&diagram.properties);
        let mut object = BytesStart::new("object");
        object.push_attribute(("label", ""));
        object.push_attribute(("id", ROOT_CELL));
        for (key, value) in data_attributes(&data, false) {
            object.push_attribute((key.as_str(), value.as_str()));
        }
        w.write_event(Event::Start(object))?;
        cell(w, &[], None)?;
        w.write_event(Event::End(BytesEnd::new("object")))?;
    } else {
        cell(w, &[("id", ROOT_CELL)], None)?;
    }
    cell(w, &[("id", LAYER_CELL), ("parent", ROOT_CELL)], None)?;

    write_nodes(w, diagram, (dx, dy), options)?;

    let by_id: HashMap<&NodeId, &Node> = diagram.nodes.iter().map(|n| (&n.id, n)).collect();
    for edge in &diagram.edges {
        let id = edge_cell_id(edge);
        let data = options.semantics.then_some(&edge.semantics);
        let points: Vec<Point> = edge
            .waypoints
            .iter()
            .map(|p| Point::new(p.x + dx, p.y + dy))
            .collect();
        let path = EdgePath::new(edge, by_id.get(&edge.source), by_id.get(&edge.target));
        let label_offset = edge.label_position.map(|p| path.offset_from_middle(p));
        let value = match &edge.markup {
            Some(markup) => markup.clone(),
            None => html_label(edge.label.as_deref().unwrap_or("")),
        };
        data_cell(
            w,
            data,
            &[
                ("id", &id),
                ("value", &value),
                (
                    "style",
                    &style::edge_style(
                        edge,
                        &diagram.kind,
                        path.constraints,
                        &diagram_fonts(diagram, options),
                    ),
                ),
                ("edge", "1"),
                ("parent", LAYER_CELL),
                ("source", &node_cell_id(&edge.source)),
                ("target", &node_cell_id(&edge.target)),
            ],
            Some(Geometry::Edge {
                points: &points,
                offset: label_offset,
            }),
        )?;
        let ends = [
            (true, &edge.source_label, edge.source_label_position),
            (false, &edge.target_label, edge.target_label_position),
        ];
        for (at_source, label, position) in ends {
            let Some(label) = label else { continue };
            let label_id = format!("l-{}-{}", if at_source { "src" } else { "dst" }, edge.id);
            let end = if at_source { path.start() } else { path.end() };
            let offset = position.map(|p| Point::new(p.x - end.x, p.y - end.y));
            cell(
                w,
                &[
                    ("id", &label_id),
                    ("value", &html_label(label)),
                    (
                        "style",
                        &style::end_label_style(at_source, offset.is_some()),
                    ),
                    ("vertex", "1"),
                    ("connectable", "0"),
                    ("parent", &id),
                ],
                Some(Geometry::EndLabel { at_source, offset }),
            )?;
        }
    }

    w.write_event(Event::End(BytesEnd::new("root")))?;
    w.write_event(Event::End(BytesEnd::new("mxGraphModel")))?;
    Ok(())
}

/// Attribute names that would clash with draw.io's own on `<object>`. `link` and `tooltip`
/// are not among them: draw.io gives them their meaning (click target, hover text).
const RESERVED: [&str; 5] = ["id", "label", "placeholders", "kind", "stereotypes"];

/// `<object>` attributes for semantics: `kind`, `stereotypes` (comma-separated) and one
/// attribute per property; texts as they are, other values as JSON. Names that are not XML
/// names or clash with draw.io's are prefixed with `prop.` and sanitized.
fn data_attributes(data: &Semantics, with_kind: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if with_kind {
        out.push(("kind".to_owned(), data.kind.to_string()));
    }
    if !data.stereotypes.is_empty() {
        out.push(("stereotypes".to_owned(), data.stereotypes.join(",")));
    }
    for (key, value) in &data.properties {
        out.push((attribute_name(key), Value::to_text(value)));
    }
    out
}

fn attribute_name(key: &str) -> String {
    let clean: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let starts_ok = clean.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if starts_ok && !RESERVED.contains(&clean.as_str()) && !clean.starts_with("xml") {
        clean
    } else {
        format!("prop.{clean}")
    }
}

/// A cell carrying semantics: `<object id label …data><mxCell …/></object>`. Untyped
/// elements without data stay plain cells.
fn data_cell<W: Write>(
    w: &mut Writer<W>,
    data: Option<&Semantics>,
    attributes: &[(&str, &str)],
    geometry: Option<Geometry<'_>>,
) -> Result<(), Error> {
    let data = data.filter(|d| {
        !(d.kind.is(kinds::NODE) || d.kind.is(kinds::EDGE))
            || !d.stereotypes.is_empty()
            || !d.properties.is_empty()
    });
    let Some(data) = data else {
        return cell(w, attributes, geometry);
    };
    let mut object = BytesStart::new("object");
    let find = |name: &str| attributes.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
    object.push_attribute(("label", find("value").unwrap_or("")));
    if let Some(id) = find("id") {
        object.push_attribute(("id", id));
    }
    for (key, value) in data_attributes(data, true) {
        object.push_attribute((key.as_str(), value.as_str()));
    }
    w.write_event(Event::Start(object))?;
    let rest: Vec<(&str, &str)> = attributes
        .iter()
        .copied()
        .filter(|(k, _)| *k != "id" && *k != "value")
        .collect();
    cell(w, &rest, geometry)?;
    w.write_event(Event::End(BytesEnd::new("object")))?;
    Ok(())
}

/// The edge as draw.io lays it out: terminal points (exact when the IR pins them, else the
/// node centers, which draw.io then clips) and bend points. draw.io positions labels along
/// this polyline, so offsets computed against it place them exactly.
struct EdgePath {
    points: Vec<Point>,
    constraints: style::Constraints,
}

impl EdgePath {
    fn new(edge: &Edge, source: Option<&&Node>, target: Option<&&Node>) -> Self {
        let center = |n: Option<&&Node>| {
            n.map_or(Point::new(0.0, 0.0), |n| {
                Point::new(
                    n.bounds.x + n.bounds.width / 2.0,
                    n.bounds.y + n.bounds.height / 2.0,
                )
            })
        };
        // Relative position of a pinned point on its node: draw.io's exitX/exitY.
        let relative = |n: Option<&&Node>, p: Option<Point>| -> Option<(f64, f64)> {
            let (n, p) = (n?, p?);
            let b = n.bounds;
            if b.width <= 0.0 || b.height <= 0.0 {
                return None;
            }
            Some(((p.x - b.x) / b.width, (p.y - b.y) / b.height))
        };
        let start = edge.source_point.unwrap_or_else(|| center(source));
        let end = edge.target_point.unwrap_or_else(|| center(target));
        let mut points = vec![start];
        points.extend(edge.waypoints.iter().copied());
        points.push(end);
        Self {
            points,
            constraints: style::Constraints {
                exit: relative(source, edge.source_point),
                entry: relative(target, edge.target_point),
            },
        }
    }

    fn start(&self) -> Point {
        self.points[0]
    }

    fn end(&self) -> Point {
        self.points[self.points.len() - 1]
    }

    /// `p` relative to the point halfway along the polyline (draw.io's default label spot).
    fn offset_from_middle(&self, p: Point) -> Point {
        let segments: Vec<(Point, Point, f64)> = self
            .points
            .windows(2)
            .map(|w| (w[0], w[1], (w[1].x - w[0].x).hypot(w[1].y - w[0].y)))
            .collect();
        let total: f64 = segments.iter().map(|s| s.2).sum();
        let mut remaining = total / 2.0;
        let mut middle = self.start();
        for (a, b, length) in segments {
            if remaining <= length && length > 0.0 {
                let t = remaining / length;
                middle = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                break;
            }
            remaining -= length;
            middle = b;
        }
        Point::new(p.x - middle.x, p.y - middle.y)
    }
}

enum Geometry<'a> {
    /// Parent-relative bounds.
    Vertex(Rect),
    /// Absolute bend points and label offset from the middle of the path.
    Edge {
        points: &'a [Point],
        offset: Option<Point>,
    },
    /// Label pinned to one end of its parent edge, offset from that end.
    EndLabel {
        at_source: bool,
        offset: Option<Point>,
    },
}

fn write_point<W: Write>(w: &mut Writer<W>, p: Point, as_: Option<&str>) -> Result<(), Error> {
    let mut point = BytesStart::new("mxPoint");
    point.push_attribute(("x", fmt_num(p.x).as_str()));
    point.push_attribute(("y", fmt_num(p.y).as_str()));
    if let Some(as_) = as_ {
        point.push_attribute(("as", as_));
    }
    w.write_event(Event::Empty(point))?;
    Ok(())
}

fn cell<W: Write>(
    w: &mut Writer<W>,
    attributes: &[(&str, &str)],
    geometry: Option<Geometry<'_>>,
) -> Result<(), Error> {
    let mut start = BytesStart::new("mxCell");
    for &attribute in attributes {
        start.push_attribute(attribute);
    }
    let Some(geometry) = geometry else {
        w.write_event(Event::Empty(start))?;
        return Ok(());
    };
    w.write_event(Event::Start(start))?;
    let mut geo = BytesStart::new("mxGeometry");
    match geometry {
        Geometry::Vertex(r) => {
            for (key, value) in [
                ("x", r.x),
                ("y", r.y),
                ("width", r.width),
                ("height", r.height),
            ] {
                geo.push_attribute((key, fmt_num(value).as_str()));
            }
            geo.push_attribute(("as", "geometry"));
            w.write_event(Event::Empty(geo))?;
        }
        Geometry::Edge { points, offset } => {
            geo.push_attribute(("relative", "1"));
            geo.push_attribute(("as", "geometry"));
            if points.is_empty() && offset.is_none() {
                w.write_event(Event::Empty(geo))?;
            } else {
                w.write_event(Event::Start(geo))?;
                if let Some(offset) = offset {
                    write_point(w, offset, Some("offset"))?;
                }
                if !points.is_empty() {
                    let mut array = BytesStart::new("Array");
                    array.push_attribute(("as", "points"));
                    w.write_event(Event::Start(array))?;
                    for p in points {
                        write_point(w, *p, None)?;
                    }
                    w.write_event(Event::End(BytesEnd::new("Array")))?;
                }
                w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
            }
        }
        Geometry::EndLabel { at_source, offset } => {
            geo.push_attribute(("x", if at_source { "-1" } else { "1" }));
            geo.push_attribute(("relative", "1"));
            geo.push_attribute(("as", "geometry"));
            w.write_event(Event::Start(geo))?;
            if let Some(offset) = offset {
                write_point(w, offset, Some("offset"))?;
            } else {
                let mut empty = BytesStart::new("mxPoint");
                empty.push_attribute(("as", "offset"));
                w.write_event(Event::Empty(empty))?;
            }
            w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
        }
    }
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}
