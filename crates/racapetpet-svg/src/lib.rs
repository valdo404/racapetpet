//! What a source renderer actually drew, read back from its SVG: per element, the vector
//! drawing, the paint (stylesheet resolved: colors, stroke, dashes, shadow) and the labels
//! (rendered markup, font, exact box).
//!
//! The SVG is the reference for appearance and text; the converters use it so that the
//! target looks like the source, not like a re-interpretation of it.

pub mod color;
pub use roxmltree;
mod css;
mod html;

use std::collections::BTreeMap;

use racapetpet_ir::{Outline, OutlinePath, PathSegment, Point, Rect};
use roxmltree::{Document, Node};
use svgtypes::{PointsParser, SimplePathSegment, SimplifyingPathParser, Transform};

/// Failure to read the SVG document.
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid SVG: {}", self.0)
    }
}

impl std::error::Error for Error {}

/// Drawing of one element, in the coordinates of its group (origin = the group's own
/// position, usually the element's center).
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    /// Paths, in document order.
    pub paths: Vec<OutlinePath>,
}

impl Drawing {
    /// Bounds of all points, control points included.
    pub fn bounds(&self) -> Option<Rect> {
        self.points()
            .map(|p| Rect::new(p.x, p.y, 0.0, 0.0))
            .reduce(|a, b| a.union(&b))
    }

    fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.paths
            .iter()
            .flat_map(|p| p.segments.iter())
            .flat_map(|s| match *s {
                PathSegment::MoveTo(a) | PathSegment::LineTo(a) => vec![a],
                PathSegment::QuadTo(c, a) => vec![c, a],
                PathSegment::CubicTo(c1, c2, a) => vec![c1, c2, a],
                PathSegment::Close => vec![],
            })
    }

    /// The drawing as an outline of a `width` × `height` box whose center is the group
    /// origin.
    pub fn centered(&self, width: f64, height: f64) -> Outline {
        let (dx, dy) = (width / 2.0, height / 2.0);
        let shift = |p: Point| Point::new(p.x + dx, p.y + dy);
        let paths = self
            .paths
            .iter()
            .map(|path| OutlinePath {
                segments: path
                    .segments
                    .iter()
                    .map(|s| match *s {
                        PathSegment::MoveTo(a) => PathSegment::MoveTo(shift(a)),
                        PathSegment::LineTo(a) => PathSegment::LineTo(shift(a)),
                        PathSegment::QuadTo(c, a) => PathSegment::QuadTo(shift(c), shift(a)),
                        PathSegment::CubicTo(c1, c2, a) => {
                            PathSegment::CubicTo(shift(c1), shift(c2), shift(a))
                        }
                        PathSegment::Close => PathSegment::Close,
                    })
                    .collect(),
                ..path.clone()
            })
            .collect();
        Outline {
            width,
            height,
            paths,
        }
    }
}

/// What the renderer painted for one element.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paint {
    /// Fill, as CSS wrote it (`#fff`, `hsl(…)`, `none`…).
    pub fill: Option<String>,
    /// Stroke, as CSS wrote it.
    pub stroke: Option<String>,
    /// Stroke width in pixels.
    pub stroke_width: Option<f64>,
    /// Dash pattern in pixels; `None` for a solid line.
    pub dash: Option<Vec<f64>>,
    /// Opacity, 0–1, when below 1.
    pub opacity: Option<f64>,
    /// A drop-shadow filter applies.
    pub shadow: bool,
    /// Corner radius of a rounded `rect` (CSS `rx` wins over the attribute).
    pub corner_radius: Option<f64>,
}

/// Font of a label, as computed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Font {
    /// `font-family` list.
    pub family: Option<String>,
    /// Size in pixels.
    pub size: Option<f64>,
    /// Text color, as CSS wrote it.
    pub color: Option<String>,
    /// Bold (weight ≥ 600).
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// `left`, `center` or `right`.
    pub align: Option<String>,
}

/// A label as rendered.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Inline markup (XHTML subset: `b`, `i`, `u`, `s`, `sub`, `sup`, `br`, `div`,
    /// `span style`, `a`, `code`), escaped text otherwise.
    pub html: String,
    /// Plain text, lines separated by `\n`.
    pub text: String,
    /// Absolute box the text is laid out in (HTML labels only).
    pub bounds: Option<Rect>,
    /// Font of the first text run.
    pub font: Font,
    /// Background painted behind the text (innermost one), as CSS wrote it.
    pub background: Option<String>,
    /// Absolute middle of the first line, horizontally at its anchor (SVG text only).
    pub anchor: Option<Point>,
}

/// One keyed element of the rendered document.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Absolute position of the element's group origin.
    pub origin: Point,
    /// Its drawing, relative to `origin` (text excluded).
    pub drawing: Drawing,
    /// Paint of its first visible shape.
    pub paint: Option<Paint>,
    /// Its labels, in document order.
    pub labels: Vec<Label>,
    /// Its child groups that carry a class (dividers, member groups…), with absolute bounds.
    pub parts: Vec<Part>,
}

/// A classed child group of an [`Element`].
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its `class` attribute.
    pub class: String,
    /// Absolute bounds of what it draws, labels included.
    pub bounds: Rect,
}

impl Part {
    /// Whether its class list holds `name`.
    pub fn is(&self, name: &str) -> bool {
        self.class.split_whitespace().any(|c| c == name)
    }
}

impl Element {
    /// First label.
    pub fn label(&self) -> Option<&Label> {
        self.labels.first()
    }
}

/// Drawings of every element carrying `attribute` (e.g. Mermaid's `data-id`), keyed by its
/// value. Elements without visible geometry are omitted.
///
/// # Errors
///
/// When the document is not well-formed XML.
pub fn drawings_by(svg: &str, attribute: &str) -> Result<BTreeMap<String, Drawing>, Error> {
    Ok(
        elements_with(svg, |n| n.attribute(attribute).map(str::to_owned))?
            .into_iter()
            .filter(|(_, e)| !e.drawing.paths.is_empty())
            .map(|(k, e)| (k, e.drawing))
            .collect(),
    )
}

/// The fonts the document's stylesheet declares with their file (`@font-face`).
///
/// # Errors
///
/// When the document is not well-formed XML.
pub fn font_faces(svg: &str) -> Result<Vec<racapetpet_ir::FontFace>, Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document = Document::parse_with_options(svg, options).map_err(|e| Error(e.to_string()))?;
    Ok(css::StyleSheet::from_document(&document)
        .font_faces()
        .to_vec())
}

/// Every element `key` names (first occurrence wins), with its drawing, paint and labels,
/// styles resolved through the document's stylesheet.
///
/// # Errors
///
/// When the document is not well-formed XML.
pub fn elements_with(
    svg: &str,
    key: impl Fn(Node<'_, '_>) -> Option<String>,
) -> Result<BTreeMap<String, Element>, Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document = Document::parse_with_options(svg, options).map_err(|e| Error(e.to_string()))?;
    let sheet = css::StyleSheet::from_document(&document);
    let mut out = BTreeMap::new();
    for node in document.descendants().filter(Node::is_element) {
        let Some(name) = key(node) else {
            continue;
        };
        if out.contains_key(&name) || hidden(&sheet, node) {
            continue;
        }
        let context = Context { sheet: &sheet };
        let mut paths = Vec::new();
        let mut paint = None;
        // An element that is itself a label (edge labels) has no drawing of its own.
        // A keyed shape (an edge's path) is its own drawing, placed by its parent.
        let is_shape = !matches!(node.tag_name().name(), "g" | "svg" | "a" | "switch");
        if is_shape && !is_label(node) {
            context.collect(node, Affine::IDENTITY, &mut paths, &mut paint);
        } else if !is_label(node) {
            for child in node.children() {
                context.collect(child, Affine::IDENTITY, &mut paths, &mut paint);
            }
        }
        let mut labels = Vec::new();
        context.labels(node, &mut labels);
        let frame = if is_shape {
            node.parent_element().map_or(Affine::IDENTITY, absolute)
        } else {
            absolute(node)
        };
        let origin = frame.point(Point::new(0.0, 0.0));
        let parts = if is_shape {
            Vec::new()
        } else {
            context.parts(node)
        };
        out.insert(
            name,
            Element {
                origin,
                drawing: Drawing { paths },
                paint,
                labels,
                parts,
            },
        );
    }
    Ok(out)
}

/// Composed transform from the document root down to `node` (inclusive).
fn absolute(node: Node<'_, '_>) -> Affine {
    node.ancestors()
        .filter(Node::is_element)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .fold(Affine::IDENTITY, |acc, n| match transform_of(n) {
            Some(t) => acc.then(t),
            None => acc,
        })
}

fn transform_of(node: Node<'_, '_>) -> Option<Affine> {
    let mut t = node
        .attribute("transform")
        .and_then(|t| t.parse::<Transform>().ok())
        .map(Affine::from);
    // `<foreignObject>`/`<svg>`/`<use>` position their content with x/y.
    if matches!(node.tag_name().name(), "foreignObject" | "svg" | "use")
        && node.parent().is_some_and(|p| p.is_element())
    {
        let (x, y) = (number(node, "x"), number(node, "y"));
        if x != 0.0 || y != 0.0 {
            let shift = Affine {
                e: x,
                f: y,
                ..Affine::IDENTITY
            };
            t = Some(t.unwrap_or(Affine::IDENTITY).then(shift));
        }
    }
    t
}

fn is_label(node: Node<'_, '_>) -> bool {
    let name = node.tag_name().name();
    if matches!(name, "text" | "foreignObject") {
        return true;
    }
    node.attribute("class")
        .unwrap_or_default()
        .split_whitespace()
        .any(|c| c == "label" || c.ends_with("Label") || c.ends_with("-label"))
}

fn hidden(sheet: &css::StyleSheet, node: Node<'_, '_>) -> bool {
    sheet.specified(node, "display").as_deref() == Some("none")
        || sheet.computed(node, "visibility").as_deref() == Some("hidden")
}

struct Context<'s> {
    sheet: &'s css::StyleSheet,
}

impl Context<'_> {
    /// Whether a subtree is text, definitions or invisible.
    fn skipped(&self, node: Node<'_, '_>) -> bool {
        let name = node.tag_name().name();
        if matches!(
            name,
            "title" | "desc" | "defs" | "style" | "marker" | "clipPath" | "mask"
        ) {
            return true;
        }
        if is_label(node) || hidden(self.sheet, node) {
            return true;
        }
        let zero = |property: &str| {
            self.sheet
                .specified(node, property)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .is_some_and(|v| v == 0.0)
        };
        zero("opacity") || zero("stroke-opacity") && zero("fill-opacity")
    }

    fn collect(
        &self,
        node: Node<'_, '_>,
        parent: Affine,
        out: &mut Vec<OutlinePath>,
        paint: &mut Option<Paint>,
    ) {
        if !node.is_element() || self.skipped(node) {
            return;
        }
        let transform = transform_of(node).map_or(parent, |t| parent.then(t));
        let segments = match node.tag_name().name() {
            "g" | "a" | "switch" => {
                for child in node.children() {
                    self.collect(child, transform, out, paint);
                }
                return;
            }
            "path" => node.attribute("d").map(path_segments).unwrap_or_default(),
            "polygon" | "polyline" => {
                let mut segments = polyline(node.attribute("points").unwrap_or_default());
                if node.tag_name().name() == "polygon" && !segments.is_empty() {
                    segments.push(PathSegment::Close);
                }
                segments
            }
            "line" => {
                let n = |k| number(node, k);
                vec![
                    PathSegment::MoveTo(Point::new(n("x1"), n("y1"))),
                    PathSegment::LineTo(Point::new(n("x2"), n("y2"))),
                ]
            }
            "rect" => {
                let (x, y, w, h) = (
                    number(node, "x"),
                    number(node, "y"),
                    number(node, "width"),
                    number(node, "height"),
                );
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                vec![
                    PathSegment::MoveTo(Point::new(x, y)),
                    PathSegment::LineTo(Point::new(x + w, y)),
                    PathSegment::LineTo(Point::new(x + w, y + h)),
                    PathSegment::LineTo(Point::new(x, y + h)),
                    PathSegment::Close,
                ]
            }
            "circle" => {
                let r = number(node, "r");
                ellipse(number(node, "cx"), number(node, "cy"), r, r)
            }
            "ellipse" => ellipse(
                number(node, "cx"),
                number(node, "cy"),
                number(node, "rx"),
                number(node, "ry"),
            ),
            _ => return,
        };
        let segments = dedupe_rough(segments);
        if segments.len() < 2 {
            return;
        }
        let shape_paint = self.paint(node);
        let open = matches!(node.tag_name().name(), "polyline" | "line");
        let fill = !open && shape_paint.fill.as_deref().is_none_or(is_painted);
        let stroke = shape_paint.stroke.as_deref().is_some_and(is_painted)
            && shape_paint.stroke_width.is_none_or(|w| w > 0.0);
        if !fill && !stroke {
            return;
        }
        if paint.is_none() {
            *paint = Some(shape_paint);
        }
        out.push(OutlinePath {
            segments: segments.into_iter().map(|s| transform.segment(s)).collect(),
            fill,
            stroke,
        });
    }

    fn paint(&self, node: Node<'_, '_>) -> Paint {
        let computed = |property: &str| self.sheet.computed(node, property);
        let dash = computed("stroke-dasharray").and_then(|d| dash_pattern(&d));
        // Opacity is not inherited but multiplies down the tree.
        let opacity = node
            .ancestors()
            .filter(Node::is_element)
            .filter_map(|n| {
                self.sheet
                    .specified(n, "opacity")?
                    .trim()
                    .parse::<f64>()
                    .ok()
            })
            .product::<f64>();
        let shadow = node.ancestors().filter(Node::is_element).any(|n| {
            self.sheet
                .specified(n, "filter")
                .is_some_and(|f| f.contains("shadow"))
        });
        let corner_radius = (node.tag_name().name() == "rect")
            .then(|| self.sheet.specified(node, "rx").and_then(|r| length(&r)))
            .flatten()
            .filter(|r| *r > 0.0);
        Paint {
            corner_radius,
            fill: computed("fill"),
            stroke: computed("stroke"),
            stroke_width: computed("stroke-width").and_then(|w| length(&w)),
            dash,
            opacity: (opacity < 1.0).then_some(opacity),
            shadow,
        }
    }

    /// Classed child groups of `node`, with the absolute bounds of their drawings and labels.
    fn parts(&self, node: Node<'_, '_>) -> Vec<Part> {
        let frame = absolute(node);
        node.children()
            .filter(|c| c.is_element() && c.tag_name().name() == "g" && !hidden(self.sheet, *c))
            .filter_map(|child| {
                let class = child.attribute("class")?.to_owned();
                let mut paths = Vec::new();
                let mut paint = None;
                // Labels are skipped by `collect`: their boxes are added below.
                self.collect(child, frame, &mut paths, &mut paint);
                let mut labels = Vec::new();
                self.labels(child, &mut labels);
                let boxes = Drawing { paths }
                    .bounds()
                    .into_iter()
                    .chain(labels.iter().filter_map(|l| l.bounds));
                let bounds = boxes.reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(
                        x,
                        y,
                        a.right().max(b.right()) - x,
                        a.bottom().max(b.bottom()) - y,
                    )
                })?;
                Some(Part { class, bounds })
            })
            .collect()
    }

    /// Labels under `node` (itself included), in document order.
    fn labels(&self, node: Node<'_, '_>, out: &mut Vec<Label>) {
        for n in node.descendants().filter(Node::is_element) {
            if hidden(self.sheet, n) || n.ancestors().skip(1).any(|a| a.tag_name().name() == "defs")
            {
                continue;
            }
            let label = match n.tag_name().name() {
                "foreignObject" => self.html_label(n),
                // Text inside a foreignObject is HTML, handled above.
                "text" => self.text_label(n),
                _ => None,
            };
            if let Some(label) = label {
                out.push(label);
            }
        }
    }

    fn font(&self, node: Node<'_, '_>, html: bool) -> Font {
        let computed = |property: &str| self.sheet.computed(node, property);
        let weight = computed("font-weight").unwrap_or_default();
        let bold =
            weight == "bold" || weight == "bolder" || weight.parse::<u32>().is_ok_and(|w| w >= 600);
        let align = if html {
            computed("text-align")
        } else {
            computed("text-anchor").map(|a| {
                match a.as_str() {
                    "start" => "left",
                    "end" => "right",
                    _ => "center",
                }
                .to_owned()
            })
        };
        Font {
            family: computed("font-family").map(|f| f.trim_end_matches(';').trim().to_owned()),
            size: self.font_size(node),
            color: computed(if html { "color" } else { "fill" }),
            bold,
            italic: computed("font-style").is_some_and(|s| s == "italic" || s == "oblique"),
            align,
        }
    }

    fn html_label(&self, node: Node<'_, '_>) -> Option<Label> {
        let mut html = String::new();
        let mut text = String::new();
        for child in node.children() {
            html::convert(child, &mut html, &mut text);
        }
        let (html, text) = (html::finish(&html), html::normalize_text(&text));
        if text.is_empty() {
            return None;
        }
        let (w, h) = (number(node, "width"), number(node, "height"));
        let t = absolute(node);
        let top_left = t.point(Point::new(0.0, 0.0));
        let bottom_right = t.point(Point::new(w, h));
        let bounds = (w > 0.0 && h > 0.0).then(|| {
            Rect::new(
                top_left.x,
                top_left.y,
                bottom_right.x - top_left.x,
                bottom_right.y - top_left.y,
            )
        });
        let first_run = node
            .descendants()
            .filter(Node::is_element)
            .find(|n| {
                n.children()
                    .any(|c| c.text().is_some_and(|t| !t.trim().is_empty()))
            })
            .unwrap_or(node);
        let background = first_run
            .ancestors()
            .take_while(|n| *n != node)
            .filter(Node::is_element)
            .filter_map(|n| self.sheet.specified(n, "background-color"))
            .find(|c| color::parse(c).is_some_and(|c| c.a > 0.0));
        Some(Label {
            html,
            text,
            bounds,
            font: self.font(first_run, true),
            background,
            anchor: None,
        })
    }

    /// Font size in pixels, relative sizes (`em`, `%`) resolved against the parent's;
    /// `None` when nothing sets one (the user agent's 16px).
    fn font_size(&self, node: Node<'_, '_>) -> Option<f64> {
        let parent = || node.parent_element().and_then(|p| self.font_size(p));
        let Some(value) = self.sheet.specified(node, "font-size") else {
            return parent();
        };
        let value = value.trim();
        if let Some(factor) = value
            .strip_suffix("em")
            .and_then(|v| v.trim().parse::<f64>().ok())
        {
            return Some(factor * parent().unwrap_or(16.0));
        }
        if let Some(percent) = value
            .strip_suffix('%')
            .and_then(|v| v.trim().parse::<f64>().ok())
        {
            return Some(percent / 100.0 * parent().unwrap_or(16.0));
        }
        length(value).or_else(parent)
    }

    /// Middle of a `<text>`'s first line: its `x`, `y` and `dy`, moved from the baseline it
    /// names to the middle of the em box.
    fn text_anchor(&self, node: Node<'_, '_>) -> Option<Point> {
        let first = node
            .children()
            .find(|c| {
                c.is_element() && c.tag_name().name() == "tspan" && c.attribute("x").is_some()
            })
            .unwrap_or(node);
        let coordinate = |name: &str| {
            first
                .attribute(name)
                .or_else(|| node.attribute(name))
                .and_then(|v| v.split([' ', ',']).next()?.parse::<f64>().ok())
        };
        let (x, y) = (coordinate("x")?, coordinate("y")?);
        let size = self.font_size(node).unwrap_or(16.0);
        let em = |value: &str| -> f64 {
            let value = value.trim();
            value
                .strip_suffix("em")
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| v * size)
                .or_else(|| length(value))
                .unwrap_or(0.0)
        };
        let dy = std::iter::once(node)
            .chain((first != node).then_some(first))
            .filter_map(|n| n.attribute("dy"))
            .map(em)
            .sum::<f64>();
        let baseline = self
            .sheet
            .computed(node, "dominant-baseline")
            .or_else(|| self.sheet.computed(node, "alignment-baseline"))
            .unwrap_or_default();
        let shift = match baseline.as_str() {
            "middle" | "central" => 0.0,
            "hanging" | "text-before-edge" => 0.4 * size,
            // Alphabetic: the middle of lower-case letters sits about 0.35 em above.
            _ => -0.35 * size,
        };
        let point = absolute(node.parent_element()?).point(Point::new(x, y + dy + shift));
        Some(point)
    }

    fn text_label(&self, node: Node<'_, '_>) -> Option<Label> {
        if node
            .ancestors()
            .skip(1)
            .any(|a| a.tag_name().name() == "text")
        {
            return None;
        }
        // One line per `tspan` that starts a line (has x or dy), else the whole text.
        let mut lines: Vec<String> = Vec::new();
        let spans: Vec<Node<'_, '_>> = node
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "tspan")
            .collect();
        if spans.is_empty() {
            lines.push(
                node.descendants()
                    .filter(Node::is_text)
                    .filter_map(|n| n.text())
                    .collect(),
            );
        } else {
            for span in spans {
                let content: String = span
                    .descendants()
                    .filter(Node::is_text)
                    .filter_map(|n| n.text())
                    .collect();
                let new_line = span.attribute("x").is_some() || span.attribute("dy").is_some();
                match lines.last_mut() {
                    Some(last) if !new_line => last.push_str(&content),
                    _ => lines.push(content),
                }
            }
        }
        let lines: Vec<String> = lines
            .iter()
            .map(|l| html::normalize_text(l))
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            return None;
        }
        let html = lines
            .iter()
            .map(|l| html::escape(l))
            .collect::<Vec<_>>()
            .join("<br>");
        Some(Label {
            html,
            text: lines.join("\n"),
            bounds: None,
            anchor: self.text_anchor(node),
            // Styles often target the `tspan`s (`text.actor > tspan`).
            font: self.font(
                node.descendants()
                    .find(|n| n.is_element() && n.tag_name().name() == "tspan")
                    .unwrap_or(node),
                false,
            ),
            background: None,
        })
    }
}

/// The repeating unit of a dash array; `None` for a solid line.
///
/// Mermaid writes patterns sized to the path: a leading `0 0` (or `0 g`, a gap for the start
/// marker), the unit repeated, and a last
/// gap left for the marker (`0 0 2 2 2 2 … 2 4`). A single dash after that `0 0` is a solid
/// line shortened for its marker.
fn dash_pattern(value: &str) -> Option<Vec<f64>> {
    let mut values: Vec<f64> = value
        .split([',', ' '])
        .filter_map(|v| v.trim().trim_end_matches("px").parse().ok())
        .collect();
    if values.len() % 2 == 1 {
        values.extend_from_within(..);
    }
    let pairs: Vec<(f64, f64)> = values.chunks_exact(2).map(|p| (p[0], p[1])).collect();
    let leading = pairs.iter().take_while(|(d, _)| *d == 0.0).count();
    let pairs = &pairs[leading..];
    match pairs {
        [] => None,
        _ if pairs.iter().all(|(_, g)| *g == 0.0) => None,
        [_] if leading > 0 => None,
        [(d, g)] => Some(vec![*d, *g]),
        _ => {
            // The most frequent pair is the unit.
            let mut best = (pairs[0], 0);
            for pair in pairs {
                let count = pairs.iter().filter(|p| *p == pair).count();
                if count > best.1 {
                    best = (*pair, count);
                }
            }
            let ((d, g), count) = best;
            if count >= 2 {
                Some(vec![d, g])
            } else {
                Some(pairs.iter().flat_map(|(d, g)| [*d, *g]).collect())
            }
        }
    }
}

fn is_painted(value: &str) -> bool {
    !matches!(value.trim(), "none" | "transparent")
}

/// CSS length in pixels (`2px`, `1.5`, `12pt`).
fn length(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(points) = value.strip_suffix("pt") {
        return points.trim().parse::<f64>().ok().map(|p| p * 4.0 / 3.0);
    }
    value.trim_end_matches("px").trim().parse().ok()
}

fn number(node: Node<'_, '_>, name: &str) -> f64 {
    node.attribute(name)
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(0.0)
}

fn path_segments(d: &str) -> Vec<PathSegment> {
    SimplifyingPathParser::from(d)
        .map_while(Result::ok)
        .map(|s| match s {
            SimplePathSegment::MoveTo { x, y } => PathSegment::MoveTo(Point::new(x, y)),
            SimplePathSegment::LineTo { x, y } => PathSegment::LineTo(Point::new(x, y)),
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                PathSegment::QuadTo(Point::new(x1, y1), Point::new(x, y))
            }
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => PathSegment::CubicTo(Point::new(x1, y1), Point::new(x2, y2), Point::new(x, y)),
            SimplePathSegment::ClosePath => PathSegment::Close,
        })
        .collect()
}

fn polyline(points: &str) -> Vec<PathSegment> {
    PointsParser::from(points)
        .enumerate()
        .map(|(i, (x, y))| {
            let p = Point::new(x, y);
            if i == 0 {
                PathSegment::MoveTo(p)
            } else {
                PathSegment::LineTo(p)
            }
        })
        .collect()
}

/// Four cubic arcs; `k` is the usual circle approximation constant.
fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<PathSegment> {
    const K: f64 = 0.552_284_749_8;
    if rx <= 0.0 || ry <= 0.0 {
        return Vec::new();
    }
    let (kx, ky) = (rx * K, ry * K);
    let p = Point::new;
    vec![
        PathSegment::MoveTo(p(cx + rx, cy)),
        PathSegment::CubicTo(p(cx + rx, cy + ky), p(cx + kx, cy + ry), p(cx, cy + ry)),
        PathSegment::CubicTo(p(cx - kx, cy + ry), p(cx - rx, cy + ky), p(cx - rx, cy)),
        PathSegment::CubicTo(p(cx - rx, cy - ky), p(cx - kx, cy - ry), p(cx, cy - ry)),
        PathSegment::CubicTo(p(cx + kx, cy - ry), p(cx + rx, cy - ky), p(cx + rx, cy)),
        PathSegment::Close,
    ]
}

/// Hand-drawn renderers stroke every segment twice (`M a C… b M a C… b`); keep one.
fn dedupe_rough(segments: Vec<PathSegment>) -> Vec<PathSegment> {
    let mut subpaths: Vec<Vec<PathSegment>> = Vec::new();
    for segment in segments {
        match segment {
            PathSegment::MoveTo(_) => subpaths.push(vec![segment]),
            _ => match subpaths.last_mut() {
                Some(current) => current.push(segment),
                None => subpaths.push(vec![segment]),
            },
        }
    }
    let ends = |sub: &[PathSegment]| -> Option<(Point, Point)> {
        let PathSegment::MoveTo(start) = *sub.first()? else {
            return None;
        };
        let (PathSegment::LineTo(end)
        | PathSegment::QuadTo(_, end)
        | PathSegment::CubicTo(_, _, end)) = *sub.last()?
        else {
            return None;
        };
        Some((start, end))
    };
    let mut out: Vec<PathSegment> = Vec::new();
    let mut previous: Option<(Point, Point)> = None;
    for sub in subpaths {
        let current = ends(&sub);
        if current.is_some() && current == previous {
            continue;
        }
        previous = current;
        out.extend(sub);
    }
    out
}

/// 2-D affine transform `[a c e; b d f]`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Affine {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// `self` applied after `inner` (outer × inner).
    fn then(self, inner: Self) -> Self {
        Self {
            a: self.a.mul_add(inner.a, self.c * inner.b),
            b: self.b.mul_add(inner.a, self.d * inner.b),
            c: self.a.mul_add(inner.c, self.c * inner.d),
            d: self.b.mul_add(inner.c, self.d * inner.d),
            e: self.a.mul_add(inner.e, self.c.mul_add(inner.f, self.e)),
            f: self.b.mul_add(inner.e, self.d.mul_add(inner.f, self.f)),
        }
    }

    fn point(self, p: Point) -> Point {
        Point::new(
            self.a.mul_add(p.x, self.c.mul_add(p.y, self.e)),
            self.b.mul_add(p.x, self.d.mul_add(p.y, self.f)),
        )
    }

    fn segment(self, s: PathSegment) -> PathSegment {
        match s {
            PathSegment::MoveTo(a) => PathSegment::MoveTo(self.point(a)),
            PathSegment::LineTo(a) => PathSegment::LineTo(self.point(a)),
            PathSegment::QuadTo(c, a) => PathSegment::QuadTo(self.point(c), self.point(a)),
            PathSegment::CubicTo(c1, c2, a) => {
                PathSegment::CubicTo(self.point(c1), self.point(c2), self.point(a))
            }
            PathSegment::Close => PathSegment::Close,
        }
    }
}

impl From<Transform> for Affine {
    fn from(t: Transform) -> Self {
        Self {
            a: t.a,
            b: t.b,
            c: t.c,
            d: t.d,
            e: t.e,
            f: t.f,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg">
      <g data-id="A" transform="translate(100,100)">
        <g transform="translate(-10,-5)">
          <path d="M0 0 L20 0 L20 10 Z" fill="#fff" stroke="none"/>
          <path d="M0 0 L20 0 M0 0 L20 0 M20 0 L20 10" fill="none" stroke="#000"/>
        </g>
        <g class="label"><rect width="5" height="5"/><foreignObject/></g>
        <g stroke-opacity="0" fill-opacity="0"><rect width="9" height="9"/></g>
      </g>
      <g data-id="B"><circle cx="0" cy="0" r="2" style="fill: none; stroke: #333"/></g>
      <g data-id="C"><text>only text</text></g>
    </svg>"##;

    #[test]
    fn reads_drawings_relative_to_the_group() {
        let drawings = drawings_by(SVG, "data-id").unwrap();
        assert_eq!(drawings.keys().collect::<Vec<_>>(), ["A", "B"]);
        let a = &drawings["A"];
        assert_eq!(a.paths.len(), 2);
        assert!(a.paths[0].fill && !a.paths[0].stroke);
        assert!(!a.paths[1].fill && a.paths[1].stroke);
        // The doubled rough stroke keeps one copy of the first segment.
        assert_eq!(a.paths[1].segments.len(), 4);
        assert_eq!(a.bounds(), Some(Rect::new(-10.0, -5.0, 20.0, 10.0)));
        let outline = a.centered(20.0, 10.0);
        assert_eq!(
            outline.paths[0].segments[0],
            PathSegment::MoveTo(Point::new(0.0, 0.0))
        );
        let b = &drawings["B"];
        assert!(!b.paths[0].fill && b.paths[0].stroke);
        assert_eq!(b.bounds(), Some(Rect::new(-2.0, -2.0, 4.0, 4.0)));
    }

    #[test]
    fn resolves_paint_and_labels_through_css() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" id="m">
          <style>#m{font-family:"Trebuchet MS",sans-serif;font-size:16px;fill:#333;}
            #m .node rect{fill:#ECECFF;stroke:#9370DB;stroke-width:1px;}
            #m .dashed rect{stroke-dasharray:3 1;}
            #m .nodeLabel{color:#131300;}
            #m text.t{font-size:12px;text-anchor:start;}</style>
          <g class="node dashed" data-id="A" transform="translate(50,20)" style="filter:drop-shadow(1px 1px 2px #000)">
            <rect x="-30" y="-10" width="60" height="20"/>
            <g class="label" transform="translate(-20,-8)">
              <foreignObject width="40" height="16"><div xmlns="http://www.w3.org/1999/xhtml"><span class="nodeLabel"><p>Hi <b>you</b></p></span></div></foreignObject>
            </g>
          </g>
          <g data-id="B"><text class="t"><tspan x="0">one</tspan><tspan x="0" dy="1em">two</tspan></text></g>
        </svg>"#;
        let elements = elements_with(svg, |n| n.attribute("data-id").map(str::to_owned)).unwrap();
        let a = &elements["A"];
        assert_eq!(a.origin, Point::new(50.0, 20.0));
        let paint = a.paint.as_ref().unwrap();
        assert_eq!(paint.fill.as_deref(), Some("#ECECFF"));
        assert_eq!(paint.stroke.as_deref(), Some("#9370DB"));
        assert_eq!(paint.stroke_width, Some(1.0));
        assert_eq!(paint.dash, Some(vec![3.0, 1.0]));
        assert!(paint.shadow);
        let label = a.label().unwrap();
        assert_eq!(label.html, "Hi <b>you</b>");
        assert_eq!(label.text, "Hi you");
        assert_eq!(label.bounds, Some(Rect::new(30.0, 12.0, 40.0, 16.0)));
        assert_eq!(label.font.color.as_deref(), Some("#131300"));
        assert_eq!(label.background, None);
        assert_eq!(label.font.size, Some(16.0));
        assert_eq!(
            label.font.family.as_deref(),
            Some("\"Trebuchet MS\",sans-serif")
        );
        let b = elements["B"].label().unwrap();
        assert_eq!(b.text, "one\ntwo");
        assert_eq!(b.html, "one<br>two");
        assert_eq!(b.font.size, Some(12.0));
        assert_eq!(b.font.align.as_deref(), Some("left"));
        assert_eq!(b.font.color.as_deref(), Some("#333"));
    }

    #[test]
    fn dash_patterns() {
        assert_eq!(dash_pattern("3"), Some(vec![3.0, 3.0]));
        assert_eq!(dash_pattern("0"), None);
        assert_eq!(dash_pattern("0 0 79.5 4"), None);
        assert_eq!(dash_pattern("0 4 544.27 4"), None);
        assert_eq!(dash_pattern("0 0 2 2 2 2 2 2 2 4"), Some(vec![2.0, 2.0]));
        assert_eq!(dash_pattern("5px, 3px"), Some(vec![5.0, 3.0]));
    }

    #[test]
    fn composes_transforms() {
        let t = Affine::from("translate(10,0) scale(2)".parse::<Transform>().unwrap());
        assert_eq!(t.point(Point::new(1.0, 1.0)), Point::new(12.0, 2.0));
        let nested = Affine::IDENTITY.then(t);
        assert_eq!(nested.point(Point::new(0.0, 0.0)), Point::new(10.0, 0.0));
    }
}
