//! Vector outlines of diagram elements, read from the SVG a source renderer produced.
//!
//! Used when a shape has no counterpart in the target: its exact drawing is kept instead
//! of a placeholder. Text (`<text>`, `<foreignObject>`, label groups) and invisible parts
//! are left out; the label stays a separate, editable cell.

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

/// Drawings of every element carrying `attribute` (e.g. Mermaid's `data-id`), keyed by its
/// value. Elements without visible geometry are omitted.
///
/// # Errors
///
/// When the document is not well-formed XML.
pub fn drawings_by(svg: &str, attribute: &str) -> Result<BTreeMap<String, Drawing>, Error> {
    let document = Document::parse(svg).map_err(|e| Error(e.to_string()))?;
    let mut out = BTreeMap::new();
    for node in document.descendants().filter(Node::is_element) {
        let Some(key) = node.attribute(attribute) else {
            continue;
        };
        let mut paths = Vec::new();
        for child in node.children() {
            collect(child, Affine::IDENTITY, &mut paths);
        }
        if !paths.is_empty() {
            out.entry(key.to_owned()).or_insert(Drawing { paths });
        }
    }
    Ok(out)
}

/// Whether a subtree is text or invisible.
fn skipped(node: Node<'_, '_>) -> bool {
    let name = node.tag_name().name();
    if matches!(
        name,
        "text" | "foreignObject" | "title" | "desc" | "defs" | "style"
    ) {
        return true;
    }
    let classes = node.attribute("class").unwrap_or_default();
    if classes
        .split_whitespace()
        .any(|c| c == "label" || c.ends_with("Label"))
    {
        return true;
    }
    let zero = |name: &str| attribute(node, name).is_some_and(|v| v.trim() == "0");
    zero("opacity")
        || zero("stroke-opacity") && zero("fill-opacity")
        || attribute(node, "display") == Some("none")
        || attribute(node, "visibility") == Some("hidden")
}

/// Attribute or inline `style` declaration.
fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    if let Some(style) = node.attribute("style") {
        for declaration in style.split(';') {
            if let Some((key, value)) = declaration.split_once(':')
                && key.trim() == name
            {
                return Some(value.trim());
            }
        }
    }
    node.attribute(name)
}

/// Fill/stroke as inherited down the tree: `None` = not set.
fn painted(node: Node<'_, '_>, name: &str) -> Option<bool> {
    node.ancestors()
        .filter(Node::is_element)
        .find_map(|n| attribute(n, name))
        .map(|v| v != "none" && v != "transparent")
}

fn collect(node: Node<'_, '_>, parent: Affine, out: &mut Vec<OutlinePath>) {
    if !node.is_element() || skipped(node) {
        return;
    }
    let transform = node
        .attribute("transform")
        .and_then(|t| t.parse::<Transform>().ok())
        .map_or(parent, |t| parent.then(Affine::from(t)));
    let segments = match node.tag_name().name() {
        "g" | "a" | "switch" => {
            for child in node.children() {
                collect(child, transform, out);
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
    let open = matches!(node.tag_name().name(), "polyline" | "line");
    let fill = !open && painted(node, "fill").unwrap_or(true);
    let stroke_width_zero = node
        .ancestors()
        .filter(Node::is_element)
        .find_map(|n| attribute(n, "stroke-width"))
        .is_some_and(|w| {
            w.trim_end_matches("px")
                .parse::<f64>()
                .is_ok_and(|w| w == 0.0)
        });
    let stroke = painted(node, "stroke").unwrap_or(true) && !stroke_width_zero;
    if !fill && !stroke {
        return;
    }
    out.push(OutlinePath {
        segments: segments.into_iter().map(|s| transform.segment(s)).collect(),
        fill,
        stroke,
    });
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
      <g data-id="B"><circle cx="0" cy="0" r="2" style="fill: none"/></g>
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
    fn composes_transforms() {
        let t = Affine::from("translate(10,0) scale(2)".parse::<Transform>().unwrap());
        assert_eq!(t.point(Point::new(1.0, 1.0)), Point::new(12.0, 2.0));
        let nested = Affine::IDENTITY.then(t);
        assert_eq!(nested.point(Point::new(0.0, 0.0)), Point::new(10.0, 0.0));
    }
}
