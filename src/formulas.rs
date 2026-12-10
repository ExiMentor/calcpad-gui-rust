//! Engineering formula library: a structured database (JSON) of canonical
//! equations with variable definitions, units, assumptions, restrictions and
//! keywords. The built-in file is `data/formulas/electrical.json`; more files
//! can be added in `<config>/calcpad-gui/formulas/*.json` without changing the
//! program. Rearrangements are not stored: the symbolic engine derives them.
//!
//! The person's own formulas live in `<config>/calcpad-gui/formulas/custom.json`
//! (outside the installation, so updates keep them). Built-in entries are
//! read-only. Files carry `schema_version` (currently 1); newer versions are
//! refused with a clear message instead of being half-read.

use crate::globals::{identifiers, plain_number, GlobalVar};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// The formula file format this program reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct Variable {
    pub symbol: String,
    pub description: String,
    /// CalcPad unit (`V`, `Ω`, `J/(kg*K)`); empty for dimensionless.
    #[serde(default)]
    pub unit: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct Formula {
    pub id: String,
    pub name: String,
    pub category: String,
    pub subcategory: String,
    /// CalcPad syntax, one `=`.
    pub formula: String,
    pub variables: Vec<Variable>,
    pub description: String,
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub restrictions: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Read from a file of the person (editable), not the built-in library.
    #[serde(skip)]
    pub custom: bool,
}

#[derive(Debug, Deserialize, Serialize)]
struct File {
    #[serde(default = "one", alias = "version")]
    schema_version: u32,
    formulas: Vec<Formula>,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    pub formulas: Vec<Formula>,
    /// Entries left out, with the reason.
    pub problems: Vec<String>,
}

const BUILT_IN: &str = include_str!("../data/formulas/electrical.json");
/// Functions both the symbolic engine and CalcPad understand.
pub const FUNCTIONS: &[&str] = &["sqrt", "cbrt", "root", "exp", "ln", "log", "log_2", "sin", "cos", "tan", "cot", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "abs", "sqr"];
const CONSTANTS: &[&str] = &["π", "e"];

/// Check one entry; the reason when it can't be used. Nothing is changed.
pub fn validate(f: &Formula) -> Result<(), String> {
    let id = if f.id.trim().is_empty() { "(no id)" } else { f.id.as_str() };
    if f.id.trim().is_empty() {
        return Err("an entry has no id".into());
    }
    if !f.id.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.') {
        return Err(format!("{id}: the id may only use letters, digits, _ - ."));
    }
    for (field, v) in [("name", &f.name), ("category", &f.category), ("subcategory", &f.subcategory)] {
        if v.trim().is_empty() {
            return Err(format!("{id}: {field} is empty"));
        }
    }
    if f.formula.matches('=').count() != 1 {
        return Err(format!("{id}: the formula needs exactly one \"=\""));
    }
    let (l, r) = f.formula.split_once('=').unwrap();
    if l.trim().is_empty() || r.trim().is_empty() {
        return Err(format!("{id}: both sides of \"=\" need an expression"));
    }
    if let Some(c) = f.formula.chars().find(|c| !(c.is_alphanumeric() || " _+-*/^().,;=′″".contains(*c) || *c == 'π')) {
        return Err(format!("{id}: the character \"{c}\" can't be used in a formula"));
    }
    let mut depth = 0i32;
    for c in f.formula.chars() {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        if depth < 0 {
            break;
        }
    }
    if depth != 0 {
        return Err(format!("{id}: the brackets don't match"));
    }
    if f.variables.is_empty() {
        return Err(format!("{id}: no variables are described"));
    }
    let mut seen = HashSet::new();
    for v in &f.variables {
        crate::globals::validate_name(&v.symbol).map_err(|e| format!("{id}: {e}"))?;
        if FUNCTIONS.contains(&v.symbol.as_str()) || CONSTANTS.contains(&v.symbol.as_str()) {
            return Err(format!("{id}: {} is a function or constant, not a variable name", v.symbol));
        }
        if !seen.insert(v.symbol.as_str()) {
            return Err(format!("{id}: variable {} is described twice", v.symbol));
        }
        if v.unit.chars().any(|c| "=;'\"#".contains(c)) {
            return Err(format!("{id}: the unit of {} is not a unit (\"{}\")", v.symbol, v.unit));
        }
    }
    static CALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"([\p{L}_][\p{L}\p{N}_]*)\s*\(").unwrap());
    for c in CALL.captures_iter(&f.formula) {
        if !FUNCTIONS.contains(&&c[1]) {
            return Err(format!("{id}: the function {}( is not supported (supported: {})", &c[1], FUNCTIONS.join(", ")));
        }
    }
    let used: HashSet<String> = identifiers(&f.formula).into_iter().collect();
    for i in &used {
        if !FUNCTIONS.contains(&i.as_str()) && !CONSTANTS.contains(&i.as_str()) && !seen.contains(i.as_str()) {
            return Err(format!("{id}: variable {i} is used but not described"));
        }
    }
    if let Some(v) = f.variables.iter().find(|v| !used.contains(&v.symbol)) {
        return Err(format!("{id}: variable {} is described but not used in the formula", v.symbol));
    }
    Ok(())
}

/// A worksheet that gives every variable a value with its unit and
/// evaluates `lhs - rhs`: the engine reports an error when the units of the
/// two sides don't match. Returns the text and, per formula, its last line.
pub fn unit_check_worksheet(formulas: &[&Formula]) -> (String, Vec<(usize, String)>) {
    // Evaluate every unit first (before variables can hide unit names like C or H).
    let mut units: Vec<String> = formulas.iter().flat_map(|f| f.variables.iter().map(|v| v.unit.clone())).filter(|u| !u.trim().is_empty()).collect();
    units.sort();
    units.dedup();
    let mut ws = String::new();
    for (k, u) in units.iter().enumerate() {
        ws.push_str(&format!("qu_{k} = 1*{u}\n"));
    }
    let mut owner = Vec::new();
    for f in formulas {
        for v in &f.variables {
            let val = units.iter().position(|u| *u == v.unit).map(|k| format!("qu_{k}")).unwrap_or_else(|| "1".into());
            ws.push_str(&format!("{} = 1.3*{val}\n", v.symbol));
        }
        let (l, r) = f.formula.split_once('=').unwrap_or((&f.formula, "0"));
        ws.push_str(&format!("chk = ({}) - ({})\n", l.trim(), r.trim()));
        owner.push((ws.lines().count(), f.id.clone()));
    }
    (ws, owner)
}

/// Check units with the CalcPad engine; one message per formula with a problem.
pub fn unit_check(engine: &crate::engine::Engine, formulas: &[&Formula]) -> Result<Vec<String>, String> {
    if formulas.is_empty() {
        return Ok(Vec::new());
    }
    let (ws, owner) = unit_check_worksheet(formulas);
    let out = crate::engine::run(engine, &ws, crate::engine::Format::Html, true).map_err(|e| e.to_string())?;
    let html = out.read_string().map_err(|e| e.to_string())?;
    static ERR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"Error in "([^"]*)" on line \[<a[^>]*data-text="(\d+)">\d+</a>\]: ([^<]*)"#).unwrap());
    Ok(ERR
        .captures_iter(&html)
        .map(|c| {
            let line: usize = c[2].parse().unwrap_or(0);
            match owner.iter().find(|(l, _)| *l >= line) {
                Some((_, id)) => format!("{id}: units don't fit (\"{}\": {})", crate::preview::dom::decode_entities(&c[1]), crate::preview::dom::decode_entities(c[3].trim())),
                None => format!("a unit is not known to CalcPad (\"{}\": {})", crate::preview::dom::decode_entities(&c[1]), crate::preview::dom::decode_entities(c[3].trim())),
            }
        })
        .collect())
}

/// Read a formula file. Entries that fail validation or reuse an id of
/// `existing` are reported and left out; nothing is modified.
pub fn read_file(json: &str, existing: &[Formula]) -> Result<(Vec<Formula>, Vec<String>), String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not valid JSON ({e})"))?;
    let version = v.get("schema_version").or_else(|| v.get("version")).and_then(|x| x.as_u64()).unwrap_or(1);
    if version as u32 > SCHEMA_VERSION {
        return Err(format!("this file uses formula format version {version}; this program reads version {SCHEMA_VERSION}. Please update the program."));
    }
    let Some(list) = v.get("formulas").and_then(|x| x.as_array()) else {
        return Err("the file has no \"formulas\" list".into());
    };
    let mut ok: Vec<Formula> = Vec::new();
    let mut problems = Vec::new();
    for (k, item) in list.iter().enumerate() {
        let f: Formula = match serde_json::from_value(item.clone()) {
            Ok(f) => f,
            Err(e) => {
                let id = item.get("id").and_then(|x| x.as_str()).unwrap_or("?");
                problems.push(format!("entry {} ({id}): {e}", k + 1));
                continue;
            }
        };
        if existing.iter().chain(ok.iter()).any(|g| g.id == f.id) {
            problems.push(format!("{}: this id already exists; the entry was not imported", f.id));
            continue;
        }
        match validate(&f) {
            Ok(()) => ok.push(f),
            Err(e) => problems.push(e),
        }
    }
    Ok((ok, problems))
}

/// A formula file (schema version 1) with these entries.
pub fn to_json(formulas: &[Formula]) -> String {
    let file = File { schema_version: SCHEMA_VERSION, formulas: formulas.to_vec() };
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// Where the person's own formulas are kept.
pub fn custom_path(settings_path: &std::path::Path) -> std::path::PathBuf {
    settings_path.parent().map(|d| d.join("formulas")).unwrap_or_default().join("custom.json")
}

/// Save the person's formulas (written to a temporary file, then renamed).
pub fn save_custom(settings_path: &std::path::Path, formulas: &[Formula]) -> std::io::Result<()> {
    let p = custom_path(settings_path);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, to_json(formulas))?;
    std::fs::rename(&tmp, &p)
}

/// Parse a formula file; invalid entries are reported and left out.
pub fn parse(json: &str, source: &str, lib: &mut Library) {
    parse_as(json, source, lib, false)
}

fn parse_as(json: &str, source: &str, lib: &mut Library, custom: bool) {
    match read_file(json, &[]) {
        Ok((list, problems)) => {
            lib.problems.extend(problems.into_iter().map(|p| format!("{source}: {p}")));
            for mut f in list {
                if lib.formulas.iter().any(|g| g.id == f.id) {
                    lib.problems.push(format!("{source}: id {} is used twice; the second entry is ignored", f.id));
                    continue;
                }
                f.custom = custom;
                lib.formulas.push(f);
            }
        }
        Err(e) => lib.problems.push(format!("{source}: not a valid formula file ({e})")),
    }
}

/// The built-in library plus the person's own files.
pub fn load(settings_path: &std::path::Path) -> Library {
    let mut lib = Library::default();
    parse(BUILT_IN, "built-in library", &mut lib);
    if let Some(dir) = settings_path.parent().map(|d| d.join("formulas")) {
        let mut files: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        for p in files {
            match std::fs::read_to_string(&p) {
                Ok(t) => parse_as(&t, &p.display().to_string(), &mut lib, true),
                Err(e) => lib.problems.push(format!("{}: {e}", p.display())),
            }
        }
    }
    lib
}

impl Library {
    /// The person's own formulas (in the order they were added).
    pub fn custom(&self) -> Vec<Formula> {
        self.formulas.iter().filter(|f| f.custom).cloned().collect()
    }

    /// Formulas matching every word of `query` in name, keywords, subcategory, id or equation.
    pub fn search(&self, query: &str) -> Vec<&Formula> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        self.formulas
            .iter()
            .filter(|f| {
                let hay = format!("{} {} {} {} {} {}", f.name, f.keywords.join(" "), f.subcategory, f.category, f.id, f.formula).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect()
    }
}

/// Replace whole identifiers (`C` → `C_2`), leaving everything else as it is.
pub fn rename(expr: &str, map: &HashMap<String, String>) -> String {
    static IDENT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"[\p{L}°′″℧∡][\p{L}\p{N}_,′″‴‾]*").unwrap());
    IDENT
        .replace_all(expr, |c: &regex::Captures| map.get(&c[0]).cloned().unwrap_or_else(|| c[0].to_string()))
        .into_owned()
}

/// Can a global variable stand for a formula variable with `unit`?
/// `Ok(None)`: compatible; `Ok(Some(note))`: unknown (expression); `Err`: incompatible.
pub fn unit_compatible(unit: &str, g: &GlobalVar) -> Result<Option<String>, String> {
    if plain_number(&g.value).is_none() {
        return Ok(Some(format!("{} is an expression; its unit can't be checked here (the calculation checks it)", g.name)));
    }
    let base = |u: &str| -> String {
        let u = u.trim().replace('µ', "μ");
        let mut cs = u.chars();
        match cs.next() {
            Some(p) if "pnμumkMG".contains(p) && cs.clone().next().is_some() && ["Ω", "F", "H", "V", "A", "W", "Hz", "J", "s", "S", "Wb", "T", "VA", "VAR"].contains(&cs.as_str()) => cs.as_str().to_string(),
            _ => u,
        }
    };
    let (a, b) = (base(unit), base(&g.unit));
    if a == b {
        Ok(None)
    } else {
        let show = |s: &str| if s.is_empty() { "no unit".to_string() } else { s.to_string() };
        Err(format!("{} has {}, but the formula needs {}", g.name, show(&g.unit), show(unit)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globals::Origin;

    #[test]
    fn built_in_library_is_valid_and_large_enough() {
        let mut lib = Library::default();
        parse(BUILT_IN, "built-in", &mut lib);
        assert!(lib.problems.is_empty(), "{:?}", lib.problems);
        assert!(lib.formulas.len() >= 160, "{}", lib.formulas.len());
        let subs: HashSet<&str> = lib.formulas.iter().map(|f| f.subcategory.as_str()).collect();
        assert_eq!(subs.len(), 13);
        let f = lib.formulas.iter().find(|f| f.id == "capacitor_stored_energy").unwrap();
        assert_eq!(f.formula, "E = 1/2*C*U^2");
        assert_eq!(f.variables.iter().map(|v| (v.symbol.as_str(), v.unit.as_str())).collect::<Vec<_>>(), vec![("E", "J"), ("C", "F"), ("U", "V")]);
    }

    #[test]
    fn search_and_invalid_entries() {
        let mut lib = Library::default();
        parse(BUILT_IN, "built-in", &mut lib);
        assert!(lib.search("capacitor energy").iter().any(|f| f.id == "capacitor_stored_energy"));
        assert!(lib.search("intrinsic safety zener").len() >= 2);
        assert!(lib.search("no such thing xyz").is_empty());
        let bad = r#"{"formulas":[{"id":"x","name":"X","category":"c","subcategory":"s","formula":"a = b*c","variables":[{"symbol":"a","description":"","unit":""}],"description":""},
            {"id":"capacitor_stored_energy","name":"dup","category":"c","subcategory":"s","formula":"a = 1","variables":[{"symbol":"a","description":"","unit":""}],"description":""}]}"#;
        parse(bad, "user", &mut lib);
        assert_eq!(lib.problems.len(), 2, "{:?}", lib.problems);
        parse("not json", "broken.json", &mut lib);
        assert!(lib.problems[2].contains("not a valid formula file"));
    }

    fn sample(id: &str, formula: &str, vars: &[(&str, &str)]) -> Formula {
        Formula {
            id: id.into(),
            name: "Sample".into(),
            category: "My formulas".into(),
            subcategory: "Tests".into(),
            formula: formula.into(),
            variables: vars.iter().map(|(s, u)| Variable { symbol: s.to_string(), description: String::new(), unit: u.to_string() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn validation_reports_clear_problems() {
        assert_eq!(validate(&sample("a1", "P = U*I", &[("P", "W"), ("U", "V"), ("I", "A")])), Ok(()));
        let e = |f: Formula| validate(&f).unwrap_err();
        assert!(e(sample("", "P = U*I", &[])).contains("no id"));
        assert!(e(sample("a b", "P = U*I", &[])).contains("id may only"));
        assert!(e(sample("a", "P = U*I = 2", &[("P", "W")])).contains("exactly one"));
        assert!(e(sample("a", "P = (U*I", &[("P", "W"), ("U", "V"), ("I", "A")])).contains("brackets"));
        assert!(e(sample("a", "P = U*I", &[("P", "W"), ("U", "V")])).contains("I is used but not described"));
        assert!(e(sample("a", "P = U", &[("P", "W"), ("U", "V"), ("I", "A")])).contains("described but not used"));
        assert!(e(sample("a", "P = foo(U)", &[("P", "W"), ("U", "V")])).contains("foo( is not supported"));
        assert!(e(sample("a", "P = U*I", &[("P", "W"), ("U", "V"), ("I", "A"), ("I", "A")])).contains("twice"));
        assert!(e(sample("a", "P = U#I", &[("P", "W"), ("U", "V"), ("I", "A")])).contains("character"));
        assert!(validate(&sample("a", "P = sqrt(U)", &[("P", "W"), ("U", "V"), ("sqrt", "")])).is_err(), "a function name is no variable");
    }

    #[test]
    fn custom_files_round_trip_and_import() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let mine = sample("my_power", "P = U*I", &[("P", "W"), ("U", "V"), ("I", "A")]);
        save_custom(&settings, std::slice::from_ref(&mine)).unwrap();
        let text = std::fs::read_to_string(custom_path(&settings)).unwrap();
        assert!(text.contains("\"schema_version\": 1"));
        let lib = load(&settings);
        let got = lib.formulas.iter().find(|f| f.id == "my_power").unwrap();
        assert!(got.custom && got.formula == "P = U*I");
        assert!(!lib.formulas.iter().find(|f| f.id == "capacitor_stored_energy").unwrap().custom, "built-ins stay read-only");
        assert_eq!(lib.custom(), vec![got.clone()]);
        // Import: duplicates and invalid entries are reported, the rest is taken unchanged.
        let other = sample("my_energy", "W = P*t", &[("W", "J"), ("P", "W"), ("t", "s")]);
        let bad = sample("my_bad", "W = P*q", &[("W", "J"), ("P", "W")]);
        let file = to_json(&[mine.clone(), other.clone(), bad]);
        let (ok, problems) = read_file(&file, &lib.formulas).unwrap();
        assert_eq!(ok, vec![other]);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(read_file(r#"{"schema_version": 7, "formulas": []}"#, &[]).unwrap_err().contains("version 7"));
        assert!(read_file(r#"{"formulas": [{"id": 3}]}"#, &[]).unwrap().1[0].contains("entry 1"));
        assert!(read_file("[1,2", &[]).is_err());
    }

    #[test]
    fn mapping_and_units() {
        let map: HashMap<String, String> = [("C".to_string(), "C_2".to_string())].into();
        assert_eq!(rename("E = 1/2*C*U^2", &map), "E = 1/2*C_2*U^2");
        assert_eq!(rename("C_s = C_1 + C", &map), "C_s = C_1 + C_2", "only whole names");
        let g = |unit: &str, value: &str| GlobalVar { id: 1, name: "C_2".into(), value: value.into(), unit: unit.into(), description: String::new(), tolerance: None, origin: Origin::Manual, edited: false };
        assert_eq!(unit_compatible("F", &g("nF", "100")), Ok(None));
        assert!(unit_compatible("F", &g("kΩ", "1")).unwrap_err().contains("needs F"));
        assert!(unit_compatible("F", &g("", "C_1*2")).unwrap().is_some());
        assert_eq!(unit_compatible("", &g("", "3")), Ok(None));
    }
}
