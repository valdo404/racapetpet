//! Cell values (HTML labels) and the child cells some semantic shapes are made of.

use std::fmt::Write as _;

use racapetpet_ir::{CompartmentLayout, Detail, Node, Rect, Shape, TextLine};

use crate::font::{self, FontResolver};
use crate::num::fmt_num;

/// Escapes plain text for a `html=1` label: markup characters, then line breaks as `<br>`.
pub(crate) fn html_label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br>"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn html_line(line: &TextLine) -> String {
    let mut html = html_label(&line.text);
    if line.underline {
        html = format!("<u>{html}</u>");
    }
    if line.italic {
        html = format!("<i>{html}</i>");
    }
    if line.bold {
        html = format!("<b>{html}</b>");
    }
    html
}

/// The `value` of a node's own cell.
pub(crate) fn node_value(node: &Node) -> String {
    match &node.detail {
        Detail::Compartments {
            stereotype: Some(stereotype),
            ..
        } => format!(
            "&laquo;{}&raquo;<br>{}",
            html_label(stereotype),
            html_label(&node.label)
        ),
        Detail::C4 { .. } if node.markup.is_some() => node.markup.clone().unwrap_or_default(),
        Detail::C4 {
            type_label,
            technology,
            description,
        } => {
            let kind = match technology {
                Some(technology) => {
                    format!("{}: {}", html_label(type_label), html_label(technology))
                }
                None => html_label(type_label),
            };
            let mut html = format!(
                "<font style=\"font-size: 16px\"><b>{}</b></font><div>[{kind}]</div>",
                html_label(&node.label)
            );
            if let Some(description) = description.as_deref().filter(|d| !d.is_empty()) {
                html.push_str("<br><div><font style=\"font-size: 11px\">");
                html.push_str(&html_label(description));
                html.push_str("</font></div>");
            }
            html
        }
        _ => node
            .markup
            .clone()
            .unwrap_or_else(|| html_label(&node.label)),
    }
}

/// A cell drawn inside a node, geometry relative to the node.
pub(crate) struct Child {
    pub suffix: String,
    pub value: String,
    pub style: String,
    pub bounds: Rect,
}

const ROW_STYLE: &str = "text;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;overflow=hidden;rotatable=0;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;whiteSpace=wrap;html=1;";
const DIVIDER_STYLE: &str = "line;strokeWidth=1;fillColor=none;align=left;verticalAlign=middle;spacingTop=-1;spacingLeft=3;spacingRight=3;rotatable=0;labelPosition=right;points=[];portConstraint=eastwest;strokeColor=inherit;";

/// Height of a compartment box's header.
pub(crate) fn header_height(node: &Node) -> f64 {
    if let Detail::Compartments {
        layout: Some(layout),
        ..
    } = &node.detail
        && let Some(first) = layout.dividers.first()
    {
        return *first;
    }
    match &node.detail {
        Detail::Compartments {
            stereotype: Some(_),
            ..
        } => 40.0,
        _ => 26.0,
    }
}

const DIVIDER: f64 = 8.0;

/// Rows and dividers of a [`Shape::Compartments`] node, stacked under the header and stretched
/// to fill the node's height.
pub(crate) fn children(node: &Node, fonts: &dyn FontResolver) -> Vec<Child> {
    let (
        Shape::Compartments,
        Detail::Compartments {
            sections, layout, ..
        },
    ) = (&node.shape, &node.detail)
    else {
        return Vec::new();
    };
    let row_style = format!("{ROW_STYLE}{}", font_style(node, fonts));
    let even_style = format!("{row_style}spacingLeft=4;spacingRight=4;");
    if let Some(layout) = layout.as_ref().filter(|l| {
        l.dividers.len() == sections.len()
            && l.rows.len() == sections.len()
            && l.rows.iter().zip(sections).all(|(r, s)| r.len() == s.len())
    }) {
        return exact_children(node, sections, layout, &row_style);
    }
    let width = node.bounds.width;
    let header = header_height(node);
    let rows: usize = sections.iter().map(Vec::len).sum();
    let empty = sections.iter().filter(|s| s.is_empty()).count();
    #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
    let fixed = DIVIDER * (sections.len().saturating_sub(1) + empty) as f64;
    #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
    let row_height = if rows == 0 {
        0.0
    } else {
        ((node.bounds.height - header - fixed) / rows as f64).max(1.0)
    };
    let mut children = Vec::new();
    let mut y = header;
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            children.push(Child {
                suffix: format!("div{index}"),
                value: String::new(),
                style: DIVIDER_STYLE.to_owned(),
                bounds: Rect::new(0.0, y, width, DIVIDER),
            });
            y += DIVIDER;
        }
        if section.is_empty() {
            y += DIVIDER;
        }
        for (row, line) in section.iter().enumerate() {
            children.push(Child {
                suffix: format!("s{index}r{row}"),
                value: html_line(line),
                style: even_style.clone(),
                bounds: Rect::new(0.0, y, width, row_height),
            });
            y += row_height;
        }
    }
    children
}

/// Rows and dividers where the source drew them: dividers centered on their line, rows on
/// their text box, indented as the text was.
fn exact_children(
    node: &Node,
    sections: &[Vec<TextLine>],
    layout: &CompartmentLayout,
    row_style: &str,
) -> Vec<Child> {
    let width = node.bounds.width;
    let mut children = Vec::new();
    for (index, (section, rows)) in sections.iter().zip(&layout.rows).enumerate() {
        // The first divider is the header's bottom edge, drawn by the swimlane itself.
        if index > 0 {
            children.push(Child {
                suffix: format!("div{index}"),
                value: String::new(),
                style: DIVIDER_STYLE.to_owned(),
                bounds: Rect::new(0.0, layout.dividers[index] - DIVIDER / 2.0, width, DIVIDER),
            });
        }
        for (row, (line, text)) in section.iter().zip(rows).enumerate() {
            children.push(Child {
                suffix: format!("s{index}r{row}"),
                value: html_line(line),
                style: format!("{row_style}spacingLeft={};spacingRight=0;", fmt_num(text.x)),
                bounds: Rect::new(0.0, text.y, width, text.height),
            });
        }
    }
    children
}

/// The node's font, for the cells that carry its text.
fn font_style(node: &Node, fonts: &dyn FontResolver) -> String {
    let mut style = String::new();
    if let Some(families) = &node.style.font_family {
        for (key, value) in font::style_entries(fonts, families) {
            let _ = write!(style, "{key}={value};");
        }
    }
    if let Some(size) = node.style.font_size {
        let _ = write!(style, "fontSize={};", fmt_num(size));
    }
    if let Some(color) = &node.style.font_color {
        let _ = write!(style, "fontColor={};", color.as_str());
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_label_escapes_markup_and_breaks_lines() {
        assert_eq!(
            html_label("a < b & \"c\"\r\nd"),
            "a &lt; b &amp; &quot;c&quot;<br>d"
        );
    }

    #[test]
    fn compartments_fill_the_box() {
        let node = Node::new(
            "c",
            Shape::Compartments,
            "Duck",
            Rect::new(0.0, 0.0, 100.0, 90.0),
        )
        .with_detail(Detail::Compartments {
            stereotype: None,
            sections: vec![
                vec![TextLine::plain("+a"), TextLine::plain("-b")],
                vec![TextLine {
                    text: "go()".into(),
                    italic: true,
                    ..TextLine::default()
                }],
            ],
            layout: None,
        });
        let children = children(&node, &crate::FontChain::standard());
        assert_eq!(children.len(), 4);
        // 90 - 26 header - 8 divider = 56 for 3 rows.
        let last = &children[3];
        assert!((last.bounds.bottom() - 90.0).abs() < 1e-9);
        assert_eq!(last.value, "<i>go()</i>");
        assert_eq!(children[2].style, DIVIDER_STYLE);
    }
}
