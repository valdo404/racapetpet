//! Font resolution: which family a cell names for a CSS `font-family` list, and where draw.io
//! loads it from when it is a web font (`fontSource`, fetched when the diagram opens).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

use percent_encoding::utf8_percent_encode;
use racapetpet_ir::FontFace;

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

/// Google Fonts: families of the catalog load from the Google Fonts API (regular, italic, bold
/// and bold italic where they exist). Fontsource's `<Family> Variable` names (as Mermaid's
/// themes write them) resolve to `<Family>`.
///
/// [`GoogleFonts::online`] fetches the catalog at run time, once, on the first family the
/// resolvers before it did not know; when it cannot be fetched, nothing resolves here and
/// [`GoogleFonts::load_error`] says why.
#[derive(Debug)]
pub struct GoogleFonts {
    origin: Origin,
    catalog: OnceLock<Result<HashMap<String, String>, String>>,
}

#[derive(Debug)]
enum Origin {
    #[cfg_attr(not(feature = "web-fonts"), allow(dead_code))]
    Url(String),
    Families(Vec<String>),
}

/// Where Google publishes the catalog's metadata (JSON, families under `familyMetadataList`).
pub const GOOGLE_FONTS_METADATA: &str = "https://fonts.google.com/metadata/fonts";

impl GoogleFonts {
    /// The catalog published by Google, fetched on first use.
    #[cfg(feature = "web-fonts")]
    #[must_use]
    pub fn online() -> Self {
        Self::from_url(GOOGLE_FONTS_METADATA)
    }

    /// A catalog fetched on first use from `url` (Google's metadata format: a mirror, a proxy).
    #[cfg(feature = "web-fonts")]
    #[must_use]
    pub fn from_url(url: &str) -> Self {
        Self {
            origin: Origin::Url(url.to_owned()),
            catalog: OnceLock::new(),
        }
    }

    /// A catalog given as family names (tests, offline use).
    #[must_use]
    pub fn from_families<S: AsRef<str>>(families: impl IntoIterator<Item = S>) -> Self {
        Self {
            origin: Origin::Families(
                families
                    .into_iter()
                    .map(|f| f.as_ref().trim().to_owned())
                    .collect(),
            ),
            catalog: OnceLock::new(),
        }
    }

    /// Why the catalog could not be loaded, once a lookup tried to.
    #[must_use]
    pub fn load_error(&self) -> Option<&str> {
        self.catalog.get()?.as_ref().err().map(String::as_str)
    }

    fn catalog(&self) -> Option<&HashMap<String, String>> {
        self.catalog
            .get_or_init(|| {
                let families = match &self.origin {
                    Origin::Families(families) => families.clone(),
                    #[cfg(feature = "web-fonts")]
                    Origin::Url(url) => fetch_catalog(url)?,
                    #[cfg(not(feature = "web-fonts"))]
                    Origin::Url(_) => return Err("built without the web-fonts feature".into()),
                };
                Ok(families
                    .into_iter()
                    .filter(|family| !family.is_empty())
                    .map(|family| (family.to_lowercase(), family))
                    .collect())
            })
            .as_ref()
            .ok()
    }

    fn find(&self, family: &str) -> Option<&str> {
        let catalog = self.catalog()?;
        let lower = family.to_lowercase();
        catalog
            .get(&lower)
            .or_else(|| {
                lower
                    .strip_suffix(" variable")
                    .and_then(|base| catalog.get(base.trim_end()))
            })
            .map(String::as_str)
    }
}

/// Family names of Google's catalog metadata (served behind an anti-JSON-hijacking prefix).
///
/// # Errors
///
/// When the metadata is not JSON or has no family list.
pub fn parse_metadata(metadata: &str) -> Result<Vec<String>, String> {
    let json = metadata
        .find('{')
        .map_or(metadata, |start| &metadata[start..]);
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Google Fonts metadata: {e}"))?;
    let list = value
        .get("familyMetadataList")
        .and_then(serde_json::Value::as_array)
        .ok_or("Google Fonts metadata: no familyMetadataList")?;
    Ok(list
        .iter()
        .filter_map(|entry| entry.get("family")?.as_str().map(str::to_owned))
        .collect())
}

#[cfg(feature = "web-fonts")]
fn fetch_catalog(url: &str) -> Result<Vec<String>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .into();
    let metadata = agent
        .get(url)
        .call()
        .and_then(|mut response| {
            response
                .body_mut()
                .with_config()
                .limit(64 << 20)
                .read_to_string()
        })
        .map_err(|e| format!("fetching {url}: {e}"))?;
    parse_metadata(&metadata)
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

/// The `@font-face` rules a diagram's source declared ([`racapetpet_ir::FontFace`]): each
/// family loads from its own font file, before any other resolver is asked.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FontFaces<'a> {
    pub faces: &'a [FontFace],
    pub then: &'a dyn FontResolver,
}

impl FontResolver for FontFaces<'_> {
    fn resolve(&self, family: &str) -> Option<ResolvedFont> {
        self.faces
            .iter()
            .find(|face| face.family.eq_ignore_ascii_case(family))
            .map(|face| ResolvedFont {
                family: face.family.clone(),
                source: Some(face.source.clone()),
            })
            .or_else(|| self.then.resolve(family))
    }
}

/// Resolvers tried in order, the first answer winning.
#[derive(Debug, Clone, Default)]
pub struct FontChain(pub Vec<Arc<dyn FontResolver>>);

impl FontChain {
    /// System fonts only: no lookup leaves the machine.
    #[must_use]
    pub fn system() -> Self {
        Self(vec![Arc::new(SystemFonts)])
    }

    /// System fonts, then Google Fonts, whose catalog is fetched on first use.
    #[cfg(feature = "web-fonts")]
    #[must_use]
    pub fn web() -> Self {
        Self::system().then(GoogleFonts::online())
    }

    /// Tries `resolver` after the others.
    #[must_use]
    pub fn then(mut self, resolver: impl FontResolver + 'static) -> Self {
        self.0.push(Arc::new(resolver));
        self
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

    fn fixture() -> FontChain {
        FontChain::system().then(GoogleFonts::from_families(["Recursive", "Open Sans"]))
    }

    #[test]
    fn parses_google_metadata() {
        let metadata = r#")]}'
{"familyMetadataList":[{"family":"Recursive"},{"family":"Open Sans"}]}"#;
        assert_eq!(
            parse_metadata(metadata).unwrap(),
            ["Recursive", "Open Sans"]
        );
        assert!(parse_metadata("{}").is_err());
    }

    #[test]
    fn declared_font_faces_come_first() {
        let faces = [FontFace {
            family: "Open Sans".into(),
            source: "https://cdn.example/open-sans.woff2".into(),
        }];
        let chain = fixture();
        let fonts = FontFaces {
            faces: &faces,
            then: &chain,
        };
        assert_eq!(
            resolve(&fonts, "'open sans'").unwrap().source.as_deref(),
            Some("https://cdn.example/open-sans.woff2")
        );
        assert_eq!(resolve(&fonts, "Recursive").unwrap().family, "Recursive");
    }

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
        let fonts = fixture();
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
        let custom = FontChain::default()
            .then(WebFonts::default().with("Corp Sans", "https://cdn.example/corp.css"));
        assert_eq!(
            resolve(&custom, "corp sans").unwrap().source.as_deref(),
            Some("https://cdn.example/corp.css")
        );
    }

    #[test]
    fn writes_draw_io_entries() {
        assert_eq!(
            style_entries(&fixture(), "'Open Sans'"),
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
