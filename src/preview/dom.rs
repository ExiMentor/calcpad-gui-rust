//! A small, tolerant HTML parser for Calcpad's report output.
//!
//! Calcpad produces a well-defined subset of HTML (paragraphs, headings, tables,
//! spans with math classes, images and inline SVG). This parser turns it into a
//! simple tree without pulling in a browser engine.

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Text(String),
    Element(Element),
    /// Inline SVG kept as source text, rasterised by the renderer.
    Svg(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|c| c.split_ascii_whitespace().any(|x| x == class))
    }

    /// First class name, if any.
    pub fn class(&self) -> &str {
        self.attr("class").and_then(|c| c.split_ascii_whitespace().next()).unwrap_or("")
    }

    /// Concatenated text of all descendants.
    pub fn text(&self) -> String {
        let mut s = String::new();
        collect_text(&self.children, &mut s);
        s
    }

    pub fn child_elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        })
    }
}

pub fn collect_text(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => collect_text(&e.children, out),
            Node::Svg(_) => {}
        }
    }
}

const VOID: &[&str] = &[
    "img", "br", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source", "embed", "param",
];
const CLOSES_P: &[&str] = &[
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "table", "ul", "ol", "pre", "hr", "blockquote",
];

/// Decode HTML character references.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace() || c == '<').map(|e| e + 1);
        match end {
            Some(e) if rest.as_bytes()[e] == b';' && e <= 32 => {
                let name = &rest[1..e];
                if let Some(c) = entity(name) {
                    out.push(c);
                    rest = &rest[e + 1..];
                    continue;
                }
                out.push('&');
                rest = &rest[1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        return char::from_u32(code);
    }
    Some(match name {
        "nbsp" => '\u{a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "hairsp" => '\u{200a}',
        "zwsp" => '\u{200b}',
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "deg" => '°',
        "times" => '×',
        "divide" => '÷',
        "middot" => '·',
        "minus" => '−',
        "plusmn" => '±',
        "le" => '≤',
        "ge" => '≥',
        "ne" => '≠',
        "equiv" => '≡',
        "asymp" => '≈',
        "infin" => '∞',
        "radic" => '√',
        "sum" => '∑',
        "prod" => '∏',
        "int" => '∫',
        "part" => '∂',
        "ang" => '∠',
        "isin" => '∈',
        "and" => '∧',
        "or" => '∨',
        "rarr" => '→',
        "larr" => '←',
        "harr" => '↔',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "bull" => '•',
        "prime" => '′',
        "Prime" => '″',
        "permil" => '‰',
        "micro" => 'µ',
        "copy" => '©',
        "reg" => '®',
        "sup2" => '²',
        "sup3" => '³',
        "frac12" => '½',
        "alpha" => 'α', "beta" => 'β', "gamma" => 'γ', "delta" => 'δ', "epsilon" => 'ε',
        "zeta" => 'ζ', "eta" => 'η', "theta" => 'θ', "iota" => 'ι', "kappa" => 'κ',
        "lambda" => 'λ', "mu" => 'μ', "nu" => 'ν', "xi" => 'ξ', "omicron" => 'ο', "pi" => 'π',
        "rho" => 'ρ', "sigma" => 'σ', "sigmaf" => 'ς', "tau" => 'τ', "upsilon" => 'υ',
        "phi" => 'φ', "chi" => 'χ', "psi" => 'ψ', "omega" => 'ω',
        "Alpha" => 'Α', "Beta" => 'Β', "Gamma" => 'Γ', "Delta" => 'Δ', "Epsilon" => 'Ε',
        "Zeta" => 'Ζ', "Eta" => 'Η', "Theta" => 'Θ', "Iota" => 'Ι', "Kappa" => 'Κ',
        "Lambda" => 'Λ', "Mu" => 'Μ', "Nu" => 'Ν', "Xi" => 'Ξ', "Omicron" => 'Ο', "Pi" => 'Π',
        "Rho" => 'Ρ', "Sigma" => 'Σ', "Tau" => 'Τ', "Upsilon" => 'Υ', "Phi" => 'Φ',
        "Chi" => 'Χ', "Psi" => 'Ψ', "Omega" => 'Ω',
        _ => return None,
    })
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_past(&mut self, pat: &str) {
        match self.rest().find(pat) {
            Some(i) => self.pos += i + pat.len(),
            None => self.pos = self.src.len(),
        }
    }

    /// Parse `<name attr=...>`; returns (name, attrs, self_closing). `pos` is at '<'.
    fn parse_open_tag(&mut self) -> Option<(String, Vec<(String, String)>, bool)> {
        let bytes = self.src.as_bytes();
        let mut i = self.pos + 1;
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        let name = self.src[start..i].to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'>' => {
                    i += 1;
                    break;
                }
                b'/' => {
                    self_closing = true;
                    i += 1;
                    continue;
                }
                _ => {}
            }
            let ks = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'=' | b'>' | b'/') {
                i += 1;
            }
            let key = self.src[ks..i].to_ascii_lowercase();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let mut value = String::new();
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let q = bytes[i];
                    let vs = i + 1;
                    let ve = self.src[vs..].find(q as char).map_or(self.src.len(), |e| vs + e);
                    value = decode_entities(&self.src[vs..ve]);
                    i = (ve + 1).min(self.src.len());
                } else {
                    let vs = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                        i += 1;
                    }
                    value = decode_entities(&self.src[vs..i]);
                }
            }
            if !key.is_empty() {
                attrs.push((key, value));
            } else {
                i += 1;
            }
        }
        self.pos = i.min(self.src.len());
        Some((name, attrs, self_closing))
    }

    /// Return raw source of an `<svg>` element starting at `start`, advancing past it.
    fn capture_svg(&mut self, start: usize) -> String {
        let mut depth = 1usize;
        let lower = self.src[self.pos..].to_ascii_lowercase();
        let mut i = 0usize;
        while depth > 0 {
            let open = lower[i..].find("<svg");
            let close = lower[i..].find("</svg");
            match (open, close) {
                (Some(o), Some(c)) if o < c => {
                    depth += 1;
                    i += o + 4;
                }
                (_, Some(c)) => {
                    depth -= 1;
                    i += c + 5;
                    if depth == 0 {
                        let end = lower[i..].find('>').map_or(lower.len(), |e| i + e + 1);
                        let raw = self.src[start..self.pos + end].to_string();
                        self.pos += end;
                        return raw;
                    }
                }
                _ => break,
            }
        }
        let raw = self.src[start..].to_string();
        self.pos = self.src.len();
        raw
    }
}

/// Parse an HTML fragment or document into a list of top-level nodes.
pub fn parse(html: &str) -> Vec<Node> {
    let mut p = Parser { src: html, pos: 0 };
    // Stack of open elements; index 0 is a synthetic root.
    let mut stack: Vec<Element> = vec![Element { tag: "#root".into(), ..Default::default() }];

    fn close_top(stack: &mut Vec<Element>) {
        if stack.len() > 1 {
            let el = stack.pop().unwrap();
            stack.last_mut().unwrap().children.push(Node::Element(el));
        }
    }

    while p.pos < html.len() {
        let rest = p.rest();
        if !rest.starts_with('<') {
            let end = rest.find('<').unwrap_or(rest.len());
            let text = decode_entities(&rest[..end]);
            p.pos += end;
            if !text.is_empty() {
                stack.last_mut().unwrap().children.push(Node::Text(text));
            }
            continue;
        }
        if rest.starts_with("<!--") {
            p.skip_past("-->");
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            p.skip_past(">");
            continue;
        }
        if let Some(close) = rest.strip_prefix("</") {
            let name_end = close.find(|c: char| c == '>' || c.is_whitespace()).unwrap_or(close.len());
            let name = close[..name_end].to_ascii_lowercase();
            p.skip_past(">");
            if let Some(idx) = stack.iter().rposition(|e| e.tag == name) {
                if idx > 0 {
                    while stack.len() > idx {
                        close_top(&mut stack);
                    }
                }
            }
            continue;
        }
        let start = p.pos;
        let Some((name, attrs, self_closing)) = p.parse_open_tag() else {
            // A lone '<' is text.
            stack.last_mut().unwrap().children.push(Node::Text("<".into()));
            p.pos += 1;
            continue;
        };
        match name.as_str() {
            "script" | "style" | "title" | "head" if !self_closing => {
                p.skip_past(&format!("</{name}"));
                p.skip_past(">");
                continue;
            }
            "svg" => {
                let raw = if self_closing { html[start..p.pos].to_string() } else { p.capture_svg(start) };
                stack.last_mut().unwrap().children.push(Node::Svg(raw));
                continue;
            }
            "html" | "body" => continue,
            _ => {}
        }
        if CLOSES_P.contains(&name.as_str()) && stack.last().is_some_and(|e| e.tag == "p") {
            close_top(&mut stack);
        }
        let el = Element { tag: name.clone(), attrs, children: Vec::new() };
        if self_closing || VOID.contains(&name.as_str()) {
            stack.last_mut().unwrap().children.push(Node::Element(el));
        } else {
            stack.push(el);
        }
    }
    while stack.len() > 1 {
        close_top(&mut stack);
    }
    stack.pop().unwrap().children
}
