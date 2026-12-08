//! Lowers Mermaid diagrams into [`racapetpet_ir::Diagram`]s: flowchart, class, state,
//! entity-relationship, sequence and C4.
//!
//! [merman](https://github.com/Latias94/merman) parses and lays the source out (Mermaid 12.4.1
//! semantics, dagre layout, deterministic text measurement). Its layout snapshot carries the
//! semantic model and the geometry of one operation; this crate reads both and joins them by id.
//!
//! ```
//! let conversion = racapetpet_mermaid::convert("flowchart LR\n  A[Start] --> B{Ok?}").unwrap();
//! assert_eq!(conversion.diagram.nodes.len(), 2);
//! assert_eq!(conversion.diagram.edges.len(), 1);
//! ```

mod c4;
mod class;
mod css;
mod er;
mod flowchart;
mod label;
mod props;
mod render;
mod sequence;
mod snapshot;
mod state;

use racapetpet_ir::{Diagram, SourceLanguage, SourceRef};

/// A converted diagram and what could not be represented faithfully.
#[derive(Debug, Clone)]
pub struct Conversion {
    /// The diagram, positioned.
    pub diagram: Diagram,
    /// Human-readable notes about approximations and dropped features.
    pub warnings: Vec<String>,
}

/// Why a source could not be converted.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// merman rejected the source or failed to lay it out.
    #[error("mermaid: {0}")]
    Mermaid(String),
    /// The source contains no Mermaid diagram.
    #[error("no Mermaid diagram found")]
    NoDiagram,
    /// The diagram type has no native conversion yet.
    #[error("diagram type `{0}` is not supported yet")]
    Unsupported(String),
    /// merman's snapshot did not have the expected shape.
    #[error("unexpected layout snapshot: {0}")]
    Snapshot(String),
}

/// Parses, lays out and lowers one Mermaid diagram.
///
/// # Errors
///
/// See [`Error`].
pub fn convert(source: &str) -> Result<Conversion, Error> {
    let snapshot = snapshot::Snapshot::render(source)?;
    let mut conversion = match snapshot.meta.diagram_type.as_str() {
        "flowchart-v2" | "flowchart" | "graph" => flowchart::lower(&snapshot)?,
        "classDiagram" | "class" => class::lower(&snapshot)?,
        "stateDiagram" | "state" => state::lower(&snapshot)?,
        "er" | "erDiagram" => er::lower(&snapshot)?,
        "sequence" | "sequenceDiagram" => sequence::lower(&snapshot)?,
        "c4" => c4::lower(&snapshot)?,
        other => return Err(Error::Unsupported(other.to_owned())),
    };
    conversion.diagram.title = snapshot.meta.title.clone().filter(|t| !t.is_empty());
    // Fonts the rendering declares with their file, for the viewer to load.
    if let Ok(svg) = snapshot.svg() {
        conversion.diagram.fonts = racapetpet_svg::font_faces(&svg).unwrap_or_default();
    }
    conversion.diagram.source = Some(SourceRef {
        language: SourceLanguage::Mermaid,
        text: source.to_owned(),
    });
    Ok(conversion)
}

/// The SVG Mermaid renders for `source`: the reference the conversion reproduces.
///
/// # Errors
///
/// See [`Error`].
pub fn render_svg(source: &str) -> Result<String, Error> {
    snapshot::Snapshot::render(source)?.svg()
}

/// merman's layout snapshot for `source` (`meta`, `semantic`, `layout`), for inspection.
///
/// # Errors
///
/// See [`Error`].
pub fn layout_json(source: &str) -> Result<serde_json::Value, Error> {
    let snapshot = snapshot::Snapshot::render(source)?;
    Ok(serde_json::json!({
        "meta": { "diagram_type": snapshot.meta.diagram_type, "title": snapshot.meta.title },
        "semantic": snapshot.semantic,
        "layout": snapshot.layout,
    }))
}
