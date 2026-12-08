use racapetpet_ir::{
    Arrow, Color, Diagram, DiagramKind, Edge, LineStyle, Node, Point, Rect, Shape, Style,
};

/// A small flowchart exercising every M0 feature: shapes, a container, styles, labels with
/// markup and line breaks, end labels, bend points, negative coordinates.
pub fn sample() -> Diagram {
    let mut d = Diagram::new(DiagramKind::Flowchart);
    d.title = Some("M0 sample".into());
    d.nodes = vec![
        Node::new(
            "start",
            Shape::Stadium,
            "Start",
            Rect::new(-40.0, 0.0, 120.0, 40.0),
        ),
        Node::new(
            "check",
            Shape::Diamond,
            "x < 10 && ok?",
            Rect::new(-50.0, 80.0, 140.0, 80.0),
        ),
        Node::new(
            "group",
            Shape::Container,
            "Worker",
            Rect::new(160.0, 60.0, 220.0, 200.0),
        ),
        Node::new(
            "work",
            Shape::Rectangle,
            "Process\nitem",
            Rect::new(190.0, 100.0, 160.0, 50.0),
        )
        .in_container("group")
        .with_style(Style {
            fill: Color::hex("#dae8fc"),
            stroke: Color::hex("#6c8ebf"),
            ..Style::default()
        }),
        Node::new(
            "db",
            Shape::Cylinder,
            "Store",
            Rect::new(220.0, 180.0, 100.0, 60.0),
        )
        .in_container("group"),
        Node::new(
            "end",
            Shape::Ellipse,
            "Été ✓",
            Rect::new(-10.0, 300.0, 60.0, 60.0),
        )
        .with_style(Style {
            bold: true,
            ..Style::default()
        }),
    ];
    d.edges = vec![
        Edge::new("e1", "start", "check"),
        Edge::new("e2", "check", "work").with_label("yes"),
        Edge::new("e3", "work", "db")
            .with_arrows(Arrow::DiamondHollow, Arrow::Open)
            .with_end_labels(Some("1"), Some("0..*")),
        Edge::new("e4", "check", "end")
            .with_label("no")
            .with_line(LineStyle::Dashed)
            .with_waypoints(vec![Point::new(-80.0, 120.0), Point::new(-80.0, 330.0)]),
        Edge::new("e5", "db", "end").with_line(LineStyle::Dotted),
    ];
    d
}
