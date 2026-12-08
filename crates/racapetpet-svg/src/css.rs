//! The style the renderer's stylesheet gives each SVG element.
//!
//! Parsing is `cssparser`'s, selector matching and specificity are Servo's `selectors`:
//! this module only adapts `roxmltree` nodes to them and applies the cascade (`!important`,
//! specificity, source order, inline styles, presentation attributes) and inheritance.

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser, ToCss, Token,
};
use racapetpet_ir::FontFace;
use roxmltree::{Node, NodeId};
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::BloomFilter;
use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::{ElementSelectorFlags, matches_selector};
use selectors::parser::{ParseRelative, Selector, SelectorList, SelectorParseErrorKind};
use selectors::{OpaqueElement, SelectorImpl};

/// Properties inherited from the parent when not set (SVG and CSS).
const INHERITED: [&str; 15] = [
    "fill",
    "fill-opacity",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-opacity",
    "color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-anchor",
    "text-align",
    "dominant-baseline",
    "visibility",
];

/// SVG attributes that act as (lowest-priority) style declarations.
const PRESENTATION: [&str; 20] = [
    "fill",
    "fill-opacity",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-opacity",
    "opacity",
    "color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-anchor",
    "visibility",
    "display",
    "filter",
    "dominant-baseline",
    "alignment-baseline",
    "rx",
    "ry",
];

/// One `name: value [!important]` declaration, name lower-cased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
}

/// The declarations of a style attribute or rule body, in source order; invalid ones are
/// dropped, as a browser does.
#[must_use]
pub fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut parser = Parser::new(body);
    RuleBodyParser::new(&mut parser, &mut Declarations)
        .filter_map(Result::ok)
        .collect()
}

/// Parsed stylesheet, with the declared values of each element memoized.
#[derive(Debug, Default)]
pub(crate) struct StyleSheet {
    rules: Vec<Rule>,
    font_faces: Vec<FontFace>,
    /// One byte per document node: their addresses identify elements for `selectors`.
    anchors: Box<[u8]>,
    declared: RefCell<HashMap<NodeId, Rc<Declared>>>,
}

#[derive(Debug)]
struct Rule {
    selectors: SelectorList<Svg>,
    declarations: Vec<Declaration>,
}

/// Winning declaration per property, with its rank.
type Declared = HashMap<String, (Rank, String)>;

/// Origin (presentation attribute, sheet, inline, then `!important` sheet and inline),
/// specificity, source order: the cascade's ordering.
type Rank = (u8, u32, usize);

impl StyleSheet {
    /// Parses every `<style>` element of the document.
    pub(crate) fn from_document(document: &roxmltree::Document<'_>) -> Self {
        let mut sheet = Self {
            anchors: vec![0; document.descendants().count()].into_boxed_slice(),
            ..Self::default()
        };
        for style in document
            .descendants()
            .filter(|n| n.tag_name().name() == "style")
        {
            let text: String = style.children().filter_map(|c| c.text()).collect();
            sheet.parse(&text);
        }
        sheet
    }

    fn parse(&mut self, css: &str) {
        let mut parser = Parser::new(css);
        let items: Vec<Item> = StyleSheetParser::new(&mut parser, &mut Rules)
            .filter_map(Result::ok)
            .flatten()
            .collect();
        for item in items {
            match item {
                Item::Style(rule) => self.rules.push(rule),
                Item::FontFace(face) => self.font_faces.push(face),
            }
        }
    }

    /// The fonts the sheet declares with their file (`@font-face` with a `url()` source).
    pub(crate) fn font_faces(&self) -> &[FontFace] {
        &self.font_faces
    }

    /// Value of `property` set on `node` itself (cascade, no inheritance).
    pub(crate) fn specified(&self, node: Node<'_, '_>, property: &str) -> Option<String> {
        self.declared(node)
            .get(property)
            .map(|(_, value)| value.clone())
    }

    /// Computed value: specified, else inherited for inherited properties.
    pub(crate) fn computed(&self, node: Node<'_, '_>, property: &str) -> Option<String> {
        let mut current = Some(node);
        while let Some(n) = current.filter(Node::is_element) {
            if let Some(value) = self.specified(n, property) {
                if value != "inherit" {
                    return Some(value);
                }
            } else if !INHERITED.contains(&property) {
                return None;
            }
            current = n.parent();
        }
        None
    }

    fn declared(&self, node: Node<'_, '_>) -> Rc<Declared> {
        if let Some(declared) = self.declared.borrow().get(&node.id()) {
            return Rc::clone(declared);
        }
        let mut declared = Declared::new();
        let mut put = |declaration: &Declaration, origin: u8, specificity: u32, order: usize| {
            let origin = origin + if declaration.important { 2 } else { 0 };
            let rank = (origin, specificity, order);
            if declared
                .get(&declaration.name)
                .is_none_or(|(best, _)| *best <= rank)
            {
                declared.insert(declaration.name.clone(), (rank, declaration.value.clone()));
            }
        };
        for attribute in node.attributes() {
            if PRESENTATION.contains(&attribute.name()) {
                let declaration = Declaration {
                    name: attribute.name().to_owned(),
                    value: attribute.value().trim().to_owned(),
                    important: false,
                };
                put(&declaration, 0, 0, 0);
            }
        }
        let element = Element {
            node,
            anchors: &self.anchors,
        };
        let mut caches = SelectorCaches::default();
        let mut context = MatchingContext::new(
            MatchingMode::Normal,
            None,
            &mut caches,
            QuirksMode::NoQuirks,
            NeedsSelectorFlags::No,
            MatchingForInvalidation::No,
        );
        for (order, rule) in self.rules.iter().enumerate() {
            let specificity = rule
                .selectors
                .slice()
                .iter()
                .filter(|selector| matches_selector(selector, 0, None, element, &mut context))
                .map(Selector::specificity)
                .max();
            if let Some(specificity) = specificity {
                for declaration in &rule.declarations {
                    put(declaration, 1, specificity, order);
                }
            }
        }
        if let Some(style) = node.attribute("style") {
            for (order, declaration) in parse_declarations(style).iter().enumerate() {
                put(declaration, 2, 0, order);
            }
        }
        let declared = Rc::new(declared);
        self.declared
            .borrow_mut()
            .insert(node.id(), Rc::clone(&declared));
        declared
    }
}

/// What a stylesheet contributes.
enum Item {
    Style(Rule),
    FontFace(FontFace),
}

/// The at-rules that matter for a static rendering.
enum AtRule {
    /// `@media`, `@supports`: their rules apply (screen rendering).
    Group,
    FontFace,
    /// `@keyframes`, `@page`…
    Skipped,
}

/// Rule parser: style rules, those inside `@media` and `@supports`, and `@font-face`; other
/// at-rules are skipped.
struct Rules;

impl<'i> QualifiedRuleParser<'i> for Rules {
    type Prelude = SelectorList<Svg>;
    type QualifiedRule = Vec<Item>;
    type Error = SelectorParseErrorKind;

    fn parse_prelude(
        &mut self,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        SelectorList::parse(&SelectorParser, input, ParseRelative::No)
    }

    fn parse_block(
        &mut self,
        selectors: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, ParseError<Self::Error>> {
        let declarations = RuleBodyParser::new(input, &mut Declarations)
            .filter_map(Result::ok)
            .collect();
        Ok(vec![Item::Style(Rule {
            selectors,
            declarations,
        })])
    }
}

impl<'i> AtRuleParser<'i> for Rules {
    type Prelude = AtRule;
    type AtRule = Vec<Item>;
    type Error = SelectorParseErrorKind;

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        while input.next().is_ok() {}
        Ok(
            if name.eq_ignore_ascii_case("media") || name.eq_ignore_ascii_case("supports") {
                AtRule::Group
            } else if name.eq_ignore_ascii_case("font-face") {
                AtRule::FontFace
            } else {
                AtRule::Skipped
            },
        )
    }

    fn rule_without_block(
        &mut self,
        _rule: Self::Prelude,
        _start: &ParserState,
    ) -> Result<Self::AtRule, ()> {
        Ok(Vec::new())
    }

    fn parse_block(
        &mut self,
        rule: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, ParseError<Self::Error>> {
        Ok(match rule {
            AtRule::Group => StyleSheetParser::new(input, &mut Self)
                .filter_map(Result::ok)
                .flatten()
                .collect(),
            AtRule::FontFace => {
                let declarations: Vec<Declaration> = RuleBodyParser::new(input, &mut Declarations)
                    .filter_map(Result::ok)
                    .collect();
                font_face(&declarations)
                    .map(Item::FontFace)
                    .into_iter()
                    .collect()
            }
            AtRule::Skipped => Vec::new(),
        })
    }
}

/// A `@font-face` with a family and a `url()` source (the first one: browsers try them in
/// order); `local()` sources name installed fonts and give nothing to load.
fn font_face(declarations: &[Declaration]) -> Option<FontFace> {
    let value = |name: &str| {
        declarations
            .iter()
            .rev()
            .find(|d| d.name == name)
            .map(|d| d.value.as_str())
    };
    let family = {
        let mut parser = Parser::new(value("font-family")?);
        parser
            .try_parse(|i| i.expect_string_cloned().map(|s| s.to_string()))
            .or_else(|_| {
                let mut words = Vec::new();
                while let Ok(word) = parser.expect_ident_cloned() {
                    words.push(word.to_string());
                }
                if words.is_empty() {
                    Err(())
                } else {
                    Ok(words.join(" "))
                }
            })
            .ok()?
    };
    let mut parser = Parser::new(value("src")?);
    let source = parser
        .parse_comma_separated_ignoring_errors(|input| {
            let url = match input.next()?.clone() {
                Token::UnquotedUrl(url) => Some(url.to_string()),
                Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                    Some(input.parse_nested_block(|nested| {
                        Ok::<_, ParseError<()>>(nested.expect_string()?.to_string())
                    })?)
                }
                _ => None,
            };
            while input.next().is_ok() {}
            Ok::<_, ParseError<()>>(url)
        })
        .into_iter()
        .flatten()
        .next()?;
    Some(FontFace {
        family: family.trim().to_owned(),
        source,
    })
}

/// Declaration-only rule body parser; values are kept as source text.
struct Declarations;

impl<'i> DeclarationParser<'i> for Declarations {
    type Declaration = Declaration;
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _start: &ParserState,
    ) -> Result<Self::Declaration, ParseError<Self::Error>> {
        let start = input.position();
        let mut end = start;
        let mut important = false;
        while !input.is_exhausted() {
            if input.try_parse(cssparser::parse_important).is_ok() {
                important = true;
                break;
            }
            let block = matches!(
                input.next_including_whitespace_and_comments()?,
                Token::Function(_)
                    | Token::ParenthesisBlock
                    | Token::SquareBracketBlock
                    | Token::CurlyBracketBlock
            );
            if block {
                // Consumed here so that `position` lands after the closing bracket.
                input.parse_nested_block(|nested| {
                    while nested.next_including_whitespace_and_comments().is_ok() {}
                    Ok::<_, ParseError<()>>(())
                })?;
            }
            end = input.position();
        }
        input.expect_exhausted()?;
        let value = input.slice(start..end).trim();
        if value.is_empty() {
            return Err(input.new_error_for_next_token());
        }
        Ok(Declaration {
            name: name.to_ascii_lowercase(),
            value: value.to_owned(),
            important,
        })
    }
}

impl AtRuleParser<'_> for Declarations {
    type Prelude = ();
    type AtRule = Declaration;
    type Error = ();
}

impl QualifiedRuleParser<'_> for Declarations {
    type Prelude = ();
    type QualifiedRule = Declaration;
    type Error = ();
}

impl RuleBodyItemParser<'_, Declaration, ()> for Declarations {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

/// `selectors` glue: plain strings for every name, no pseudo-element and no
/// non-tree-structural pseudo-class (`:hover`… never match a static rendering).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Svg;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Name(String);

impl From<&str> for Name {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl Borrow<str> for Name {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl ToCss for Name {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_identifier(&self.0, dest)
    }
}

impl precomputed_hash::PrecomputedHash for Name {
    fn precomputed_hash(&self) -> u32 {
        // FNV-1a; only the (unused) Bloom filter reads it.
        self.0.bytes().fold(0x811c_9dc5, |hash: u32, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }
}

/// Uninhabited: no pseudo-class or pseudo-element parses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Never {}

impl ToCss for Never {
    fn to_css<W: fmt::Write>(&self, _dest: &mut W) -> fmt::Result {
        match *self {}
    }
}

impl selectors::parser::NonTSPseudoClass for Never {
    fn is_active_or_hover(&self) -> bool {
        match *self {}
    }

    fn is_user_action_state(&self) -> bool {
        match *self {}
    }
}

impl selectors::parser::PseudoElement for Never {}

impl SelectorImpl for Svg {
    type ExtraMatchingData<'a> = ();
    type AttrValue = Name;
    type Identifier = Name;
    type LocalName = Name;
    type NamespaceUrl = Name;
    type NamespacePrefix = Name;
    type BorrowedNamespaceUrl = str;
    type BorrowedLocalName = str;
    type NonTSPseudoClass = Never;
    type PseudoElement = Never;
}

struct SelectorParser;

impl selectors::parser::Parser<'_> for SelectorParser {
    type Impl = Svg;
    type Error = SelectorParseErrorKind;

    fn parse_is_and_where(&self) -> bool {
        true
    }

    fn parse_nth_child_of(&self) -> bool {
        true
    }
}

/// A `roxmltree` element seen by `selectors`.
#[derive(Debug, Clone, Copy)]
struct Element<'s, 'a, 'i> {
    node: Node<'a, 'i>,
    anchors: &'s [u8],
}

impl<'a, 'i> Element<'_, 'a, 'i> {
    fn with(self, node: Option<Node<'a, 'i>>) -> Option<Self> {
        node.map(|node| Self { node, ..self })
    }
}

impl selectors::Element for Element<'_, '_, '_> {
    type Impl = Svg;

    fn opaque(&self) -> OpaqueElement {
        OpaqueElement::new(&self.anchors[self.node.id().get_usize()])
    }

    fn parent_element(&self) -> Option<Self> {
        self.with(self.node.parent_element())
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.with(self.node.prev_sibling_element())
    }

    fn next_sibling_element(&self) -> Option<Self> {
        self.with(self.node.next_sibling_element())
    }

    fn first_element_child(&self) -> Option<Self> {
        self.with(self.node.first_element_child())
    }

    fn is_html_element_in_html_document(&self) -> bool {
        false
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.node.tag_name().name() == name
    }

    fn has_namespace(&self, namespace: &str) -> bool {
        self.node.tag_name().namespace().unwrap_or("") == namespace
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.node.tag_name() == other.node.tag_name()
    }

    fn attr_matches(
        &self,
        namespace: &NamespaceConstraint<&Name>,
        local_name: &Name,
        operation: &AttrSelectorOperation<&Name>,
    ) -> bool {
        self.node.attributes().any(|attribute| {
            attribute.name() == local_name.0
                && match namespace {
                    NamespaceConstraint::Any => true,
                    NamespaceConstraint::Specific(url) => {
                        attribute.namespace().unwrap_or("") == url.0
                    }
                }
                && operation.eval_str(attribute.value())
        })
    }

    fn match_non_ts_pseudo_class(
        &self,
        pseudo_class: &Never,
        _context: &mut MatchingContext<'_, Svg>,
    ) -> bool {
        match *pseudo_class {}
    }

    fn match_pseudo_element(
        &self,
        pseudo_element: &Never,
        _context: &mut MatchingContext<'_, Svg>,
    ) -> bool {
        match *pseudo_element {}
    }

    fn apply_selector_flags(&self, _flags: ElementSelectorFlags) {}

    fn is_link(&self) -> bool {
        false
    }

    fn is_html_slot_element(&self) -> bool {
        false
    }

    fn has_id(&self, id: &Name, case_sensitivity: CaseSensitivity) -> bool {
        self.node
            .attribute("id")
            .is_some_and(|own| case_sensitivity.eq(own.as_bytes(), id.0.as_bytes()))
    }

    fn has_class(&self, name: &Name, case_sensitivity: CaseSensitivity) -> bool {
        self.node
            .attribute("class")
            .unwrap_or("")
            .split_ascii_whitespace()
            .any(|class| case_sensitivity.eq(class.as_bytes(), name.0.as_bytes()))
    }

    fn has_custom_state(&self, _name: &Name) -> bool {
        false
    }

    fn imported_part(&self, _name: &Name) -> Option<Name> {
        None
    }

    fn is_part(&self, _name: &Name) -> bool {
        false
    }

    fn is_empty(&self) -> bool {
        !self
            .node
            .children()
            .any(|c| c.is_element() || c.text().is_some_and(|t| !t.is_empty()))
    }

    fn is_root(&self) -> bool {
        self.node.parent().is_some_and(|p| p.is_root())
    }

    fn add_element_unique_hashes(&self, _filter: &mut BloomFilter) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" id="m">
      <style>
        /* theme */
        #m .node rect { fill: #fff; stroke: #333; stroke-width: 2px }
        #m [data-look="neo"].node:not(.special) rect { stroke: #f0f }
        #m g > rect:first-of-type { stroke-dasharray: 3 }
        #m .label { color: #123456; font-family: "Trebuchet MS", arial }
        @keyframes dash { to { stroke-dashoffset: 0 } }
        @media screen { #m [id$="b"] { opacity: 0.5 } }
        :root { --x: 1 }
        @font-face { font-family: "Corp Sans"; src: local(Corp), url("https://cdn.example/corp.woff2") format("woff2") }
        @font-face { font-family: Plain Mono; src: url(data:font/woff2;base64,AAAA) }
        @font-face { font-family: Installed; src: local(Installed) }
        #m .loud { fill: red !important }
      </style>
      <g class="node" data-look="neo">
        <rect id="a" style="fill: #eee"/>
        <rect id="b" fill="#000"/>
        <g class="label"><text id="t">x</text></g>
      </g>
      <g class="node special" data-look="neo"><rect id="c" class="loud" style="fill: blue"/></g>
    </svg>"##;

    fn find<'a, 'i>(doc: &'a roxmltree::Document<'i>, id: &str) -> Node<'a, 'i> {
        doc.descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap()
    }

    #[test]
    fn cascade_and_inheritance() {
        let doc = roxmltree::Document::parse(SVG).unwrap();
        let sheet = StyleSheet::from_document(&doc);
        let (a, b, c, t) = (
            find(&doc, "a"),
            find(&doc, "b"),
            find(&doc, "c"),
            find(&doc, "t"),
        );
        // Inline beats the sheet; the sheet beats presentation attributes.
        assert_eq!(sheet.computed(a, "fill").as_deref(), Some("#eee"));
        assert_eq!(sheet.computed(b, "fill").as_deref(), Some("#fff"));
        // `:not()` and attribute selectors, more specific than the plain rule.
        assert_eq!(sheet.computed(a, "stroke").as_deref(), Some("#f0f"));
        assert_eq!(sheet.computed(c, "stroke").as_deref(), Some("#333"));
        // `!important` beats inline.
        assert_eq!(sheet.computed(c, "fill").as_deref(), Some("red"));
        // Structural pseudo-classes.
        assert_eq!(sheet.computed(a, "stroke-dasharray").as_deref(), Some("3"));
        assert_eq!(sheet.computed(b, "stroke-dasharray"), None);
        // `@media` applies, with `[id$=…]`.
        assert_eq!(sheet.computed(b, "opacity").as_deref(), Some("0.5"));
        // Inherited from the label group; not inherited: none.
        assert_eq!(sheet.computed(t, "color").as_deref(), Some("#123456"));
        assert_eq!(
            sheet.computed(t, "font-family").as_deref(),
            Some("\"Trebuchet MS\", arial")
        );
        assert_eq!(sheet.computed(t, "opacity"), None);
        // `@font-face` with a `url()` source.
        assert_eq!(
            sheet.font_faces(),
            [
                FontFace {
                    family: "Corp Sans".into(),
                    source: "https://cdn.example/corp.woff2".into()
                },
                FontFace {
                    family: "Plain Mono".into(),
                    source: "data:font/woff2;base64,AAAA".into()
                }
            ]
        );
    }

    #[test]
    fn declarations() {
        let parsed = parse_declarations(
            "fill: hsl(0, 50%, 50%); font-family: 'a;b', x ;bogus; color:rgb(1 2 3) !important",
        );
        let triples: Vec<_> = parsed
            .iter()
            .map(|d| (d.name.as_str(), d.value.as_str(), d.important))
            .collect();
        assert_eq!(
            triples,
            [
                ("fill", "hsl(0, 50%, 50%)", false),
                ("font-family", "'a;b', x", false),
                ("color", "rgb(1 2 3)", true)
            ]
        );
    }
}
