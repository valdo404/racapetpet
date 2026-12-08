use std::collections::BTreeMap;
use std::fmt;

use crate::geometry::{Point, Rect};
use crate::semantics::{Semantics, Value, kinds};

/// Identifier of a node, unique within a diagram (shared namespace with edges).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub String);

/// Identifier of an edge, unique within a diagram (shared namespace with nodes).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EdgeId(pub String);

macro_rules! id_impls {
    ($t:ident) => {
        impl $t {
            /// The identifier as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl From<&str> for $t {
            fn from(s: &str) -> Self {
                Self(s.to_owned())
            }
        }
        impl From<String> for $t {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}
id_impls!(NodeId);
id_impls!(EdgeId);

/// What the diagram represents; drives back-end conventions (shape libraries, defaults).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagramKind {
    /// Mermaid flowchart, PlantUML activity.
    Flowchart,
    /// Sequence diagram.
    Sequence,
    /// UML class diagram.
    Class,
    /// State machine.
    State,
    /// Entity-relationship diagram.
    EntityRelationship,
    /// Component, use case or deployment diagram.
    Component,
    /// C4 model diagram.
    C4,
    /// Anything else, named by the front end.
    Other(String),
}

/// Language a diagram was converted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceLanguage {
    /// Mermaid.
    Mermaid,
    /// `PlantUML`.
    PlantUml,
}

/// Original source text, kept so back ends can embed it for re-editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRef {
    /// Source language.
    pub language: SourceLanguage,
    /// Source text, verbatim.
    pub text: String,
}

/// How a node is drawn. What it *is* lives in [`Node::semantics`]; a shape the IR does not
/// name is a [`Shape::Custom`].
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Plain rectangle.
    Rectangle,
    /// Rectangle with rounded corners.
    RoundedRectangle,
    /// Rectangle with fully rounded ends.
    Stadium,
    /// Ellipse (a circle when width equals height).
    Ellipse,
    /// Decision diamond.
    Diamond,
    /// Hexagon.
    Hexagon,
    /// Parallelogram.
    Parallelogram,
    /// Database cylinder.
    Cylinder,
    /// Titled group that contains other nodes (subgraph, package, boundary…).
    Container,
    /// Text without outline.
    Text,
    /// Rectangle with doubled vertical sides (predefined process, subroutine).
    Subroutine,
    /// Two concentric circles (stop, final state).
    DoubleCircle,
    /// Trapezoid, wide base at the bottom.
    Trapezoid,
    /// Trapezoid, wide base at the top (manual operation).
    InvertedTrapezoid,
    /// Parallelogram leaning left.
    ParallelogramLeft,
    /// Flag-like asymmetric shape (Mermaid `>text]`).
    Asymmetric,
    /// Document with a wavy bottom.
    Document,
    /// Stack of documents.
    MultiDocument,
    /// Rectangle with a sloped top (manual input).
    ManualInput,
    /// Half-rounded rectangle (delay).
    Delay,
    /// Rectangle with an inner frame corner (internal storage).
    InternalStorage,
    /// Triangle pointing up (extract).
    Triangle,
    /// Triangle pointing down (merge, manual file).
    FlippedTriangle,
    /// Rectangle with a cut corner (card).
    Card,
    /// Wavy band (paper tape).
    Tape,
    /// Hourglass (collate).
    Collate,
    /// Filled bar (fork/join).
    ForkBar,
    /// Small filled circle (junction, initial state).
    FilledCircle,
    /// Circle with a cross (summary).
    CrossedCircle,
    /// Cloud.
    Cloud,
    /// Sticky note with a folded corner.
    Note,
    /// Bull's-eye (UML final state).
    FinalState,
    /// Box with a header and compartments ([`Detail::Compartments`]): UML class, ER entity.
    Compartments,
    /// Sequence-diagram participant: header box (or stick figure) and a dashed life line
    /// down to the bottom of the bounds. A container for its activations.
    Lifeline {
        /// Header figure.
        kind: LifelineKind,
        /// Height of the header in pixels.
        header: u32,
    },
    /// Activation bar on a life line.
    Activation,
    /// Combined fragment (`loop`, `alt`, `opt`…); the label is the operator, drawn in the tab.
    Frame,
    /// Dashed horizontal divider (fragment operand, concurrent region); label below the line.
    Separator,
    /// C4 model element; name in the label, the rest in [`Detail::C4`].
    C4 {
        /// Element kind.
        kind: C4Kind,
        /// Outside the system being described.
        external: bool,
    },
    /// C4 boundary (enterprise, system, container); a container.
    C4Boundary,
    /// Any other outline, drawn from a back-end style or from its own geometry.
    Custom(CustomShape),
}

impl Shape {
    /// Whether nodes may have this node as parent.
    pub fn is_container(&self) -> bool {
        matches!(
            self,
            Shape::Container | Shape::Lifeline { .. } | Shape::C4Boundary
        )
    }
}

/// A shape outside the IR's vocabulary.
///
/// Back ends use, in order: their own style for it ([`CustomShape::styles`]), its
/// [`Outline`], then a plain rectangle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CustomShape {
    /// Source name of the shape (`bolt`, `braces`…).
    pub name: String,
    /// Native styles per back end (`"drawio"` → `shape=mxgraph.basic.flash`…).
    pub styles: BTreeMap<String, String>,
    /// Vector outline, when the source renderer provides one.
    pub outline: Option<Outline>,
}

impl CustomShape {
    /// A named custom shape without styles or outline.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

/// Vector drawing of a shape in its own `width` × `height` box, scaled to the node bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Width of the drawing box.
    pub width: f64,
    /// Height of the drawing box.
    pub height: f64,
    /// Paths, painted in order.
    pub paths: Vec<OutlinePath>,
}

/// One path of an [`Outline`].
#[derive(Debug, Clone, PartialEq)]
pub struct OutlinePath {
    /// Segments, absolute coordinates in the outline box.
    pub segments: Vec<PathSegment>,
    /// Painted with the node fill.
    pub fill: bool,
    /// Painted with the node stroke.
    pub stroke: bool,
}

/// Path command, absolute coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSegment {
    /// Starts a sub-path.
    MoveTo(Point),
    /// Straight line.
    LineTo(Point),
    /// Quadratic Bézier curve: control point, end.
    QuadTo(Point, Point),
    /// Cubic Bézier curve: two control points, end.
    CubicTo(Point, Point, Point),
    /// Closes the sub-path.
    Close,
}

/// Header of a sequence-diagram life line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LifelineKind {
    /// Labelled box.
    #[default]
    Box,
    /// Stick figure.
    Actor,
    /// UML boundary symbol.
    Boundary,
    /// UML control symbol.
    Control,
    /// UML entity symbol.
    Entity,
}

/// C4 element kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum C4Kind {
    /// Person.
    Person,
    /// Software system.
    System,
    /// Software system, as a database.
    SystemDb,
    /// Software system, as a queue.
    SystemQueue,
    /// Container.
    Container,
    /// Container, as a database.
    ContainerDb,
    /// Container, as a queue.
    ContainerQueue,
    /// Component.
    Component,
    /// Component, as a database.
    ComponentDb,
    /// Component, as a queue.
    ComponentQueue,
    /// Deployment node.
    Node,
}

/// One line of text with inline emphasis.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextLine {
    /// Plain text.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic (UML abstract).
    pub italic: bool,
    /// Underlined (UML static, primary key).
    pub underline: bool,
}

impl TextLine {
    /// Plain line without emphasis.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

/// Content beyond the label, for semantic shapes.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Detail {
    /// Nothing more than the label.
    #[default]
    None,
    /// Header (stereotype above the label) and compartments of lines, top to bottom.
    Compartments {
        /// Stereotype without guillemets (`interface`, `abstract`…).
        stereotype: Option<String>,
        /// Compartments; an empty one is still drawn.
        sections: Vec<Vec<TextLine>>,
        /// Where the source drew them; `None` lets the back end stack them evenly.
        layout: Option<CompartmentLayout>,
    },
    /// C4 element or boundary text.
    C4 {
        /// Type shown in brackets (`Person`, `Container`, `System Boundary`…).
        type_label: String,
        /// Technology.
        technology: Option<String>,
        /// Description.
        description: Option<String>,
    },
}

/// Visual overrides; `None` means "back-end default".
#[derive(Debug, Clone, Default, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent toggles, as in draw.io and CSS"
)]
pub struct Style {
    /// Fill color.
    pub fill: Option<Color>,
    /// Stroke color.
    pub stroke: Option<Color>,
    /// Stroke width in pixels.
    pub stroke_width: Option<f64>,
    /// Text color.
    pub font_color: Option<Color>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Dashed outline (nodes; edges use [`LineStyle`]).
    pub dashed: bool,
    /// Exact dash pattern (dash, gap…) in pixels; refines `dashed` / [`LineStyle`].
    pub dash_pattern: Option<Vec<f64>>,
    /// CSS `font-family` list, most preferred first (`"Recursive Variable", arial,
    /// sans-serif`); back-ends pick the family they can draw.
    pub font_family: Option<String>,
    /// Font size in pixels.
    pub font_size: Option<f64>,
    /// Horizontal text alignment.
    pub text_align: Option<TextAlign>,
    /// Corner radius in pixels (rounded rectangles).
    pub corner_radius: Option<f64>,
    /// Drop shadow.
    pub shadow: bool,
    /// Opacity, 0–1.
    pub opacity: Option<f64>,
    /// Background behind the label text (edge labels).
    pub label_background: Option<Color>,
    /// Raw, back-end specific entries passed through as they are, keyed by back end
    /// (`"drawio"` → `{"rounded": "1"}`); they override what the writer derives.
    pub extra: BTreeMap<String, BTreeMap<String, String>>,
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// Left.
    Left,
    /// Centered.
    Center,
    /// Right.
    Right,
}

/// A CSS-style hex color, `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Color(String);

impl Color {
    /// Parses `#rgb` or `#rrggbb` (case-insensitive) into the normalized `#rrggbb` form.
    pub fn hex(s: &str) -> Option<Self> {
        let digits = s.strip_prefix('#')?;
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let full = match digits.len() {
            3 => digits.chars().flat_map(|c| [c, c]).collect(),
            6 => digits.to_owned(),
            _ => return None,
        };
        Some(Self(format!("#{}", full.to_ascii_lowercase())))
    }

    /// The normalized `#rrggbb` text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Exact placement of a compartment box's parts, relative to the node's top-left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct CompartmentLayout {
    /// Y of the divider above each section (the first one closes the header).
    pub dividers: Vec<f64>,
    /// Text box of each row, per section.
    pub rows: Vec<Vec<Rect>>,
}

/// A shape placed on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Unique identifier.
    pub id: NodeId,
    /// Enclosing container, if any. Its bounds should contain this node's.
    pub parent: Option<NodeId>,
    /// Outline.
    pub shape: Shape,
    /// Plain-text label; `\n` separates lines.
    pub label: String,
    /// The label as rendered by the source, with inline formatting: a small XHTML subset
    /// (`b`, `i`, `u`, `s`, `sub`, `sup`, `br`, `div`, `span style`, `a`, `code`). Back ends
    /// that cannot render it use [`Node::label`].
    pub markup: Option<String>,
    /// Absolute area the label is laid out in (wrapping width, offset from the center).
    pub label_bounds: Option<Rect>,
    /// Absolute bounds.
    pub bounds: Rect,
    /// Visual overrides.
    pub style: Style,
    /// Content beyond the label.
    pub detail: Detail,
    /// What the node is.
    pub semantics: Semantics,
}

impl Node {
    /// Creates a top-level node with the default style.
    pub fn new(
        id: impl Into<NodeId>,
        shape: Shape,
        label: impl Into<String>,
        bounds: Rect,
    ) -> Self {
        Self {
            id: id.into(),
            parent: None,
            shape,
            label: label.into(),
            markup: None,
            label_bounds: None,
            bounds,
            style: Style::default(),
            detail: Detail::None,
            semantics: Semantics::new(kinds::NODE),
        }
    }

    /// Sets the semantics.
    #[must_use]
    pub fn with_semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = semantics;
        self
    }

    /// Sets the enclosing container.
    #[must_use]
    pub fn in_container(mut self, parent: impl Into<NodeId>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    /// Sets the style.
    #[must_use]
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Sets the detail.
    #[must_use]
    pub fn with_detail(mut self, detail: Detail) -> Self {
        self.detail = detail;
        self
    }
}

/// Arrow head drawn at an edge end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrow {
    /// No marker.
    #[default]
    None,
    /// Open "V" arrow.
    Open,
    /// Filled triangle.
    Block,
    /// Hollow triangle (UML generalization).
    BlockHollow,
    /// Filled diamond (UML composition).
    Diamond,
    /// Hollow diamond (UML aggregation).
    DiamondHollow,
    /// Filled circle.
    Circle,
    /// Hollow circle.
    CircleHollow,
    /// Cross.
    Cross,
    /// ER: exactly one (`||`).
    ErOne,
    /// ER: zero or one (`|o`).
    ErZeroOrOne,
    /// ER: one or more (`|{`).
    ErOneOrMore,
    /// ER: zero or more (`o{`).
    ErZeroOrMore,
}

/// Stroke pattern of an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineStyle {
    /// Continuous line.
    #[default]
    Solid,
    /// Dashed line.
    Dashed,
    /// Dotted line.
    Dotted,
}

/// A connector between two nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Unique identifier.
    pub id: EdgeId,
    /// Node the edge starts from.
    pub source: NodeId,
    /// Node the edge ends at.
    pub target: NodeId,
    /// Intermediate bend points, absolute, endpoints excluded.
    pub waypoints: Vec<Point>,
    /// Exact start point on the source outline, absolute; `None` lets the back end choose.
    pub source_point: Option<Point>,
    /// Exact end point on the target outline, absolute.
    pub target_point: Option<Point>,
    /// Label at the middle of the edge.
    pub label: Option<String>,
    /// Rich form of [`Edge::label`] (see [`Node::markup`]).
    pub markup: Option<String>,
    /// Center of the middle label, absolute; `None` = middle of the path.
    pub label_position: Option<Point>,
    /// Center of the source-end label, absolute.
    pub source_label_position: Option<Point>,
    /// Center of the target-end label, absolute.
    pub target_label_position: Option<Point>,
    /// Label near the source end (multiplicity, role…).
    pub source_label: Option<String>,
    /// Label near the target end.
    pub target_label: Option<String>,
    /// Marker at the source end.
    pub tail: Arrow,
    /// Marker at the target end.
    pub head: Arrow,
    /// Stroke pattern.
    pub line: LineStyle,
    /// Smooth the path through its waypoints instead of drawing straight segments.
    pub curved: bool,
    /// Put the middle label above the line instead of on it (sequence messages).
    pub label_above: bool,
    /// Visual overrides (fill is ignored).
    pub style: Style,
    /// What the edge is.
    pub semantics: Semantics,
}

impl Edge {
    /// Creates a solid edge with a filled arrow head and no labels.
    pub fn new(
        id: impl Into<EdgeId>,
        source: impl Into<NodeId>,
        target: impl Into<NodeId>,
    ) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            target: target.into(),
            waypoints: Vec::new(),
            source_point: None,
            target_point: None,
            label: None,
            markup: None,
            label_position: None,
            source_label_position: None,
            target_label_position: None,
            source_label: None,
            target_label: None,
            tail: Arrow::None,
            head: Arrow::Block,
            line: LineStyle::Solid,
            curved: false,
            label_above: false,
            style: Style::default(),
            semantics: Semantics::new(kinds::EDGE),
        }
    }

    /// Sets the semantics.
    #[must_use]
    pub fn with_semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = semantics;
        self
    }

    /// Sets the middle label.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the end labels.
    #[must_use]
    pub fn with_end_labels(
        mut self,
        source: Option<impl Into<String>>,
        target: Option<impl Into<String>>,
    ) -> Self {
        self.source_label = source.map(Into::into);
        self.target_label = target.map(Into::into);
        self
    }

    /// Sets the end markers.
    #[must_use]
    pub fn with_arrows(mut self, tail: Arrow, head: Arrow) -> Self {
        self.tail = tail;
        self.head = head;
        self
    }

    /// Sets the stroke pattern.
    #[must_use]
    pub fn with_line(mut self, line: LineStyle) -> Self {
        self.line = line;
        self
    }

    /// Smooths the path through the waypoints.
    #[must_use]
    pub fn curved(mut self, curved: bool) -> Self {
        self.curved = curved;
        self
    }

    /// Sets the bend points.
    #[must_use]
    pub fn with_waypoints(mut self, waypoints: Vec<Point>) -> Self {
        self.waypoints = waypoints;
        self
    }
}

/// A font the source declares with its file (`@font-face`), so viewers can load it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    /// Family name, as `font-family` lists name it.
    pub family: String,
    /// URL of the font file (`https:`, `data:`…).
    pub source: String,
}

/// One diagram: what a single draw.io page shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    /// What the diagram represents.
    pub kind: DiagramKind,
    /// Title, used as page name.
    pub title: Option<String>,
    /// Nodes; containers may appear in any order relative to their children.
    pub nodes: Vec<Node>,
    /// Edges.
    pub edges: Vec<Edge>,
    /// Original source.
    pub source: Option<SourceRef>,
    /// Diagram-wide properties (direction, autonumbering, theme…).
    pub properties: BTreeMap<String, Value>,
    /// Fonts the source declares (`@font-face`), loaded before any other.
    pub fonts: Vec<FontFace>,
}

impl Diagram {
    /// Creates an empty diagram.
    pub fn new(kind: DiagramKind) -> Self {
        Self {
            kind,
            title: None,
            nodes: Vec::new(),
            edges: Vec::new(),
            source: None,
            properties: BTreeMap::new(),
            fonts: Vec::new(),
        }
    }

    /// Looks a node up by id.
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| &n.id == id)
    }

    /// Bounds of all nodes and waypoints, if the diagram is not empty.
    pub fn bounds(&self) -> Option<Rect> {
        let nodes = self.nodes.iter().map(|n| n.bounds);
        let points = self
            .edges
            .iter()
            .flat_map(|e| e.waypoints.iter().copied())
            .map(|p| Rect::new(p.x, p.y, 0.0, 0.0));
        nodes.chain(points).reduce(|a, b| a.union(&b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_parsing() {
        assert_eq!(Color::hex("#ABC").unwrap().as_str(), "#aabbcc");
        assert_eq!(Color::hex("#12aB9f").unwrap().as_str(), "#12ab9f");
        assert!(Color::hex("12ab9f").is_none());
        assert!(Color::hex("#12ab9").is_none());
        assert!(Color::hex("#ggg").is_none());
    }

    #[test]
    fn bounds_include_waypoints() {
        let mut d = Diagram::new(DiagramKind::Flowchart);
        d.nodes.push(Node::new(
            "a",
            Shape::Rectangle,
            "A",
            Rect::new(0.0, 0.0, 10.0, 10.0),
        ));
        d.nodes.push(Node::new(
            "b",
            Shape::Rectangle,
            "B",
            Rect::new(50.0, 0.0, 10.0, 10.0),
        ));
        d.edges
            .push(Edge::new("e", "a", "b").with_waypoints(vec![Point::new(30.0, 40.0)]));
        assert_eq!(d.bounds(), Some(Rect::new(0.0, 0.0, 60.0, 40.0)));
        assert_eq!(Diagram::new(DiagramKind::Class).bounds(), None);
    }
}
