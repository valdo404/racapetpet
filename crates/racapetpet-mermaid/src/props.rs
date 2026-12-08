//! merman's semantic JSON → free-form IR properties.
//!
//! Fields a lowering does not map explicitly are kept as properties, under merman's own
//! names, so nothing the source said is lost on the way.

use std::collections::BTreeMap;

use racapetpet_ir::{Semantics, Value};

/// Remaining fields of a semantic object (`#[serde(flatten)]`).
pub(crate) type Rest = BTreeMap<String, serde_json::Value>;

/// IR value of a JSON value; `None` for what carries no information (null, `false`, empty).
pub(crate) fn value(json: &serde_json::Value) -> Option<Value> {
    match json {
        serde_json::Value::Null | serde_json::Value::Bool(false) => None,
        serde_json::Value::Bool(true) => Some(Value::Bool(true)),
        serde_json::Value::Number(n) => n.as_f64().map(Value::Number),
        serde_json::Value::String(s) if s.is_empty() => None,
        serde_json::Value::String(s) => Some(Value::Text(s.clone())),
        serde_json::Value::Array(items) => {
            let items: Vec<Value> = items.iter().filter_map(value).collect();
            (!items.is_empty()).then_some(Value::List(items))
        }
        serde_json::Value::Object(map) => {
            let map: BTreeMap<String, Value> = map
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), value(v)?)))
                .collect();
            (!map.is_empty()).then_some(Value::Map(map))
        }
    }
}

/// Rendering details merman records next to the semantics; they say nothing about the
/// diagram itself.
const PRESENTATION: [&str; 12] = [
    "constants",
    "look",
    "domId",
    "cssClasses",
    "cssStyle",
    "labelStyle",
    "labelType",
    "labelpos",
    "arrowheadStyle",
    "callbackEffective",
    "haveCallback",
    "vertexCalls",
];

/// Adds the informative remaining fields, except presentation details and `skip`, as
/// properties (existing keys win).
pub(crate) fn extend(mut semantics: Semantics, rest: &Rest, skip: &[&str]) -> Semantics {
    for (key, json) in rest {
        if skip.contains(&key.as_str())
            || PRESENTATION.contains(&key.as_str())
            || semantics.properties.contains_key(key)
        {
            continue;
        }
        if let Some(value) = value(json) {
            semantics.properties.insert(key.clone(), value);
        }
    }
    semantics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_informative_fields() {
        let rest: Rest = serde_json::from_str(
            r#"{"icon":"fa:user","img":null,"haveCallback":false,"pos":"t","h":60,"tags":[],"x":{"a":null}}"#,
        )
        .unwrap();
        let s = extend(Semantics::new("flow.node").with("pos", "b"), &rest, &["h"]);
        assert_eq!(s.properties.len(), 2);
        assert_eq!(s.get("icon"), Some(&Value::from("fa:user")));
        assert_eq!(s.get("pos"), Some(&Value::from("b")));
    }
}
