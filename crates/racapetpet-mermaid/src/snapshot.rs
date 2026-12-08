//! merman's layout snapshot (`schema_version` 1): `meta`, `semantic` and `layout`.
//!
//! Only the fields this crate reads are declared; everything else is ignored, so new merman
//! fields do not break deserialization.

use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};
use std::collections::BTreeMap;

use racapetpet_svg::Drawing;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Error;

#[derive(Debug, Deserialize)]
pub(crate) struct Snapshot {
    pub meta: Meta,
    pub semantic: serde_json::Value,
    pub layout: serde_json::Value,
    /// Mermaid source, to render SVG on demand.
    #[serde(skip)]
    pub source: String,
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
        let mut snapshot: Self =
            serde_json::from_slice(&json).map_err(|e| Error::Snapshot(e.to_string()))?;
        source.clone_into(&mut snapshot.source);
        Ok(snapshot)
    }

    /// Drawings of the rendered SVG's elements, keyed by Mermaid id (`data-id`). Rendered on
    /// demand: only shapes without a native counterpart need it.
    pub fn drawings(&self) -> Result<BTreeMap<String, Drawing>, Error> {
        let output = Renderer::new()
            .render(RenderRequest::svg(
                &self.source,
                OperationControl::new(),
                SvgRequest::default(),
            ))
            .map_err(|e| Error::Mermaid(e.to_string()))?;
        let RenderOutput::Svg(Some(svg)) = output else {
            return Err(Error::NoDiagram);
        };
        racapetpet_svg::drawings_by(svg.svg(), "data-id").map_err(|e| Error::Mermaid(e.to_string()))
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

/// Layout payload shared by the dagre-based families (flowchart, class, state, ER).
#[derive(Debug, Deserialize)]
pub(crate) struct GraphLayout {
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
}

/// Position is the center of the node, as dagre reports it.
#[derive(Debug, Deserialize)]
pub(crate) struct LayoutNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub is_cluster: bool,
}

impl LayoutNode {
    pub fn bounds(&self) -> racapetpet_ir::Rect {
        racapetpet_ir::Rect::from_center(self.x, self.y, self.width, self.height)
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct LayoutEdge {
    pub id: String,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub start_marker: Option<String>,
    #[serde(default)]
    pub end_marker: Option<String>,
}

/// Route without its endpoints, which lie on the node outlines: draw.io computes its own.
pub(crate) fn inner_points(points: &[Point]) -> Vec<racapetpet_ir::Point> {
    if points.len() <= 2 {
        return Vec::new();
    }
    points[1..points.len() - 1]
        .iter()
        .map(|p| racapetpet_ir::Point::new(p.x, p.y))
        .collect()
}
