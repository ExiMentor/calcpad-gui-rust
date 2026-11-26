//! Number presentation in the calculation output (decimal places, decimal comma).
//!
//! All functions only touch text between HTML tags, never attributes.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use std::sync::LazyLock;

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static NUMBER: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(r"(?<![A-Za-z0-9_.,])([+-]?\d+\.\d+(?:[eE][+-]?\d+)?)(?![A-Za-z0-9_.,])").unwrap()
});
static DOT_BETWEEN_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d)\.(\d)").unwrap());

/// Apply `f` to every text segment outside of `<...>` tags.
pub fn map_text_segments(html: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    for m in TAG.find_iter(html) {
        out.push_str(&f(&html[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&f(&html[last..]));
    out
}

/// Clamp the decimal-places setting for the preview (0..=10).
pub fn preview_places(places: i64) -> usize {
    places.clamp(0, 10) as usize
}

/// Re-format every decimal number in the output text to a fixed number of places.
///
/// `keep_small_values`: when fixed formatting would turn a non-zero value into
/// zero (e.g. 0.0002209 with 3 places), the value is kept as Calcpad printed it
/// instead of silently showing `0.000`. With `false` the behaviour is identical
/// to the previous GUI.
pub fn format_preview_numbers(html: &str, places: i64, use_comma: bool, keep_small_values: bool) -> String {
    let places = preview_places(places);
    map_text_segments(html, |text| {
        NUMBER
            .replace_all(text, |c: &fancy_regex::Captures| {
                let raw = &c[1];
                let Ok(value) = raw.parse::<f64>() else {
                    return raw.to_string();
                };
                let mut formatted = format!("{value:.places$}");
                if keep_small_values && value != 0.0 && formatted.trim_start_matches(['-', '+']).chars().all(|ch| ch == '0' || ch == '.') {
                    formatted = raw.to_string();
                }
                if use_comma {
                    formatted = formatted.replace('.', ",");
                }
                formatted
            })
            .into_owned()
    })
}

/// `1.5` → `1,5` for digits on both sides of a dot.
pub fn dots_to_commas(text: &str) -> String {
    DOT_BETWEEN_DIGITS.replace_all(text, "$1,$2").into_owned()
}

/// Decimal comma for HTML text content (attributes are left untouched).
pub fn apply_decimal_comma_html(html: &str) -> String {
    map_text_segments(html, dots_to_commas)
}

/// Prefix the worksheet with Calcpad's own rounding directive (0..=15 places).
pub fn code_with_decimal_places(code: &str, places: i64) -> String {
    format!("#round {}\n{}", places.clamp(0, 15), code)
}

/// Number of lines that [`code_with_decimal_places`] adds in front of the worksheet.
pub const ROUND_PREFIX_LINES: usize = 1;
