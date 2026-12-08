//! Source-independent, positioned diagram IR.
//!
//! Each element has two faces: [`Semantics`] (what it is, open vocabulary) and a drawing
//! ([`Shape`], bounds, [`Style`]).
//!
//! Every front end (Mermaid, PlantUML) lowers into this model after layout, and every back end
//! (draw.io today) reads from it. Coordinates are absolute pixels, origin top-left, y pointing
//! down, like draw.io; the writer turns them into parent-relative geometry.

mod geometry;
mod model;
mod semantics;
mod validate;

pub use geometry::{Point, Rect};
pub use model::{
    Arrow, C4Kind, Color, CompartmentLayout, CustomShape, Detail, Diagram, DiagramKind, Edge,
    EdgeId, FontFace, LifelineKind, LineStyle, Node, NodeId, Outline, OutlinePath, PathSegment,
    Shape, SourceLanguage, SourceRef, Style, TextAlign, TextLine,
};
pub use semantics::{Kind, Semantics, Value, kinds};
pub use validate::ValidationError;
