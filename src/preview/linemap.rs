//! Map output blocks of the calculation report back to worksheet source lines.
//!
//! Calcpad's report does not carry source positions (except in error messages),
//! so blocks are aligned with the source by content: assigned variable names,
//! comment/heading text, blank lines and plots. Error messages use the exact
//! line number the engine reports.

use super::dom::{Element, Node};

#[derive(Debug, Clone, PartialEq)]
pub enum Signature {
    /// Exact 1-based line in the engine input.
    ErrorLine(usize),
    /// Expression starting with this identifier (normalised).
    Ident(String),
    /// Expression not starting with an identifier.
    Expr,
    /// Comment / heading text (normalised prefix).
    Text(String),
    Blank,
    Plot,
    Unknown,
}

fn norm_ident(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !('\u{20d0}'..='\u{20ff}').contains(c))
        .map(|c| if c == 'µ' { 'μ' } else { c })
        .collect()
}

fn norm_text(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .take(24)
        .collect()
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == ',' || c == '′' || c == '″'
}

/// Signature of a worksheet source line, or `None` if the line never produces output.
pub fn source_signature(line: &str) -> Option<Signature> {
    let t = line.trim();
    if t.is_empty() {
        return Some(Signature::Blank);
    }
    let first = t.chars().next().unwrap();
    match first {
        '\'' | '"' | '“' | '‘' => {
            let body = t.trim_start_matches(['\'', '"', '“', '‘']);
            let segment = body.split('\'').next().unwrap_or("");
            Some(Signature::Text(norm_text(segment)))
        }
        '#' => None,
        '$' => {
            let lower = t.to_lowercase();
            if lower.starts_with("$plot") || lower.starts_with("$map") {
                Some(Signature::Plot)
            } else {
                Some(Signature::Expr)
            }
        }
        c if is_ident_start(c) => {
            let ident: String = t.chars().take_while(|&c| is_ident_char(c)).collect();
            Some(Signature::Ident(norm_ident(&ident)))
        }
        _ => Some(Signature::Expr),
    }
}

fn first_error_line(nodes: &[Node]) -> Option<usize> {
    for n in nodes {
        if let Node::Element(e) = n {
            if e.has_class("err") {
                for a in e.child_elements() {
                    if a.tag == "a" {
                        if let Some(v) = a.attr("data-text").and_then(|v| v.trim().parse().ok()) {
                            return Some(v);
                        }
                    }
                }
            }
            if let Some(l) = first_error_line(&e.children) {
                return Some(l);
            }
        }
    }
    None
}

/// Identifier at the start of a `span.eq`: `<var>C</var><sub>15pF</sub>` → `C_15pF`.
fn leading_ident(eq: &Element) -> Option<String> {
    let mut name = String::new();
    for n in &eq.children {
        match n {
            Node::Text(t) if name.is_empty() && t.trim().is_empty() => continue,
            Node::Element(e) if name.is_empty() && e.tag == "var" => name.push_str(&e.text()),
            Node::Element(e) if name.is_empty() && e.tag == "b" && e.child_elements().any(|c| c.tag == "var") => {
                name.push_str(&e.text())
            }
            Node::Element(e) if !name.is_empty() && e.tag == "sub" => {
                name.push('_');
                name.push_str(&e.text());
                break;
            }
            _ => break,
        }
    }
    (!name.is_empty()).then(|| norm_ident(&name))
}

/// Signature of an output block element.
pub fn block_signature(el: &Element) -> Signature {
    if let Some(l) = first_error_line(&el.children) {
        return Signature::ErrorLine(l);
    }
    if el.tag == "img" || (el.tag == "p" && el.child_elements().any(|c| c.tag == "img") && el.text().trim().is_empty()) {
        return Signature::Plot;
    }
    let text = el.text();
    if text.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}').is_empty() {
        return Signature::Blank;
    }
    if let Some(eq) = el.child_elements().find(|c| c.has_class("eq")) {
        let starts_with_eq = el
            .children
            .iter()
            .find(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()))
            .is_some_and(|n| matches!(n, Node::Element(e) if e.has_class("eq")));
        if starts_with_eq {
            return match leading_ident(eq) {
                Some(id) => Signature::Ident(id),
                None => Signature::Expr,
            };
        }
    }
    if el.tag.starts_with('h') || el.tag == "p" {
        return Signature::Text(norm_text(&text));
    }
    Signature::Unknown
}

fn matches(src: &Signature, out: &Signature) -> bool {
    match (src, out) {
        (Signature::Text(a), Signature::Text(b)) => {
            !a.is_empty() && !b.is_empty() && (a.starts_with(b.as_str()) || b.starts_with(a.as_str()))
                || (a.is_empty() && b.is_empty())
        }
        (Signature::Ident(a), Signature::Ident(b)) => a == b,
        (Signature::Expr, Signature::Expr) => true,
        (Signature::Ident(_), Signature::Expr) => true,
        (Signature::Blank, Signature::Blank) => true,
        (Signature::Plot, Signature::Plot) => true,
        _ => false,
    }
}

/// Align output block signatures with the worksheet.
///
/// Returns a 0-based source line for each block (or `None`).
/// `prefix_lines` is the number of lines the GUI prepended before sending the
/// worksheet to the engine (error line numbers are corrected by it).
pub fn map_blocks_to_lines(source: &str, blocks: &[Signature], prefix_lines: usize) -> Vec<Option<usize>> {
    let lines: Vec<Option<Signature>> = {
        let mut hidden = false;
        source
            .lines()
            .map(|l| {
                let t = l.trim_start().to_ascii_lowercase();
                if t.starts_with("#hide") {
                    hidden = true;
                    return None;
                }
                if t.starts_with("#show") || t.starts_with("#pre") || t.starts_with("#post") {
                    hidden = false;
                    return None;
                }
                if hidden {
                    None
                } else {
                    source_signature(l)
                }
            })
            .collect()
    };
    let n = lines.len();
    let mut cursor = 0usize;
    let mut last: Option<usize> = None;
    let mut out = Vec::with_capacity(blocks.len());
    for sig in blocks {
        if let Signature::ErrorLine(l) = sig {
            let line = l.checked_sub(1 + prefix_lines).filter(|&x| x < n.max(1));
            if let Some(x) = line {
                cursor = x + 1;
                last = Some(x);
            }
            out.push(line.or(last));
            continue;
        }
        const WINDOW: usize = 80;
        let found = (cursor..n.min(cursor + WINDOW)).find(|&i| lines[i].as_ref().is_some_and(|s| matches(s, sig)));
        match found {
            Some(i) => {
                cursor = i + 1;
                last = Some(i);
                out.push(Some(i));
            }
            None => out.push(last),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_alignment() {
        let src = "' Title\nx = 1\n#hide\ny = 2\n#show\nz = x + 1\n";
        let blocks = vec![
            Signature::Text("title".into()),
            Signature::Ident("x".into()),
            Signature::Ident("z".into()),
            Signature::ErrorLine(7),
        ];
        let m = map_blocks_to_lines(src, &blocks, 1);
        assert_eq!(m, vec![Some(0), Some(1), Some(5), Some(5)]);
    }
}
