//! Electronic BOM import: tables from CSV/XLSX ([`table`]), values and
//! tolerances ([`values`]), column mapping, part recognition and variable
//! generation (here), and the comparison with variables that already exist
//! (re-import plan). The GUI only shows these results and asks for choices.

pub mod table;
pub mod values;

use crate::globals::{validate_name, Bound, Component, GlobalVar, Globals, Origin, PartKind, Tolerance};
use std::collections::{BTreeMap, HashMap, HashSet};
use values::Quantity;

/// What a BOM column contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Column {
    Designator,
    Value,
    Tolerance,
    Description,
    Manufacturer,
    Mpn,
    Footprint,
    Quantity,
    ForwardVoltage,
    ZenerVoltage,
    ZenerVoltageMin,
    ZenerVoltageMax,
    ReverseVoltage,
    MaxCurrent,
    PowerRating,
}

impl Column {
    pub const ALL: [Column; 15] = [
        Column::Designator,
        Column::Value,
        Column::Tolerance,
        Column::Description,
        Column::Manufacturer,
        Column::Mpn,
        Column::Footprint,
        Column::Quantity,
        Column::ForwardVoltage,
        Column::ZenerVoltage,
        Column::ZenerVoltageMin,
        Column::ZenerVoltageMax,
        Column::ReverseVoltage,
        Column::MaxCurrent,
        Column::PowerRating,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Column::Designator => "Designator *",
            Column::Value => "Value *",
            Column::Tolerance => "Tolerance",
            Column::Description => "Description",
            Column::Manufacturer => "Manufacturer",
            Column::Mpn => "Manufacturer part number",
            Column::Footprint => "Footprint",
            Column::Quantity => "Quantity",
            Column::ForwardVoltage => "Diode: forward voltage",
            Column::ZenerVoltage => "Diode: Zener voltage",
            Column::ZenerVoltageMin => "Diode: minimum Zener voltage",
            Column::ZenerVoltageMax => "Diode: maximum Zener voltage",
            Column::ReverseVoltage => "Diode: reverse voltage",
            Column::MaxCurrent => "Diode: maximum current",
            Column::PowerRating => "Diode: power rating",
        }
    }

    /// Recognised header spellings (lower case, letters and digits only).
    fn names(self) -> &'static [&'static str] {
        match self {
            Column::Designator => &["designator", "designators", "reference", "references", "refdes", "ref", "refs", "component", "referencedesignator", "referencedesignators", "partreference", "parts", "part"],
            Column::Value => &["value", "componentvalue", "nominalvalue", "resistance", "capacitance", "inductance", "val", "nominal", "comment"],
            Column::Tolerance => &["tolerance", "tol", "tolerance%", "tolerancepercent", "accuracy", "tolerance(%)", "tol%"],
            Column::Description => &["description", "desc", "partdescription", "componentdescription"],
            Column::Manufacturer => &["manufacturer", "mfr", "mfg", "manufacturername", "vendor", "maker"],
            Column::Mpn => &["manufacturerpartnumber", "mpn", "mfrpartnumber", "mfrpn", "mfgpartnumber", "partnumber", "pn", "manufacturerpn", "mfrno", "partno"],
            Column::Footprint => &["footprint", "package", "case", "pcbfootprint", "casepackage"],
            Column::Quantity => &["quantity", "qty", "count", "amount"],
            Column::ForwardVoltage => &["forwardvoltage", "vf", "vforward"],
            Column::ZenerVoltage => &["zenervoltage", "vz", "vznom", "nominalzenervoltage", "breakdownvoltage", "vbr"],
            Column::ZenerVoltageMin => &["vzmin", "zenervoltagemin", "minimumzenervoltage", "minzenervoltage"],
            Column::ZenerVoltageMax => &["vzmax", "zenervoltagemax", "maximumzenervoltage", "maxzenervoltage"],
            Column::ReverseVoltage => &["reversevoltage", "vr", "vrrm", "vrwm"],
            Column::MaxCurrent => &["maxcurrent", "maximumcurrent", "if", "ifmax", "imax", "forwardcurrent", "current"],
            Column::PowerRating => &["power", "powerrating", "pd", "pmax", "ptot"],
        }
    }

    /// Diode parameter: (variable suffix, base unit).
    pub fn diode_param(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Column::ForwardVoltage => ("Vf", "V"),
            Column::ZenerVoltage => ("Vz", "V"),
            Column::ZenerVoltageMin => ("Vz_min", "V"),
            Column::ZenerVoltageMax => ("Vz_max", "V"),
            Column::ReverseVoltage => ("VR", "V"),
            Column::MaxCurrent => ("I_max", "A"),
            Column::PowerRating => ("P_max", "W"),
            _ => return None,
        })
    }
}

/// Electrical parameters of diodes and Zener diodes: (variable suffix, unit,
/// label). Variables are named `<part>_<suffix>`, e.g. `D_1_Vz`, `D_1_Vz_min`.
pub fn diode_params(kind: PartKind) -> &'static [(&'static str, &'static str, &'static str)] {
    match kind {
        PartKind::Zener => &[
            ("Vz", "V", "Nominal Zener voltage"),
            ("Vz_min", "V", "Minimum Zener voltage"),
            ("Vz_max", "V", "Maximum Zener voltage"),
            ("Vf", "V", "Forward voltage"),
            ("I_max", "A", "Maximum current"),
            ("P_max", "W", "Power rating"),
        ],
        PartKind::Diode => &[("Vf", "V", "Forward voltage"), ("VR", "V", "Reverse voltage"), ("I_max", "A", "Maximum current"), ("P_max", "W", "Power rating")],
        _ => &[],
    }
}

fn param_column(suffix: &str) -> Option<Column> {
    Column::ALL.into_iter().find(|c| c.diode_param().is_some_and(|(s, _)| s == suffix))
}

/// The reader's corrections of one BOM row in the import preview. `None`
/// keeps what was read from the file; `Some("")` clears it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Correction {
    pub designators: Option<String>,
    pub kind: Option<PartKind>,
    /// Number of the nominal value (`10`, `4,7`).
    pub value: Option<String>,
    /// Unit with prefix (`µF`, `kΩ`).
    pub unit: Option<String>,
    pub tolerance: Option<String>,
    pub description: Option<String>,
    /// Diode parameters by suffix (`Vz` → `6.2`).
    pub params: BTreeMap<String, String>,
}

impl Correction {
    /// Electrical data was changed by hand.
    pub fn touches_values(&self) -> bool {
        self.value.is_some() || self.unit.is_some() || self.tolerance.is_some() || !self.params.is_empty()
    }
}

fn header_key(h: &str) -> String {
    h.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '%' || *c == '(' || *c == ')').collect::<String>().replace(['(', ')'], "")
}

/// Which column of the sheet holds what, and where the data starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mapping {
    /// Row with the headers (0-based), or None when the file has no header row.
    pub header_row: Option<usize>,
    pub columns: BTreeMap<Column, usize>,
}

impl Mapping {
    pub fn col(&self, c: Column) -> Option<usize> {
        self.columns.get(&c).copied()
    }
    pub fn first_data_row(&self) -> usize {
        self.header_row.map_or(0, |h| h + 1)
    }
}

fn recognise(header: &str) -> Option<Column> {
    let k = header_key(header);
    if k.is_empty() {
        return None;
    }
    Column::ALL.into_iter().find(|c| c.names().contains(&k.as_str()))
}

/// Does a cell look like a reference designator (or a list of them)?
pub fn looks_like_designator(s: &str) -> bool {
    let first = s.split([',', ';', ' ']).find(|p| !p.trim().is_empty()).unwrap_or("").trim();
    let letters: String = first.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    !letters.is_empty() && letters.len() <= 4 && first[letters.len()..].chars().next().is_some_and(|c| c.is_ascii_digit())
}

/// Find the header row and the columns automatically.
pub fn auto_mapping(sheet: &table::Sheet) -> Mapping {
    // A header row is the first row (of the first 30) naming a designator and a value column.
    for (ri, row) in sheet.rows.iter().enumerate().take(30) {
        let mut cols: BTreeMap<Column, usize> = BTreeMap::new();
        for (ci, h) in row.iter().enumerate() {
            if let Some(c) = recognise(h) {
                cols.entry(c).or_insert(ci);
            }
        }
        if cols.contains_key(&Column::Designator) && cols.contains_key(&Column::Value) {
            // "Comment" only counts as value column when there is no better one.
            return Mapping { header_row: Some(ri), columns: cols };
        }
    }
    // No header: guess from the contents (designator column, value column, % column).
    let rows: Vec<&Vec<String>> = sheet.rows.iter().take(50).collect();
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let score = |ci: usize, f: &dyn Fn(&str) -> bool| rows.iter().filter(|r| r.get(ci).is_some_and(|c| f(c))).count();
    let mut columns = BTreeMap::new();
    let designator = (0..ncols).max_by_key(|&ci| score(ci, &|c| looks_like_designator(c)));
    if let Some(d) = designator.filter(|&d| score(d, &|c| looks_like_designator(c)) > 0) {
        columns.insert(Column::Designator, d);
        let value = (0..ncols).filter(|&ci| ci != d).max_by_key(|&ci| score(ci, &|c| c.chars().next().is_some_and(|ch| ch.is_ascii_digit()) && !c.contains('%')));
        if let Some(v) = value {
            columns.insert(Column::Value, v);
        }
        if let Some(t) = (0..ncols).filter(|&ci| ci != d && Some(ci) != value).find(|&ci| score(ci, &|c| c.contains('%') || c.contains('±')) > 0) {
            columns.insert(Column::Tolerance, t);
        }
    }
    Mapping { header_row: None, columns }
}

/// Split a designator cell into single designators: `R1, R2;R3 R4`, `R1-R4`.
pub fn expand_designators(cell: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in cell.split([',', ';', ' ', '\t', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        if let Some((a, b)) = part.split_once(['-', '–']) {
            let split = |s: &str| -> Option<(String, u64)> {
                let letters: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                let num = s[letters.len()..].parse::<u64>().ok()?;
                Some((letters, num))
            };
            let (Some((pa, na)), Some((pb, nb))) = (split(a), split(b).or_else(|| b.parse::<u64>().ok().map(|n| (String::new(), n)))) else {
                return Err(format!("\"{part}\" is not a designator range like R1-R4"));
            };
            let pb = if pb.is_empty() { pa.clone() } else { pb };
            if pa != pb || pa.is_empty() || nb < na || nb - na > 2000 {
                return Err(format!("\"{part}\" is not a designator range like R1-R4"));
            }
            out.extend((na..=nb).map(|n| format!("{pa}{n}")));
        } else {
            out.push(part.to_string());
        }
    }
    Ok(out)
}

/// `R1` → `R_1`, `C12` → `C_12`, `R1A` → `R_1A`, `D2.1` → `D_2_1`.
pub fn variable_name(designator: &str) -> String {
    let letters: String = designator.chars().take_while(|c| c.is_alphabetic()).collect();
    let rest: String = designator[letters.len()..].chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    if rest.is_empty() {
        letters
    } else {
        format!("{letters}_{rest}")
    }
}

/// Kind of a part from its designator, with its description as a second
/// opinion. The flag says the result is uncertain and should be reviewed.
pub fn classify(designator: &str, description: &str, value: &str) -> (PartKind, bool) {
    let letters: String = designator.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_uppercase();
    let text = format!("{} {}", description.to_lowercase(), value.to_lowercase());
    let hint = if text.contains("resistor") || text.contains(" res ") || text.starts_with("res ") || text.contains("ohm") || text.contains('Ω') {
        Some(PartKind::Resistor)
    } else if text.contains("capacitor") || text.starts_with("cap ") || text.contains(" cap ") || text.contains("mlcc") {
        Some(PartKind::Capacitor)
    } else if text.contains("inductor") || text.contains("choke") || text.starts_with("ind ") {
        Some(PartKind::Inductor)
    } else if text.contains("zener") {
        Some(PartKind::Zener)
    } else if text.contains("diode") || text.contains("schottky") || text.contains("rectifier") || text.contains("tvs") {
        Some(PartKind::Diode)
    } else {
        None
    };
    let by_prefix = match letters.as_str() {
        "R" => Some(PartKind::Resistor),
        "C" => Some(PartKind::Capacitor),
        "L" => Some(PartKind::Inductor),
        "D" | "CR" => Some(PartKind::Diode),
        "Z" | "ZD" | "DZ" => Some(PartKind::Zener),
        _ => None,
    };
    match (by_prefix, hint) {
        (Some(p), None) => (p, false),
        (Some(p), Some(h)) if p == h => (p, false),
        // A D-designator described as Zener is a Zener diode.
        (Some(PartKind::Diode), Some(PartKind::Zener)) => (PartKind::Zener, false),
        // Designator and description disagree: keep the designator, ask for review.
        (Some(p), Some(_)) => (p, true),
        // Unusual designator (RN, LED, FB...): the description decides, reviewed.
        (None, Some(h)) => (h, true),
        (None, None) => {
            let uncertain = matches!(letters.as_str(), "RN" | "RV" | "VR" | "RP" | "LED" | "FB" | "CN" | "CP");
            (PartKind::Other, uncertain)
        }
    }
}

/// One BOM row, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// 1-based row number in the file / sheet.
    pub line: usize,
    pub designators: Vec<String>,
    pub kind: PartKind,
    pub uncertain: bool,
    pub value_text: String,
    pub tolerance_text: String,
    pub value: Option<Quantity>,
    pub tolerance: Option<Tolerance>,
    pub params: Vec<(String, Quantity, String)>,
    pub meta: Component,
    pub warnings: Vec<String>,
    /// Values or tolerance were corrected by hand in the preview.
    pub corrected: bool,
}

impl Row {
    /// Rows that produce nothing (ignored parts or rows with errors only).
    pub fn usable(&self) -> bool {
        match self.kind {
            PartKind::Other => false,
            PartKind::Diode | PartKind::Zener => !self.designators.is_empty(),
            _ => self.value.is_some() && !self.designators.is_empty(),
        }
    }
}

fn cell(row: &[String], col: Option<usize>) -> String {
    col.and_then(|c| row.get(c)).cloned().unwrap_or_default()
}

/// Read every data row with the mapping. `corrections[line]` holds the
/// reader's corrections of a row (kind, designators, value, unit, tolerance,
/// description, diode parameters); they replace what was read automatically.
pub fn parse_rows(sheet: &table::Sheet, m: &Mapping, corrections: &HashMap<usize, Correction>) -> Result<Vec<Row>, String> {
    if m.col(Column::Designator).is_none() {
        return Err("No designator column: choose which column holds the reference designators (R1, C3...).".into());
    }
    if m.col(Column::Value).is_none() {
        return Err("No value column: choose which column holds the component values (10k, 100n...).".into());
    }
    let tol_header = m.header_row.and_then(|h| sheet.rows.get(h)).and_then(|r| m.col(Column::Tolerance).and_then(|c| r.get(c))).map(|h| h.contains('%')).unwrap_or(false);
    let mut out = Vec::new();
    for (i, r) in sheet.rows.iter().enumerate().skip(m.first_data_row()) {
        let line = i + 1;
        let none = Correction::default();
        let corr = corrections.get(&line).unwrap_or(&none);
        let des_cell = corr.designators.clone().unwrap_or_else(|| cell(r, m.col(Column::Designator)));
        if des_cell.trim().is_empty() && r.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let value_text = cell(r, m.col(Column::Value));
        let tolerance_text = cell(r, m.col(Column::Tolerance));
        let mut meta = Component {
            row: line,
            value: value_text.clone(),
            tolerance: tolerance_text.clone(),
            description: corr.description.clone().unwrap_or_else(|| cell(r, m.col(Column::Description))),
            manufacturer: cell(r, m.col(Column::Manufacturer)),
            mpn: cell(r, m.col(Column::Mpn)),
            footprint: cell(r, m.col(Column::Footprint)),
            quantity: cell(r, m.col(Column::Quantity)),
            ..Default::default()
        };
        let mut warnings = Vec::new();
        let designators = match expand_designators(&des_cell) {
            Ok(d) if d.is_empty() => {
                warnings.push(format!("Row {line}: no designator - row skipped."));
                Vec::new()
            }
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!("Row {line}: {e} - row skipped."));
                Vec::new()
            }
        };
        let first = designators.first().cloned().unwrap_or_default();
        let (mut auto, uncertain) = classify(&first, &meta.description, &value_text);
        // A Zener voltage in the BOM makes a diode a Zener diode.
        if auto == PartKind::Diode && m.col(Column::ZenerVoltage).is_some_and(|c| !cell(r, Some(c)).trim().is_empty()) {
            auto = PartKind::Zener;
        }
        let kind = corr.kind.unwrap_or(auto);
        meta.kind = Some(kind);
        let mut value = None;
        let mut tolerance = None;
        let mut params = Vec::new();
        let label = des_cell.trim().to_string();
        match kind {
            PartKind::Resistor | PartKind::Capacitor | PartKind::Inductor => {
                let read = values::parse_value(&value_text, kind);
                if corr.value.is_some() || corr.unit.is_some() {
                    let num = corr.value.clone().unwrap_or_else(|| read.as_ref().map(|q| crate::globals::fmt_num(q.value)).unwrap_or_default());
                    let unit = corr.unit.clone().unwrap_or_else(|| read.as_ref().map(|q| q.unit.clone()).unwrap_or_default());
                    let text = format!("{} {}", num.trim(), unit.trim());
                    if num.trim().is_empty() {
                        warnings.push(format!("Row {line} ({label}): value missing - enter the nominal value."));
                    } else {
                        match values::parse_value(&text, kind) {
                            Ok(q) => value = Some(q),
                            Err(e) => warnings.push(format!("Row {line} ({label}): corrected value \"{}\" not usable: {e}.", text.trim())),
                        }
                    }
                } else {
                    match read {
                        Ok(q) => value = Some(q),
                        Err(e) => warnings.push(format!("Row {line} ({label}): value \"{}\" not readable: {e}. Enter value and unit.", value_text.trim())),
                    }
                }
                let (tol, hint) = match &corr.tolerance {
                    Some(t) => (t.clone(), false),
                    None => (tolerance_text.clone(), tol_header),
                };
                if !tol.trim().is_empty() {
                    match values::parse_tolerance(&tol, kind, hint) {
                        Ok(t) => tolerance = Some(t),
                        Err(e) => warnings.push(format!("Row {line} ({label}): tolerance not used: {e}. Only the nominal value is imported.")),
                    }
                }
            }
            PartKind::Diode | PartKind::Zener => {
                for (suffix, base, name) in diode_params(kind) {
                    let from_file = param_column(suffix).and_then(|c| m.col(c)).map(|c| cell(r, Some(c))).unwrap_or_default();
                    let t = corr.params.get(*suffix).cloned().unwrap_or(from_file.clone());
                    if !from_file.trim().is_empty() {
                        meta.extra.push((name.to_string(), from_file.clone()));
                    }
                    if t.trim().is_empty() {
                        continue;
                    }
                    match values::parse_param(&t, base) {
                        Ok(q) => params.push((suffix.to_string(), q, t.clone())),
                        Err(e) => warnings.push(format!("Row {line} ({label}): {} not imported: {e}.", name.to_lowercase())),
                    }
                }
            }
            PartKind::Other => {}
        }
        if uncertain && corr.kind.is_none() {
            warnings.push(format!("Row {line} ({label}): classified as {} - please check.", kind.label().to_lowercase()));
        }
        let corrected = corr.touches_values();
        out.push(Row { line, designators, kind, uncertain, value_text, tolerance_text, value, tolerance, params, meta, warnings, corrected });
    }
    // The same designator in two rows: only the first counts.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for row in &mut out {
        let line = row.line;
        let mut dupes = Vec::new();
        row.designators.retain(|d| match seen.get(d) {
            Some(first) => {
                dupes.push(format!("Row {line}: designator {d} already appears in row {first}; this one is ignored."));
                false
            }
            None => {
                seen.insert(d.clone(), line);
                true
            }
        });
        row.warnings.extend(dupes);
    }
    Ok(out)
}

/// A part as it would be stored after the import.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub component: Component,
    /// Values were corrected by hand in the preview (kept as "changed by hand").
    pub corrected: bool,
    /// (variable name, value, tolerance, parameter suffix "" for nominal).
    pub vars: Vec<(String, Quantity, Option<Tolerance>, String)>,
}

/// One designator per part.
pub fn parts(rows: &[Row], bom: &str, source_file: &str, imported_at: &str) -> (Vec<Part>, Vec<String>) {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for r in rows.iter().filter(|r| r.usable()) {
        for d in &r.designators {
            let mut component = r.meta.clone();
            component.bom = bom.to_string();
            component.designator = d.clone();
            component.source_file = source_file.to_string();
            component.imported_at = imported_at.to_string();
            let name = variable_name(d);
            if let Err(e) = validate_name(&name) {
                warnings.push(format!("Row {} ({d}): variable name {name} is not valid: {e}", r.line));
                continue;
            }
            let mut vars = Vec::new();
            if let Some(q) = &r.value {
                vars.push((name.clone(), q.clone(), r.tolerance.clone(), String::new()));
            }
            for (suffix, q, _) in &r.params {
                vars.push((format!("{name}_{suffix}"), q.clone(), None, suffix.clone()));
            }
            out.push(Part { component, vars, corrected: r.corrected });
        }
    }
    (out, warnings)
}

/// How a part compares with what is already there.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Added,
    Modified(Vec<String>),
    Unchanged,
}

/// A part whose variable was changed by hand and would be changed by the BOM.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub designator: String,
    pub name: String,
    pub mine: String,
    pub bom: String,
}

/// What an import would do.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub bom: String,
    pub parts: Vec<(Part, Change)>,
    /// Designators of this BOM that the new file no longer has.
    pub removed: Vec<String>,
    pub conflicts: Vec<Conflict>,
    /// Parts that can't be imported (name clashes with manual variables...).
    pub blocked: Vec<String>,
}

impl Plan {
    pub fn count(&self, f: impl Fn(&Change) -> bool) -> usize {
        self.parts.iter().filter(|(_, c)| f(c)).count()
    }
}

fn quantity_text(q: &Quantity) -> (String, String) {
    (crate::globals::fmt_num(q.value), q.unit.clone())
}

/// Compare the parts with the current globals of the same BOM.
pub fn plan(existing: &Globals, bom: &str, new_parts: Vec<Part>) -> Plan {
    let mut plan = Plan { bom: bom.to_string(), ..Default::default() };
    let new_set: HashSet<&str> = new_parts.iter().map(|p| p.component.designator.as_str()).collect();
    for c in existing.components.iter().filter(|c| c.bom == bom) {
        if !new_set.contains(c.designator.as_str()) {
            plan.removed.push(c.designator.clone());
        }
    }
    let other_names: HashMap<String, String> = existing
        .vars
        .iter()
        .filter(|v| !matches!(&v.origin, Origin::Bom { bom: b, .. } if b == bom))
        .flat_map(|v| {
            let mut n = vec![(v.name.clone(), crate::globals::source_label(&v.origin))];
            n.extend(v.limit_defs().into_iter().map(|(l, _, _)| (l, crate::globals::source_label(&v.origin))));
            n
        })
        .collect();
    'parts: for p in new_parts {
        for (name, _, tol, _) in &p.vars {
            let mut names = vec![name.clone()];
            if tol.is_some() {
                names.push(format!("{name}_min"));
                names.push(format!("{name}_max"));
            }
            for n in names {
                if let Some(src) = other_names.get(&n) {
                    plan.blocked.push(format!("{}: variable {n} already exists ({src}); the part is not imported. Rename one of them first.", p.component.designator));
                    continue 'parts;
                }
            }
        }
        let des = p.component.designator.clone();
        let Some(old) = existing.component(bom, &des) else {
            plan.parts.push((p, Change::Added));
            continue;
        };
        let mut diffs = Vec::new();
        if old.value.trim() != p.component.value.trim() {
            diffs.push(format!("value {} → {}", old.value.trim(), p.component.value.trim()));
        }
        if old.tolerance.trim() != p.component.tolerance.trim() {
            diffs.push(format!("tolerance {} → {}", empty_dash(&old.tolerance), empty_dash(&p.component.tolerance)));
        }
        for (label, a, b) in [
            ("description", &old.description, &p.component.description),
            ("manufacturer", &old.manufacturer, &p.component.manufacturer),
            ("part number", &old.mpn, &p.component.mpn),
            ("footprint", &old.footprint, &p.component.footprint),
        ] {
            if a.trim() != b.trim() {
                diffs.push(format!("{label} changed"));
            }
        }
        // Manually edited variables of this part that the BOM would change.
        for (_, q, tol, param) in &p.vars {
            let current = existing.vars.iter().find(|v| matches!(&v.origin, Origin::Bom { bom: b, designator: d, parameter: pa } if *b == bom && *d == des && pa == param));
            if let Some(v) = current.filter(|v| v.edited) {
                let (num, unit) = quantity_text(q);
                let bom_text = format!("{num} {unit}{}", tol.as_ref().map(|t| format!(" {}", t.describe())).unwrap_or_default());
                let mine = format!("{}{}", v.display_value(), v.tolerance.as_ref().map(|t| format!(" {}", t.describe())).unwrap_or_default());
                if mine.trim() != bom_text.trim() {
                    plan.conflicts.push(Conflict { designator: des.clone(), name: v.name.clone(), mine, bom: bom_text });
                }
            }
        }
        let change = if diffs.is_empty() { Change::Unchanged } else { Change::Modified(diffs) };
        plan.parts.push((p, change));
    }
    plan
}

fn empty_dash(s: &str) -> &str {
    if s.trim().is_empty() {
        "none"
    } else {
        s.trim()
    }
}

/// The reader's decisions for an import.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choices {
    /// Designators of removed parts to delete (all others are kept).
    pub remove: HashSet<String>,
    /// Variable names whose manual value should be replaced by the BOM value.
    pub take_bom: HashSet<String>,
}

/// The globals after the import. Works on a copy: the caller replaces its
/// data only with a complete result, so a failure leaves everything as it was.
pub fn apply(existing: &Globals, plan: &Plan, choices: &Choices) -> Globals {
    let mut g = existing.clone();
    let bom = plan.bom.as_str();
    // Removed parts the reader chose to delete: component and its variables.
    g.components.retain(|c| !(c.bom == bom && choices.remove.contains(&c.designator)));
    g.vars.retain(|v| !matches!(&v.origin, Origin::Bom { bom: b, designator: d, .. } if b == bom && choices.remove.contains(d)));
    for (part, change) in &plan.parts {
        let des = &part.component.designator;
        // Component metadata always follows the newest BOM.
        match g.components.iter_mut().find(|c| c.bom == bom && c.designator == *des) {
            Some(c) => *c = part.component.clone(),
            None => g.components.push(part.component.clone()),
        }
        if *change == Change::Unchanged {
            continue;
        }
        for (name, q, tol, param) in &part.vars {
            let (num, unit) = quantity_text(q);
            let existing_var = g.vars.iter().position(|v| matches!(&v.origin, Origin::Bom { bom: b, designator: d, parameter: p } if b == bom && d == des && p == param));
            match existing_var {
                Some(i) => {
                    let v = &mut g.vars[i];
                    if v.edited && !choices.take_bom.contains(&v.name) {
                        continue; // keep the reader's own value
                    }
                    v.value = num;
                    v.unit = unit;
                    v.tolerance = tol.clone();
                    v.edited = part.corrected;
                    if v.description.is_empty() || v.description == description_of(&g.components, bom, des) {
                        v.description = part.component.description.clone();
                    }
                }
                None => {
                    let id = g.new_id();
                    g.vars.push(GlobalVar {
                        id,
                        name: name.clone(),
                        value: num,
                        unit,
                        description: if param.is_empty() { part.component.description.clone() } else { format!("{des} {param}") },
                        tolerance: tol.clone(),
                        origin: Origin::Bom { bom: bom.to_string(), designator: des.clone(), parameter: param.clone() },
                        edited: part.corrected,
                    });
                }
            }
        }
        // Parameters that the new BOM no longer gives are removed from this part.
        let params: HashSet<&str> = part.vars.iter().map(|(_, _, _, p)| p.as_str()).collect();
        g.vars.retain(|v| !matches!(&v.origin, Origin::Bom { bom: b, designator: d, parameter: p } if b == bom && d == des && !params.contains(p.as_str()) && !v.edited));
    }
    g
}

fn description_of(components: &[Component], bom: &str, des: &str) -> String {
    components.iter().find(|c| c.bom == bom && c.designator == des).map(|c| c.description.clone()).unwrap_or_default()
}

/// A tolerance for display in the preview ("none" when there is none).
pub fn tolerance_text(t: &Option<Tolerance>) -> String {
    t.as_ref().map(Tolerance::describe).unwrap_or_else(|| "none".into())
}

/// Limits for display in the preview: (min, max) in the value's unit.
pub fn limits_text(q: &Quantity, t: &Tolerance) -> String {
    let v = GlobalVar {
        id: 0,
        name: String::new(),
        value: crate::globals::fmt_num(q.value),
        unit: q.unit.clone(),
        description: String::new(),
        tolerance: Some(t.clone()),
        origin: Origin::Manual,
        edited: false,
    };
    match v.limit_values() {
        Some((lo, hi)) => format!("{} … {} {}", crate::globals::fmt_num(lo), crate::globals::fmt_num(hi), q.unit),
        None => match (&t.minus, &t.plus) {
            (Bound::Abs { value: a, unit }, Bound::Abs { value: b, .. }) => format!("-{} / +{} {unit}", crate::globals::fmt_num(*a), crate::globals::fmt_num(*b)),
            _ => t.describe(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &[&[&str]]) -> table::Sheet {
        table::Sheet { name: "t".into(), rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect() }
    }

    fn import(g: &Globals, s: &table::Sheet, bom: &str) -> (Plan, Vec<Row>) {
        let m = auto_mapping(s);
        let rows = parse_rows(s, &m, &HashMap::new()).unwrap();
        let (p, _) = parts(&rows, bom, "test.csv", "2026-12-09T10:00:00Z");
        (plan(g, bom, p), rows)
    }

    fn value_of(g: &Globals, name: &str) -> String {
        g.vars.iter().find(|v| v.name == name).map(|v| v.display_value()).unwrap_or_else(|| "missing".into())
    }

    #[test]
    fn headers_are_recognised() {
        let s = sheet(&[&["Project X"], &["Qty", "Reference Designator", "Comment", "Tolerance %", "MPN", "Footprint"], &["1", "R1", "10k", "1", "RC0603", "0603"]]);
        let m = auto_mapping(&s);
        assert_eq!(m.header_row, Some(1));
        assert_eq!(m.col(Column::Designator), Some(1));
        assert_eq!(m.col(Column::Value), Some(2));
        assert_eq!(m.col(Column::Tolerance), Some(3));
        assert_eq!(m.col(Column::Mpn), Some(4));
        assert_eq!(m.col(Column::Quantity), Some(0));
        let rows = parse_rows(&s, &m, &HashMap::new()).unwrap();
        // "Tolerance %" header: the bare 1 is 1 %.
        assert_eq!(tolerance_text(&rows[0].tolerance), "±1 %");
    }

    #[test]
    fn no_header_rows_are_guessed() {
        let s = sheet(&[&["R1", "100R", "1%"], &["C1", "100n", "10%"], &["L1", "10uH", "5%"]]);
        let m = auto_mapping(&s);
        assert_eq!((m.header_row, m.col(Column::Designator), m.col(Column::Value), m.col(Column::Tolerance)), (None, Some(0), Some(1), Some(2)));
    }

    #[test]
    fn designator_lists_and_ranges() {
        assert_eq!(expand_designators("R1, R2;R3 R4").unwrap(), vec!["R1", "R2", "R3", "R4"]);
        assert_eq!(expand_designators("R1-R4").unwrap(), vec!["R1", "R2", "R3", "R4"]);
        assert_eq!(expand_designators("C3-5").unwrap(), vec!["C3", "C4", "C5"]);
        assert!(expand_designators("R4-C1").is_err());
        assert_eq!(variable_name("R15"), "R_15");
        assert_eq!(variable_name("C3"), "C_3");
        assert_eq!(variable_name("R1A"), "R_1A");
        assert_eq!(variable_name("D2.1"), "D_2_1");
    }

    #[test]
    fn classification() {
        assert_eq!(classify("R1", "", "10k"), (PartKind::Resistor, false));
        assert_eq!(classify("U1", "MCU", "STM32"), (PartKind::Other, false));
        assert_eq!(classify("J1", "Connector", ""), (PartKind::Other, false));
        assert_eq!(classify("RN1", "Resistor network", "10k"), (PartKind::Resistor, true));
        assert_eq!(classify("LED1", "", "red").1, true);
        assert_eq!(classify("D1", "Zener diode", "BZX84C5V1"), (PartKind::Zener, false));
        assert_eq!(classify("ZD2", "", "BZX84C5V1"), (PartKind::Zener, false));
        assert_eq!(classify("C1", "Resistor", "10k"), (PartKind::Capacitor, true));
    }

    #[test]
    fn basic_import_generates_values_and_limits() {
        let s = sheet(&[&["R1", "100R", "1%"], &["C1", "100n", "10%"], &["L1", "10uH", "5%"], &["U1", "LM358", ""], &["R2", "100R", ""]]);
        let (p, _) = import(&Globals::default(), &s, "board");
        let g = apply(&Globals::default(), &p, &Choices::default());
        assert_eq!(value_of(&g, "R_1"), "100 Ω");
        assert_eq!(value_of(&g, "C_1"), "100 nF");
        assert_eq!(value_of(&g, "L_1"), "10 μH");
        let names: HashSet<String> = g.names();
        for n in ["R_1_min", "R_1_max", "C_1_min", "C_1_max", "L_1_min", "L_1_max", "R_2"] {
            assert!(names.contains(n), "{n}");
        }
        // No tolerance → no invented limits.
        assert!(!names.contains("R_2_min") && !names.contains("R_2_max"));
        // ICs are ignored.
        assert!(!g.components.iter().any(|c| c.designator == "U1"));
        let r1 = g.vars.iter().find(|v| v.name == "R_1").unwrap();
        assert_eq!(r1.limit_values(), Some((99.0, 101.0)));
        let c1 = g.vars.iter().find(|v| v.name == "C_1").unwrap();
        assert_eq!(c1.limit_values().map(|(a, b)| (crate::globals::fmt_num(a), crate::globals::fmt_num(b))), Some(("90".into(), "110".into())));
    }

    #[test]
    fn grouped_designators_become_separate_parts() {
        let s = sheet(&[&["Designator", "Value", "Tolerance"], &["R1, R2, R3", "10k", "1%"]]);
        let (p, _) = import(&Globals::default(), &s, "b");
        let g = apply(&Globals::default(), &p, &Choices::default());
        for i in 1..=3 {
            assert_eq!(value_of(&g, &format!("R_{i}")), "10 kΩ");
            assert!(g.names().contains(&format!("R_{i}_min")));
        }
        assert_eq!(g.components.len(), 3);
    }

    #[test]
    fn invalid_values_are_reported_not_zeroed() {
        let s = sheet(&[&["Designator", "Value", "Tolerance"], &["R1", "10x", "1%"], &["C1", "10", ""], &["R2", "4k7", "abc"], &["R3", "1k", ""]]);
        let (p, rows) = import(&Globals::default(), &s, "b");
        let w: Vec<String> = rows.iter().flat_map(|r| r.warnings.clone()).collect();
        assert!(w.iter().any(|m| m.contains("Row 2") && m.contains("10x")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("Row 3") && m.contains("neither a unit")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("Row 4") && m.contains("tolerance not used")), "{w:?}");
        let g = apply(&Globals::default(), &p, &Choices::default());
        assert_eq!(value_of(&g, "R_1"), "missing");
        assert_eq!(value_of(&g, "C_1"), "missing");
        assert_eq!(value_of(&g, "R_2"), "4.7 kΩ");
        assert!(!g.names().contains("R_2_min"));
        assert_eq!(value_of(&g, "R_3"), "1 kΩ");
    }

    #[test]
    fn diodes_keep_metadata_without_invented_values() {
        let s = sheet(&[&["Designator", "Value", "MPN", "Vf"], &["D1", "BZX84C5V1", "BZX84C5V1-7-F", ""], &["D2", "1N4148", "1N4148W", "0.7"]]);
        let (p, _) = import(&Globals::default(), &s, "b");
        let g = apply(&Globals::default(), &p, &Choices::default());
        let d1 = g.components.iter().find(|c| c.designator == "D1").unwrap();
        assert_eq!(d1.mpn, "BZX84C5V1-7-F");
        assert!(!g.vars.iter().any(|v| v.name.starts_with("D_1")), "no electrical values invented for D1");
        assert_eq!(value_of(&g, "D_2_Vf"), "0.7 V");
    }

    #[test]
    fn reimport_shows_changes_and_keeps_manual_data() {
        let v1 = sheet(&[&["Designator", "Value", "Tolerance"], &["R1", "10k", "1%"], &["R2", "4k7", "5%"], &["R4", "1k", ""]]);
        let (p, _) = import(&Globals::default(), &v1, "board");
        let mut g = apply(&Globals::default(), &p, &Choices::default());
        let id = g.new_id();
        g.vars.push(GlobalVar { id, name: "U_supply".into(), value: "24".into(), unit: "V".into(), description: String::new(), tolerance: None, origin: Origin::Manual, edited: false });
        // The reader changed R2 by hand.
        let r2 = g.vars.iter_mut().find(|v| v.name == "R_2").unwrap();
        r2.value = "5.1".into();
        r2.edited = true;

        let v2 = sheet(&[&["Designator", "Value", "Tolerance"], &["R1", "12k", "1%"], &["R2", "4k7", "1%"], &["R3", "100R", ""]]);
        let (plan2, _) = import(&g, &v2, "board");
        assert_eq!(plan2.count(|c| *c == Change::Added), 1);
        assert_eq!(plan2.count(|c| matches!(c, Change::Modified(_))), 2);
        assert_eq!(plan2.removed, vec!["R4".to_string()]);
        assert_eq!(plan2.conflicts.len(), 1);
        assert_eq!(plan2.conflicts[0].name, "R_2");

        // Keep R4 and the manual R2 value.
        let g2 = apply(&g, &plan2, &Choices::default());
        assert_eq!(value_of(&g2, "R_1"), "12 kΩ");
        assert_eq!(value_of(&g2, "R_2"), "5.1 kΩ");
        assert_eq!(value_of(&g2, "R_3"), "100 Ω");
        assert_eq!(value_of(&g2, "R_4"), "1 kΩ");
        assert_eq!(value_of(&g2, "U_supply"), "24 V");
        let (lo, hi) = g2.vars.iter().find(|v| v.name == "R_1").unwrap().limit_values().unwrap();
        assert_eq!((crate::globals::fmt_num(lo), crate::globals::fmt_num(hi)), ("11.88".into(), "12.12".into()));
        // Remove R4, take the BOM value for R2.
        let c = Choices { remove: ["R4".to_string()].into(), take_bom: ["R_2".to_string()].into() };
        let g3 = apply(&g, &plan2, &c);
        assert_eq!(value_of(&g3, "R_4"), "missing");
        assert_eq!(value_of(&g3, "R_2"), "4.7 kΩ");
        assert_eq!(value_of(&g3, "U_supply"), "24 V");
        // Unchanged import: nothing changes.
        let (plan3, _) = import(&g3, &v2, "board");
        assert_eq!(plan3.count(|c| *c == Change::Unchanged), 3);
    }

    #[test]
    fn manual_variables_block_clashing_parts() {
        let mut g = Globals::default();
        g.vars.push(GlobalVar { id: 1, name: "R_1".into(), value: "1".into(), unit: "Ω".into(), description: String::new(), tolerance: None, origin: Origin::Manual, edited: false });
        let s = sheet(&[&["R1", "100R", "1%"]]);
        let (p, _) = import(&g, &s, "b");
        assert_eq!(p.blocked.len(), 1);
        let g2 = apply(&g, &p, &Choices::default());
        assert_eq!(value_of(&g2, "R_1"), "1 Ω", "manual variable never overwritten");
    }

    #[test]
    fn large_bom() {
        let mut rows: Vec<Vec<String>> = vec![vec!["Designator".into(), "Value".into(), "Tolerance".into()]];
        for i in 1..=1200 {
            rows.push(vec![format!("R{i}"), "10k".into(), "1%".into()]);
        }
        let s = table::Sheet { name: "big".into(), rows };
        let t = std::time::Instant::now();
        let (p, _) = import(&Globals::default(), &s, "big");
        let g = apply(&Globals::default(), &p, &Choices::default());
        let prep = g.prepare();
        assert_eq!(prep.ordered.len(), 3600);
        assert!(t.elapsed().as_secs_f64() < 5.0, "{:?}", t.elapsed());
    }
}
