//! [`Outline`] → draw.io stencil (`shape=stencil(…)`): the shape's own vector drawing,
//! scaled to the cell and painted with the cell's fill and stroke.

use std::fmt::Write as _;

use racapetpet_ir::{Outline, PathSegment, Point};

use crate::codec::compress;
use crate::num::fmt_num;

/// Stencil XML, as draw.io's "Edit Shape" dialog shows it.
pub(crate) fn stencil_xml(name: &str, outline: &Outline) -> String {
    let mut xml = String::new();
    let _ = write!(
        xml,
        "<shape name=\"{}\" w=\"{}\" h=\"{}\" aspect=\"variable\" strokewidth=\"inherit\"><connections/>",
        escape(name),
        fmt_num(outline.width),
        fmt_num(outline.height)
    );
    let mut paths = outline.paths.iter().filter(|p| !p.segments.is_empty());
    // The background path gets the shadow and the hit area; the rest is foreground.
    let Some(first) = paths.next() else {
        xml.push_str("<foreground/></shape>");
        return xml;
    };
    xml.push_str("<background>");
    write_path(&mut xml, &first.segments);
    xml.push_str("</background><foreground>");
    xml.push_str(paint(first.fill, first.stroke));
    for path in paths {
        write_path(&mut xml, &path.segments);
        xml.push_str(paint(path.fill, path.stroke));
    }
    xml.push_str("</foreground></shape>");
    xml
}

/// `shape=stencil(…)` value: the stencil XML compressed like a draw.io page.
pub(crate) fn stencil_shape(name: &str, outline: &Outline) -> String {
    let xml = stencil_xml(name, outline);
    // Compression only fails on I/O errors of an in-memory buffer.
    compress(&xml).map_or_else(
        |_| "rectangle".to_owned(),
        |data| format!("stencil({data})"),
    )
}

fn paint(fill: bool, stroke: bool) -> &'static str {
    match (fill, stroke) {
        (true, true) => "<fillstroke/>",
        (true, false) => "<fill/>",
        (false, true) => "<stroke/>",
        (false, false) => "",
    }
}

fn write_path(xml: &mut String, segments: &[PathSegment]) {
    let p = |p: Point| (fmt_num(p.x), fmt_num(p.y));
    xml.push_str("<path>");
    for segment in segments {
        let _ = match *segment {
            PathSegment::MoveTo(a) => {
                let (x, y) = p(a);
                write!(xml, "<move x=\"{x}\" y=\"{y}\"/>")
            }
            PathSegment::LineTo(a) => {
                let (x, y) = p(a);
                write!(xml, "<line x=\"{x}\" y=\"{y}\"/>")
            }
            PathSegment::QuadTo(c, a) => {
                let ((x1, y1), (x2, y2)) = (p(c), p(a));
                write!(
                    xml,
                    "<quad x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"/>"
                )
            }
            PathSegment::CubicTo(c1, c2, a) => {
                let ((x1, y1), (x2, y2), (x3, y3)) = (p(c1), p(c2), p(a));
                write!(
                    xml,
                    "<curve x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" x3=\"{x3}\" y3=\"{y3}\"/>"
                )
            }
            PathSegment::Close => write!(xml, "<close/>"),
        };
    }
    xml.push_str("</path>");
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use racapetpet_ir::OutlinePath;

    use super::*;
    use crate::codec::decompress;

    fn triangle() -> Outline {
        Outline {
            width: 10.0,
            height: 20.0,
            paths: vec![
                OutlinePath {
                    segments: vec![
                        PathSegment::MoveTo(Point::new(0.0, 20.0)),
                        PathSegment::LineTo(Point::new(5.0, 0.0)),
                        PathSegment::QuadTo(Point::new(8.0, 10.0), Point::new(10.0, 20.0)),
                        PathSegment::Close,
                    ],
                    fill: true,
                    stroke: false,
                },
                OutlinePath {
                    segments: vec![
                        PathSegment::MoveTo(Point::new(0.0, 0.0)),
                        PathSegment::CubicTo(
                            Point::new(1.0, 1.0),
                            Point::new(2.0, 2.0),
                            Point::new(3.5, 3.0),
                        ),
                    ],
                    fill: false,
                    stroke: true,
                },
            ],
        }
    }

    #[test]
    fn stencil_xml_layout() {
        assert_eq!(
            stencil_xml("tri<1>", &triangle()),
            "<shape name=\"tri&lt;1&gt;\" w=\"10\" h=\"20\" aspect=\"variable\" strokewidth=\"inherit\"><connections/>\
             <background><path><move x=\"0\" y=\"20\"/><line x=\"5\" y=\"0\"/><quad x1=\"8\" y1=\"10\" x2=\"10\" y2=\"20\"/><close/></path></background>\
             <foreground><fill/><path><move x=\"0\" y=\"0\"/><curve x1=\"1\" y1=\"1\" x2=\"2\" y2=\"2\" x3=\"3.5\" y3=\"3\"/></path><stroke/></foreground></shape>"
        );
    }

    #[test]
    fn stencil_shape_round_trips() {
        let shape = stencil_shape("tri", &triangle());
        let data = shape
            .strip_prefix("stencil(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap();
        assert_eq!(decompress(data).unwrap(), stencil_xml("tri", &triangle()));
    }
}
