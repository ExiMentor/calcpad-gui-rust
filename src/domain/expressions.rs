//! Text transformations applied to worksheet code before it is sent to Calcpad.
//!
//! The editor content itself is never changed by these functions; only the copy
//! passed to the calculation engine is normalised.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use std::sync::LazyLock;

static OPERATORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*(≤|≥|≠|==|!=|=|<|>|\+|\*|/|\\\\|\^)\s*").unwrap());
static SPACED_MINUS: LazyLock<FancyRegex> =
    LazyLock::new(|| FancyRegex::new(r"(?<=\S)\s+-\s+(?=\S)").unwrap());
static BINARY_MINUS: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(r"(?<=[A-Za-z0-9_)\]Α-Ωα-ωµμ])\s*-\s*(?=[A-Za-z0-9_(\[Α-Ωα-ωµμ])").unwrap()
});
static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").unwrap());
static SUPERSCRIPTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([⁺⁻]?)([\u{2070}\u{00b9}\u{00b2}\u{00b3}\u{2074}-\u{2079}]+)").unwrap());
static SUBSCRIPTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\u{2080}-\u{2089}]+").unwrap());

/// Pretty-print one line of Calcpad code: spaces around operators, single blanks,
/// comments (starting with ' or ") are kept verbatim.
pub fn format_calcpad_line(line: &str) -> String {
    let split_at = [line.find('\''), line.find('"')].into_iter().flatten().min();
    let (code, comment) = match split_at {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    };
    let code = OPERATORS.replace_all(code, " $1 ").into_owned();
    let code = SPACED_MINUS.replace_all(&code, " - ").into_owned();
    let code = BINARY_MINUS.replace_all(&code, " - ").into_owned();

    let body_start = code.len() - code.trim_start().len();
    let leading = &code[..body_start];
    let body = BLANKS.replace_all(&code[body_start..], " ");
    format!("{}{}{}", leading, body.trim(), comment)
}

/// Expand `a || b [|| c]` (parallel resistors) into `1 / (1 / (a) + 1 / (b))`.
pub fn parallel_resistance_expression(expression: &str) -> String {
    let expression = expression.trim();
    if !expression.contains("||") {
        return expression.to_string();
    }
    let chars: Vec<char> = expression.chars().collect();

    // Split only at the current parenthesis level.
    let mut parts: Vec<String> = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' && depth == 0 => {
                parts.push(chars[start..i].iter().collect::<String>().trim().to_string());
                start = i + 2;
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    if !parts.is_empty() {
        parts.push(chars[start.min(chars.len())..].iter().collect::<String>().trim().to_string());
        if parts.iter().any(|p| p.is_empty()) {
            return expression.to_string();
        }
        let sum = parts
            .iter()
            .map(|p| format!("1 / ({})", parallel_resistance_expression(p)))
            .collect::<Vec<_>>()
            .join(" + ");
        return format!("1 / ({sum})");
    }

    // No top-level operator: recurse into balanced parentheses, e.g. 2 * (R1 || R2).
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '(' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut depth = 1usize;
        let mut end = i + 1;
        while end < chars.len() && depth > 0 {
            match chars[end] {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        if depth > 0 {
            return expression.to_string();
        }
        let inner: String = chars[i + 1..end - 1].iter().collect();
        out.push('(');
        out.push_str(&parallel_resistance_expression(&inner));
        out.push(')');
        i = end;
    }
    out
}

/// Expand the custom `||` operator line by line, leaving comments and directives alone.
pub fn expand_parallel_resistors(text: &str) -> String {
    let mut result = String::with_capacity(text.len() + 16);
    for line in text.split_inclusive('\n') {
        let (raw, ending) = match line.strip_suffix('\n') {
            Some(r) => (r, "\n"),
            None => (line, ""),
        };
        let stripped = raw.trim_start();
        if !raw.contains("||")
            || stripped.starts_with('\'')
            || stripped.starts_with('"')
            || stripped.starts_with('#')
        {
            result.push_str(line);
            continue;
        }
        let (code, comment) = match raw.find('\'') {
            Some(i) => (&raw[..i], &raw[i..]),
            None => (raw, ""),
        };

        // For assignments, transform only the right-hand side.
        let cchars: Vec<(usize, char)> = code.char_indices().collect();
        let mut eq_at: Option<usize> = None;
        let mut depth = 0usize;
        for (k, &(byte, ch)) in cchars.iter().enumerate() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                '=' if depth == 0 => {
                    let previous = if k > 0 { Some(cchars[k - 1].1) } else { None };
                    let following = cchars.get(k + 1).map(|c| c.1);
                    // An '=' at the very start never counts (matches the previous GUI).
                    let prev_ok = matches!(previous, Some(p) if !"<>!=".contains(p));
                    if prev_ok && following != Some('=') {
                        eq_at = Some(byte);
                        break;
                    }
                }
                _ => {}
            }
        }

        let new_code = match eq_at {
            Some(b) => {
                let left = &code[..=b];
                let right = &code[b + 1..];
                let leading = &right[..right.len() - right.trim_start().len()];
                format!("{left}{leading}{}", parallel_resistance_expression(right))
            }
            None => {
                let leading = &code[..code.len() - code.trim_start().len()];
                format!("{leading}{}", parallel_resistance_expression(code))
            }
        };
        result.push_str(&new_code);
        result.push_str(comment);
        result.push_str(ending);
    }
    result
}

fn superscript_digit(c: char) -> char {
    match c {
        '⁰' => '0', '¹' => '1', '²' => '2', '³' => '3', '⁴' => '4',
        '⁵' => '5', '⁶' => '6', '⁷' => '7', '⁸' => '8', '⁹' => '9',
        other => other,
    }
}

fn subscript_digit(c: char) -> char {
    match c {
        '₀'..='₉' => char::from_u32(c as u32 - '₀' as u32 + '0' as u32).unwrap_or(c),
        other => other,
    }
}

/// Prepare editor text for the Calcpad engine:
/// * µ (micro sign, German keyboards) → μ (Greek mu, Calcpad's micro prefix)
/// * superscript digits → `^n` (a leading superscript minus becomes `^-n`)
/// * subscript digits → `_n`
/// * `a || b` → reciprocal sum
pub fn normalize(text: &str) -> String {
    let text = text.replace('µ', "μ");
    let text = SUPERSCRIPTS.replace_all(&text, |c: &regex::Captures| {
        let sign = match &c[1] {
            "⁻" => "-",
            _ => "",
        };
        let digits: String = c[2].chars().map(superscript_digit).collect();
        format!("^{sign}{digits}")
    });
    let text = SUBSCRIPTS.replace_all(&text, |c: &regex::Captures| {
        let digits: String = c[0].chars().map(subscript_digit).collect();
        format!("_{digits}")
    });
    expand_parallel_resistors(&text)
}
