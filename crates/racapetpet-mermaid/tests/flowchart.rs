//! Converts every flowchart example of the Mermaid 12.4.1 docs
//! (`specs/mermaid/packages/mermaid/src/docs/syntax/flowchart.md`, extracted to
//! `tests/fixtures/flowchart/`) and checks the result.

use racapetpet_drawio::Options;
use racapetpet_ir::{Arrow, Diagram, LineStyle, Rect, Shape};

/// Children must sit inside their container; 1 px of slack for rounding.
fn assert_contained(diagram: &Diagram, name: &str) {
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
        assert_eq!(parent.shape, Shape::Container, "{name}: {}", node.id);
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

#[test]
fn docs_examples() {
    insta::glob!("fixtures/flowchart/*.mmd", |path| {
        let source = std::fs::read_to_string(path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let conversion =
            racapetpet_mermaid::convert(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_contained(&conversion.diagram, &name);
        let xml = racapetpet_drawio::write(&[conversion.diagram], &Options::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        insta::assert_snapshot!(xml);
    });
}

#[test]
fn rich_flowchart_mapping() {
    let source = "flowchart TD
  A([Start]) --> B{Decide}
  B -- yes --> C[Do it]
  B -. no .-> D[(DB)]
  C ==> E((End))
  D --o E
  subgraph G [Group one]
    C
    F[/In/] --x C
  end
  classDef hot fill:#f96,stroke:#333,stroke-width:2px,color:#fff
  class C hot
  style D fill:#bbf
  E <--> A";
    let conversion = racapetpet_mermaid::convert(source).unwrap();
    assert!(conversion.warnings.is_empty(), "{:?}", conversion.warnings);
    let d = &conversion.diagram;
    let node = |id: &str| d.node(&id.into()).unwrap();
    assert_eq!(node("A").shape, Shape::Stadium);
    assert_eq!(node("B").shape, Shape::Diamond);
    assert_eq!(node("D").shape, Shape::Cylinder);
    assert_eq!(node("E").shape, Shape::Ellipse);
    assert_eq!(node("F").shape, Shape::Parallelogram);
    assert_eq!(node("G").shape, Shape::Container);
    assert_eq!(node("C").parent, Some("G".into()));
    assert_eq!(node("C").style.fill.as_ref().unwrap().as_str(), "#ff9966");
    assert_eq!(node("C").style.stroke_width, Some(2.0));
    assert_eq!(node("D").style.fill.as_ref().unwrap().as_str(), "#bbbbff");

    let edge = |id: &str| d.edges.iter().find(|e| e.id.as_str() == id).unwrap();
    assert_eq!(edge("L_B_C_0").label.as_deref(), Some("yes"));
    assert_eq!(edge("L_B_D_0").line, LineStyle::Dashed);
    assert_eq!(edge("L_C_E_0").style.stroke_width, Some(3.0));
    assert_eq!(edge("L_D_E_0").head, Arrow::Circle);
    assert_eq!(edge("L_F_C_0").head, Arrow::Cross);
    assert_eq!(
        (edge("L_E_A_0").tail, edge("L_E_A_0").head),
        (Arrow::Block, Arrow::Block)
    );
    assert!(d.edges.iter().all(|e| e.curved));
    assert_contained(d, "rich");
}

#[test]
fn unsupported_and_empty_sources() {
    // Families without a native conversion are not even compiled into merman yet.
    let error = racapetpet_mermaid::convert("sequenceDiagram\n  A->>B: hi").unwrap_err();
    assert!(error.to_string().contains("sequence"), "{error}");
    assert!(racapetpet_mermaid::convert("").is_err());
}

#[test]
fn committed_example_is_up_to_date() {
    // Regenerate with
    // `cargo run -p racapetpet-cli -- convert examples/m1-flowchart.mmd -o examples/m1-flowchart.drawio`.
    let source = include_str!("../../../examples/m1-flowchart.mmd");
    let conversion = racapetpet_mermaid::convert(source).unwrap();
    let xml = racapetpet_drawio::write(&[conversion.diagram], &Options::default()).unwrap();
    assert_eq!(xml, include_str!("../../../examples/m1-flowchart.drawio"));
}
