//! Writes [`racapetpet_ir::Diagram`]s as draw.io documents (`.drawio`, the `mxfile` format).
//!
//! Each diagram becomes one page. Node and edge cell ids are derived from IR ids
//! (`n-<id>`, `e-<id>`), so the output is deterministic and diffable.
//!
//! ```
//! use racapetpet_drawio::{Options, write};
//! use racapetpet_ir::{Diagram, DiagramKind, Edge, Node, Rect, Shape};
//!
//! let mut d = Diagram::new(DiagramKind::Flowchart);
//! d.nodes.push(Node::new("a", Shape::Rectangle, "Start", Rect::new(0.0, 0.0, 120.0, 40.0)));
//! d.nodes.push(Node::new("b", Shape::Ellipse, "End", Rect::new(200.0, 0.0, 80.0, 40.0)));
//! d.edges.push(Edge::new("ab", "a", "b"));
//! let xml = write(&[d], &Options::default()).unwrap();
//! assert!(xml.contains(r#"<mxCell id="e-ab""#));
//! ```

mod codec;
mod content;
pub mod font;
mod num;
mod stencil;
mod style;
mod writer;

pub use codec::{compress, decompress};
pub use font::{FontChain, FontResolver};
pub use writer::{Options, write};

/// Why a document could not be written.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The diagram breaks an IR invariant.
    #[error("invalid diagram: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<racapetpet_ir::ValidationError>),
    /// Writing to memory failed.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// A compressed payload could not be decoded.
    #[error("invalid compressed payload: {0}")]
    Payload(String),
}
