//! Mermaid `classDef` / `style` / `linkStyle` declarations (`fill:#f96`, `stroke-width:2px`…).

use racapetpet_ir::{Color, Style};

/// Applies declarations in order onto `style`; returns the ones that were not understood.
pub(crate) fn apply<'a>(
    style: &mut Style,
    declarations: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut ignored = Vec::new();
    for declaration in declarations {
        for part in declaration.split(';') {
            let Some((key, value)) = part.split_once(':') else {
                if !part.trim().is_empty() {
                    ignored.push(part.trim().to_owned());
                }
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_end_matches("!important").trim();
            let understood = match key.as_str() {
                "fill" => set_color(&mut style.fill, value),
                "stroke" => set_color(&mut style.stroke, value),
                "color" => set_color(&mut style.font_color, value),
                "stroke-width" => match parse_px(value) {
                    Some(width) => {
                        style.stroke_width = Some(width);
                        true
                    }
                    None => false,
                },
                "font-weight" => {
                    style.bold = value == "bold" || value.parse::<u16>().is_ok_and(|w| w >= 600);
                    true
                }
                "stroke-dasharray" => {
                    style.dashed = !matches!(value, "" | "0" | "none");
                    true
                }
                "font-style" => {
                    style.italic = value == "italic" || value == "oblique";
                    true
                }
                _ => false,
            };
            if !understood {
                ignored.push(format!("{key}:{value}"));
            }
        }
    }
    ignored
}

fn set_color(slot: &mut Option<Color>, value: &str) -> bool {
    match parse_color(value) {
        Some(color) => {
            *slot = Some(color);
            true
        }
        None => false,
    }
}

fn parse_px(value: &str) -> Option<f64> {
    value
        .trim_end_matches("px")
        .trim()
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite() && *v >= 0.0)
}

/// Any CSS color, composited over white when translucent (Mermaid draws on white).
pub(crate) fn parse_color(value: &str) -> Option<Color> {
    racapetpet_svg::color::parse(value)
        .filter(|c| c.a > 0.0)
        .and_then(|c| Color::hex(&c.over(racapetpet_svg::color::Rgba::WHITE).hex()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_known_declarations_in_order() {
        let mut style = Style::default();
        let ignored = apply(
            &mut style,
            [
                "fill:#f96",
                "stroke:#333,stroke-width:2px",
                "color:white !important",
                "font-weight:bold;stroke-dasharray: 5 5",
            ],
        );
        assert_eq!(style.fill, Color::hex("#ff9966"));
        assert_eq!(style.font_color, Color::hex("#ffffff"));
        assert!(style.bold);
        // "stroke:#333,stroke-width:2px" is not valid CSS: Mermaid splits on commas earlier.
        assert_eq!(style.stroke, None);
        assert!(style.dashed);
        assert!(ignored.contains(&"stroke:#333,stroke-width:2px".to_owned()));
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#ABCDEF80"), Color::hex("#d5e6f7"));
        assert_eq!(parse_color("rgb(255, 0, 10)"), Color::hex("#ff000a"));
        assert_eq!(parse_color("rgba(1,2,3,0.5)"), Color::hex("#808181"));
        assert_eq!(parse_color("hsl(-120, 0%, 80%)"), Color::hex("#cccccc"));
        assert_eq!(parse_color("Grey"), Color::hex("#808080"));
        assert_eq!(parse_color("none"), None);
        assert_eq!(parse_color("rgb(1,2)"), None);
    }
}
