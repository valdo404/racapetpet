//! Appearance from merman's rendered SVG: what the browser would paint (theme colors, stroke
//! widths, dash patterns, shadows, fonts, rich labels), resolved through the SVG's stylesheet.

use std::collections::BTreeMap;

use racapetpet_ir::{Color, Edge, Node, Shape, Style, TextAlign};
use racapetpet_svg::roxmltree::Node as XmlNode;
use racapetpet_svg::{Element, Font, Label, Paint, color};

use crate::Error;
use crate::snapshot::Snapshot;

/// Rendered elements by key; label groups are keyed `label:<id>`.
pub(crate) struct Rendering {
    elements: BTreeMap<String, Element>,
}

/// Key prefix of label groups, whose id is shared with the element they label.
pub(crate) const LABEL: &str = "label:";

impl Rendering {
    /// Renders `snapshot` and keys its elements with `key`.
    pub fn of(
        snapshot: &Snapshot,
        key: impl Fn(XmlNode<'_, '_>) -> Option<String>,
    ) -> Result<Self, Error> {
        let svg = snapshot.svg()?;
        let elements =
            racapetpet_svg::elements_with(&svg, key).map_err(|e| Error::Mermaid(e.to_string()))?;
        Ok(Self { elements })
    }

    /// No rendering: nothing applies.
    pub fn empty() -> Self {
        Self {
            elements: BTreeMap::new(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Element> {
        self.elements.get(key)
    }

    pub fn label(&self, id: &str) -> Option<&Element> {
        self.elements.get(&format!("{LABEL}{id}"))
    }

    /// A node by its id, also when merman appended an index (`<id>-<n>`).
    pub fn node(&self, id: &str) -> Option<&Element> {
        self.elements.get(id).or_else(|| {
            let prefix = format!("{id}-");
            self.elements
                .iter()
                .find(|(k, _)| {
                    k.strip_prefix(&prefix)
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
                .map(|(_, e)| e)
        })
    }

    pub fn drawing(&self, id: &str) -> Option<&racapetpet_svg::Drawing> {
        self.node(id)
            .map(|e| &e.drawing)
            .filter(|d| !d.paths.is_empty())
    }
}

/// `data-id`, with label groups (`class="label"`, `edgeLabel`…) keyed apart.
pub(crate) fn data_id(node: XmlNode<'_, '_>) -> Option<String> {
    let id = node.attribute("data-id")?;
    let is_label = node.attribute("class").is_some_and(|c| {
        c.split_whitespace()
            .any(|c| c == "label" || c == "edgeLabel")
    });
    Some(if is_label {
        format!("{LABEL}{id}")
    } else {
        id.to_owned()
    })
}

/// [`data_id`], else the id of a node or cluster group, `merman-` and `prefix` removed
/// (class, state, ER and C4 nodes carry no `data-id`). Indices merman appends (`-<n>`) are
/// kept: [`Rendering::node`] looks past them.
pub(crate) fn node_key(prefix: &'static str) -> impl Fn(XmlNode<'_, '_>) -> Option<String> {
    move |node| {
        if let Some(key) = data_id(node) {
            return Some(key);
        }
        let is_node = node.tag_name().name() == "g"
            && node.attribute("class").is_some_and(|c| {
                c.split_whitespace().any(|c| {
                    matches!(
                        c,
                        "node" | "cluster" | "note-cluster" | "statediagram-cluster"
                    )
                })
            });
        if !is_node {
            return None;
        }
        let id = node.attribute("id")?.strip_prefix("merman-")?;
        Some(id.strip_prefix(prefix).unwrap_or(id).to_owned())
    }
}

/// Key of an element the SVG identifies only by where it is drawn.
pub(crate) fn at(what: &str, x: f64, y: f64) -> String {
    format!("{what}@{x:.0},{y:.0}")
}

impl Rendering {
    /// SVG key of the `nth` edge from `from` to `to` (`id_<from>_<to>_<n>`, in `n` order).
    pub fn edge_key(&self, from: &str, to: &str, nth: usize) -> Option<String> {
        let prefix = format!("id_{from}_{to}_");
        let mut keys: Vec<(u32, &String)> = self
            .elements
            .keys()
            .filter_map(|k| Some((k.strip_prefix(&prefix)?.parse().ok()?, k)))
            .collect();
        keys.sort_unstable();
        keys.get(nth).map(|(_, k)| (*k).clone())
    }
}

fn opaque(value: &str) -> Option<Color> {
    let parsed = color::parse(value)?;
    (parsed.a > 0.0).then(|| Color::hex(&parsed.over(color::Rgba::WHITE).hex()))?
}

fn is_none(value: &str) -> bool {
    let value = value.trim();
    value == "none" || color::parse(value).is_some_and(|c| c.a == 0.0)
}

fn set_extra(style: &mut Style, key: &str, value: &str) {
    style
        .extra
        .entry(BACKEND.to_owned())
        .or_default()
        .insert(key.to_owned(), value.to_owned());
}

/// draw.io's key in [`Style::extra`].
const BACKEND: &str = "drawio";

/// Fill, stroke, width, dashes, opacity and shadow as painted.
pub(crate) fn apply_paint(style: &mut Style, paint: &Paint, fill: bool) {
    if fill {
        match paint.fill.as_deref() {
            Some(v) if is_none(v) => set_extra(style, "fillColor", "none"),
            Some(v) => style.fill = opaque(v).or(style.fill.take()),
            None => {}
        }
    }
    match paint.stroke.as_deref() {
        Some(v) if is_none(v) => set_extra(style, "strokeColor", "none"),
        Some(v) => style.stroke = opaque(v).or(style.stroke.take()),
        None => {}
    }
    if let Some(width) = paint.stroke_width {
        if width == 0.0 {
            set_extra(style, "strokeColor", "none");
        } else {
            style.stroke_width = Some(width);
        }
    }
    style.dashed = paint.dash.is_some();
    style.dash_pattern.clone_from(&paint.dash);
    style.opacity = paint.opacity;
    style.shadow = paint.shadow;
}

/// Font family, size, color, weight, slant and alignment of the label's first run.
pub(crate) fn apply_font(style: &mut Style, font: &Font) {
    if let Some(family) = &font.family {
        style.font_family = Some(first_family(family));
    }
    style.font_size = font.size.or(style.font_size);
    if let Some(color) = font.color.as_deref().and_then(opaque) {
        style.font_color = Some(color);
    }
    style.bold = font.bold;
    style.italic = font.italic;
    style.text_align = match font.align.as_deref() {
        Some("left" | "start") => Some(TextAlign::Left),
        Some("right" | "end") => Some(TextAlign::Right),
        Some("center") => Some(TextAlign::Center),
        _ => style.text_align,
    };
}

/// draw.io takes one family: the first listed, unquoted.
fn first_family(list: &str) -> String {
    list.split(',')
        .next()
        .unwrap_or(list)
        .trim()
        .trim_matches(['"', '\''])
        .to_owned()
}

/// Markup worth keeping over the plain label: formatting beyond line breaks.
fn rich(label: &Label) -> Option<String> {
    let plain = label
        .text
        .lines()
        .map(escape)
        .collect::<Vec<_>>()
        .join("<br>");
    (label.html != plain).then(|| label.html.clone())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn apply_label(style: &mut Style, markup: &mut Option<String>, label: &Label) {
    apply_font(style, &label.font);
    if let Some(background) = label.background.as_deref().and_then(opaque) {
        style.label_background = Some(background);
    }
    if let Some(html) = rich(label) {
        *markup = Some(html);
    }
}

/// A node as rendered: its shape's paint and its label's font and markup.
pub(crate) fn apply_node(node: &mut Node, element: &Element) {
    if let Some(paint) = &element.paint {
        apply_paint(&mut node.style, paint, true);
        if let Some(radius) = paint.corner_radius
            && matches!(
                node.shape,
                Shape::Rectangle | Shape::RoundedRectangle | Shape::C4 { .. } | Shape::C4Boundary
            )
        {
            node.style.corner_radius = Some(radius);
        }
    }
    if let Some(label) = element.label() {
        apply_label(&mut node.style, &mut node.markup, label);
        if let Some(align) = placed_alignment(element, label) {
            node.style.text_align = Some(align);
        }
    }
}

/// Alignment shown by where a shrink-wrapped label sits in its shape, when CSS does not
/// center it (merman positions such labels itself).
fn placed_alignment(element: &Element, label: &Label) -> Option<TextAlign> {
    if label.font.align.as_deref() == Some("center") {
        return None;
    }
    let text = label.bounds?;
    let shape = element.drawing.bounds()?;
    let (left, right) = (element.origin.x + shape.x, element.origin.x + shape.right());
    let gap_left = text.x - left;
    let gap_right = right - text.right();
    Some(if (gap_left - gap_right).abs() <= 2.0 {
        TextAlign::Center
    } else if gap_left < gap_right {
        TextAlign::Left
    } else {
        TextAlign::Right
    })
}

/// Text lines as drawn, each with its own size, weight and slant: for shapes whose label is
/// several differently styled texts (C4 elements). Size, weight and slant go into the
/// markup; family and color into the style.
pub(crate) fn apply_lines(node: &mut Node, element: &Element) {
    if let Some(paint) = &element.paint {
        apply_paint(&mut node.style, paint, true);
        node.style.corner_radius = paint.corner_radius.or(node.style.corner_radius);
    }
    let Some(first) = element.labels.first() else {
        return;
    };
    apply_font(&mut node.style, &first.font);
    node.style.bold = false;
    node.style.italic = false;
    node.markup = Some(lines_markup(&element.labels, node.style.font_size));
}

/// An edge whose label is several differently styled texts (C4 relations), placed at their
/// middle.
pub(crate) fn apply_edge_lines(edge: &mut Edge, element: &Element) {
    if let Some(paint) = &element.paint {
        apply_paint(&mut edge.style, paint, false);
    }
    let Some(first) = element.labels.first() else {
        return;
    };
    apply_font(&mut edge.style, &first.font);
    edge.style.bold = false;
    edge.style.italic = false;
    edge.markup = Some(lines_markup(&element.labels, edge.style.font_size));
    let anchors: Vec<_> = element.labels.iter().filter_map(|l| l.anchor).collect();
    if !anchors.is_empty() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let n = anchors.len() as f64;
        edge.label_position = Some(racapetpet_ir::Point::new(
            anchors.iter().map(|p| p.x).sum::<f64>() / n,
            anchors.iter().map(|p| p.y).sum::<f64>() / n,
        ));
    }
}

/// One line per label, with the size, weight and slant that differ from `base_size`.
fn lines_markup(labels: &[Label], base_size: Option<f64>) -> String {
    labels
        .iter()
        .map(|label| {
            let mut html = label.html.clone();
            if label.font.bold {
                html = format!("<b>{html}</b>");
            }
            if label.font.italic {
                html = format!("<i>{html}</i>");
            }
            match label.font.size {
                Some(size) if Some(size) != base_size => {
                    format!("<span style=\"font-size: {}px\">{html}</span>", round(size))
                }
                _ => html,
            }
        })
        .collect::<Vec<_>>()
        .join("<br>")
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// A frame (sequence fragment) as rendered: its line's stroke and dashes, its title's font.
pub(crate) fn apply_frame(node: &mut Node, element: &Element) {
    if let Some(paint) = &element.paint {
        apply_paint(&mut node.style, paint, false);
    }
    if let Some(label) = element.label() {
        apply_font(&mut node.style, &label.font);
    }
}

/// An edge as rendered: its path's stroke, its label's font, background and markup.
pub(crate) fn apply_edge(edge: &mut Edge, path: Option<&Element>, label: Option<&Element>) {
    if let Some(paint) = path.and_then(|p| p.paint.as_ref()) {
        apply_paint(&mut edge.style, paint, false);
    }
    if let Some(label) = label.and_then(Element::label) {
        apply_label(&mut edge.style, &mut edge.markup, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_and_rich_text() {
        assert_eq!(
            first_family("\"Recursive Variable\",arial,sans-serif"),
            "Recursive Variable"
        );
        let label = |html: &str, text: &str| Label {
            html: html.to_owned(),
            text: text.to_owned(),
            bounds: None,
            font: Font::default(),
            background: None,
            anchor: None,
        };
        assert_eq!(rich(&label("a &amp; b<br>c", "a & b\nc")), None);
        assert_eq!(
            rich(&label("a <b>b</b>", "a b")).as_deref(),
            Some("a <b>b</b>")
        );
    }
}
