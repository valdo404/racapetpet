//! Source-independent, positioned diagram IR.
//!
//! Every front end (Mermaid, PlantUML) lowers into this model after layout, and every back end
//! (draw.io today) reads from it. Coordinates are absolute pixels, origin top-left, y pointing
//! down, like draw.io; the writer turns them into parent-relative geometry.

mod geometry;
mod model;
mod validate;

pub use geometry::{Point, Rect};
pub use model::{
    Arrow, Color, Diagram, DiagramKind, Edge, EdgeId, LineStyle, Node, NodeId, Shape,
    SourceLanguage, SourceRef, Style,
};
pub use validate::ValidationError;
