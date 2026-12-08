#![allow(dead_code, reason = "each test binary uses part of the helpers")]

use racapetpet_ir::{Diagram, Rect};

/// Children must sit inside their container; 1 px of slack for rounding.
pub fn assert_contained(diagram: &Diagram, name: &str) {
    let inside = |inner: &Rect, outer: &Rect| {
        inner.x >= outer.x - 1.0
            && inner.y >= outer.y - 1.0
            && inner.right() <= outer.right() + 1.0
            && inner.bottom() <= outer.bottom() + 1.0
    };
    for node in &diagram.nodes {
        let Some(parent) = node.parent.as_ref().and_then(|p| diagram.node(p)) else {
            continue;
        };
        assert!(parent.shape.is_container(), "{name}: {}", node.id);
        assert!(
            inside(&node.bounds, &parent.bounds),
            "{name}: `{}` {:?} outside `{}` {:?}",
            node.id,
            node.bounds,
            parent.id,
            parent.bounds
        );
    }
}

/// Converts a fixture, checks it and returns the draw.io document.
pub fn convert_fixture(path: &std::path::Path) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let conversion = racapetpet_mermaid::convert(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_contained(&conversion.diagram, &name);
    // M1.5 exit criterion: no shape silently falls back to a rectangle.
    for warning in &conversion.warnings {
        assert!(
            !warning.contains("rectangle") && !warning.contains("no drawing"),
            "{name}: {warning}"
        );
    }
    racapetpet_drawio::write(&[conversion.diagram], &drawio_options())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Default output, with Google Fonts resolved against the fonts the fixtures use instead of the
/// catalog fetched online: tests stay offline and deterministic.
pub fn drawio_options() -> racapetpet_drawio::Options {
    use racapetpet_drawio::FontChain;
    use racapetpet_drawio::font::GoogleFonts;

    racapetpet_drawio::Options {
        fonts: std::sync::Arc::new(
            FontChain::system().then(GoogleFonts::from_families(["Recursive", "Open Sans"])),
        ),
        ..racapetpet_drawio::Options::default()
    }
}
