//! Free-form semantics and shapes: nothing the source says is dropped or flattened.

mod common;

use racapetpet_ir::{Diagram, Shape, Value, kinds};

fn convert(source: &str) -> Diagram {
    racapetpet_mermaid::convert(source).unwrap().diagram
}

fn text(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_text)
}

#[test]
fn unknown_flowchart_shapes_keep_their_drawing_and_name() {
    let d = convert(
        "flowchart LR\n  A@{ shape: bolt, label: \"Link\" }\n  B@{ shape: braces, label: \"Comment\" }\n  C[Plain]\n  A --> B ~~~ C",
    );
    for (id, name) in [("A", "bolt"), ("B", "braces")] {
        let node = d.nodes.iter().find(|n| n.id.as_str() == id).unwrap();
        let Shape::Custom(custom) = &node.shape else {
            panic!("{id}: {:?}", node.shape)
        };
        assert_eq!(custom.name, name);
        let outline = custom.outline.as_ref().expect("drawn from merman's SVG");
        assert_eq!(
            (outline.width, outline.height),
            (node.bounds.width, node.bounds.height)
        );
        assert!(!outline.paths.is_empty());
        assert!(node.semantics.kind.is(kinds::FLOW_NODE));
        assert_eq!(text(node.semantics.get("shape")), Some(name));
    }
    // The invisible link is kept (semantics), just not stroked.
    let hidden = d.edges.iter().find(|e| e.target.as_str() == "C").unwrap();
    assert_eq!(text(hidden.semantics.get("stroke")), Some("invisible"));
    assert_eq!(
        hidden.style.extra["drawio"]
            .get("strokeColor")
            .map(String::as_str),
        Some("none")
    );
    assert_eq!(text(d.properties.get("direction")), Some("LR"));
}

#[test]
fn source_fields_without_a_mapping_become_properties() {
    let d = convert(
        "flowchart TD\n  A@{ icon: \"fa:user\", form: \"square\", label: \"User\", pos: \"t\" }\n  click A \"https://example.org\" \"Who\"",
    );
    let node = &d.nodes[0];
    assert_eq!(text(node.semantics.get("icon")), Some("fa:user"));
    assert_eq!(text(node.semantics.get("form")), Some("square"));
    assert_eq!(
        text(node.semantics.get("link")),
        Some("https://example.org/")
    );
    assert_eq!(text(node.semantics.get("tooltip")), Some("Who"));
    // Rendering details are not semantics.
    assert!(node.semantics.get("domId").is_none());
}

#[test]
fn class_semantics() {
    let d = convert(
        "classDiagram\n  class Shape {\n    <<abstract>>\n    -int id\n    +area()* double\n  }\n  Shape <|-- Circle\n  Circle \"1\" o-- \"*\" Point : center\n  Circle ..|> Drawable",
    );
    let shape = d.nodes.iter().find(|n| n.id.as_str() == "Shape").unwrap();
    assert!(shape.semantics.kind.is(kinds::UML_CLASS));
    assert_eq!(shape.semantics.stereotypes, ["abstract"]);
    let Some(Value::List(attributes)) = shape.semantics.get("attributes") else {
        panic!()
    };
    let Value::Map(id) = &attributes[0] else {
        panic!()
    };
    assert_eq!(id.get("visibility"), Some(&Value::from("-")));
    let relations: Vec<_> = d
        .edges
        .iter()
        .map(|e| text(e.semantics.get("relation")).unwrap())
        .collect();
    assert_eq!(relations, ["generalization", "aggregation", "realization"]);
    let aggregation = &d.edges[1].semantics;
    assert_eq!(text(aggregation.get("multiplicity.source")), Some("1"));
    assert_eq!(text(aggregation.get("multiplicity.target")), Some("*"));
}

#[test]
fn sequence_semantics_are_ordered_and_nested() {
    let d = convert(
        "sequenceDiagram\n  autonumber\n  participant B as Bob\n  actor A as Alice\n  A->>B: hi\n  alt sick\n    B-->>A: bad\n  else well\n    loop daily\n      B-)A: fine\n    end\n  end\n  Note over A,B: done",
    );
    assert_eq!(d.properties.get("autonumber"), Some(&Value::Bool(true)));
    let participant = |id: &str| {
        d.nodes
            .iter()
            .find(|n| n.id.as_str() == id)
            .map(|n| &n.semantics)
            .unwrap()
    };
    assert_eq!(participant("B").get("order"), Some(&Value::Number(0.0)));
    assert_eq!(text(participant("A").get("type")), Some("actor"));

    let messages: Vec<_> = d
        .edges
        .iter()
        .filter(|e| e.semantics.kind.is(kinds::SEQ_MESSAGE))
        .map(|e| &e.semantics)
        .collect();
    let orders: Vec<f64> = messages
        .iter()
        .map(|m| m.get("order").and_then(Value::as_number).unwrap())
        .collect();
    assert!(orders.is_sorted(), "{orders:?}");
    assert_eq!(text(messages[0].get("text")), Some("hi"));
    assert_eq!(messages[0].get("number"), Some(&Value::Number(1.0)));
    assert!(messages[0].get("fragment").is_none());
    assert_eq!(messages[1].get("operand"), Some(&Value::Number(0.0)));
    // `fine` is in the loop, itself in the alt's second operand.
    let in_loop = messages[2];
    let loop_id = text(in_loop.get("fragment")).unwrap();
    let frame = d
        .nodes
        .iter()
        .find(|n| n.id.as_str() == format!("frame-{loop_id}"))
        .unwrap();
    assert_eq!(text(frame.semantics.get("operator")), Some("loop"));
    assert_eq!(frame.semantics.get("operand"), Some(&Value::Number(1.0)));
    let alt = d
        .nodes
        .iter()
        .find(|n| text(n.semantics.get("operator")) == Some("alt"))
        .unwrap();
    assert_eq!(
        alt.semantics.get("conditions"),
        Some(&Value::from(vec!["sick", "well"]))
    );
    let note = d
        .nodes
        .iter()
        .find(|n| n.semantics.kind.is(kinds::NOTE))
        .unwrap();
    assert_eq!(text(note.semantics.get("placement")), Some("over"));
}

#[test]
fn er_semantics() {
    let d = convert(
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER {\n    string id PK \"key\"\n  }",
    );
    let customer = d.nodes.iter().find(|n| n.label == "CUSTOMER").unwrap();
    let Some(Value::List(attributes)) = customer.semantics.get("attributes") else {
        panic!()
    };
    let Value::Map(id) = &attributes[0] else {
        panic!()
    };
    assert_eq!(id.get("keys"), Some(&Value::from(vec!["PK"])));
    assert_eq!(id.get("comment"), Some(&Value::from("key")));
    let places = &d.edges[0].semantics;
    assert_eq!(text(places.get("cardinality.source")), Some("only-one"));
    assert_eq!(text(places.get("cardinality.target")), Some("zero-or-more"));
    assert_eq!(places.get("identifying"), Some(&Value::Bool(true)));
}

#[test]
fn c4_semantics_and_style_updates() {
    let d = convert(
        "C4Context\n  Person(u, \"User\")\n  SystemDb_Ext(db, \"Ledger\", \"Stores\")\n  Rel(u, db, \"Reads\", \"SQL\")\n  UpdateElementStyle(u, $bgColor=\"#ff0000\", $fontColor=\"#ffffff\")\n  UpdateRelStyle(u, db, $lineColor=\"#00ff00\")",
    );
    let user = d.nodes.iter().find(|n| n.id.as_str() == "u").unwrap();
    assert!(user.semantics.kind.is("c4.person"));
    assert_eq!(
        user.style.fill.as_ref().map(racapetpet_ir::Color::as_str),
        Some("#ff0000")
    );
    let ledger = d.nodes.iter().find(|n| n.id.as_str() == "db").unwrap();
    assert!(ledger.semantics.kind.is("c4.system"));
    assert_eq!(text(ledger.semantics.get("variant")), Some("db"));
    assert_eq!(ledger.semantics.get("external"), Some(&Value::Bool(true)));
    let rel = &d.edges[0];
    assert_eq!(text(rel.semantics.get("technology")), Some("SQL"));
    assert_eq!(
        rel.style.stroke.as_ref().map(racapetpet_ir::Color::as_str),
        Some("#00ff00")
    );
}
