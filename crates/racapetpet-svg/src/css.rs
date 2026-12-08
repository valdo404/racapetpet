//! Just enough CSS to compute the style the renderer's stylesheet gives each SVG element:
//! selectors (type, `#id`, `.class`, `[attr op "v"]`, `:not()`, `:first-child`,
//! `:last-child`, `:nth-child()`, `:first-of-type`, `:last-of-type`, `:nth-of-type()`,
//! descendant / child / sibling combinators), specificity, `!important`, inline styles,
//! presentation attributes and inheritance.

use roxmltree::Node;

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

/// Parsed stylesheet.
#[derive(Debug, Default)]
pub(crate) struct StyleSheet {
    rules: Vec<Rule>,
}

#[derive(Debug)]
struct Rule {
    selector: Selector,
    specificity: (u32, u32, u32),
    declarations: Vec<(String, String, bool)>,
    order: usize,
}

impl StyleSheet {
    /// Parses every `<style>` element of the document.
    pub(crate) fn from_document(document: &roxmltree::Document<'_>) -> Self {
        let mut sheet = Self::default();
        for style in document
            .descendants()
            .filter(|n| n.has_tag_name("style") || n.tag_name().name() == "style")
        {
            let text: String = style
                .children()
                .filter_map(|c| c.text())
                .collect::<Vec<_>>()
                .concat();
            sheet.parse(&text);
        }
        sheet
    }

    pub(crate) fn parse(&mut self, css: &str) {
        let css = strip_comments(css);
        let mut rest = css.as_str();
        while let Some(open) = rest.find('{') {
            let prelude = rest[..open].trim();
            let Some(close) = matching_brace(&rest[open..]).map(|c| c + open) else {
                break;
            };
            let body = &rest[open + 1..close];
            rest = &rest[close + 1..];
            if prelude.starts_with('@') {
                // @media, @supports: rules inside apply (screen rendering); others are skipped.
                if prelude.starts_with("@media") || prelude.starts_with("@supports") {
                    self.parse(body);
                }
                continue;
            }
            let declarations = parse_declarations(body);
            if declarations.is_empty() {
                continue;
            }
            for text in split_top_level(prelude, ',') {
                if let Some(selector) = Selector::parse(text.trim()) {
                    let order = self.rules.len();
                    self.rules.push(Rule {
                        specificity: selector.specificity(),
                        selector,
                        declarations: declarations.clone(),
                        order,
                    });
                }
            }
        }
    }

    /// Value of `property` set on `node` itself (cascade, no inheritance).
    pub(crate) fn specified(&self, node: Node<'_, '_>, property: &str) -> Option<String> {
        // Inline `style` wins over the sheet unless the sheet says `!important`.
        let inline = node.attribute("style").and_then(|style| {
            parse_declarations(style)
                .into_iter()
                .rev()
                .find(|(name, _, _)| name == property)
        });
        let mut best: Option<(Rank, &str)> = None;
        for rule in &self.rules {
            for (name, value, important) in &rule.declarations {
                if name != property || !rule.selector.matches(node) {
                    continue;
                }
                let rank = (*important, rule.specificity, rule.order);
                if best.is_none_or(|(b, _)| b <= rank) {
                    best = Some((rank, value));
                }
            }
        }
        let sheet_important = best.is_some_and(|((important, _, _), _)| important);
        match (inline, best) {
            (Some((_, value, important)), _) if important || !sheet_important => Some(value),
            (_, Some((_, value))) => Some(value.to_owned()),
            (_, None) => PRESENTATION
                .contains(&property)
                .then(|| node.attribute(property).map(str::to_owned))
                .flatten(),
        }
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
}

/// `!important`, specificity, source order: the cascade's ordering.
type Rank = (bool, (u32, u32, u32), usize);

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// Index of the `}` closing the `{` at the start of `s`.
fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits on `separator` outside parentheses, brackets and quotes.
fn split_top_level(s: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote = None;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, c) if c == separator && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// `name: value [!important]` pairs, names lower-cased.
pub(crate) fn parse_declarations(body: &str) -> Vec<(String, String, bool)> {
    split_top_level(body, ';')
        .into_iter()
        .filter_map(|declaration| {
            let (name, value) = declaration.split_once(':')?;
            let name = name.trim().to_ascii_lowercase();
            let mut value = value.trim();
            let important = value.to_ascii_lowercase().ends_with("!important");
            if important {
                value = value[..value.len() - "!important".len()].trim_end();
            }
            (!name.is_empty() && !value.is_empty()).then(|| (name, value.to_owned(), important))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Combinator {
    Descendant,
    Child,
    Adjacent,
    Sibling,
}

/// Compound selectors from left to right, each with the combinator to its left neighbour.
#[derive(Debug, Clone)]
struct Selector {
    parts: Vec<(Option<Combinator>, Compound)>,
}

#[derive(Debug, Clone, Default)]
struct Compound {
    tag: Option<String>,
    simple: Vec<Simple>,
}

#[derive(Debug, Clone)]
enum Simple {
    Id(String),
    Class(String),
    Attribute {
        name: String,
        op: Option<(char, String)>,
    },
    Not(Vec<Compound>),
    /// `(a, b)` of `an+b`, and whether only same-type siblings count.
    Nth {
        a: i64,
        b: i64,
        of_type: bool,
        from_end: bool,
    },
    /// Never matches (`:hover`, pseudo-elements…).
    Never,
}

impl Selector {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = Vec::new();
        let mut pending: Option<Combinator> = None;
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                if !parts.is_empty() && pending.is_none() {
                    pending = Some(Combinator::Descendant);
                }
                i += 1;
                continue;
            }
            if matches!(c, '>' | '+' | '~') {
                pending = Some(match c {
                    '>' => Combinator::Child,
                    '+' => Combinator::Adjacent,
                    _ => Combinator::Sibling,
                });
                i += 1;
                continue;
            }
            let (compound, next) = parse_compound(&chars, i)?;
            if next == i {
                return None;
            }
            let combinator = if parts.is_empty() {
                None
            } else {
                pending.take()
            };
            if !parts.is_empty() && combinator.is_none() {
                return None;
            }
            parts.push((combinator, compound));
            pending = None;
            i = next;
        }
        (!parts.is_empty()).then_some(Self { parts })
    }

    fn specificity(&self) -> (u32, u32, u32) {
        self.parts
            .iter()
            .map(|(_, c)| c.specificity())
            .fold((0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2))
    }

    fn matches(&self, node: Node<'_, '_>) -> bool {
        self.matches_from(self.parts.len() - 1, node)
    }

    fn matches_from(&self, index: usize, node: Node<'_, '_>) -> bool {
        let (combinator, compound) = &self.parts[index];
        if !compound.matches(node) {
            return false;
        }
        let Some(combinator) = combinator else {
            return true;
        };
        let previous = index - 1;
        match combinator {
            Combinator::Child => {
                parent_element(node).is_some_and(|p| self.matches_from(previous, p))
            }
            Combinator::Descendant => {
                let mut current = parent_element(node);
                while let Some(p) = current {
                    if self.matches_from(previous, p) {
                        return true;
                    }
                    current = parent_element(p);
                }
                false
            }
            Combinator::Adjacent => {
                previous_element(node).is_some_and(|p| self.matches_from(previous, p))
            }
            Combinator::Sibling => {
                let mut current = previous_element(node);
                while let Some(p) = current {
                    if self.matches_from(previous, p) {
                        return true;
                    }
                    current = previous_element(p);
                }
                false
            }
        }
    }
}

fn parent_element<'a, 'i>(node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    node.parent().filter(Node::is_element)
}

fn previous_element<'a, 'i>(node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    node.prev_siblings().skip(1).find(Node::is_element)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii()
}

fn read_name(chars: &[char], mut i: usize) -> (String, usize) {
    let mut name = String::new();
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            name.push(chars[i + 1]);
            i += 2;
        } else if is_name_char(chars[i]) {
            name.push(chars[i]);
            i += 1;
        } else {
            break;
        }
    }
    (name, i)
}

/// Text up to the parenthesis closing the one before `i`.
fn read_parenthesized(chars: &[char], mut i: usize) -> Option<(String, usize)> {
    let mut depth = 1;
    let mut text = String::new();
    while i < chars.len() {
        match chars[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((text, i + 1));
                }
            }
            _ => {}
        }
        text.push(chars[i]);
        i += 1;
    }
    None
}

fn parse_compound(chars: &[char], mut i: usize) -> Option<(Compound, usize)> {
    let mut compound = Compound::default();
    if i < chars.len() && chars[i] == '*' {
        i += 1;
    } else if i < chars.len() && is_name_char(chars[i]) {
        let (name, next) = read_name(chars, i);
        compound.tag = Some(name.to_ascii_lowercase());
        i = next;
    }
    while i < chars.len() {
        match chars[i] {
            '#' => {
                let (name, next) = read_name(chars, i + 1);
                compound.simple.push(Simple::Id(name));
                i = next;
            }
            '.' => {
                let (name, next) = read_name(chars, i + 1);
                compound.simple.push(Simple::Class(name));
                i = next;
            }
            '[' => {
                let end = chars[i..].iter().position(|c| *c == ']')? + i;
                let inner: String = chars[i + 1..end].iter().collect();
                compound.simple.push(parse_attribute(&inner));
                i = end + 1;
            }
            ':' => {
                let element = chars.get(i + 1) == Some(&':');
                let start = if element { i + 2 } else { i + 1 };
                let (name, mut next) = read_name(chars, start);
                let mut argument = None;
                if chars.get(next) == Some(&'(') {
                    let (text, after) = read_parenthesized(chars, next + 1)?;
                    argument = Some(text);
                    next = after;
                }
                compound.simple.push(if element {
                    Simple::Never
                } else {
                    pseudo_class(&name.to_ascii_lowercase(), argument.as_deref())
                });
                i = next;
            }
            _ => break,
        }
    }
    Some((compound, i))
}

fn parse_attribute(inner: &str) -> Simple {
    let ops = ["~=", "|=", "^=", "$=", "*=", "="];
    for op in ops {
        if let Some((name, value)) = inner.split_once(op) {
            let value = value.trim().trim_matches(['"', '\'']).to_owned();
            let symbol = op.chars().next().unwrap_or('=');
            return Simple::Attribute {
                name: name.trim().to_owned(),
                op: Some((symbol, value)),
            };
        }
    }
    Simple::Attribute {
        name: inner.trim().to_owned(),
        op: None,
    }
}

fn pseudo_class(name: &str, argument: Option<&str>) -> Simple {
    let nth = |of_type, from_end, text: &str| match parse_nth(text) {
        Some((a, b)) => Simple::Nth {
            a,
            b,
            of_type,
            from_end,
        },
        None => Simple::Never,
    };
    match (name, argument) {
        ("not", Some(list)) => {
            let compounds: Option<Vec<Compound>> = split_top_level(list, ',')
                .into_iter()
                .map(|s| {
                    let chars: Vec<char> = s.trim().chars().collect();
                    parse_compound(&chars, 0)
                        .filter(|(_, end)| *end == chars.len())
                        .map(|(c, _)| c)
                })
                .collect();
            compounds.map_or(Simple::Never, Simple::Not)
        }
        ("first-child", None) => nth(false, false, "1"),
        ("last-child", None) => nth(false, true, "1"),
        ("first-of-type", None) => nth(true, false, "1"),
        ("last-of-type", None) => nth(true, true, "1"),
        ("nth-child", Some(text)) => nth(false, false, text),
        ("nth-last-child", Some(text)) => nth(false, true, text),
        ("nth-of-type", Some(text)) => nth(true, false, text),
        ("nth-last-of-type", Some(text)) => nth(true, true, text),
        _ => Simple::Never,
    }
}

/// `an+b`, `odd`, `even`, `3`.
fn parse_nth(text: &str) -> Option<(i64, i64)> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match text.split_once('n') {
        Some((a, b)) => {
            let a = match a {
                "" | "+" => 1,
                "-" => -1,
                a => a.parse().ok()?,
            };
            let b = if b.is_empty() { 0 } else { b.parse().ok()? };
            Some((a, b))
        }
        None => Some((0, text.parse().ok()?)),
    }
}

impl Compound {
    fn specificity(&self) -> (u32, u32, u32) {
        let mut s = (0, 0, u32::from(self.tag.is_some()));
        for simple in &self.simple {
            match simple {
                Simple::Id(_) => s.0 += 1,
                Simple::Not(list) => {
                    let inner = list
                        .iter()
                        .map(Compound::specificity)
                        .max()
                        .unwrap_or_default();
                    s = (s.0 + inner.0, s.1 + inner.1, s.2 + inner.2);
                }
                Simple::Never => s.2 += 1,
                _ => s.1 += 1,
            }
        }
        s
    }

    fn matches(&self, node: Node<'_, '_>) -> bool {
        if !node.is_element() {
            return false;
        }
        if let Some(tag) = &self.tag
            && !node.tag_name().name().eq_ignore_ascii_case(tag)
        {
            return false;
        }
        self.simple.iter().all(|s| s.matches(node))
    }
}

impl Simple {
    fn matches(&self, node: Node<'_, '_>) -> bool {
        match self {
            Simple::Id(id) => node.attribute("id") == Some(id.as_str()),
            Simple::Class(class) => node
                .attribute("class")
                .is_some_and(|c| c.split_whitespace().any(|c| c == class)),
            Simple::Attribute { name, op } => {
                let Some(value) = attribute(node, name) else {
                    return false;
                };
                match op {
                    None => true,
                    Some(('=', v)) => value == v,
                    Some(('~', v)) => value.split_whitespace().any(|w| w == v),
                    Some(('|', v)) => value == v || value.starts_with(&format!("{v}-")),
                    Some(('^', v)) => !v.is_empty() && value.starts_with(v.as_str()),
                    Some(('$', v)) => !v.is_empty() && value.ends_with(v.as_str()),
                    Some(('*', v)) => !v.is_empty() && value.contains(v.as_str()),
                    Some(_) => false,
                }
            }
            Simple::Not(list) => !list.iter().any(|c| c.matches(node)),
            Simple::Nth {
                a,
                b,
                of_type,
                from_end,
            } => {
                let same = |n: &Node<'_, '_>| {
                    n.is_element() && (!of_type || n.tag_name().name() == node.tag_name().name())
                };
                let siblings = if *from_end {
                    node.next_siblings().filter(same).count()
                } else {
                    node.prev_siblings().filter(same).count()
                };
                let position = i64::try_from(siblings).unwrap_or(i64::MAX);
                if *a == 0 {
                    position == *b
                } else {
                    let n = position - b;
                    n % a == 0 && n / a >= 0
                }
            }
            Simple::Never => false,
        }
    }
}

/// Attribute by local name, whatever its namespace.
fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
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
        // Inherited from the label group; not inherited: none.
        assert_eq!(sheet.computed(t, "color").as_deref(), Some("#123456"));
        assert_eq!(
            sheet.computed(t, "font-family").as_deref(),
            Some("\"Trebuchet MS\", arial")
        );
        assert_eq!(sheet.computed(t, "opacity"), None);
    }

    #[test]
    fn nth_expressions() {
        assert_eq!(parse_nth("2n+1"), Some((2, 1)));
        assert_eq!(parse_nth("odd"), Some((2, 1)));
        assert_eq!(parse_nth("-n+3"), Some((-1, 3)));
        assert_eq!(parse_nth("4"), Some((0, 4)));
        assert_eq!(parse_nth("x"), None);
    }
}
