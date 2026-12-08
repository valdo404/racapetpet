//! Mermaid labels → plain text with `\n` line breaks (the IR's label format).

/// Turns `<br>` variants into line breaks, drops other tags, decodes common entities and
/// Mermaid's `#name;` escapes. Markdown labels lose their emphasis markers.
pub(crate) fn plain(label: &str, markdown: bool) -> String {
    let mut out = String::with_capacity(label.len());
    let mut rest = label;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            out.push_str(after);
            rest = "";
            break;
        };
        let tag = after[1..end].trim().to_ascii_lowercase();
        let name = tag.trim_start_matches('/').trim_end_matches('/').trim();
        if name == "br" || name.starts_with("br ") {
            out.push('\n');
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    let mut text = decode_entities(&out);
    if markdown {
        text = text.replace("**", "").replace("__", "").replace('`', "");
    }
    text.trim().to_owned()
}

fn decode_entities(text: &str) -> String {
    const ENTITIES: [(&str, &str); 10] = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("#quot;", "\""),
        ("#lt;", "<"),
        ("#gt;", ">"),
        ("#35;", "#"),
    ];
    let mut text = text.to_owned();
    for (entity, value) in ENTITIES {
        text = text.replace(entity, value);
    }
    // Last, so `&amp;lt;` stays `&lt;`.
    text.replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn line_breaks_tags_and_entities() {
        assert_eq!(plain("a<br>b<BR/>c<br />d", false), "a\nb\nc\nd");
        assert_eq!(
            plain("<b>bold</b> &amp; #quot;q#quot;", false),
            "bold & \"q\""
        );
        assert_eq!(plain("x < y", false), "x < y");
        assert_eq!(plain("&amp;lt;", false), "&lt;");
    }

    #[test]
    fn markdown_markers_are_dropped() {
        assert_eq!(plain("**Hello** `code`", true), "Hello code");
        assert_eq!(plain("**kept**", false), "**kept**");
    }
}
