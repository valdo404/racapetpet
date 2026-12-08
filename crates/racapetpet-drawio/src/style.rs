//! IR → draw.io style strings. Base styles follow draw.io's own shape libraries
//! (`specs/drawio/src/main/webapp/js/diagramly/sidebar/`) so output looks hand-drawn in draw.io.

use std::fmt::Write;

use racapetpet_ir::{Arrow, Edge, LineStyle, Node, Shape, Style};

use crate::num::fmt_num;

/// Ordered `key=value;` list. Keys are appended in insertion order, which keeps output stable.
#[derive(Debug, Default)]
pub(crate) struct StyleBuilder(String);

impl StyleBuilder {
    fn base(base: &str) -> Self {
        Self(base.to_owned())
    }

    fn set(&mut self, key: &str, value: impl std::fmt::Display) -> &mut Self {
        let _ = write!(self.0, "{key}={value};");
        self
    }

    fn finish(self) -> String {
        self.0
    }
}

fn base_shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Rectangle => "rounded=0;whiteSpace=wrap;html=1;",
        Shape::RoundedRectangle => "rounded=1;whiteSpace=wrap;html=1;",
        Shape::Stadium => "rounded=1;arcSize=50;whiteSpace=wrap;html=1;",
        Shape::Ellipse => "ellipse;whiteSpace=wrap;html=1;",
        Shape::Diamond => "rhombus;whiteSpace=wrap;html=1;",
        Shape::Hexagon => {
            "shape=hexagon;perimeter=hexagonPerimeter2;fixedSize=1;whiteSpace=wrap;html=1;"
        }
        Shape::Parallelogram => {
            "shape=parallelogram;perimeter=parallelogramPerimeter;fixedSize=1;whiteSpace=wrap;html=1;"
        }
        Shape::Cylinder => {
            "shape=cylinder3;boundedLbl=1;backgroundOutline=1;size=15;whiteSpace=wrap;html=1;"
        }
        Shape::Container => {
            "swimlane;startSize=23;container=1;collapsible=0;whiteSpace=wrap;html=1;"
        }
        Shape::Text => "text;align=center;verticalAlign=middle;whiteSpace=wrap;html=1;",
        Shape::Subroutine => "shape=process;backgroundOutline=1;whiteSpace=wrap;html=1;",
        Shape::DoubleCircle => "ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;",
        Shape::Trapezoid => {
            "shape=trapezoid;perimeter=trapezoidPerimeter;fixedSize=1;whiteSpace=wrap;html=1;"
        }
        Shape::InvertedTrapezoid => {
            "shape=trapezoid;perimeter=trapezoidPerimeter;fixedSize=1;flipV=1;whiteSpace=wrap;html=1;"
        }
        Shape::ParallelogramLeft => {
            "shape=parallelogram;perimeter=parallelogramPerimeter;fixedSize=1;flipH=1;whiteSpace=wrap;html=1;"
        }
        Shape::Asymmetric => {
            "shape=step;perimeter=stepPerimeter;fixedSize=1;size=15;flipH=1;whiteSpace=wrap;html=1;"
        }
        Shape::Document => "shape=document;boundedLbl=1;whiteSpace=wrap;html=1;",
        Shape::MultiDocument => "shape=mxgraph.flowchart.multi-document;whiteSpace=wrap;html=1;",
        Shape::ManualInput => "shape=manualInput;whiteSpace=wrap;html=1;",
        Shape::Delay => "shape=delay;whiteSpace=wrap;html=1;",
        Shape::InternalStorage => {
            "shape=internalStorage;backgroundOutline=1;whiteSpace=wrap;html=1;"
        }
        Shape::Triangle => "triangle;direction=north;whiteSpace=wrap;html=1;",
        Shape::FlippedTriangle => "triangle;direction=south;whiteSpace=wrap;html=1;",
        Shape::Card => "shape=card;whiteSpace=wrap;html=1;",
        Shape::Tape => "shape=tape;whiteSpace=wrap;html=1;",
        Shape::Collate => "shape=collate;whiteSpace=wrap;html=1;",
        Shape::ForkBar => "rounded=0;fillColor=#000000;strokeColor=none;html=1;",
        Shape::FilledCircle => "ellipse;fillColor=#000000;html=1;",
        Shape::CrossedCircle => "shape=mxgraph.flowchart.summing_function;whiteSpace=wrap;html=1;",
        Shape::Cloud => "ellipse;shape=cloud;whiteSpace=wrap;html=1;",
    }
}

fn apply_common(builder: &mut StyleBuilder, style: &Style, with_fill: bool) {
    if with_fill && let Some(fill) = &style.fill {
        builder.set("fillColor", fill.as_str());
    }
    if let Some(stroke) = &style.stroke {
        builder.set("strokeColor", stroke.as_str());
    }
    if let Some(width) = style.stroke_width {
        builder.set("strokeWidth", fmt_num(width));
    }
    if let Some(color) = &style.font_color {
        builder.set("fontColor", color.as_str());
    }
    // draw.io fontStyle bit mask: 1 bold, 2 italic.
    let font_style = u8::from(style.bold) | (u8::from(style.italic) << 1);
    if font_style != 0 {
        builder.set("fontStyle", font_style);
    }
}

/// Style of a vertex cell.
pub(crate) fn node_style(node: &Node) -> String {
    let mut builder = StyleBuilder::base(base_shape(node.shape));
    apply_common(&mut builder, &node.style, true);
    if node.style.dashed {
        builder.set("dashed", 1);
    }
    builder.finish()
}

/// draw.io marker name and fill flag.
fn marker(arrow: Arrow) -> (&'static str, bool) {
    match arrow {
        Arrow::None => ("none", false),
        Arrow::Open => ("open", false),
        Arrow::Block => ("block", true),
        Arrow::BlockHollow => ("block", false),
        Arrow::Diamond => ("diamondThin", true),
        Arrow::DiamondHollow => ("diamondThin", false),
        Arrow::Circle => ("oval", true),
        Arrow::CircleHollow => ("oval", false),
        Arrow::Cross => ("cross", false),
    }
}

/// Style of an edge cell.
pub(crate) fn edge_style(edge: &Edge) -> String {
    let mut builder = StyleBuilder::base("edgeStyle=none;rounded=0;html=1;");
    if edge.curved {
        builder.set("curved", 1);
    }
    let (end, end_fill) = marker(edge.head);
    let (start, start_fill) = marker(edge.tail);
    builder
        .set("endArrow", end)
        .set("endFill", u8::from(end_fill))
        .set("startArrow", start)
        .set("startFill", u8::from(start_fill));
    match edge.line {
        LineStyle::Solid => {}
        LineStyle::Dashed => {
            builder.set("dashed", 1);
        }
        LineStyle::Dotted => {
            builder.set("dashed", 1).set("dashPattern", "1 4");
        }
    }
    apply_common(&mut builder, &edge.style, false);
    builder.finish()
}

/// Style of a label attached to an edge end; `-1` is the source end, `1` the target end.
pub(crate) fn end_label_style(at_source: bool) -> String {
    let align = if at_source { "left" } else { "right" };
    format!("edgeLabel;resizable=0;html=1;align={align};verticalAlign=bottom;")
}

#[cfg(test)]
mod tests {
    use racapetpet_ir::{Color, Rect};

    use super::*;

    #[test]
    fn node_style_appends_overrides_in_order() {
        let node =
            Node::new("a", Shape::Diamond, "A", Rect::new(0.0, 0.0, 1.0, 1.0)).with_style(Style {
                fill: Color::hex("#fff"),
                stroke: Color::hex("#000"),
                stroke_width: Some(2.0),
                font_color: None,
                bold: true,
                italic: true,
                dashed: true,
            });
        assert_eq!(
            node_style(&node),
            "rhombus;whiteSpace=wrap;html=1;fillColor=#ffffff;strokeColor=#000000;strokeWidth=2;fontStyle=3;dashed=1;"
        );
    }

    #[test]
    fn edge_style_maps_markers_and_lines() {
        let edge = Edge::new("e", "a", "b")
            .with_arrows(Arrow::DiamondHollow, Arrow::BlockHollow)
            .with_line(LineStyle::Dotted);
        assert_eq!(
            edge_style(&edge),
            "edgeStyle=none;rounded=0;html=1;endArrow=block;endFill=0;startArrow=diamondThin;startFill=0;dashed=1;dashPattern=1 4;"
        );
    }
}
