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

/// Hex (`#rgb`, `#rrggbb`, alpha dropped), `rgb()`/`rgba()`, and the common named colors.
pub(crate) fn parse_color(value: &str) -> Option<Color> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(digits) = value.strip_prefix('#') {
        let without_alpha = match digits.len() {
            4 => &digits[..3],
            8 => &digits[..6],
            _ => digits,
        };
        return Color::hex(&format!("#{without_alpha}"));
    }
    if let Some(args) = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let channels: Vec<u8> = args
            .split(',')
            .take(3)
            .filter_map(|c| c.trim().parse::<f64>().ok())
            .map(|c| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped"
                )]
                let byte = c.round().clamp(0.0, 255.0) as u8;
                byte
            })
            .collect();
        let [r, g, b] = channels[..] else { return None };
        return Color::hex(&format!("#{r:02x}{g:02x}{b:02x}"));
    }
    let hex = match value.as_str() {
        "black" => "#000000",
        "white" => "#ffffff",
        "red" => "#ff0000",
        "green" => "#008000",
        "lime" => "#00ff00",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "pink" => "#ffc0cb",
        "gray" | "grey" => "#808080",
        "lightgray" | "lightgrey" => "#d3d3d3",
        "darkgray" | "darkgrey" => "#a9a9a9",
        "lightblue" => "#add8e6",
        "lightgreen" => "#90ee90",
        "cyan" | "aqua" => "#00ffff",
        "magenta" | "fuchsia" => "#ff00ff",
        "brown" => "#a52a2a",
        "navy" => "#000080",
        "teal" => "#008080",
        "olive" => "#808000",
        "maroon" => "#800000",
        "silver" => "#c0c0c0",
        "gold" => "#ffd700",
        _ => return None,
    };
    Color::hex(hex)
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
        assert_eq!(parse_color("#ABCDEF80"), Color::hex("#abcdef"));
        assert_eq!(parse_color("rgb(255, 0, 10)"), Color::hex("#ff000a"));
        assert_eq!(parse_color("rgba(1,2,3,0.5)"), Color::hex("#010203"));
        assert_eq!(parse_color("Grey"), Color::hex("#808080"));
        assert_eq!(parse_color("none"), None);
        assert_eq!(parse_color("rgb(1,2)"), None);
    }
}
