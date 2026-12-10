//! Electronic component values and tolerances as written in BOMs:
//! `100R`, `4R7`, `10k`, `4k7`, `1M`, `100n`, `4u7`, `10µF`, `4m7H`, `4,7 kΩ`,
//! `1%`, `±5 %`, `+5%/-2%`, `±0.25 pF`, `± 2 Ω`.
//!
//! Nothing is guessed: a value that can't be read unambiguously is an error
//! with the reason, never zero and never a default.

use crate::globals::{fmt_num, Bound, PartKind, Tolerance};

/// A number in a (prefixed) unit, e.g. 4.7 kΩ.
#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub unit: String,
}

impl Quantity {
    pub fn describe(&self) -> String {
        if self.unit.is_empty() {
            fmt_num(self.value)
        } else {
            format!("{} {}", fmt_num(self.value), self.unit)
        }
    }
}

/// SI prefix letter → (Calcpad prefix, factor). `u` and `µ` become `μ`.
fn prefix(c: char) -> Option<(&'static str, f64)> {
    Some(match c {
        'p' => ("p", 1e-12),
        'n' => ("n", 1e-9),
        'u' | 'µ' | 'μ' => ("μ", 1e-6),
        'm' => ("m", 1e-3),
        'k' | 'K' => ("k", 1e3),
        'M' => ("M", 1e6),
        'G' => ("G", 1e9),
        _ => return None,
    })
}

/// Factor of a unit's prefix relative to its base (`kΩ` → 1000, `Ω` → 1).
pub fn prefix_factor_of(unit: &str) -> Option<f64> {
    let mut cs = unit.chars();
    let first = cs.next()?;
    let rest: String = cs.collect();
    if ["Ω", "F", "H", "V", "A", "W"].contains(&unit) {
        return Some(1.0);
    }
    if ["Ω", "F", "H", "V", "A", "W"].contains(&rest.as_str()) {
        return prefix(first).map(|p| p.1);
    }
    None
}

fn normalize(text: &str) -> String {
    let mut s: String = text.trim().replace(['\u{a0}', '\u{202f}'], " ");
    // Decimal comma between digits; the CSV delimiter is already gone here.
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == ',' && i > 0 && i + 1 < chars.len() && chars[i - 1].is_ascii_digit() && chars[i + 1].is_ascii_digit() {
            out.push('.');
        } else {
            out.push(c);
        }
    }
    s = out;
    for (a, b) in [("Ohms", "Ω"), ("ohms", "Ω"), ("OHMS", "Ω"), ("Ohm", "Ω"), ("ohm", "Ω"), ("OHM", "Ω"), ("Ω", "Ω"), ("µ", "μ")] {
        s = s.replace(a, b);
    }
    s
}

struct Scan<'a> {
    c: Vec<char>,
    i: usize,
    _t: std::marker::PhantomData<&'a ()>,
}

impl Scan<'_> {
    fn new(s: &str) -> Self {
        Self { c: s.chars().collect(), i: 0, _t: Default::default() }
    }
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.i += 1;
        }
    }
    fn digits(&mut self) -> String {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.c[start..self.i].iter().collect()
    }
    /// Unsigned decimal number (`4`, `4.7`, `.5`).
    fn number(&mut self) -> Option<String> {
        let int = self.digits();
        let mut s = int.clone();
        if self.peek() == Some('.') && self.c.get(self.i + 1).is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
            s.push('.');
            s.push_str(&self.digits());
        }
        (!s.is_empty() && s != ".").then_some(s)
    }
    fn rest(&self) -> String {
        self.c[self.i..].iter().collect()
    }
}

/// Read a component value for a part of `kind`.
pub fn parse_value(text: &str, kind: PartKind) -> Result<Quantity, String> {
    let base = kind.base_unit();
    if base.is_empty() {
        return Err("this kind of part has no single value".into());
    }
    let s = normalize(text);
    if s.is_empty() {
        return Err("no value".into());
    }
    let mut sc = Scan::new(&s);
    sc.ws();
    let Some(num) = sc.number() else { return Err(format!("\"{}\" does not start with a number", text.trim())) };
    let mut number = num.clone();
    sc.ws();
    let mut pfx: Option<(&str, f64)> = None;
    let mut rkm = false;
    if let Some(c) = sc.peek() {
        if let Some(p) = prefix(c) {
            // `m`/`M` followed by a unit letter is a prefix; `M` alone is mega.
            sc.i += 1;
            pfx = Some(p);
        } else if (c == 'R' || c == 'r') && kind == PartKind::Resistor {
            sc.i += 1;
            pfx = Some(("", 1.0));
        }
        if pfx.is_some() && sc.peek().is_some_and(|c| c.is_ascii_digit()) {
            // RKM code: 4k7, 4R7, 4u7, 4m7.
            if num.contains('.') {
                return Err(format!("\"{}\" mixes a decimal point with a multiplier letter", text.trim()));
            }
            number = format!("{num}.{}", sc.digits());
            rkm = true;
        }
    }
    let before_unit = sc.i;
    sc.ws();
    // Optional unit symbol.
    let mut unit_seen = false;
    match sc.peek() {
        Some(u @ ('Ω' | 'F' | 'H')) => {
            let expected = base.chars().next().unwrap();
            if u != expected {
                return Err(format!("unit \"{u}\" does not fit a {} (expected {base})", kind.label().to_lowercase()));
            }
            sc.i += 1;
            unit_seen = true;
        }
        Some('f' | 'h') if !rkm => {
            return Err(format!("\"{}\": unit letters must be F (farad) or H (henry)", text.trim()));
        }
        _ => {
            // No unit: the text after the gap (e.g. "50V" in "27p 50V") is a separate note.
            sc.i = before_unit;
        }
    }
    let rest = sc.rest();
    let rest_t = rest.trim_start();
    if !rest_t.is_empty() {
        let separated = rest.starts_with([' ', '\t', '/', '(', ',', ';', '_', '@', '±']) || rest_t.starts_with('±');
        if !separated {
            return Err(format!("\"{}\" has unexpected characters \"{}\"", text.trim(), rest_t));
        }
    }
    let (p, _) = pfx.unwrap_or(("", 1.0));
    if pfx.is_none() && !unit_seen && kind != PartKind::Resistor {
        return Err(format!("\"{}\" has neither a unit nor a multiplier - is it {} or n{}?", text.trim(), base, base));
    }
    let value: f64 = number.parse().map_err(|_| format!("\"{}\" is not a number", text.trim()))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("\"{}\" is not a positive value", text.trim()));
    }
    Ok(Quantity { value, unit: format!("{p}{base}") })
}

/// Read a diode parameter (or any value in `base` V/A/W). A bare number is
/// taken in `base`, because the column says what it is.
pub fn parse_param(text: &str, base: &str) -> Result<Quantity, String> {
    let s = normalize(text);
    let mut sc = Scan::new(&s);
    sc.ws();
    let Some(num) = sc.number() else { return Err(format!("\"{}\" does not start with a number", text.trim())) };
    sc.ws();
    let mut p = "";
    if let Some(c) = sc.peek() {
        let next = sc.c.get(sc.i + 1).copied();
        if let Some(pp) = prefix(c).filter(|_| next.is_some_and(|n| base.starts_with(n))) {
            p = pp.0;
            sc.i += 1;
        }
    }
    let rest: String = sc.rest().trim().to_string();
    if !(rest.is_empty() || rest == base || rest.starts_with(&format!("{base} ")) || rest.starts_with(&format!("{base}/"))) {
        return Err(format!("\"{}\" is not a value in {base}", text.trim()));
    }
    let value: f64 = num.parse().map_err(|_| format!("\"{}\" is not a number", text.trim()))?;
    Ok(Quantity { value, unit: format!("{p}{base}") })
}

fn parse_bound(s: &str, kind: PartKind, percent_hint: bool, original: &str) -> Result<Bound, String> {
    let s = s.trim();
    let mut sc = Scan::new(s);
    let Some(num) = sc.number() else { return Err(format!("\"{original}\" is not a tolerance")) };
    let v: f64 = num.parse().map_err(|_| format!("\"{original}\" is not a tolerance"))?;
    sc.ws();
    let rest: String = sc.rest().trim().to_string();
    if rest == "%" || (rest.is_empty() && percent_hint) {
        if v >= 100.0 {
            return Err(format!("\"{original}\": a tolerance of 100 % or more is not a tolerance"));
        }
        return Ok(Bound::Rel(v / 100.0));
    }
    if rest.is_empty() {
        return Err(format!("\"{original}\" has no % and no unit - is it a percentage?"));
    }
    if rest == "ppm" {
        return Ok(Bound::Rel(v / 1e6));
    }
    // Absolute tolerance: prefix + the part's unit.
    let base = kind.base_unit();
    if base.is_empty() {
        return Err(format!("\"{original}\": absolute tolerances need a part with a unit"));
    }
    let mut chars = rest.chars();
    let first = chars.next().unwrap();
    let tail: String = chars.collect();
    let unit = if rest == base {
        base.to_string()
    } else if tail == base && prefix(first).is_some() {
        format!("{}{base}", prefix(first).unwrap().0)
    } else {
        return Err(format!("\"{original}\": unit \"{rest}\" does not fit a {} ({base})", kind.label().to_lowercase()));
    };
    Ok(Bound::Abs { value: v, unit })
}

/// Read a tolerance. `percent_hint`: the column header says the numbers are
/// percentages (e.g. "Tolerance %").
pub fn parse_tolerance(text: &str, kind: PartKind, percent_hint: bool) -> Result<Tolerance, String> {
    let original = text.trim().to_string();
    let mut s = normalize(text);
    for (a, b) in [("+/-", "±"), ("+-", "±"), ("-/+", "±"), (" ", "")] {
        s = s.replace(a, b);
    }
    if s.is_empty() {
        return Err("no tolerance".into());
    }
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [one] => {
            let body = one.trim_start_matches('±');
            if one.starts_with('-') || (one.starts_with('+') && !one.starts_with('±')) {
                return Err(format!("\"{original}\" gives only one side; write ±, or both sides like +5%/-2%"));
            }
            let b = parse_bound(body, kind, percent_hint, &original)?;
            Ok(Tolerance { minus: b.clone(), plus: b, text: original })
        }
        [a, b] => {
            // +5%/-2% (either order). A unit or % on only the last part applies to both.
            let unit_of = |p: &str| -> String { p.trim_start_matches(['+', '-']).chars().skip_while(|c| c.is_ascii_digit() || *c == '.').collect() };
            let (ua, ub) = (unit_of(a), unit_of(b));
            let a2 = if ua.is_empty() { format!("{a}{ub}") } else { a.to_string() };
            let b2 = if ub.is_empty() { format!("{b}{ua}") } else { b.to_string() };
            let (plus, minus) = match (a2.chars().next(), b2.chars().next()) {
                (Some('+'), Some('-')) => (a2, b2),
                (Some('-'), Some('+')) => (b2, a2),
                _ => return Err(format!("\"{original}\": write asymmetric tolerances as +5%/-2%")),
            };
            let p = parse_bound(&plus[1..], kind, percent_hint, &original)?;
            let m = parse_bound(&minus[1..], kind, percent_hint, &original)?;
            Ok(Tolerance { minus: m, plus: p, text: original })
        }
        _ => Err(format!("\"{original}\" is not a tolerance")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PartKind::*;

    fn v(t: &str, k: PartKind) -> String {
        parse_value(t, k).map(|q| q.describe()).unwrap_or_else(|e| format!("ERR {e}"))
    }

    #[test]
    fn resistor_notation() {
        assert_eq!(v("100R", Resistor), "100 Ω");
        assert_eq!(v("4R7", Resistor), "4.7 Ω");
        assert_eq!(v("10k", Resistor), "10 kΩ");
        assert_eq!(v("4k7", Resistor), "4.7 kΩ");
        assert_eq!(v("1M", Resistor), "1 MΩ");
        assert_eq!(v("1m", Resistor), "1 mΩ", "m is milli, M is mega");
        assert_eq!(v("4,7 kΩ", Resistor), "4.7 kΩ");
        assert_eq!(v(" 10 kOhm ", Resistor), "10 kΩ");
        assert_eq!(v("100", Resistor), "100 Ω");
        assert_eq!(v("0R", Resistor).starts_with("ERR"), true, "zero is not a resistor value here");
        assert!(v("10x", Resistor).starts_with("ERR"));
        assert!(v("abc", Resistor).starts_with("ERR"));
        assert!(v("4.7k7", Resistor).starts_with("ERR"));
        assert!(v("10 kF", Resistor).starts_with("ERR"));
    }

    #[test]
    fn capacitor_and_inductor_notation() {
        assert_eq!(v("100n", Capacitor), "100 nF");
        assert_eq!(v("4u7", Capacitor), "4.7 μF");
        assert_eq!(v("10µF", Capacitor), "10 μF");
        assert_eq!(v("100pF", Capacitor), "100 pF");
        assert_eq!(v("100nF 50V X7R", Capacitor), "100 nF");
        assert_eq!(v("100nF/50V", Capacitor), "100 nF");
        assert_eq!(v("27p 50V", Capacitor), "27 pF");
        assert_eq!(v("10u 6V3", Capacitor), "10 μF");
        assert!(v("10u6V3", Capacitor).starts_with("ERR"));
        assert_eq!(v("10uH", Inductor), "10 μH");
        assert_eq!(v("4m7H", Inductor), "4.7 mH");
        assert_eq!(v("100nH", Inductor), "100 nH");
        assert_eq!(v("2,2 µH", Inductor), "2.2 μH");
        assert!(v("10", Capacitor).contains("neither a unit"), "bare capacitor numbers are ambiguous");
        assert!(v("10nH", Capacitor).starts_with("ERR"));
        assert!(v("4R7", Capacitor).starts_with("ERR"));
    }

    #[test]
    fn tolerances() {
        let t = |s: &str| parse_tolerance(s, Resistor, false).map(|t| t.describe()).unwrap_or_else(|e| format!("ERR {e}"));
        assert_eq!(t("1%"), "±1 %");
        assert_eq!(t("± 5 %"), "±5 %");
        assert_eq!(t("+/-0,5%"), "±0.5 %");
        assert_eq!(t("+5%/-2%"), "+5 % / -2 %");
        assert_eq!(t("-2% / +5%"), "+5 % / -2 %");
        assert_eq!(t("± 2 Ω"), "±2 Ω");
        assert_eq!(t("±0.1kΩ"), "±0.1 kΩ");
        assert!(t("5").contains("percentage"));
        assert!(t("abc").starts_with("ERR"));
        assert!(t("+5%").starts_with("ERR"));
        assert!(t("120%").starts_with("ERR"));
        assert!(t("±2 F").starts_with("ERR"), "unit must fit the part");
        assert_eq!(parse_tolerance("5", Resistor, true).unwrap().describe(), "±5 %");
        assert_eq!(parse_tolerance("±0.25pF", Capacitor, false).unwrap().describe(), "±0.25 pF");
    }

    #[test]
    fn diode_parameters() {
        assert_eq!(parse_param("0.7", "V").unwrap().describe(), "0.7 V");
        assert_eq!(parse_param("5,1 V", "V").unwrap().describe(), "5.1 V");
        assert_eq!(parse_param("200mA", "A").unwrap().describe(), "200 mA");
        assert_eq!(parse_param("500 mW", "W").unwrap().describe(), "500 mW");
        assert!(parse_param("fast", "V").is_err());
        assert!(parse_param("3 A", "V").is_err());
    }

    #[test]
    fn prefix_factors() {
        assert_eq!(prefix_factor_of("kΩ"), Some(1e3));
        assert_eq!(prefix_factor_of("Ω"), Some(1.0));
        assert_eq!(prefix_factor_of("pF"), Some(1e-12));
        assert_eq!(prefix_factor_of("xyz"), None);
    }
}
