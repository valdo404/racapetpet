//! merman's layout snapshot (`schema_version` 1): `meta`, `semantic` and `layout`.
//!
//! Only the fields this crate reads are declared; everything else is ignored, so new merman
//! fields do not break deserialization.

use std::cell::OnceCell;

use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};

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
    /// The rendered SVG, once rendered.
    #[serde(skip)]
    svg: OnceCell<String>,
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

    /// The SVG Mermaid renders for this source.
    pub fn svg(&self) -> Result<String, Error> {
        if let Some(svg) = self.svg.get() {
            return Ok(svg.clone());
        }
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
        Ok(self.svg.get_or_init(|| svg.svg().to_owned()).clone())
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
    /// Outline and label area of each node, relative to its center.
    #[serde(default, rename = "shapeGeometries")]
    pub shape_geometries: Vec<ShapeGeometry>,
}

impl GraphLayout {
    pub fn geometry(&self, id: &str) -> Option<&ShapeGeometry> {
        self.shape_geometries.iter().find(|g| g.id == id)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShapeGeometry {
    pub id: String,
    #[serde(default)]
    pub boundary: Option<Boundary>,
    #[serde(default)]
    pub label_bounds: Option<Box>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Boundary {
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub rx: Option<f64>,
}

impl ShapeGeometry {
    /// Corner radius of a rounded rectangle outline.
    pub fn corner_radius(&self) -> Option<f64> {
        self.boundary
            .as_ref()
            .filter(|b| b.shape.as_deref() == Some("rect"))
            .and_then(|b| b.rx)
            .filter(|r| *r > 0.0)
    }

    /// Label area, absolute, for a node centered on `center`.
    pub fn label_area(&self, center: racapetpet_ir::Point) -> Option<racapetpet_ir::Rect> {
        let b = self.label_bounds.as_ref()?;
        (b.width > 0.0 && b.height > 0.0)
            .then(|| racapetpet_ir::Rect::new(center.x + b.x, center.y + b.y, b.width, b.height))
    }
}

/// `x`, `y`, `width`, `height`; centered or top-left depending on the field.
#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct Box {
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
}

impl Box {
    pub fn point(self) -> racapetpet_ir::Point {
        racapetpet_ir::Point::new(self.x, self.y)
    }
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
    /// Middle label, centered on `x`, `y`.
    #[serde(default)]
    pub label: Option<Box>,
    #[serde(default)]
    pub start_label_left: Option<Box>,
    #[serde(default)]
    pub start_label_right: Option<Box>,
    #[serde(default)]
    pub end_label_left: Option<Box>,
    #[serde(default)]
    pub end_label_right: Option<Box>,
}

impl LayoutEdge {
    /// Exact ends on the node outlines.
    pub fn ends(&self) -> Option<(racapetpet_ir::Point, racapetpet_ir::Point)> {
        let (first, last) = (self.points.first()?, self.points.last()?);
        (self.points.len() >= 2).then(|| {
            (
                racapetpet_ir::Point::new(first.x, first.y),
                racapetpet_ir::Point::new(last.x, last.y),
            )
        })
    }

    /// Pins `edge`'s ends and labels where merman laid them out.
    pub fn place(&self, edge: &mut racapetpet_ir::Edge) {
        if let Some((start, end)) = self.ends() {
            edge.source_point = Some(start);
            edge.target_point = Some(end);
        }
        edge.waypoints = inner_points(&self.points);
        if edge.label.is_some() {
            edge.label_position = self.label.map(Box::point);
        }
        if edge.source_label.is_some() {
            edge.source_label_position = self
                .start_label_right
                .or(self.start_label_left)
                .map(Box::point);
        }
        if edge.target_label.is_some() {
            edge.target_label_position =
                self.end_label_left.or(self.end_label_right).map(Box::point);
        }
    }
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
