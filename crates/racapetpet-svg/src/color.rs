//! CSS colors, as `cssparser-color` parses them, and alpha compositing.

/// A color with its alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha, 0–1.
    pub a: f64,
}

impl Rgba {
    /// `#rrggbb`, alpha ignored.
    #[must_use]
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// The opaque color it shows as over `background` (alpha compositing).
    #[must_use]
    pub fn over(self, background: Self) -> Self {
        let mix =
            |c: u8, under: u8| byte(f64::from(c) * self.a + f64::from(under) * (1.0 - self.a));
        Self {
            r: mix(self.r, background.r),
            g: mix(self.g, background.g),
            b: mix(self.b, background.b),
            a: 1.0,
        }
    }

    /// Opaque white.
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 1.0,
    };
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0–255"
)]
fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Parses a CSS color with Servo's `cssparser-color`; `None` for `none`, `currentColor`,
/// gradients, references and the colour spaces a diagram renderer does not emit (`Lab`, `LCh`,
/// `Oklab`…).
#[must_use]
pub fn parse(value: &str) -> Option<Rgba> {
    use cssparser_color::{Color, hsl_to_rgb, hwb_to_rgb};

    let value = value.trim().trim_end_matches("!important");
    let mut parser = cssparser::Parser::new(value);
    let color = parser.parse_entirely(Color::parse).ok()?;
    let unit = |hue: Option<f32>| hue.unwrap_or(0.0).rem_euclid(360.0) / 360.0;
    let (r, g, b, a) = match color {
        Color::Rgba(c) => {
            return Some(Rgba {
                r: c.red,
                g: c.green,
                b: c.blue,
                a: f64::from(c.alpha),
            });
        }
        Color::Hsl(c) => {
            let (r, g, b) = hsl_to_rgb(
                unit(c.hue),
                c.saturation.unwrap_or(0.0),
                c.lightness.unwrap_or(0.0),
            );
            (r, g, b, c.alpha)
        }
        Color::Hwb(c) => {
            let (r, g, b) = hwb_to_rgb(
                unit(c.hue),
                c.whiteness.unwrap_or(0.0),
                c.blackness.unwrap_or(0.0),
            );
            (r, g, b, c.alpha)
        }
        _ => return None,
    };
    Some(Rgba {
        r: byte(f64::from(r) * 255.0),
        g: byte(f64::from(g) * 255.0),
        b: byte(f64::from(b) * 255.0),
        a: f64::from(a.unwrap_or(1.0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_of(value: &str) -> Option<String> {
        parse(value).map(|c| c.over(Rgba::WHITE).hex())
    }

    #[test]
    fn parses_css_colors() {
        assert_eq!(hex_of("#ABC").as_deref(), Some("#aabbcc"));
        assert_eq!(hex_of("rgb(255, 0, 10)").as_deref(), Some("#ff000a"));
        assert_eq!(hex_of("rgb(100% 0% 0% / 50%)").as_deref(), Some("#ff8080"));
        assert_eq!(
            hex_of("rgba(204, 204, 204, 0.5)").as_deref(),
            Some("#e6e6e6")
        );
        assert_eq!(hex_of("hsl(-120, 0%, 80%)").as_deref(), Some("#cccccc"));
        assert_eq!(hex_of("hsl(240, 100%, 50%)").as_deref(), Some("#0000ff"));
        assert_eq!(hex_of("hsl(80, 100%, 96.27%)").as_deref(), Some("#f9ffec"));
        assert_eq!(hex_of("RebeccaPurple").as_deref(), Some("#663399"));
        assert_eq!(parse("transparent").map(|c| c.a), Some(0.0));
        assert_eq!(hex_of("#00000080").as_deref(), Some("#7f7f7f"));
        assert_eq!(parse("none"), None);
        assert_eq!(parse("url(#g)"), None);
        assert_eq!(parse("rgb(1,2)"), None);
    }
}
