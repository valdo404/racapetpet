//! Font resolution: which family a cell names for a CSS `font-family` list, and where draw.io
//! loads it from when it is a web font (`fontSource`, fetched when the diagram opens).

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use percent_encoding::utf8_percent_encode;

use crate::codec::URI_COMPONENT;

/// A family draw.io can draw text with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFont {
    /// Family name, as the cell's `fontFamily`.
    pub family: String,
    /// URL of a stylesheet declaring the family (`@font-face`), loaded by draw.io; `None` for
    /// a family the viewer already has.
    pub source: Option<String>,
}

impl ResolvedFont {
    /// A family the viewer already has.
    #[must_use]
    pub fn installed(family: &str) -> Self {
        Self {
            family: family.to_owned(),
            source: None,
        }
    }
}

/// Finds a font for one family name.
pub trait FontResolver: fmt::Debug + Send + Sync {
    /// The font for `family` (unquoted, as written), or `None` when this resolver does not know it.
    fn resolve(&self, family: &str) -> Option<ResolvedFont>;
}

/// The font for a CSS `font-family` list: the first family a resolver knows, else the first
/// family as written (draw.io then falls back to its default font).
#[must_use]
pub fn resolve(resolver: &dyn FontResolver, list: &str) -> Option<ResolvedFont> {
    let families = families(list);
    families
        .iter()
        .find_map(|family| resolver.resolve(family))
        .or_else(|| {
            families
                .first()
                .map(|family| ResolvedFont::installed(family))
        })
}

/// The families of a CSS `font-family` list: quoted strings, or identifier runs joined by a
/// space (`Trebuchet MS`).
#[must_use]
pub fn families(list: &str) -> Vec<String> {
    let mut parser = cssparser::Parser::new(list);
    parser
        .parse_comma_separated_ignoring_errors(|input| {
            if let Ok(quoted) = input.try_parse(cssparser::Parser::expect_string_cloned) {
                return Ok::<_, cssparser::ParseError<()>>(quoted.trim().to_owned());
            }
            let mut words = vec![input.expect_ident_cloned()?.to_string()];
            while let Ok(word) = input.try_parse(cssparser::Parser::expect_ident_cloned) {
                words.push(word.to_string());
            }
            Ok(words.join(" "))
        })
        .into_iter()
        .filter(|family| !family.is_empty())
        .collect()
}

/// Draw.io's own fonts, the web-safe fonts every viewer has, and the CSS generic families
/// mapped to draw.io's equivalents.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFonts;

const SYSTEM: [&str; 16] = [
    "Arial",
    "Arial Black",
    "Comic Sans MS",
    "Courier New",
    "Garamond",
    "Georgia",
    "Helvetica",
    "Impact",
    "Lucida Console",
    "Palatino Linotype",
    "Segoe UI",
    "Tahoma",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
    "Calibri",
];

const GENERIC: [(&str, &str); 7] = [
    ("sans-serif", "Helvetica"),
    ("system-ui", "Helvetica"),
    ("ui-sans-serif", "Helvetica"),
    ("serif", "Times New Roman"),
    ("monospace", "Courier New"),
    ("ui-monospace", "Courier New"),
    ("cursive", "Comic Sans MS"),
];

impl FontResolver for SystemFonts {
    fn resolve(&self, family: &str) -> Option<ResolvedFont> {
        SYSTEM
            .iter()
            .find(|known| known.eq_ignore_ascii_case(family))
            .or_else(|| {
                GENERIC
                    .iter()
                    .find(|(generic, _)| generic.eq_ignore_ascii_case(family))
                    .map(|(_, font)| font)
            })
            .map(|font| ResolvedFont::installed(font))
    }
}

/// The Google Fonts catalog (`data/google-fonts.txt`, refreshed by
/// `scripts/update-google-fonts.sh`): its families load from the Google Fonts API, regular,
/// italic, bold and bold italic where they exist. Fontsource's `<Family> Variable` names (as
/// Mermaid's themes write them) resolve to `<Family>`.
#[derive(Debug, Clone)]
pub struct GoogleFonts {
    by_lowercase: HashMap<String, String>,
}

impl GoogleFonts {
    /// The catalog built into this crate.
    #[must_use]
    pub fn builtin() -> Self {
        Self::from_catalog(include_str!("../data/google-fonts.txt"))
    }

    /// A catalog of family names, one per line.
    #[must_use]
    pub fn from_catalog(catalog: &str) -> Self {
        Self {
            by_lowercase: catalog
                .lines()
                .map(str::trim)
                .filter(|family| !family.is_empty())
                .map(|family| (family.to_lowercase(), family.to_owned()))
                .collect(),
        }
    }

    fn find(&self, family: &str) -> Option<&str> {
        let lower = family.to_lowercase();
        self.by_lowercase
            .get(&lower)
            .or_else(|| {
                lower
                    .strip_suffix(" variable")
                    .and_then(|base| self.by_lowercase.get(base.trim_end()))
            })
            .map(String::as_str)
    }
}

impl Default for GoogleFonts {
    fn default() -> Self {
        Self::builtin()
    }
}

impl FontResolver for GoogleFonts {
    fn resolve(&self, family: &str) -> Option<ResolvedFont> {
        let family = self.find(family)?;
        Some(ResolvedFont {
            family: family.to_owned(),
            source: Some(format!(
                "https://fonts.googleapis.com/css?family={}:400,400i,700,700i",
                family.replace(' ', "+")
            )),
        })
    }
}

/// Families declared explicitly, each with the stylesheet that loads it (self-hosted fonts,
/// another provider…); names match case-insensitively.
#[derive(Debug, Clone, Default)]
pub struct WebFonts {
    sources: Vec<(String, String)>,
}

impl WebFonts {
    /// Adds `family`, loaded from the stylesheet at `source`.
    #[must_use]
    pub fn with(mut self, family: &str, source: &str) -> Self {
        self.sources.push((family.to_owned(), source.to_owned()));
        self
    }
}

impl FontResolver for WebFonts {
    fn resolve(&self, family: &str) -> Option<ResolvedFont> {
        self.sources
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(family))
            .map(|(name, source)| ResolvedFont {
                family: name.clone(),
                source: Some(source.clone()),
            })
    }
}

/// Resolvers tried in order, the first answer winning.
#[derive(Debug, Clone, Default)]
pub struct FontChain(pub Vec<Arc<dyn FontResolver>>);

impl FontChain {
    /// System fonts, then Google Fonts.
    #[must_use]
    pub fn standard() -> Self {
        Self(vec![
            Arc::new(SystemFonts),
            Arc::new(GoogleFonts::builtin()),
        ])
    }

    /// Tries `resolver` before the others.
    #[must_use]
    pub fn first(mut self, resolver: impl FontResolver + 'static) -> Self {
        self.0.insert(0, Arc::new(resolver));
        self
    }
}

impl FontResolver for FontChain {
    fn resolve(&self, family: &str) -> Option<ResolvedFont> {
        self.0.iter().find_map(|resolver| resolver.resolve(family))
    }
}

/// `fontFamily` (and `fontSource`, URI-encoded as draw.io stores it) style entries.
pub(crate) fn style_entries(
    resolver: &dyn FontResolver,
    list: &str,
) -> Vec<(&'static str, String)> {
    let Some(font) = resolve(resolver, list) else {
        return Vec::new();
    };
    // draw.io splits the style on `;`.
    let mut entries = vec![("fontFamily", font.family.replace(';', ""))];
    if let Some(source) = font.source {
        entries.push((
            "fontSource",
            utf8_percent_encode(&source, URI_COMPONENT).to_string(),
        ));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_family_lists() {
        assert_eq!(
            families(r#""Recursive Variable",arial, Trebuchet  MS ,sans-serif"#),
            ["Recursive Variable", "arial", "Trebuchet MS", "sans-serif"]
        );
        assert_eq!(families("'Open Sans'"), ["Open Sans"]);
    }

    #[test]
    fn resolves_in_order() {
        let fonts = FontChain::standard();
        let font = |list| resolve(&fonts, list).unwrap();
        assert_eq!(
            font(r#""Recursive Variable",arial,sans-serif"#),
            ResolvedFont {
                family: "Recursive".into(),
                source: Some(
                    "https://fonts.googleapis.com/css?family=Recursive:400,400i,700,700i".into()
                ),
            }
        );
        assert_eq!(
            font(r#""trebuchet ms",verdana"#),
            ResolvedFont::installed("Trebuchet MS")
        );
        assert_eq!(
            font("Nope, monospace"),
            ResolvedFont::installed("Courier New")
        );
        assert_eq!(font("Nope, Other"), ResolvedFont::installed("Nope"));
        let custom = FontChain::standard()
            .first(WebFonts::default().with("Corp Sans", "https://cdn.example/corp.css"));
        assert_eq!(
            resolve(&custom, "corp sans").unwrap().source.as_deref(),
            Some("https://cdn.example/corp.css")
        );
    }

    #[test]
    fn writes_draw_io_entries() {
        assert_eq!(
            style_entries(&FontChain::standard(), "'Open Sans'"),
            [
                ("fontFamily", "Open Sans".to_owned()),
                (
                    "fontSource",
                    "https%3A%2F%2Ffonts.googleapis.com%2Fcss%3Ffamily%3DOpen%2BSans%3A400%2C400i%2C700%2C700i".to_owned()
                )
            ]
        );
    }
}
