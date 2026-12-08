//! IR → draw.io style strings. Base styles follow draw.io's own shape libraries
//! (`specs/drawio/src/main/webapp/js/diagramly/sidebar/`) so output looks hand-drawn in draw.io.

use racapetpet_ir::{
    Arrow, C4Kind, CustomShape, DiagramKind, Edge, LifelineKind, LineStyle, Node, Shape, Style,
    TextAlign,
};

use crate::content::header_height;
use crate::font::{self, FontResolver};
use crate::num::fmt_num;
use crate::stencil::stencil_shape;

/// Ordered `key=value;` list. Keys are appended in insertion order, which keeps output stable.
#[derive(Debug, Default)]
pub(crate) struct StyleBuilder(String);

impl StyleBuilder {
    fn base(base: &str) -> Self {
        Self(base.to_owned())
    }

    /// Sets `key`, in place when it is already set (the last value wins, once).
    fn set(&mut self, key: &str, value: impl std::fmt::Display) -> &mut Self {
        let entry = format!("{key}={value};");
        let mut start = 0;
        for part in self.0.split_inclusive(';') {
            if part.split_once('=').is_some_and(|(k, _)| k == key) {
                self.0.replace_range(start..start + part.len(), &entry);
                return self;
            }
            start += part.len();
        }
        self.0.push_str(&entry);
        self
    }

    fn finish(self) -> String {
        self.0
    }
}

fn base_shape(shape: &Shape) -> &'static str {
    #[allow(clippy::match_same_arms)]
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
        Shape::Note => {
            "shape=note;size=14;backgroundOutline=1;whiteSpace=wrap;html=1;fillColor=#fff2cc;strokeColor=#d6b656;"
        }
        Shape::FinalState => "ellipse;html=1;shape=endState;fillColor=#000000;strokeColor=#000000;",
        Shape::Activation => {
            "html=1;points=[];perimeter=orthogonalPerimeter;outlineConnect=0;targetShapes=umlLifeline;portConstraint=eastwest;"
        }
        Shape::Separator => {
            "line;strokeWidth=1;dashed=1;dashPattern=8 4;fillColor=none;labelPosition=center;verticalLabelPosition=bottom;align=left;verticalAlign=top;spacingLeft=6;html=1;"
        }
        Shape::C4Boundary => {
            "rounded=1;whiteSpace=wrap;html=1;dashed=1;arcSize=2;fillColor=none;strokeColor=#666666;fontColor=#333333;labelBackgroundColor=none;align=left;verticalAlign=bottom;spacing=10;dashPattern=8 4;container=1;collapsible=0;"
        }
        // Built in `node_style`.
        Shape::Compartments
        | Shape::Lifeline { .. }
        | Shape::Frame
        | Shape::C4 { .. }
        | Shape::Custom(_) => "",
    }
}

/// Pinned connection points, relative to the node bounds (draw.io `exitX`/`entryX`…).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Constraints {
    pub exit: Option<(f64, f64)>,
    pub entry: Option<(f64, f64)>,
}

fn apply_text(builder: &mut StyleBuilder, style: &Style, fonts: &dyn FontResolver) {
    if let Some(families) = &style.font_family {
        for (key, value) in font::style_entries(fonts, families) {
            builder.set(key, value);
        }
    }
    if let Some(size) = style.font_size {
        builder.set("fontSize", fmt_num(size));
    }
    if let Some(align) = style.text_align {
        builder.set(
            "align",
            match align {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
            },
        );
    }
    if let Some(color) = &style.label_background {
        builder.set("labelBackgroundColor", color.as_str());
    }
}

fn apply_lines(builder: &mut StyleBuilder, style: &Style) {
    if let Some(pattern) = style.dash_pattern.as_ref().filter(|p| !p.is_empty()) {
        // SVG repeats an odd-length list to make it even.
        let mut values: Vec<String> = pattern.iter().map(|v| fmt_num(*v)).collect();
        if values.len() % 2 == 1 {
            values.extend(values.clone());
        }
        builder
            .set("dashed", 1)
            .set("dashPattern", values.join(" "));
    }
    if style.shadow {
        builder.set("shadow", 1);
    }
    if let Some(opacity) = style.opacity {
        builder.set("opacity", fmt_num((opacity * 100.0).clamp(0.0, 100.0)));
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
pub(crate) fn node_style(node: &Node, fonts: &dyn FontResolver) -> String {
    let base = match node.shape {
        Shape::Compartments => format!(
            "swimlane;fontStyle=1;align=center;verticalAlign=top;childLayout=stackLayout;horizontal=1;startSize={};horizontalStack=0;resizeParent=1;resizeParentMax=0;resizeLast=0;collapsible=0;marginBottom=0;whiteSpace=wrap;html=1;",
            fmt_num(header_height(node))
        ),
        Shape::Lifeline { kind, header } => {
            let participant = match kind {
                LifelineKind::Box => "",
                LifelineKind::Actor => "participant=umlActor;",
                LifelineKind::Boundary => "participant=umlBoundary;",
                LifelineKind::Control => "participant=umlControl;",
                LifelineKind::Entity => "participant=umlEntity;",
            };
            let label = if kind == LifelineKind::Box {
                ""
            } else {
                "verticalLabelPosition=bottom;verticalAlign=top;"
            };
            format!(
                "shape=umlLifeline;perimeter=lifelinePerimeter;{participant}{label}whiteSpace=wrap;html=1;container=1;dropTarget=0;collapsible=0;recursiveResize=0;outlineConnect=0;portConstraint=eastwest;newEdgeStyle={{\"curved\":0,\"rounded\":0}};size={header};"
            )
        }
        Shape::Frame => {
            // The operator sits in the tab; size it to the text.
            #[expect(clippy::cast_precision_loss, reason = "short labels")]
            let tab = (node.label.chars().count() as f64)
                .mul_add(7.0, 20.0)
                .max(50.0);
            format!(
                "shape=umlFrame;whiteSpace=wrap;html=1;pointerEvents=0;fillColor=none;width={};height=20;",
                fmt_num(tab)
            )
        }
        Shape::C4 { kind, external } => c4_style(kind, external).to_owned(),
        Shape::Custom(ref custom) => custom_style(custom),
        ref shape => base_shape(shape).to_owned(),
    };
    let mut builder = StyleBuilder::base(&base);
    apply_common(&mut builder, &node.style, true);
    if node.style.dashed {
        builder.set("dashed", 1);
    }
    apply_text(&mut builder, &node.style, fonts);
    apply_lines(&mut builder, &node.style);
    if let Some(radius) = node.style.corner_radius.filter(|r| *r > 0.0) {
        // With absoluteArcSize, draw.io's arcSize is the corner's diameter.
        builder
            .set("rounded", 1)
            .set("absoluteArcSize", 1)
            .set("arcSize", fmt_num(radius * 2.0));
    }
    label_area(&mut builder, node);
    apply_extra(&mut builder, &node.style);
    builder.finish()
}

/// Lays the label out in its source area: spacing from each side of the node, the text
/// centered in what remains. Only for shapes whose label is the cell's own text.
fn label_area(builder: &mut StyleBuilder, node: &Node) {
    let Some(area) = node.label_bounds else {
        return;
    };
    if matches!(
        node.shape,
        Shape::Compartments
            | Shape::Lifeline { .. }
            | Shape::Frame
            | Shape::Separator
            | Shape::C4 { .. }
            | Shape::C4Boundary
            | Shape::Container
    ) {
        return;
    }
    let b = node.bounds;
    let top = area.y - b.y;
    let left = area.x - b.x;
    let bottom = b.bottom() - area.bottom();
    let right = b.right() - area.right();
    builder
        .set("spacing", 0)
        .set("spacingTop", fmt_num(top))
        .set("spacingLeft", fmt_num(left))
        .set("spacingBottom", fmt_num(bottom))
        .set("spacingRight", fmt_num(right));
}

/// Back-end key of [`CustomShape::styles`] and [`Style::extra`].
pub(crate) const BACKEND: &str = "drawio";

/// A custom shape: its draw.io style, else a stencil of its outline, else a rectangle.
fn custom_style(custom: &CustomShape) -> String {
    if let Some(style) = custom.styles.get(BACKEND) {
        let mut style = style.clone();
        if !style.is_empty() && !style.ends_with(';') {
            style.push(';');
        }
        return style;
    }
    match &custom.outline {
        Some(outline) => format!(
            "shape={};whiteSpace=wrap;html=1;",
            stencil_shape(&custom.name, outline)
        ),
        None => base_shape(&Shape::Rectangle).to_owned(),
    }
}

/// Raw draw.io entries; later keys win in draw.io, so they override derived ones.
fn apply_extra(builder: &mut StyleBuilder, style: &Style) {
    for (key, value) in style.extra.get(BACKEND).into_iter().flatten() {
        builder.set(key, value);
    }
}

/// draw.io's C4 library styles (`Sidebar-C4.js`); external elements are grey.
fn c4_style(kind: C4Kind, external: bool) -> &'static str {
    let (internal, outside) = match kind {
        C4Kind::Person => (
            "html=1;fontSize=11;dashed=0;whiteSpace=wrap;fillColor=#083F75;strokeColor=#06315C;fontColor=#ffffff;shape=mxgraph.c4.person2;align=center;",
            "html=1;fontSize=11;dashed=0;whiteSpace=wrap;fillColor=#6C6477;strokeColor=#4D4D4D;fontColor=#ffffff;shape=mxgraph.c4.person2;align=center;",
        ),
        C4Kind::System | C4Kind::Node => (
            "rounded=1;whiteSpace=wrap;html=1;labelBackgroundColor=none;fillColor=#1061B0;fontColor=#ffffff;align=center;arcSize=10;strokeColor=#0D5091;",
            "rounded=1;whiteSpace=wrap;html=1;labelBackgroundColor=none;fillColor=#8C8496;fontColor=#ffffff;align=center;arcSize=10;strokeColor=#736782;",
        ),
        C4Kind::SystemDb => (
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#1061B0;fontColor=#ffffff;align=center;strokeColor=#0D5091;",
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#8C8496;fontColor=#ffffff;align=center;strokeColor=#736782;",
        ),
        C4Kind::SystemQueue => (
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#1061B0;fontColor=#ffffff;align=center;strokeColor=#0D5091;",
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#8C8496;fontColor=#ffffff;align=center;strokeColor=#736782;",
        ),
        C4Kind::Container => (
            "rounded=1;whiteSpace=wrap;html=1;fontSize=11;labelBackgroundColor=none;fillColor=#23A2D9;fontColor=#ffffff;align=center;arcSize=10;strokeColor=#0E7DAD;",
            "rounded=1;whiteSpace=wrap;html=1;fontSize=11;labelBackgroundColor=none;fillColor=#B3B3B3;fontColor=#ffffff;align=center;arcSize=10;strokeColor=#8C8C8C;",
        ),
        C4Kind::ContainerDb => (
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#23A2D9;fontSize=12;fontColor=#ffffff;align=center;strokeColor=#0E7DAD;",
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#B3B3B3;fontSize=12;fontColor=#ffffff;align=center;strokeColor=#8C8C8C;",
        ),
        C4Kind::ContainerQueue => (
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#23A2D9;fontSize=12;fontColor=#ffffff;align=center;strokeColor=#0E7DAD;",
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#B3B3B3;fontSize=12;fontColor=#ffffff;align=center;strokeColor=#8C8C8C;",
        ),
        C4Kind::Component => (
            "rounded=1;whiteSpace=wrap;html=1;labelBackgroundColor=none;fillColor=#63BEF2;fontColor=#ffffff;align=center;arcSize=6;strokeColor=#2086C9;",
            "rounded=1;whiteSpace=wrap;html=1;labelBackgroundColor=none;fillColor=#CCCCCC;fontColor=#ffffff;align=center;arcSize=6;strokeColor=#A6A6A6;",
        ),
        C4Kind::ComponentDb => (
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#63BEF2;fontColor=#ffffff;align=center;strokeColor=#2086C9;",
            "shape=cylinder3;size=15;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#CCCCCC;fontColor=#ffffff;align=center;strokeColor=#A6A6A6;",
        ),
        C4Kind::ComponentQueue => (
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#63BEF2;fontColor=#ffffff;align=center;strokeColor=#2086C9;",
            "shape=cylinder3;size=15;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;rounded=0;labelBackgroundColor=none;fillColor=#CCCCCC;fontColor=#ffffff;align=center;strokeColor=#A6A6A6;",
        ),
    };
    if external { outside } else { internal }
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
        Arrow::ErOne => ("ERmandOne", false),
        Arrow::ErZeroOrOne => ("ERzeroToOne", false),
        Arrow::ErOneOrMore => ("ERoneToMany", false),
        Arrow::ErZeroOrMore => ("ERzeroToMany", false),
    }
}

/// Style of an edge cell.
pub(crate) fn edge_style(
    edge: &Edge,
    kind: &DiagramKind,
    constraints: Constraints,
    fonts: &dyn FontResolver,
) -> String {
    let base = match kind {
        // draw.io's C4 relationship look.
        DiagramKind::C4 => {
            "edgeStyle=none;rounded=0;html=1;fontSize=10;fontColor=#404040;strokeColor=#828282;endSize=14;startSize=14;"
        }
        _ => "edgeStyle=none;rounded=0;html=1;",
    };
    let mut builder = StyleBuilder::base(base);
    // A placed label is centered on its position.
    if edge.label_above && edge.label_position.is_none() {
        builder.set("verticalAlign", "bottom");
    }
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
    if let Some((x, y)) = constraints.exit {
        builder
            .set("exitX", fmt_num4(x))
            .set("exitY", fmt_num4(y))
            .set("exitDx", 0)
            .set("exitDy", 0)
            .set("exitPerimeter", 0);
    }
    if let Some((x, y)) = constraints.entry {
        builder
            .set("entryX", fmt_num4(x))
            .set("entryY", fmt_num4(y))
            .set("entryDx", 0)
            .set("entryDy", 0)
            .set("entryPerimeter", 0);
    }
    apply_common(&mut builder, &edge.style, false);
    apply_text(&mut builder, &edge.style, fonts);
    apply_lines(&mut builder, &edge.style);
    apply_extra(&mut builder, &edge.style);
    builder.finish()
}

/// Style of a label attached to an edge end; `-1` is the source end, `1` the target end.
/// When the label has an exact position its offset points at the label's center.
pub(crate) fn end_label_style(at_source: bool, positioned: bool) -> String {
    if positioned {
        return "edgeLabel;resizable=0;html=1;align=center;verticalAlign=middle;".to_owned();
    }
    let align = if at_source { "left" } else { "right" };
    format!("edgeLabel;resizable=0;html=1;align={align};verticalAlign=bottom;")
}

/// Relative positions need more precision than pixels: 4 decimals.
fn fmt_num4(value: f64) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{rounded}")
}

#[cfg(test)]
mod tests {
    use racapetpet_ir::{Color, Rect};

    use super::*;
    use crate::font::FontChain;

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
                extra: [(
                    BACKEND.to_owned(),
                    [("rounded".to_owned(), "1".to_owned())].into(),
                )]
                .into(),
                ..Style::default()
            });
        assert_eq!(
            node_style(&node, &FontChain::standard()),
            "rhombus;whiteSpace=wrap;html=1;fillColor=#ffffff;strokeColor=#000000;strokeWidth=2;fontStyle=3;dashed=1;rounded=1;"
        );
    }

    #[test]
    fn custom_shapes() {
        let rect = Rect::new(0.0, 0.0, 1.0, 1.0);
        let mut custom = CustomShape::named("bolt");
        let plain = Node::new("a", Shape::Custom(custom.clone()), "A", rect);
        assert_eq!(
            node_style(&plain, &FontChain::standard()),
            "rounded=0;whiteSpace=wrap;html=1;"
        );
        custom.outline = Some(racapetpet_ir::Outline {
            width: 1.0,
            height: 1.0,
            paths: Vec::new(),
        });
        let drawn = Node::new("a", Shape::Custom(custom.clone()), "A", rect);
        assert!(node_style(&drawn, &FontChain::standard()).starts_with("shape=stencil("));
        custom
            .styles
            .insert(BACKEND.to_owned(), "shape=mxgraph.basic.flash".to_owned());
        let native = Node::new("a", Shape::Custom(custom), "A", rect);
        assert_eq!(
            node_style(&native, &FontChain::standard()),
            "shape=mxgraph.basic.flash;"
        );
    }

    #[test]
    fn edge_style_maps_markers_and_lines() {
        let edge = Edge::new("e", "a", "b")
            .with_arrows(Arrow::DiamondHollow, Arrow::BlockHollow)
            .with_line(LineStyle::Dotted);
        assert_eq!(
            edge_style(
                &edge,
                &DiagramKind::Flowchart,
                Constraints::default(),
                &FontChain::standard()
            ),
            "edgeStyle=none;rounded=0;html=1;endArrow=block;endFill=0;startArrow=diamondThin;startFill=0;dashed=1;dashPattern=1 4;"
        );
    }
}
