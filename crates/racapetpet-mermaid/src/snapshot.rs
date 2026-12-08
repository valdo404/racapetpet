//! merman's layout snapshot (`schema_version` 1): `meta`, `semantic` and `layout`.
//!
//! Only the fields this crate reads are declared; everything else is ignored, so new merman
//! fields do not break deserialization.

use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Error;

#[derive(Debug, Deserialize)]
pub(crate) struct Snapshot {
    pub meta: Meta,
    pub semantic: serde_json::Value,
    pub layout: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Meta {
    pub diagram_type: String,
    #[serde(default)]
    pub title: Option<String>,
}

impl Snapshot {
    /// Runs merman with its deterministic text measurement, so output is reproducible.
    pub fn render(source: &str) -> Result<Self, Error> {
        let output = Renderer::new()
            .render(RenderRequest::layout_snapshot(
                source,
                OperationControl::new(),
                SvgRequest::default(),
            ))
            .map_err(|e| Error::Mermaid(e.to_string()))?;
        let RenderOutput::LayoutJson(Some(layout)) = output else {
            return Err(Error::NoDiagram);
        };
        let mut json = Vec::new();
        layout
            .layout()
            .write_json(&mut json)
            .map_err(|e| Error::Mermaid(e.to_string()))?;
        serde_json::from_slice(&json).map_err(|e| Error::Snapshot(e.to_string()))
    }

    pub fn semantic<T: DeserializeOwned>(&self) -> Result<T, Error> {
        T::deserialize(&self.semantic).map_err(|e| Error::Snapshot(format!("semantic: {e}")))
    }

    /// The family payload, e.g. `layout.FlowchartV2`.
    pub fn layout<T: DeserializeOwned>(&self, family: &str) -> Result<T, Error> {
        let payload = self
            .layout
            .get(family)
            .ok_or_else(|| Error::Snapshot(format!("no `{family}` layout")))?;
        T::deserialize(payload).map_err(|e| Error::Snapshot(format!("layout: {e}")))
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}
