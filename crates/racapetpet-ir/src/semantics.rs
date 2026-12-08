//! Free-form semantics: what an element *is*, independently of how it is drawn.
//!
//! The vocabulary is open. A [`Kind`] is a dotted name (`uml.class`, `seq.message`,
//! `flow.node`…); [`kinds`] lists the ones the front ends of this workspace emit, but any
//! other name is valid, so a source construct that has no counterpart elsewhere is still
//! carried, not dropped. Stereotypes and typed [`Value`] properties hold the rest. Back ends
//! that understand a kind use it; the others pass it through (draw.io keeps it as cell data).

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

/// Open, dotted element kind (`uml.class`, `c4.container`, `custom.bolt`…).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kind(String);

impl Kind {
    /// Creates a kind; any non-empty name is accepted.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The kind's name.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// First dotted segment, the family (`uml` for `uml.class`).
    pub fn family(&self) -> &str {
        self.0.split('.').next().unwrap_or_default()
    }

    /// Whether this is `name`.
    pub fn is(&self, name: &str) -> bool {
        self.0 == name
    }
}

impl From<&str> for Kind {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for Kind {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Kinds emitted by this workspace's front ends. Not exhaustive by design.
pub mod kinds {
    /// Untyped element.
    pub const NODE: &str = "node";
    /// Untyped connector.
    pub const EDGE: &str = "edge";
    /// Untyped group of elements.
    pub const GROUP: &str = "group";
    /// Free-standing note.
    pub const NOTE: &str = "note";
    /// Link from a note to what it annotates.
    pub const NOTE_LINK: &str = "note.link";

    /// Flowchart step; the source shape name is in the `shape` property.
    pub const FLOW_NODE: &str = "flow.node";
    /// Flowchart subgraph.
    pub const FLOW_GROUP: &str = "flow.group";
    /// Flowchart link.
    pub const FLOW_LINK: &str = "flow.link";

    /// UML class.
    pub const UML_CLASS: &str = "uml.class";
    /// UML interface (lollipop end).
    pub const UML_INTERFACE: &str = "uml.interface";
    /// UML namespace or package.
    pub const UML_NAMESPACE: &str = "uml.namespace";
    /// UML relation; `relation` property: `generalization`, `realization`, `composition`,
    /// `aggregation`, `dependency`, `association`, `lollipop`.
    pub const UML_RELATION: &str = "uml.relation";

    /// State.
    pub const STATE: &str = "state.state";
    /// Composite state.
    pub const STATE_COMPOSITE: &str = "state.composite";
    /// Concurrent region of a composite state.
    pub const STATE_REGION: &str = "state.region";
    /// Initial pseudo-state.
    pub const STATE_START: &str = "state.start";
    /// Final state.
    pub const STATE_END: &str = "state.end";
    /// Choice pseudo-state.
    pub const STATE_CHOICE: &str = "state.choice";
    /// Fork pseudo-state.
    pub const STATE_FORK: &str = "state.fork";
    /// Join pseudo-state.
    pub const STATE_JOIN: &str = "state.join";
    /// Transition.
    pub const STATE_TRANSITION: &str = "state.transition";

    /// ER entity; attributes in the `attributes` property.
    pub const ER_ENTITY: &str = "er.entity";
    /// ER relationship; `cardinality.source`, `cardinality.target`, `identifying`.
    pub const ER_RELATIONSHIP: &str = "er.relationship";

    /// Sequence participant; `type` (`participant`, `actor`…) and `order` properties.
    pub const SEQ_PARTICIPANT: &str = "seq.participant";
    /// Activation of a participant.
    pub const SEQ_ACTIVATION: &str = "seq.activation";
    /// Message; `order`, `type` (`sync`, `reply`, `async`, `lost`…), optional `number`.
    pub const SEQ_MESSAGE: &str = "seq.message";
    /// Combined fragment; `operator` and `conditions` properties.
    pub const SEQ_FRAGMENT: &str = "seq.fragment";
    /// Operand boundary inside a fragment.
    pub const SEQ_OPERAND: &str = "seq.operand";
    /// Participant box.
    pub const SEQ_BOX: &str = "seq.box";
    /// Highlighted region (`rect`).
    pub const SEQ_HIGHLIGHT: &str = "seq.highlight";

    /// C4 element prefix: `c4.person`, `c4.system`, `c4.container`, `c4.component`, `c4.node`.
    pub const C4_PREFIX: &str = "c4.";
    /// C4 boundary; boundary type in the `type` property.
    pub const C4_BOUNDARY: &str = "c4.boundary";
    /// C4 relationship; `technology`, `direction` properties.
    pub const C4_REL: &str = "c4.rel";
}

/// Typed property value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Boolean.
    Bool(bool),
    /// Number.
    Number(f64),
    /// Text.
    Text(String),
    /// Ordered list.
    List(Vec<Value>),
    /// Nested properties.
    Map(BTreeMap<String, Value>),
}

impl Value {
    /// The text, if this is text.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// The number, if this is a number.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// Text values as they are, everything else as compact JSON.
    pub fn to_text(&self) -> String {
        match self {
            Value::Text(s) => s.clone(),
            other => other.to_json(),
        }
    }

    /// Compact JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) if n.is_finite() => {
                let _ = write!(out, "{n}");
            }
            Value::Number(_) => out.push_str("null"),
            Value::Text(s) => write_json_string(s, out),
            Value::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Value::Map(map) => {
                out.push('{');
                for (i, (key, value)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(key, out);
                    out.push(':');
                    value.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Text(s.to_owned())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Text(s)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Self {
        Value::Number(n)
    }
}

impl From<u32> for Value {
    fn from(n: u32) -> Self {
        Value::Number(f64::from(n))
    }
}

impl From<usize> for Value {
    fn from(n: usize) -> Self {
        // Indices and counts; beyond 2^53 precision loss is irrelevant here.
        Value::Number(u32::try_from(n).map_or(f64::MAX, f64::from))
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(items: Vec<T>) -> Self {
        Value::List(items.into_iter().map(Into::into).collect())
    }
}

impl From<BTreeMap<String, Value>> for Value {
    fn from(map: BTreeMap<String, Value>) -> Self {
        Value::Map(map)
    }
}

/// What an element is: kind, stereotypes and free-form properties.
#[derive(Debug, Clone, PartialEq)]
pub struct Semantics {
    /// Element kind.
    pub kind: Kind,
    /// Stereotypes or annotations, without guillemets.
    pub stereotypes: Vec<String>,
    /// Properties, keyed by dotted names.
    pub properties: BTreeMap<String, Value>,
}

impl Semantics {
    /// Semantics of the given kind, without stereotypes or properties.
    pub fn new(kind: impl Into<Kind>) -> Self {
        Self {
            kind: kind.into(),
            stereotypes: Vec::new(),
            properties: BTreeMap::new(),
        }
    }

    /// Adds a stereotype.
    #[must_use]
    pub fn with_stereotype(mut self, stereotype: impl Into<String>) -> Self {
        self.stereotypes.push(stereotype.into());
        self
    }

    /// Sets a property.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    /// Sets a property when there is a value.
    #[must_use]
    pub fn with_opt(self, key: impl Into<String>, value: Option<impl Into<Value>>) -> Self {
        match value {
            Some(value) => self.with(key, value),
            None => self,
        }
    }

    /// Looks a property up.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.properties.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_text() {
        let mut map = BTreeMap::new();
        map.insert("name".to_owned(), Value::from("id \"pk\""));
        map.insert("keys".to_owned(), Value::from(vec!["PK", "FK"]));
        let value = Value::List(vec![Value::Map(map), true.into(), 2.5.into()]);
        assert_eq!(
            value.to_json(),
            r#"[{"keys":["PK","FK"],"name":"id \"pk\""},true,2.5]"#
        );
        assert_eq!(Value::from("a\nb").to_text(), "a\nb");
        assert_eq!(Value::from(3usize).to_text(), "3");
    }

    #[test]
    fn open_vocabulary() {
        let s = Semantics::new("custom.bolt")
            .with_stereotype("link")
            .with("shape", "bolt")
            .with_opt("missing", None::<String>);
        assert_eq!(s.kind.family(), "custom");
        assert_eq!(s.get("shape").and_then(Value::as_text), Some("bolt"));
        assert!(s.get("missing").is_none());
    }
}
