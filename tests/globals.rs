//! Acceptance tests for global variables and the BOM import with the real
//! CalcpadCE engine (skipped when no engine is available).

use calcpad_gui::bom::{self, table, Choices};
use calcpad_gui::calc::{engine_source, extract_global_values, Inputs};
use calcpad_gui::engine::{self, Format};
use calcpad_gui::globals::{join_document, split_document, GlobalVar, Globals, Origin};
use std::collections::HashMap;

fn engine() -> Option<engine::Engine> {
    engine::discover(None).ok()
}

/// Calculate `ws` with the globals; returns (report text, engine values of the globals).
fn calc(e: &engine::Engine, ws: &str, g: &Globals) -> (String, HashMap<String, String>) {
    let inputs = Inputs::new(Default::default(), g);
    let out = engine::run_with(e, &engine_source(ws, 6), Format::Html, true, None, &inputs.globals).expect("engine run");
    let (html, values) = extract_global_values(&out.read_string().unwrap());
    let text = regex::Regex::new(r"<[^>]+>").unwrap().replace_all(&html, "").replace("&nbsp;", " ").replace('\u{2009}', " ").replace('\u{200a}', "").replace('\u{2002}', " ");
    let problems = inputs.problems.join("\n");
    (format!("{problems}\n{text}"), values)
}

fn manual(id: u64, name: &str, value: &str, unit: &str) -> GlobalVar {
    GlobalVar { id, name: name.into(), value: value.into(), unit: unit.into(), description: String::new(), tolerance: None, origin: Origin::Manual, edited: false }
}

fn import_csv(existing: &Globals, csv: &str, bomname: &str) -> Globals {
    let t = table::read_csv(csv.as_bytes()).unwrap();
    let m = bom::auto_mapping(&t.sheets[0]);
    let rows = bom::parse_rows(&t.sheets[0], &m, &HashMap::new()).unwrap();
    let (parts, _) = bom::parts(&rows, bomname, "bom.csv", "2026-12-09 10:00 UTC");
    let plan = bom::plan(existing, bomname, parts);
    bom::apply(existing, &plan, &Choices::default())
}

fn has_error(report: &str) -> bool {
    report.contains("Error") || report.contains("Undefined")
}

#[test]
fn t01_manual_global_used_without_definition_in_the_worksheet() {
    let Some(e) = engine() else { return };
    let g = Globals { vars: vec![manual(1, "U_supply", "24", "V"), manual(2, "R_x", "100", "Ω")], ..Default::default() };
    let (r, v) = calc(&e, "I = U_supply/R_x\n", &g);
    assert!(!has_error(&r), "{r}");
    assert!(r.contains("0.24 A") || r.contains("0.24A"), "{r}");
    assert_eq!(v.get("U_supply").map(String::as_str), Some("24V"));
}

#[test]
fn t02_t04_basic_bom_import_values_and_limits() {
    let Some(e) = engine() else { return };
    let g = import_csv(&Globals::default(), "R1,100R,1%\nC1,100n,10%\nL1,10uH,5%\n", "b");
    let (r, v) = calc(&e, "x = 1\n", &g);
    assert!(!has_error(&r), "{r}");
    for (name, want) in [
        ("R_1", "100Ω"),
        ("R_1_min", "99Ω"),
        ("R_1_max", "101Ω"),
        ("C_1", "100nF"),
        ("C_1_min", "90nF"),
        ("C_1_max", "110nF"),
        ("L_1", "10μH"),
        ("L_1_min", "9.5μH"),
        ("L_1_max", "10.5μH"),
    ] {
        assert_eq!(v.get(name).map(String::as_str), Some(want), "{name}: {v:?}");
    }
    let g5 = import_csv(&Globals::default(), "R1,100R,5%\n", "b");
    let (_, v) = calc(&e, "x = 1\n", &g5);
    assert_eq!((v["R_1"].as_str(), v["R_1_min"].as_str(), v["R_1_max"].as_str()), ("100Ω", "95Ω", "105Ω"));
    // Asymmetric and absolute tolerances.
    let ga = import_csv(&Globals::default(), "Designator;Value;Tolerance\nR1;100R;+5%/-2%\nR2;100R;± 2 Ω\nR3;4k7;5%\n", "b");
    let (_, v) = calc(&e, "x = 1\n", &ga);
    assert_eq!((v["R_1_min"].as_str(), v["R_1_max"].as_str()), ("98Ω", "105Ω"));
    assert_eq!((v["R_2_min"].as_str(), v["R_2_max"].as_str()), ("98Ω", "102Ω"));
    assert_eq!((v["R_3_min"].as_str(), v["R_3_max"].as_str()), ("4.465kΩ", "4.935kΩ"));
}

#[test]
fn t03_imported_values_work_everywhere_in_the_worksheet() {
    let Some(e) = engine() else { return };
    let mut g = import_csv(&Globals::default(), "R1,100R,1%\n", "b");
    g.vars.push(manual(99, "U_supply", "24", "V"));
    let ws = "I_R1 = U_supply/R_1\nP_R1 = U_supply^2/R_1\nI_R1_max = U_supply/R_1_min\nf(x) = x/R_1\ni = f(U_supply)\n#if R_1 > 50 Ω\nbig = 1\n#else\nbig = 0\n#end if\ns = 0 A\n#for k = 1 : 2\ns = s + U_supply/(k*R_1)\n#loop\n$Plot{U_supply/(x*R_1) @ x = 1 : 5}\n";
    let (r, _) = calc(&e, ws, &g);
    assert!(!has_error(&r), "{r}");
    assert!(r.contains("P_R1") || r.contains("PR1"));
    assert!(r.contains("5.76 W") || r.contains("5.76W"), "{r}");
    assert!(r.contains("0.242424"), "I_max = 24 V / 99 Ω: {r}");
    assert!(r.contains("big = 1"), "{r}");
    assert!(r.contains("0.36 A") || r.contains("0.36A"), "loop: {r}");
}

#[test]
fn t05_missing_tolerance_invents_nothing() {
    let Some(e) = engine() else { return };
    let g = import_csv(&Globals::default(), "R1,100R\n", "b");
    let (r, v) = calc(&e, "y = R_1_min\n", &g);
    assert_eq!(v.get("R_1").map(String::as_str), Some("100Ω"));
    assert!(!v.contains_key("R_1_min") && !v.contains_key("R_1_max"));
    assert!(has_error(&r), "R_1_min must not exist: {r}");
}

#[test]
fn t06_grouped_designators_are_independent() {
    let Some(e) = engine() else { return };
    let mut g = import_csv(&Globals::default(), "Designator,Value,Tolerance\n\"R1,R2,R3\",10k,1%\n", "b");
    // Change one of them by hand: the others stay.
    g.vars.iter_mut().find(|v| v.name == "R_2").unwrap().value = "22".into();
    let (r, v) = calc(&e, "t = R_1 + R_2 + R_3\n", &g);
    assert!(!has_error(&r), "{r}");
    assert_eq!((v["R_1"].as_str(), v["R_2"].as_str(), v["R_3"].as_str()), ("10kΩ", "22kΩ", "10kΩ"));
    assert_eq!(v["R_3_max"], "10.1kΩ");
    assert!(r.contains("42 kΩ") || r.contains("42kΩ"), "{r}");
}

#[test]
fn t07_changing_a_value_updates_limits_and_results() {
    let Some(e) = engine() else { return };
    let mut g = import_csv(&Globals::default(), "R1,100R,1%\n", "b");
    g.vars.push(manual(99, "U", "24", "V"));
    let (r1, _) = calc(&e, "I_max = U/R_1_min\n", &g);
    assert!(r1.contains("0.242424"), "{r1}");
    g.vars.iter_mut().find(|v| v.name == "R_1").unwrap().value = "200".into();
    let (r2, v) = calc(&e, "I_max = U/R_1_min\n", &g);
    assert_eq!((v["R_1_min"].as_str(), v["R_1_max"].as_str()), ("198Ω", "202Ω"));
    assert!(r2.contains("0.121212"), "24 V / 198 Ω: {r2}");
}

#[test]
fn t08_reimport_updates_adds_and_keeps() {
    let Some(e) = engine() else { return };
    let mut g = import_csv(&Globals::default(), "Designator;Value;Tolerance\nR1;10k;1%\nR2;4k7;5%\nR9;1k;\n", "board");
    g.vars.push(manual(99, "U_supply", "24", "V"));
    let t = table::read_csv(b"Designator;Value;Tolerance\nR1;12k;1%\nR2;4k7;5%\nR3;100R;\n").unwrap();
    let rows = bom::parse_rows(&t.sheets[0], &bom::auto_mapping(&t.sheets[0]), &HashMap::new()).unwrap();
    let (parts, _) = bom::parts(&rows, "board", "bom2.csv", "now");
    let plan = bom::plan(&g, "board", parts);
    assert_eq!(plan.count(|c| *c == bom::Change::Added), 1);
    assert_eq!(plan.count(|c| matches!(c, bom::Change::Modified(_))), 1);
    assert_eq!(plan.count(|c| *c == bom::Change::Unchanged), 1);
    assert_eq!(plan.removed, vec!["R9".to_string()]);
    let g2 = bom::apply(&g, &plan, &Choices::default());
    let (r, v) = calc(&e, "x = U_supply/R_1\n", &g2);
    assert!(!has_error(&r), "{r}");
    assert_eq!((v["R_1"].as_str(), v["R_1_max"].as_str(), v["R_2"].as_str(), v["R_3"].as_str(), v["R_9"].as_str(), v["U_supply"].as_str()), ("12kΩ", "12.12kΩ", "4.7kΩ", "100Ω", "1kΩ", "24V"));
}

#[test]
fn t09_save_and_reopen_without_the_bom_file() {
    let Some(e) = engine() else { return };
    let dir = tempfile::tempdir().unwrap();
    let bomfile = dir.path().join("board.csv");
    std::fs::write(&bomfile, "Designator,Value,Tolerance,MPN\nR1,10k,1%,RC0603FR-0710KL\nD1,BZX84C5V1,,BZX84C5V1-7-F\n").unwrap();
    let t = table::read_file(&bomfile).unwrap();
    let rows = bom::parse_rows(&t.sheets[0], &bom::auto_mapping(&t.sheets[0]), &HashMap::new()).unwrap();
    let (parts, _) = bom::parts(&rows, "board", &bomfile.display().to_string(), "2026-12-09 10:00 UTC");
    let mut g = bom::apply(&Globals::default(), &bom::plan(&Globals::default(), "board", parts), &Choices::default());
    g.vars.push(manual(99, "U_supply", "24", "V"));
    let ws = "I = U_supply/R_1_min\n";
    let file = dir.path().join("calc.cpd");
    std::fs::write(&file, join_document(ws, &g)).unwrap();
    std::fs::remove_file(&bomfile).unwrap();

    let (text, back, problem) = split_document(&calcpad_gui::fileformat::read(&file).unwrap().0);
    assert!(problem.is_none());
    assert_eq!(text, ws);
    assert_eq!(back, g);
    let d1 = back.components.iter().find(|c| c.designator == "D1").unwrap();
    assert_eq!(d1.mpn, "BZX84C5V1-7-F");
    let r1 = back.components.iter().find(|c| c.designator == "R1").unwrap();
    assert_eq!((r1.value.as_str(), r1.tolerance.as_str(), r1.source_file.ends_with("board.csv")), ("10k", "1%", true));
    let (r, _) = calc(&e, &text, &back);
    assert!(!has_error(&r), "{r}");
    assert!(r.contains("0.002424242"), "24 V / 9.9 kΩ = 2.424 mA: {r}");
    // The saved file still calculates in a program that knows nothing about globals
    // (the variables line is only a comment); the names are then just undefined.
    let (plain, _) = calc(&e, &std::fs::read_to_string(&file).unwrap(), &Globals::default());
    assert!(plain.contains("Undefined"), "{plain}");
}

#[test]
fn t10_conflict_with_a_worksheet_definition() {
    let Some(e) = engine() else { return };
    let g = Globals { vars: vec![manual(1, "R_1", "100", "Ω")], ..Default::default() };
    let (r, v) = calc(&e, "R_1 = 5 Ω\nx = R_1\n", &g);
    assert!(r.contains("Conflict") && r.contains("R_1 = 100 Ω") && r.contains("Rename or remove"), "{r}");
    assert_eq!(v["R_1"], "100Ω");
    assert!(r.contains("x = R1 = 100 Ω") || r.contains("100 Ω"), "the global is not overwritten: {r}");
}

#[test]
fn t12_existing_documents_are_unchanged() {
    let Some(e) = engine() else { return };
    let ws = calcpad_gui::data::DEFAULT_SAMPLE;
    let a = engine::run(&e, &engine_source(ws, 3), Format::Html, true).unwrap().read_string().unwrap();
    let b = engine::run_with(&e, &engine_source(ws, 3), Format::Html, true, None, &[]).unwrap().read_string().unwrap();
    assert_eq!(a, b);
    assert!(!a.contains("calcpad-globals"));
    assert_eq!(join_document(ws, &Globals::default()), ws, "files without globals are written unchanged");
}

#[test]
fn t13_large_bom() {
    let Some(e) = engine() else { return };
    let mut csv = String::from("Designator;Value;Tolerance\n");
    for i in 1..=1200 {
        csv.push_str(&format!("R{i};{}k;1%\n", 1 + i % 9));
    }
    let start = std::time::Instant::now();
    let g = import_csv(&Globals::default(), &csv, "big");
    let import_time = start.elapsed();
    assert_eq!(g.vars.len(), 1200);
    let start = std::time::Instant::now();
    let (r, v) = calc(&e, "x = R_1 + R_1200_max\n", &g);
    let calc_time = start.elapsed();
    assert!(!has_error(&r), "{r}");
    assert_eq!(v.len(), 3600);
    assert!(import_time.as_secs_f64() < 2.0, "{import_time:?}");
    assert!(calc_time.as_secs_f64() < 20.0, "{calc_time:?}");
    eprintln!("1200 parts: import {import_time:?}, calculation {calc_time:?}");
}

#[test]
fn t15_diode_with_part_number_only() {
    let Some(e) = engine() else { return };
    let g = import_csv(&Globals::default(), "Designator,Value,MPN,Description\nD1,BZX84C5V1,BZX84C5V1-7-F,Zener diode\nD2,1N4148,1N4148W,Diode\n", "b");
    assert_eq!(g.components.len(), 2);
    assert!(g.vars.is_empty(), "no electrical values invented: {:?}", g.vars);
    let (r, _) = calc(&e, "x = 1\n", &g);
    assert!(!has_error(&r), "{r}");
}

#[test]
fn xlsx_bom_with_sheet_choice() {
    let Some(e) = engine() else { return };
    let bytes = table::write_xlsx(&[
        ("Cover", vec![vec!["Board".into(), "Rev B".into()]]),
        ("Parts", vec![vec!["RefDes".into(), "Nominal Value".into(), "Tol".into()], vec!["C1, C2".into(), "4u7".into(), "10%".into()], vec!["U1".into(), "MCU".into(), "".into()]]),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("bom.xlsx");
    std::fs::write(&p, bytes).unwrap();
    let t = table::read_file(&p).unwrap();
    assert_eq!(t.sheets.len(), 2);
    let sheet = &t.sheets[1];
    let rows = bom::parse_rows(sheet, &bom::auto_mapping(sheet), &HashMap::new()).unwrap();
    let (parts, _) = bom::parts(&rows, "x", "bom.xlsx", "now");
    let g = bom::apply(&Globals::default(), &bom::plan(&Globals::default(), "x", parts), &Choices::default());
    let (_, v) = calc(&e, "x = 1\n", &g);
    assert_eq!((v["C_1"].as_str(), v["C_2_min"].as_str()), ("4.7μF", "4.23μF"));
}

#[test]
fn circular_globals_give_a_clear_message() {
    let Some(e) = engine() else { return };
    let g = Globals { vars: vec![manual(1, "A_1", "B_1 + 1", ""), manual(2, "B_1", "A_1 + 1", ""), manual(3, "c", "2", "")], ..Default::default() };
    let (r, v) = calc(&e, "y = c\n", &g);
    assert!(r.contains("Circular dependency") && r.contains("A_1"), "{r}");
    assert_eq!(v.get("c").map(String::as_str), Some("2"));
    assert!(!v.contains_key("A_1"));
}

// ---------------------------------------------------------------- corrections in the import preview

fn import_with(existing: &Globals, csv: &str, bomname: &str, corr: &HashMap<usize, bom::Correction>) -> (Globals, Vec<bom::Row>) {
    let t = table::read_csv(csv.as_bytes()).unwrap();
    let m = bom::auto_mapping(&t.sheets[0]);
    let rows = bom::parse_rows(&t.sheets[0], &m, corr).unwrap();
    let (parts, _) = bom::parts(&rows, bomname, "bom.csv", "now");
    let plan = bom::plan(existing, bomname, parts);
    (bom::apply(existing, &plan, &Choices::default()), rows)
}

#[test]
fn a_corrected_capacitor_value() {
    let Some(e) = engine() else { return };
    let csv = "Designator;Value;Tolerance\nC1;10u6V3;\nC2;27p 50V;\n";
    let (_, rows) = import_with(&Globals::default(), csv, "b", &HashMap::new());
    assert!(rows[0].value.is_none() && rows[0].warnings.iter().any(|w| w.contains("not readable")), "{:?}", rows[0].warnings);
    assert_eq!(rows[1].value.as_ref().unwrap().describe(), "27 pF", "voltage text does not block the capacitance");
    let mut corr = HashMap::new();
    corr.insert(2, bom::Correction { value: Some("10".into()), unit: Some("µF".into()), tolerance: Some("10 %".into()), ..Default::default() });
    let (g, rows) = import_with(&Globals::default(), csv, "b", &corr);
    assert!(rows[0].warnings.is_empty(), "{:?}", rows[0].warnings);
    let c1 = g.vars.iter().find(|v| v.name == "C_1").unwrap();
    assert!(c1.edited, "corrections count as changed by hand");
    assert_eq!(g.components.iter().find(|c| c.designator == "C1").unwrap().value, "10u6V3", "original BOM text kept");
    let (_, v) = calc(&e, "x = 1\n", &g);
    assert_eq!((v["C_1"].as_str(), v["C_1_min"].as_str(), v["C_1_max"].as_str(), v["C_2"].as_str()), ("10μF", "9μF", "11μF", "27pF"));
}

#[test]
fn b_tolerance_entered_in_the_preview() {
    let Some(e) = engine() else { return };
    let mut corr = HashMap::new();
    corr.insert(1, bom::Correction { tolerance: Some("5 %".into()), ..Default::default() });
    let (g, _) = import_with(&Globals::default(), "R1,150R\n", "b", &corr);
    let (_, v) = calc(&e, "x = 1\n", &g);
    assert_eq!((v["R_1"].as_str(), v["R_1_min"].as_str(), v["R_1_max"].as_str()), ("150Ω", "142.5Ω", "157.5Ω"));
    // Asymmetric, same parser as the edit dialog.
    corr.insert(1, bom::Correction { tolerance: Some("+5 % / -2 %".into()), ..Default::default() });
    let (g, _) = import_with(&Globals::default(), "R1,150R\n", "b", &corr);
    let (_, v) = calc(&e, "x = 1\n", &g);
    assert_eq!((v["R_1_min"].as_str(), v["R_1_max"].as_str()), ("147Ω", "157.5Ω"));
}

#[test]
fn c_zener_type_and_voltage() {
    let Some(e) = engine() else { return };
    let csv = "Designator,Value,MPN\nD1,KDZVTF6.2B,KDZVTF6.2B\n";
    let mut corr = HashMap::new();
    corr.insert(2, bom::Correction { kind: Some(calcpad_gui::globals::PartKind::Zener), ..Default::default() });
    let (g, _) = import_with(&Globals::default(), csv, "b", &corr);
    assert_eq!(g.components[0].kind, Some(calcpad_gui::globals::PartKind::Zener));
    assert!(g.vars.is_empty(), "no Zener voltage invented from the part number");
    corr.get_mut(&2).unwrap().params.insert("Vz".into(), "6.2".into());
    let (g, _) = import_with(&Globals::default(), csv, "b", &corr);
    let (r, v) = calc(&e, "I_z = (12 V - D_1_Vz)/1 kΩ\n", &g);
    assert_eq!(v["D_1_Vz"], "6.2V");
    assert!(r.contains("0.0058"), "{r}");
}

#[test]
fn e_f_reimport_and_save_keep_corrections() {
    let Some(e) = engine() else { return };
    let v1 = "Designator,Value,Tolerance,MPN\nR1,150R,,RC\nD1,KDZVTF6.2B,,KDZVTF6.2B\n";
    let mut corr = HashMap::new();
    corr.insert(2, bom::Correction { tolerance: Some("5%".into()), ..Default::default() });
    corr.insert(3, bom::Correction { kind: Some(calcpad_gui::globals::PartKind::Zener), params: [("Vz".to_string(), "6.2".to_string())].into(), ..Default::default() });
    let (g, _) = import_with(&Globals::default(), v1, "b", &corr);
    // Save and reopen.
    let (text, g, _) = calcpad_gui::globals::split_document(&calcpad_gui::globals::join_document("y = R_1_max\n", &g));
    assert_eq!(g.components.iter().find(|c| c.designator == "D1").unwrap().kind, Some(calcpad_gui::globals::PartKind::Zener));
    assert_eq!(g.vars.iter().find(|v| v.name == "R_1").unwrap().tolerance.as_ref().unwrap().text, "5%");
    // Re-import a changed BOM: new part, kind of D1 kept from before (the window passes it on), manual Vz kept.
    let v2 = "Designator,Value,Tolerance,MPN\nR1,150R,,RC\nR2,1k,1%,RC\nD1,KDZVTF6.2B,,KDZVTF6.2B\n";
    let mut corr2 = HashMap::new();
    corr2.insert(4, bom::Correction { kind: Some(calcpad_gui::globals::PartKind::Zener), ..Default::default() });
    let (g2, _) = import_with(&g, v2, "b", &corr2);
    let mut names: Vec<String> = g2.names().into_iter().collect();
    names.sort();
    assert_eq!(names, vec!["D_1_Vz", "R_1", "R_1_max", "R_1_min", "R_2", "R_2_max", "R_2_min"]);
    let (r, v) = calc(&e, &text, &g2);
    assert!(!r.contains("Error"), "{r}");
    assert_eq!((v["R_1_max"].as_str(), v["R_2_min"].as_str(), v["D_1_Vz"].as_str()), ("157.5Ω", "0.99kΩ", "6.2V"));
}
