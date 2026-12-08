//! Rendered XHTML labels → the markup draw.io's HTML labels accept.
//!
//! Formatting is kept (`b`, `i`, `u`, `s`, `sub`, `sup`, `code`, links, colors and weights
//! set inline); layout wrappers (`div`/`span` carrying only `display`, `max-width`…) are
//! unwrapped; paragraphs become line breaks; icon-font `<i class="fa …">` and scripts are
//! dropped (an icon is not italic text).

use std::fmt::Write as _;

use roxmltree::Node;

/// Inline CSS properties worth keeping on a `<span>`.
const KEPT_STYLES: [&str; 8] = [
    "color",
    "background-color",
    "font-weight",
    "font-style",
    "text-decoration",
    "font-size",
    "font-family",
    "vertical-align",
];

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Collapses whitespace inside lines, drops empty lines at both ends.
pub(crate) fn normalize_text(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let first = lines.iter().position(|l| !l.is_empty());
    let last = lines.iter().rposition(|l| !l.is_empty());
    match (first, last) {
        (Some(first), Some(last)) => lines[first..=last].join("\n"),
        _ => String::new(),
    }
}

fn is_icon(node: Node<'_, '_>) -> bool {
    node.attribute("class").is_some_and(|c| {
        c.split_whitespace()
            .any(|c| c == "fa" || c.starts_with("fa-") || c.starts_with("fa:") || c == "label-icon")
    })
}

/// Inline style restricted to [`KEPT_STYLES`].
fn kept_style(node: Node<'_, '_>) -> String {
    node.attribute("style")
        .map(crate::css::parse_declarations)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, _, _)| KEPT_STYLES.contains(&name.as_str()))
        .map(|(name, value, _)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// At the start of a line: nothing written yet, or a break last.
fn at_line_start(text: &str) -> bool {
    text.is_empty() || text.ends_with('\n')
}

/// Appends `node` as draw.io markup to `html` and as text to `text`.
#[expect(clippy::too_many_lines, reason = "one arm per HTML element family")]
pub(crate) fn convert(node: Node<'_, '_>, html: &mut String, text: &mut String) {
    if let Some(content) = node.text().filter(|_| node.is_text()) {
        // Whitespace-only nodes between block elements carry no text.
        if content.trim().is_empty() && at_line_start(text) {
            return;
        }
        if content.trim().is_empty() {
            if !text.ends_with(' ') {
                html.push(' ');
                text.push(' ');
            }
            return;
        }
        let collapsed: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let collapsed = if content.starts_with(char::is_whitespace) && !collapsed.is_empty() {
            format!(" {collapsed}")
        } else {
            collapsed
        };
        let collapsed = if content.ends_with(char::is_whitespace) && !content.trim().is_empty() {
            format!("{collapsed} ")
        } else {
            collapsed
        };
        html.push_str(&escape(&collapsed));
        text.push_str(&collapsed);
        return;
    }
    if !node.is_element() || is_icon(node) {
        return;
    }
    let name = node.tag_name().name().to_ascii_lowercase();
    let children = |html: &mut String, text: &mut String| {
        for child in node.children() {
            convert(child, html, text);
        }
    };
    match name.as_str() {
        "script" | "style" | "img" | "svg" | "math" | "annotation" => {}
        "br" => {
            html.push_str("<br>");
            text.push('\n');
        }
        "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" => {
            // Block: its own line(s).
            if !at_line_start(text) {
                html.push_str("<br>");
                text.push('\n');
            }
            let style = kept_style(node);
            let wrap = matches!(name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
            if wrap {
                html.push_str("<b>");
            }
            if !style.is_empty() {
                let _ = write!(html, "<span style=\"{}\">", escape(&style));
            }
            children(html, text);
            if !style.is_empty() {
                html.push_str("</span>");
            }
            if wrap {
                html.push_str("</b>");
            }
            if !at_line_start(text) {
                html.push_str("<br>");
                text.push('\n');
            }
        }
        "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" | "sub" | "sup" | "code"
        | "small" | "big" | "mark" | "ins" | "kbd" => {
            let tag = match name.as_str() {
                "strong" => "b",
                "em" => "i",
                "del" | "strike" => "s",
                "ins" => "u",
                other => other,
            };
            let _ = write!(html, "<{tag}>");
            children(html, text);
            let _ = write!(html, "</{tag}>");
        }
        "a" => match node.attribute("href") {
            Some(href)
                if !href
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("javascript:") =>
            {
                let _ = write!(html, "<a href=\"{}\">", escape(href));
                children(html, text);
                html.push_str("</a>");
            }
            _ => children(html, text),
        },
        _ => {
            // span, div wrappers, unknown inline elements: keep meaningful inline style.
            let style = kept_style(node);
            if style.is_empty() {
                children(html, text);
            } else {
                let _ = write!(html, "<span style=\"{}\">", escape(&style));
                children(html, text);
                html.push_str("</span>");
            }
        }
    }
}

/// Styles the label's font already carries (its first run's computed font).
const FONT_STYLES: [&str; 6] = [
    "color",
    "font-weight",
    "font-style",
    "font-size",
    "font-family",
    "background-color",
];

/// Final clean-up: breaks moved out of closing tags, no leading or trailing breaks, and
/// no span wrapping the whole label with only what the label's font already says.
pub(crate) fn finish(html: &str) -> String {
    let mut s = html.to_owned();
    loop {
        let before = s.clone();
        for tag in ["span", "b", "i", "u", "s", "sub", "sup", "code", "a"] {
            s = s.replace(&format!("<br></{tag}>"), &format!("</{tag}><br>"));
        }
        s = trim_breaks(&s);
        if let Some(inner) = unwrap_span(&s) {
            let inner = inner.to_owned();
            s = inner;
        }
        if s == before {
            return s;
        }
    }
}

fn trim_breaks(html: &str) -> String {
    let mut s = html.trim();
    loop {
        let before = s;
        s = s.trim_start_matches("<br>").trim_end_matches("<br>").trim();
        if s == before {
            return s.to_owned();
        }
    }
}

/// The content of a `<span style>` enclosing all of `html`, when its style is font-only.
fn unwrap_span(html: &str) -> Option<&str> {
    let rest = html.strip_prefix("<span style=\"")?;
    let (style, inner) = rest.split_once("\">")?;
    let inner = inner.strip_suffix("</span>")?;
    // The first span must close at the very end: balanced inside.
    let mut depth = 0i32;
    for (i, _) in inner.match_indices('<') {
        let tail = &inner[i..];
        if tail.starts_with("<span") {
            depth += 1;
        } else if tail.starts_with("</span>") {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
    }
    let font_only = style.split(';').all(|d| {
        d.split_once(':')
            .is_none_or(|(name, _)| FONT_STYLES.contains(&name.trim()))
    });
    (depth == 0 && font_only).then_some(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(xhtml: &str) -> (String, String) {
        let doc = roxmltree::Document::parse(xhtml).unwrap();
        let (mut html, mut text) = (String::new(), String::new());
        for child in doc.root_element().children() {
            convert(child, &mut html, &mut text);
        }
        (finish(&html), normalize_text(&text))
    }

    #[test]
    fn keeps_formatting_and_drops_layout() {
        let (html, text) = render(
            r#"<foreignObject><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; max-width: 200px"><span class="nodeLabel"><p>A <strong>bold</strong> <em>move</em> &amp; <i class="fa fa-user"></i>more</p><p>line <span style="color: red; display: block">two</span></p></span></div></foreignObject>"#,
        );
        assert_eq!(
            html,
            "A <b>bold</b> <i>move</i> &amp; more<br>line <span style=\"color: red\">two</span>"
        );
        assert_eq!(text, "A bold move & more\nline two");
    }

    #[test]
    fn unwraps_font_only_spans() {
        let (html, _) = render(
            r#"<x><span style="color: #fff"><span style="color: red"><p>Do <b>it</b></p></span></span></x>"#,
        );
        assert_eq!(html, "Do <b>it</b>");
        let (html, _) =
            render(r#"<x><span style="text-decoration: underline"><p>u</p></span></x>"#);
        assert_eq!(html, "<span style=\"text-decoration: underline\">u</span>");
    }

    #[test]
    fn breaks_and_links() {
        let (html, text) = render(
            r#"<x><span>one<br/>two <a href="https://e.org">link</a><a href="javascript:x()">no</a></span></x>"#,
        );
        assert_eq!(html, "one<br>two <a href=\"https://e.org\">link</a>no");
        assert_eq!(text, "one\ntwo linkno");
    }
}
