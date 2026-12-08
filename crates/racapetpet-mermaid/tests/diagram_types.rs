//! Docs examples of the non-flowchart families, plus a few mapping checks.

mod common;

use racapetpet_ir::{Arrow, C4Kind, Detail, DiagramKind, LineStyle, Shape};

#[test]
fn class_examples() {
    insta::glob!("fixtures/class/*.mmd", |path| {
        insta::assert_snapshot!(common::convert_fixture(path));
    });
}

#[test]
fn state_examples() {
    insta::glob!("fixtures/state/*.mmd", |path| {
        insta::assert_snapshot!(common::convert_fixture(path));
    });
}

#[test]
fn er_examples() {
    insta::glob!("fixtures/er/*.mmd", |path| {
        insta::assert_snapshot!(common::convert_fixture(path));
    });
}

#[test]
fn sequence_examples() {
    insta::glob!("fixtures/sequence/*.mmd", |path| {
        insta::assert_snapshot!(common::convert_fixture(path));
    });
}

#[test]
fn c4_examples() {
    insta::glob!("fixtures/c4/*.mmd", |path| {
        insta::assert_snapshot!(common::convert_fixture(path));
    });
}

#[test]
fn class_mapping() {
    let d = racapetpet_mermaid::convert(
        "classDiagram\n  class Animal {\n    <<interface>>\n    +String name\n    +eat()*\n  }\n  Animal <|-- Dog\n  Dog *-- Leg : has",
    )
    .unwrap()
    .diagram;
    assert_eq!(d.kind, DiagramKind::Class);
    let animal = d.nodes.iter().find(|n| n.label == "Animal").unwrap();
    assert_eq!(animal.shape, Shape::Compartments);
    let Detail::Compartments {
        stereotype,
        sections,
        layout,
    } = &animal.detail
    else {
        panic!("{:?}", animal.detail)
    };
    assert_eq!(stereotype.as_deref(), Some("interface"));
    assert_eq!(sections.len(), 2);
    assert!(sections[1][0].italic);
    // Rows and dividers where merman drew them: header, then one row per section.
    let layout = layout.as_ref().expect("compartment layout from the SVG");
    assert_eq!(layout.dividers.len(), 2);
    assert!(layout.dividers[0] < layout.dividers[1]);
    assert_eq!(layout.rows.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
    assert!(layout.rows[0][0].y > layout.dividers[0]);
    assert!(layout.rows[1][0].y > layout.dividers[1]);
    let arrows: Vec<_> = d.edges.iter().map(|e| (e.tail, e.head)).collect();
    assert!(arrows.contains(&(Arrow::BlockHollow, Arrow::None)));
    assert!(arrows.contains(&(Arrow::Diamond, Arrow::None)));
}

#[test]
fn state_mapping() {
    let d = racapetpet_mermaid::convert(
        "stateDiagram-v2\n  [*] --> Still\n  Still --> Moving\n  state fork <<fork>>\n  Moving --> fork\n  fork --> [*]",
    )
    .unwrap()
    .diagram;
    let shapes: Vec<_> = d.nodes.iter().map(|n| &n.shape).collect();
    assert!(shapes.contains(&&Shape::FilledCircle));
    assert!(shapes.contains(&&Shape::FinalState));
    assert!(shapes.contains(&&Shape::ForkBar));
}

#[test]
fn er_mapping() {
    let d = racapetpet_mermaid::convert(
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER }|..|{ LINE : contains\n  CUSTOMER {\n    string id PK\n  }",
    )
    .unwrap()
    .diagram;
    let places = d
        .edges
        .iter()
        .find(|e| e.label.as_deref() == Some("places"))
        .unwrap();
    assert_eq!(places.line, LineStyle::Solid);
    assert!([places.tail, places.head].contains(&Arrow::ErZeroOrMore));
    let contains = d
        .edges
        .iter()
        .find(|e| e.label.as_deref() == Some("contains"))
        .unwrap();
    assert_eq!(contains.line, LineStyle::Dashed);
    let customer = d.nodes.iter().find(|n| n.label == "CUSTOMER").unwrap();
    let Detail::Compartments { sections, .. } = &customer.detail else {
        panic!()
    };
    assert!(sections[0][0].underline);
}

#[test]
fn sequence_mapping() {
    let d = racapetpet_mermaid::convert(
        "sequenceDiagram\n  actor A\n  participant B\n  A->>+B: hi\n  B-->>-A: ok\n  loop every minute\n    A-)B: ping\n  end",
    )
    .unwrap()
    .diagram;
    assert_eq!(d.kind, DiagramKind::Sequence);
    assert!(
        d.nodes
            .iter()
            .any(|n| matches!(n.shape, Shape::Lifeline { .. }))
    );
    assert!(d.nodes.iter().any(|n| n.shape == Shape::Activation));
    assert!(d.nodes.iter().any(|n| n.shape == Shape::Frame));
    let ok = d
        .edges
        .iter()
        .find(|e| e.label.as_deref() == Some("ok"))
        .unwrap();
    assert_eq!(ok.line, LineStyle::Dashed);
    common::assert_contained(&d, "sequence_mapping");
}

#[test]
fn c4_mapping() {
    let d = racapetpet_mermaid::convert(
        "C4Context\n  Person(u, \"User\")\n  Enterprise_Boundary(b, \"Corp\") {\n    System(s, \"Sys\", \"Does things\")\n  }\n  System_Ext(e, \"Mail\")\n  Rel(u, s, \"Uses\", \"HTTPS\")",
    )
    .unwrap()
    .diagram;
    let sys = d.nodes.iter().find(|n| n.label == "Sys").unwrap();
    assert_eq!(
        sys.shape,
        Shape::C4 {
            kind: C4Kind::System,
            external: false
        }
    );
    assert_eq!(sys.parent.as_ref().map(|p| p.0.as_str()), Some("b"));
    let mail = d.nodes.iter().find(|n| n.label == "Mail").unwrap();
    assert_eq!(
        mail.shape,
        Shape::C4 {
            kind: C4Kind::System,
            external: true
        }
    );
    assert!(
        d.edges
            .iter()
            .any(|e| e.label.as_deref() == Some("Uses\n[HTTPS]"))
    );
}

#[test]
fn committed_examples_are_up_to_date() {
    // Regenerate with
    // `cargo run -p racapetpet-cli -- convert examples/m3-<type>.mmd -o examples/m3-<type>.drawio`.
    let examples = [
        (
            include_str!("../../../examples/m3-class.mmd"),
            include_str!("../../../examples/m3-class.drawio"),
        ),
        (
            include_str!("../../../examples/m3-state.mmd"),
            include_str!("../../../examples/m3-state.drawio"),
        ),
        (
            include_str!("../../../examples/m3-er.mmd"),
            include_str!("../../../examples/m3-er.drawio"),
        ),
        (
            include_str!("../../../examples/m3-sequence.mmd"),
            include_str!("../../../examples/m3-sequence.drawio"),
        ),
        (
            include_str!("../../../examples/m3-c4.mmd"),
            include_str!("../../../examples/m3-c4.drawio"),
        ),
    ];
    for (source, expected) in examples {
        let conversion = racapetpet_mermaid::convert(source).unwrap();
        let xml = racapetpet_drawio::write(
            &[conversion.diagram],
            &racapetpet_drawio::Options::default(),
        )
        .unwrap();
        assert_eq!(xml, expected);
    }
}
