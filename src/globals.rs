//! Global input variables of a worksheet: entered by hand or imported from a
//! bill of materials (BOM). They are handed to the CalcpadCE engine, which
//! evaluates them with its own parser before the first worksheet line, so they
//! are available everywhere in the worksheet with full unit handling.
//!
//! One source of truth: every global is stored once. The tolerance limits
//! `<name>_min` / `<name>_max` are not stored; they are generated from the
//! nominal variable and its tolerance as expressions (`R_1*(1 - 0.05)`), so
//! they always follow the nominal value and the tolerance.
//!
//! Saved inside the worksheet file as one comment line at its end
//! (`'<!--calcpad-gui-variables v1 BASE64-->`); Calcpad shows a comment
//! line as an invisible HTML comment, so older programs keep working.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Kind of an imported electronic part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum PartKind {
    Resistor,
    Capacitor,
    Inductor,
    Diode,
    /// A Zener diode: a diode with Zener voltage parameters.
    Zener,
    /// Not imported (ICs, connectors, mechanics...).
    Other,
}

impl PartKind {
    pub fn label(self) -> &'static str {
        match self {
            PartKind::Resistor => "Resistor",
            PartKind::Capacitor => "Capacitor",
            PartKind::Inductor => "Inductor",
            PartKind::Diode => "Diode",
            PartKind::Zener => "Zener Diode",
            PartKind::Other => "Ignore",
        }
    }
    /// SI unit of the nominal value ("" for diodes and others).
    pub fn base_unit(self) -> &'static str {
        match self {
            PartKind::Resistor => "Ω",
            PartKind::Capacitor => "F",
            PartKind::Inductor => "H",
            _ => "",
        }
    }
    pub const ALL: [PartKind; 6] = [PartKind::Resistor, PartKind::Capacitor, PartKind::Inductor, PartKind::Diode, PartKind::Zener, PartKind::Other];

    /// Diode or Zener diode (parts described by parameters, not one value).
    pub fn is_diode(self) -> bool {
        matches!(self, PartKind::Diode | PartKind::Zener)
    }
}

/// One side of a tolerance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Bound {
    /// Relative, as a fraction (0.05 = 5 %).
    Rel(f64),
    /// Absolute in a unit compatible with the nominal value.
    Abs { value: f64, unit: String },
}

/// Tolerance of a value: lower and upper deviation, plus the text it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tolerance {
    pub minus: Bound,
    pub plus: Bound,
    pub text: String,
}

/// Where a global variable comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    Manual,
    /// Imported: `designator` links to [`Component`]; `parameter` is "" for the
    /// nominal value or the name of a diode parameter (e.g. "Vf").
    Bom { bom: String, designator: String, parameter: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalVar {
    /// Stable identity (survives renaming).
    pub id: u64,
    pub name: String,
    /// A number (`4.7`, `4,7`) or an expression using other globals (`R_1*2`).
    pub value: String,
    /// Unit for a numeric value (`kΩ`); empty for unitless values and expressions.
    pub unit: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tolerance: Option<Tolerance>,
    pub origin: Origin,
    /// An imported value or tolerance was changed by hand.
    #[serde(default)]
    pub edited: bool,
}

/// An imported BOM part with the information it was imported from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Component {
    /// BOM identity this part belongs to (used to match re-imports).
    pub bom: String,
    pub designator: String,
    pub kind: Option<PartKind>,
    /// File the data came from and when (UTC, ISO 8601).
    pub source_file: String,
    pub imported_at: String,
    /// Row in that file (1-based) and the original texts.
    pub row: usize,
    pub value: String,
    pub tolerance: String,
    pub description: String,
    pub manufacturer: String,
    pub mpn: String,
    pub footprint: String,
    pub quantity: String,
    /// Other recognised columns (diode parameters...) as given.
    #[serde(default)]
    pub extra: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Globals {
    pub vars: Vec<GlobalVar>,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub next_id: u64,
}

/// What a row of the variable table is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarType {
    Input,
    Derived,
    Calculated,
}

impl VarType {
    pub fn label(self) -> &'static str {
        match self {
            VarType::Input => "Input",
            VarType::Derived => "Derived",
            VarType::Calculated => "Calculated",
        }
    }
}

/// Which part of a variable a definition is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Value,
    Min,
    Max,
}

/// A definition handed to the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct Def {
    pub name: String,
    pub expr: String,
    pub var_id: u64,
    pub role: Role,
    pub kind: VarType,
}

/// Result of preparing the definitions for a calculation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Prepared {
    /// (name, expression) in an order where every name is defined before use.
    pub ordered: Vec<(String, String)>,
    /// Problems that kept definitions out (cycles, duplicate names, invalid values).
    pub problems: Vec<String>,
}

// ------------------------------------------------------------------ names and numbers

const RESERVED: &[&str] = &["e", "π", "pi", "i", "ans", "ANS"];

/// Built-in function names that can't be variable names.
const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "csc", "sec", "cot", "asin", "acos", "atan", "acsc", "asec", "acot", "sinh", "cosh", "tanh",
    "csch", "sech", "coth", "asinh", "acosh", "atanh", "acsch", "asech", "acoth", "log", "ln", "log_2", "exp", "sqr",
    "sqrt", "cbrt", "root", "random", "round", "floor", "ceiling", "trunc", "sign", "mod", "gcd", "lcm", "re", "im",
    "abs", "phase", "conj", "atan2", "and", "or", "xor", "not", "min", "max", "sum", "average", "sumsq", "product",
    "mean", "srss", "if", "switch", "take", "line", "spline", "vector", "range", "len", "size", "matrix", "det",
];

fn is_var_extra(c: char) -> bool {
    matches!(
        c,
        ',' | '_' | '‾' | '‴' | '⁗' | '\u{301}' | '\u{304}' | '\u{307}' | '\u{308}' | '℧' | '∡' | 'ϑ' | 'ϕ' | 'ø' | 'Ø' | '°' | '′' | '″'
            | '%' | '‰' | '‱' | '€' | '£' | '₤' | '¥' | '¢' | '₽' | '₹' | '₩' | '₪'
    ) || ('⁰'..='⁹').contains(&c)
        || ('₀'..='₎').contains(&c)
        || matches!(c, '¹' | '²' | '³' | '⁺' | '⁻' | '⁼' | '⁽' | '⁾')
}

/// Check a name against CalcpadCE's identifier rules (same character classes
/// as the engine's `Validator`). Returns an explanation when it's not valid.
pub fn validate_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return Err("The name is empty.".into()) };
    if !(first.is_alphabetic() || matches!(first, '°' | '′' | '″' | '%' | '‰' | '‱' | '℧' | '∡' | '€' | '£' | '₤' | '¥' | '¢' | '₽' | '₹' | '₩' | '₪')) {
        return Err(format!("\"{name}\" must start with a letter (it starts with \"{first}\")."));
    }
    if let Some(bad) = name.chars().find(|c| !(c.is_alphanumeric() || is_var_extra(*c))) {
        return Err(format!("\"{name}\" contains \"{bad}\", which Calcpad does not allow in names (letters, digits and _ are fine)."));
    }
    if RESERVED.contains(&name) {
        return Err(format!("\"{name}\" is a built-in constant."));
    }
    if FUNCTIONS.contains(&name) {
        return Err(format!("\"{name}\" is a built-in function."));
    }
    Ok(())
}

/// `4,7` → `4.7`; returns the number text when `s` is a plain number.
pub fn plain_number(s: &str) -> Option<String> {
    let t = s.trim().replace(',', ".");
    let ok = !t.is_empty() && t.parse::<f64>().is_ok() && !t.contains(['e', 'E', 'i', 'n', 'N']) && t != "." && t != "-";
    ok.then_some(t)
}

/// A number for the engine and for display: no exponent, no float noise.
pub fn fmt_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    // 12 significant digits removes binary noise (4.7*0.95 = 4.465, not 4.4649999...).
    let digits = 12 - (v.abs().log10().floor() as i32) - 1;
    let r = if (0..=15).contains(&digits) { format!("{:.*}", digits as usize, v) } else { format!("{v}") };
    if r.contains('.') {
        r.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        r
    }
}

static IDENT: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"[\p{L}°′″℧∡][\p{L}\p{N}_,′″‴‾]*").unwrap());

/// Identifiers used in an expression.
pub fn identifiers(expr: &str) -> Vec<String> {
    IDENT.find_iter(expr).map(|m| m.as_str().to_string()).collect()
}

impl Bound {
    /// Expression for `nominal ± bound` (sign = -1 for the minimum, +1 for the maximum).
    fn expr(&self, nominal: &str, sign: f64) -> String {
        let op = if sign < 0.0 { '-' } else { '+' };
        match self {
            Bound::Rel(f) => format!("{nominal}*(1 {op} {})", fmt_num(*f)),
            Bound::Abs { value, unit } => format!("{nominal} {op} {} {unit}", fmt_num(*value)),
        }
    }
    pub fn describe(&self) -> String {
        match self {
            Bound::Rel(f) => format!("{} %", fmt_num(f * 100.0)),
            Bound::Abs { value, unit } => format!("{} {unit}", fmt_num(*value)),
        }
    }
}

impl Tolerance {
    pub fn describe(&self) -> String {
        if self.minus == self.plus {
            format!("±{}", self.plus.describe())
        } else {
            format!("+{} / -{}", self.plus.describe(), self.minus.describe())
        }
    }
}

impl GlobalVar {
    pub fn is_bom(&self) -> bool {
        matches!(self.origin, Origin::Bom { .. })
    }

    /// Expression of the value for the engine, or a reason it can't be used.
    pub fn expr(&self) -> Result<String, String> {
        let v = self.value.trim();
        if v.is_empty() {
            return Err(format!("{}: no value", self.name));
        }
        match plain_number(v) {
            Some(n) if self.unit.trim().is_empty() => Ok(n),
            Some(n) => Ok(format!("{n} {}", self.unit.trim())),
            None if self.unit.trim().is_empty() => Ok(v.to_string()),
            None => Err(format!("{}: a unit can only follow a number; for an expression, write the unit inside it", self.name)),
        }
    }

    pub fn var_type(&self) -> VarType {
        if plain_number(&self.value).is_some() {
            VarType::Input
        } else {
            VarType::Derived
        }
    }

    /// `(name, expression)` of the tolerance limits, if there is a tolerance.
    pub fn limit_defs(&self) -> Vec<(String, String, Role)> {
        let Some(t) = &self.tolerance else { return Vec::new() };
        vec![
            (format!("{}_min", self.name), t.minus.expr(&self.name, -1.0), Role::Min),
            (format!("{}_max", self.name), t.plus.expr(&self.name, 1.0), Role::Max),
        ]
    }

    /// Value shown before the engine has calculated it (numbers only).
    pub fn display_value(&self) -> String {
        match plain_number(&self.value) {
            Some(n) if !self.unit.is_empty() => format!("{n} {}", self.unit),
            Some(n) => n,
            None => self.value.clone(),
        }
    }

    /// Numeric limits for display (same unit as the nominal), when computable.
    pub fn limit_values(&self) -> Option<(f64, f64)> {
        let n: f64 = plain_number(&self.value)?.parse().ok()?;
        let t = self.tolerance.as_ref()?;
        let side = |b: &Bound, sign: f64| match b {
            Bound::Rel(f) => Some(n * (1.0 + sign * f)),
            Bound::Abs { value, unit } if *unit == self.unit => Some(n + sign * value),
            Bound::Abs { value, unit } => {
                let f = crate::bom::values::prefix_factor_of(unit)? / crate::bom::values::prefix_factor_of(&self.unit)?;
                Some(n + sign * value * f)
            }
        };
        Some((side(&t.minus, -1.0)?, side(&t.plus, 1.0)?))
    }
}

impl Globals {
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty() && self.components.is_empty()
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id = self.next_id.max(self.vars.iter().map(|v| v.id).max().unwrap_or(0)) + 1;
        self.next_id
    }

    pub fn var(&self, id: u64) -> Option<&GlobalVar> {
        self.vars.iter().find(|v| v.id == id)
    }

    pub fn component(&self, bom: &str, designator: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.bom == bom && c.designator == designator)
    }

    /// Every definition (values and generated limits) in storage order.
    pub fn defs(&self) -> Vec<Def> {
        let mut out = Vec::new();
        for v in &self.vars {
            if let Ok(expr) = v.expr() {
                out.push(Def { name: v.name.clone(), expr, var_id: v.id, role: Role::Value, kind: v.var_type() });
            }
            for (name, expr, role) in v.limit_defs() {
                out.push(Def { name, expr, var_id: v.id, role, kind: VarType::Derived });
            }
        }
        out
    }

    /// All names that are defined globally (values and limits).
    pub fn names(&self) -> HashSet<String> {
        self.defs().into_iter().map(|d| d.name).collect()
    }

    /// Is `name` free for variable `except` (0 = a new variable)?
    pub fn name_free(&self, name: &str, except: u64) -> Result<(), String> {
        for v in &self.vars {
            if v.id == except {
                continue;
            }
            if v.name == name {
                return Err(format!("\"{name}\" already exists ({}).", source_label(&v.origin)));
            }
            if v.limit_defs().iter().any(|(n, _, _)| n == name) {
                return Err(format!("\"{name}\" is already the tolerance limit of {}.", v.name));
            }
        }
        Ok(())
    }

    /// Definitions ready for the engine: valid, unique, ordered by dependency.
    /// Cycles and duplicates are reported and left out, never guessed.
    pub fn prepare(&self) -> Prepared {
        let mut problems = Vec::new();
        let mut defs: BTreeMap<String, String> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        for v in &self.vars {
            if let Err(e) = validate_name(&v.name) {
                problems.push(e);
                continue;
            }
            match v.expr() {
                Ok(expr) => {
                    let mut all = vec![(v.name.clone(), expr)];
                    all.extend(v.limit_defs().into_iter().map(|(n, e, _)| (n, e)));
                    for (n, e) in all {
                        if defs.contains_key(&n) {
                            problems.push(format!("\"{n}\" is defined twice in the Variables panel; the second definition is ignored."));
                            continue;
                        }
                        order.push(n.clone());
                        defs.insert(n, e);
                    }
                }
                Err(e) => problems.push(e),
            }
        }
        // Dependencies between globals.
        let deps: HashMap<&str, Vec<&str>> = defs
            .iter()
            .map(|(n, e)| {
                let mut d: Vec<&str> = identifiers(e).iter().filter_map(|i| defs.get_key_value(i.as_str()).map(|(k, _)| k.as_str())).filter(|k| *k != n).collect();
                d.sort_unstable();
                d.dedup();
                (n.as_str(), d)
            })
            .collect();
        // Depth-first ordering with cycle detection.
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            New,
            Busy,
            Done,
        }
        let mut mark: HashMap<&str, Mark> = defs.keys().map(|k| (k.as_str(), Mark::New)).collect();
        let mut ordered = Vec::new();
        let mut in_cycle: HashSet<String> = HashSet::new();
        fn visit<'a>(
            n: &'a str,
            deps: &HashMap<&'a str, Vec<&'a str>>,
            mark: &mut HashMap<&'a str, Mark>,
            stack: &mut Vec<&'a str>,
            out: &mut Vec<&'a str>,
            cycles: &mut Vec<Vec<String>>,
        ) {
            match mark[n] {
                Mark::Done => return,
                Mark::Busy => {
                    let start = stack.iter().position(|s| *s == n).unwrap_or(0);
                    let mut c: Vec<String> = stack[start..].iter().map(|s| s.to_string()).collect();
                    c.push(n.to_string());
                    cycles.push(c);
                    return;
                }
                Mark::New => {}
            }
            mark.insert(n, Mark::Busy);
            stack.push(n);
            for d in &deps[n] {
                visit(d, deps, mark, stack, out, cycles);
            }
            stack.pop();
            mark.insert(n, Mark::Done);
            out.push(n);
        }
        let mut cycles = Vec::new();
        let mut out: Vec<&str> = Vec::new();
        for n in &order {
            visit(n.as_str(), &deps, &mut mark, &mut Vec::new(), &mut out, &mut cycles);
        }
        for c in &cycles {
            problems.push(format!("Circular dependency between global variables: {}. These variables are not defined until the loop is removed.", c.join(" → ")));
            in_cycle.extend(c.iter().cloned());
        }
        // Leave out everything in a cycle and everything that depends on it.
        let mut blocked = in_cycle.clone();
        for n in &out {
            if deps[n].iter().any(|d| blocked.contains(*d)) {
                blocked.insert(n.to_string());
            }
        }
        for n in out {
            if !blocked.contains(n) {
                ordered.push((n.to_string(), defs[n].clone()));
            }
        }
        Prepared { ordered, problems }
    }
}

pub fn source_label(o: &Origin) -> String {
    match o {
        Origin::Manual => "Manual".into(),
        Origin::Bom { .. } => "BOM".into(),
    }
}

// ------------------------------------------------------------------ persistence

pub const MARKER: &str = "'<!--calcpad-gui-variables v1 ";
const MARKER_END: &str = "-->";

/// Split a worksheet file into its text and the stored global variables.
/// A damaged variables line is kept in the text (never dropped) and reported.
pub fn split_document(file_text: &str) -> (String, Globals, Option<String>) {
    let trimmed = file_text.trim_end_matches(['\n', '\r']);
    let start = trimmed.rfind('\n').map_or(0, |p| p + 1);
    let last = trimmed[start..].trim_end_matches('\r');
    let Some(payload) = last.strip_prefix(MARKER).and_then(|r| r.strip_suffix(MARKER_END)) else {
        return (file_text.to_string(), Globals::default(), None);
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice::<Globals>(&b).map_err(|e| e.to_string()));
    match decoded {
        Ok(g) => {
            let mut text = file_text[..start].to_string();
            // The line break before the marker line belongs to the marker.
            if text.ends_with('\n') {
                text.pop();
                if text.ends_with('\r') {
                    text.pop();
                }
                text.push('\n');
            }
            (text, g, None)
        }
        Err(e) => (
            file_text.to_string(),
            Globals::default(),
            Some(format!("The stored global variables could not be read ({e}). The line was kept unchanged at the end of the worksheet.")),
        ),
    }
}

/// The file text: worksheet plus one line with the global variables.
pub fn join_document(text: &str, g: &Globals) -> String {
    if g.is_empty() {
        return text.to_string();
    }
    let json = serde_json::to_vec(g).unwrap_or_default();
    let b64 = base64::engine::general_purpose::STANDARD.encode(json);
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(MARKER);
    out.push_str(&b64);
    out.push_str(MARKER_END);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(id: u64, name: &str, value: &str, unit: &str) -> GlobalVar {
        GlobalVar { id, name: name.into(), value: value.into(), unit: unit.into(), description: String::new(), tolerance: None, origin: Origin::Manual, edited: false }
    }

    #[test]
    fn names_follow_calcpad_rules() {
        assert!(validate_name("U_supply").is_ok());
        assert!(validate_name("R_1_min").is_ok());
        assert!(validate_name("α_2").is_ok());
        assert!(validate_name("1R").unwrap_err().contains("start with a letter"));
        assert!(validate_name("R-1").unwrap_err().contains('-'));
        assert!(validate_name("R 1").is_err());
        assert!(validate_name("sin").unwrap_err().contains("function"));
        assert!(validate_name("").is_err());
    }

    #[test]
    fn numbers_without_noise() {
        assert_eq!(fmt_num(4.7 * 0.95), "4.465");
        assert_eq!(fmt_num(100.0), "100");
        assert_eq!(fmt_num(0.000001), "0.000001");
        assert_eq!(fmt_num(99.99975), "99.99975");
        assert_eq!(plain_number("4,7"), Some("4.7".into()));
        assert_eq!(plain_number("R_1*2"), None);
        assert_eq!(plain_number("1e3"), None);
    }

    #[test]
    fn limits_follow_value_and_tolerance() {
        let mut v = var(1, "R_1", "100", "Ω");
        v.tolerance = Some(Tolerance { minus: Bound::Rel(0.02), plus: Bound::Rel(0.05), text: "+5%/-2%".into() });
        assert_eq!(v.limit_defs()[0], ("R_1_min".into(), "R_1*(1 - 0.02)".into(), Role::Min));
        assert_eq!(v.limit_defs()[1].1, "R_1*(1 + 0.05)");
        assert_eq!(v.limit_values(), Some((98.0, 105.0)));
        v.value = "200".into();
        let (lo, hi) = v.limit_values().unwrap();
        assert_eq!((fmt_num(lo), fmt_num(hi)), ("196".into(), "210".into()));
        v.tolerance = Some(Tolerance { minus: Bound::Abs { value: 2.0, unit: "Ω".into() }, plus: Bound::Abs { value: 2.0, unit: "Ω".into() }, text: "±2 Ω".into() });
        assert_eq!(v.limit_defs()[0].1, "R_1 - 2 Ω");
        assert_eq!(v.limit_values(), Some((198.0, 202.0)));
        // No tolerance: no limits at all.
        v.tolerance = None;
        assert!(v.limit_defs().is_empty());
    }

    #[test]
    fn dependency_order_and_cycles() {
        let g = Globals {
            vars: vec![var(1, "I_x", "U_s/R_s", ""), var(2, "U_s", "24", "V"), var(3, "R_s", "100", "Ω"), var(4, "A", "B + 1", ""), var(5, "B", "A + 1", ""), var(6, "C", "A*2", "")],
            ..Default::default()
        };
        let p = g.prepare();
        let names: Vec<&str> = p.ordered.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names.len(), 3);
        assert_eq!(names[2], "I_x", "defined after the values it uses: {names:?}");
        assert!(p.problems.iter().any(|m| m.contains("Circular") && m.contains("A → B → A")), "{:?}", p.problems);
        assert!(!names.contains(&"C"), "depends on the cycle");
    }

    #[test]
    fn unit_after_expression_is_rejected() {
        assert!(var(1, "x", "R_1*2", "Ω").expr().is_err());
        assert_eq!(var(1, "x", "4,7", "kΩ").expr().unwrap(), "4.7 kΩ");
    }

    #[test]
    fn document_round_trip_keeps_text_and_metadata() {
        let mut g = Globals::default();
        g.vars.push(var(1, "U_supply", "24", "V"));
        g.components.push(Component { bom: "board".into(), designator: "R1".into(), mpn: "RC0603 \"x\" 'y' -->".into(), ..Default::default() });
        for text in ["I = U_supply/R_1\n", "I = 1", ""] {
            let file = join_document(text, &g);
            assert!(file.lines().last().unwrap().starts_with(MARKER));
            let (t, g2, err) = split_document(&file);
            assert!(err.is_none());
            assert_eq!(g2, g);
            assert_eq!(t.trim_end(), text.trim_end());
        }
        // Without variables nothing is added: existing files stay byte-identical.
        assert_eq!(join_document("x = 1\n", &Globals::default()), "x = 1\n");
        let (t, g0, e) = split_document("x = 1\n'comment\n");
        assert_eq!((t.as_str(), g0.is_empty(), e), ("x = 1\n'comment\n", true, None));
        // A damaged line is kept, not dropped.
        let bad = format!("x = 1\n{MARKER}!!!-->\n");
        let (t, g0, e) = split_document(&bad);
        assert_eq!(t, bad);
        assert!(g0.is_empty() && e.is_some());
    }
}
