//! End-to-end checks of the draw.io writer on a sample diagram.

mod common;

use std::collections::{HashMap, HashSet};

use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use racapetpet_drawio::{Error, Options, decompress, write};
use racapetpet_ir::{Diagram, DiagramKind, Edge, Node, Rect, Shape};

#[derive(Debug, Default)]
struct Cell {
    attrs: HashMap<String, String>,
    geometry: HashMap<String, String>,
}

/// Parses every `mxCell` (with its `mxGeometry` attributes) of an uncompressed document;
/// the attributes of an enclosing `<object>` (id, data, `label` as `value`) are merged in.
fn cells(xml: &str) -> Vec<Cell> {
    let mut reader = Reader::from_str(xml);
    let mut cells = Vec::new();
    let mut in_cell = false;
    let mut object: Option<HashMap<String, String>> = None;
    let read_attrs = |e: &quick_xml::events::BytesStart<'_>| -> HashMap<String, String> {
        e.attributes()
            .map(|a| {
                let a = a.unwrap();
                let key = a.key.as_ref().to_owned();
                (
                    key,
                    a.normalized_value(XmlVersion::Implicit1_0)
                        .unwrap()
                        .into_owned(),
                )
            })
            .collect()
    };
    loop {
        let event = reader.read_event().expect("well-formed XML");
        let is_start = matches!(event, Event::Start(_));
        match event {
            Event::Start(e) if e.name().as_ref() == "object" => {
                let mut attrs = read_attrs(&e);
                if let Some(label) = attrs.remove("label") {
                    attrs.insert("value".to_owned(), label);
                }
                object = Some(attrs);
            }
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == "mxCell" => {
                let mut attrs = read_attrs(&e);
                attrs.extend(object.take().unwrap_or_default());
                cells.push(Cell {
                    attrs,
                    geometry: HashMap::new(),
                });
                in_cell = is_start;
            }
            Event::Start(e) | Event::Empty(e) if in_cell && e.name().as_ref() == "mxGeometry" => {
                let cell = cells.last_mut().unwrap();
                for a in e.attributes() {
                    let a = a.unwrap();
                    cell.geometry.insert(
                        a.key.as_ref().to_owned(),
                        a.normalized_value(XmlVersion::Implicit1_0)
                            .unwrap()
                            .into_owned(),
                    );
                }
            }
            Event::End(e) if e.name().as_ref() == "mxCell" => in_cell = false,
            Event::Eof => break,
            _ => {}
        }
    }
    cells
}

fn by_id(cells: &[Cell]) -> HashMap<&str, &Cell> {
    cells.iter().map(|c| (c.attrs["id"].as_str(), c)).collect()
}

#[test]
fn snapshot_uncompressed() {
    let xml = write(&[common::sample()], &Options::default()).unwrap();
    insta::assert_snapshot!(xml);
}

#[test]
fn structure_is_consistent() {
    let xml = write(&[common::sample()], &Options::default()).unwrap();
    let cells = cells(&xml);
    let mut declared = HashSet::new();
    for cell in &cells {
        let id = cell.attrs["id"].as_str();
        assert!(declared.insert(id), "duplicate cell id {id}");
        if let Some(parent) = cell.attrs.get("parent") {
            assert!(
                declared.contains(parent.as_str()),
                "{id}: parent {parent} not declared before"
            );
        }
        for end in ["source", "target"] {
            if let Some(node) = cell.attrs.get(end) {
                assert!(
                    cells.iter().any(|c| &c.attrs["id"] == node),
                    "{id}: dangling {end}"
                );
            }
        }
    }
    // 2 structural cells + 6 nodes + 5 edges + 2 end labels.
    assert_eq!(cells.len(), 15);
}

#[test]
fn geometry_is_translated_and_parent_relative() {
    let xml = write(&[common::sample()], &Options::default()).unwrap();
    let cells = cells(&xml);
    let cells = by_id(&cells);
    // Content's top-left is (-80, 0) (a waypoint of e4); margin 20 moves it to (20, 20).
    let start = &cells["n-start"].geometry;
    assert_eq!((start["x"].as_str(), start["y"].as_str()), ("60", "20"));
    // Children are relative to their container.
    let work = &cells["n-work"];
    assert_eq!(work.attrs["parent"], "n-group");
    assert_eq!(
        (work.geometry["x"].as_str(), work.geometry["y"].as_str()),
        ("30", "40")
    );
    // Labels: markup escaped once for HTML, line breaks as <br>.
    assert_eq!(cells["n-check"].attrs["value"], "x &lt; 10 &amp;&amp; ok?");
    assert_eq!(cells["n-work"].attrs["value"], "Process<br>item");
    assert_eq!(cells["l-dst-e3"].attrs["parent"], "e-e3");
}

#[test]
fn compressed_payload_matches_plain_model() {
    let plain = write(
        &[common::sample()],
        &Options {
            pretty: false,
            ..Options::default()
        },
    )
    .unwrap();
    let compressed = write(
        &[common::sample()],
        &Options {
            compress: true,
            pretty: false,
            ..Options::default()
        },
    )
    .unwrap();
    let payload = compressed
        .split_once("name=\"M0 sample\">")
        .and_then(|(_, rest)| rest.split_once("</diagram>"))
        .map(|(payload, _)| payload)
        .unwrap();
    let model = decompress(payload).unwrap();
    assert!(
        plain.contains(&model),
        "decompressed model differs from the plain one"
    );
    assert!(compressed.contains(r#"compressed="true""#));
}

#[test]
fn one_page_per_diagram() {
    let mut second = Diagram::new(DiagramKind::Class);
    second.nodes.push(Node::new(
        "a",
        Shape::Rectangle,
        "A",
        Rect::new(0.0, 0.0, 10.0, 10.0),
    ));
    let xml = write(&[common::sample(), second], &Options::default()).unwrap();
    assert!(xml.contains(r#"<diagram id="page-1" name="M0 sample">"#));
    assert!(xml.contains(r#"<diagram id="page-2" name="Page-2">"#));
}

#[test]
fn invalid_diagram_is_rejected() {
    let mut d = Diagram::new(DiagramKind::Flowchart);
    d.edges.push(Edge::new("e", "a", "b"));
    let err = write(&[d], &Options::default()).unwrap_err();
    assert!(
        matches!(err, Error::Invalid(ref errors) if errors.len() == 2),
        "{err}"
    );
}

#[test]
fn committed_examples_are_up_to_date() {
    let plain = write(&[common::sample()], &Options::default()).unwrap();
    let compressed = write(
        &[common::sample()],
        &Options {
            compress: true,
            ..Options::default()
        },
    )
    .unwrap();
    // Regenerate with `cargo run -p racapetpet-drawio --example sample [-- --compress]`.
    assert_eq!(plain, include_str!("../../../examples/m0-sample.drawio"));
    assert_eq!(
        compressed,
        include_str!("../../../examples/m0-sample-compressed.drawio")
    );
}

#[test]
fn semantics_become_cell_data() {
    use racapetpet_ir::{Semantics, Value};
    let mut d = Diagram::new(DiagramKind::Class);
    d.properties.insert("direction".into(), Value::from("LR"));
    d.nodes.push(
        Node::new(
            "a",
            Shape::Rectangle,
            "A & B",
            Rect::new(0.0, 0.0, 10.0, 10.0),
        )
        .with_semantics(
            Semantics::new("custom.widget")
                .with_stereotype("boundary")
                .with("label", "clashes with draw.io")
                .with("2d size", vec![1u32, 2])
                .with("link", "https://example.org"),
        ),
    );
    d.nodes.push(Node::new(
        "b",
        Shape::Rectangle,
        "B",
        Rect::new(50.0, 0.0, 10.0, 10.0),
    ));
    d.edges
        .push(Edge::new("e", "a", "b").with_semantics(Semantics::new("uml.relation")));
    let xml = write(&[d.clone()], &Options::default()).unwrap();
    assert!(
        xml.contains(r#"<object label="" id="0" direction="LR">"#),
        "{xml}"
    );
    assert!(
        xml.contains(
            r#"<object label="A &amp;amp; B" id="n-a" kind="custom.widget" stereotypes="boundary" prop.2d_size="[1,2]" prop.label="clashes with draw.io" link="https://example.org">"#
        ),
        "{xml}"
    );
    assert!(xml.contains(r#"<object label="" id="e-e" kind="uml.relation">"#));
    // Untyped elements stay plain cells, and every cell keeps its id somewhere.
    assert!(xml.contains(r#"<mxCell id="n-b" value="B""#));
    let parsed = cells(&xml);
    let ids: HashSet<&str> = parsed.iter().map(|c| c.attrs["id"].as_str()).collect();
    for id in ["0", "1", "n-a", "n-b", "e-e"] {
        assert!(ids.contains(id), "{id} in {ids:?}");
    }

    let plain = write(
        &[d],
        &Options {
            semantics: false,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(!plain.contains("<object"));
}

#[test]
fn declared_font_faces_load_from_their_file() {
    let mut d = common::sample();
    d.fonts.push(racapetpet_ir::FontFace {
        family: "Corp Sans".into(),
        source: "https://cdn.example/corp.woff2".into(),
    });
    d.nodes[0].style.font_family = Some("\"Corp Sans\", sans-serif".into());
    d.nodes[1].style.font_family = Some("Unknown, monospace".into());
    let xml = write(&[d], &Options::default()).unwrap();
    assert!(
        xml.contains("fontFamily=Corp Sans;fontSource=https%3A%2F%2Fcdn.example%2Fcorp.woff2;")
    );
    assert!(xml.contains("fontFamily=Courier New;"));
}
