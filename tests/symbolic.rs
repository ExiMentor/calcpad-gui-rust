//! Symbolic algebra and the formula library with the real engines
//! (CalcpadCE for numbers, the SymPy service for algebra). Each test is
//! skipped when its engine is not available.

use calcpad_gui::calc::{engine_source, engine_source_with, extract_global_values, Inputs};
use calcpad_gui::engine::{self, Format};
use calcpad_gui::{formulas, symbolic};

fn engine() -> Option<engine::Engine> {
    engine::discover(None).ok()
}

fn sympy_available() -> bool {
    let r = symbolic::run(&["#expand (a+b)^2".to_string()]);
    let ok = r.first().is_some_and(|r| r.ok);
    if !ok {
        eprintln!("SymPy not available - skipping: {:?}", r.first().and_then(|r| r.error.clone()));
    }
    ok
}

fn report(e: &engine::Engine, ws: &str, g: &calcpad_gui::globals::Globals) -> String {
    let inputs = Inputs::new(Default::default(), g);
    let src = engine_source_with(ws, 3, &inputs.options);
    let out = engine::run_with(e, &src, Format::Html, true, None, &inputs.globals).unwrap();
    let (html, _) = extract_global_values(&out.read_string().unwrap());
    html
}

fn text(html: &str) -> String {
    regex::Regex::new(r"<[^>]+>").unwrap().replace_all(html, "").replace("&ensp;", " ").replace("&hairsp;", "")
}

#[test]
fn algebra_cases() {
    if !sympy_available() {
        return;
    }
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("#solve U = R * I for R", &["R = U/I"], &["I ≠ 0"]),
        ("#solve E = 1/2 * C * U^2 for C", &["C = 2*E/U^2"], &["U ≠ 0"]),
        ("#solve U_out = U_in * R_2 / (R_1 + R_2) for R_2", &["R_2 = R_1*U_out/(U_in - U_out)"], &["U_in - U_out ≠ 0"]),
        ("#solve E = 1/2 * C * U^2 for U", &["U = -sqrt(2*E/C)", "U = sqrt(2*E/C)"], &["C ≠ 0"]),
        ("#solve U = R_1 * I for I", &["I = U/R_1"], &["R_1 ≠ 0"]),
        ("#expand (R_1 + R_2)^2", &["R_1^2 + 2*R_1*R_2 + R_2^2"], &[]),
        ("#factor R_1^2 - R_2^2", &["(R_1 - R_2)*(R_1 + R_2)"], &[]),
        ("#simplify (R_1 * R_2) / (R_1 + R_2)", &["R_1*R_2/(R_1 + R_2)"], &["R_1 + R_2 ≠ 0"]),
        ("#solve x^2 - 5*x + 6 = 0 for x", &["x = 2", "x = 3"], &[]),
    ];
    let lines: Vec<String> = cases.iter().map(|c| c.0.to_string()).collect();
    for (r, (line, items, conds)) in symbolic::run(&lines).iter().zip(cases) {
        assert!(r.ok, "{line}: {:?}", r.error);
        let got: Vec<&str> = r.items.iter().map(|i| i.calcpad.as_str()).collect();
        assert_eq!(&got, items, "{line}");
        assert_eq!(&r.conditions, conds, "{line}");
    }
    // Multiple solutions are announced; real-valuedness is stated, not assumed.
    let u = &symbolic::run(&["#solve E = 1/2 * C * U^2 for U".to_string()])[0];
    assert!(u.notes.iter().any(|n| n.contains("2 solutions")) && u.notes.iter().any(|n| n.contains("Real-valued only if")));
    assert!(u.display.contains('±'));
    // No solution, identity, no closed form, errors.
    let special = ["#solve x + 1 = x for x", "#solve x = x for x", "#solve x = cos(x) for x", "#solve U = R*I for Q", "#solve U = R*I", "#simplify foo(x)", "#expand (a+", "#solve 1/x = 0 for x"];
    let r = symbolic::run(&special.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(r[0].notes[0].contains("no solution"));
    assert!(r[1].notes[0].contains("identity"));
    assert!(r[2].error.as_deref().unwrap().contains("no closed-form"));
    assert!(r[3].error.as_deref().unwrap().contains("does not occur"));
    assert!(r[4].error.as_deref().unwrap().contains("for <variable>"));
    assert!(r[5].error.as_deref().unwrap().contains("not supported"));
    assert!(!r[6].ok);
    assert!(r[7].notes[0].contains("no solution"));
}

#[test]
fn symbolic_lines_in_a_worksheet() {
    let Some(e) = engine() else { return };
    if !sympy_available() {
        return;
    }
    // TEST 1: numerical behaviour unchanged.
    let plain = report(&e, "U = R * I\n", &Default::default());
    assert!(text(&plain).contains("Undefined"), "{plain}");
    // TEST 3: values exist, the symbolic result ignores them and changes nothing.
    let ws = "R = 100 Ω\nI = 0.2 A\nU = R * I\n#solve U = R * I for R\nR_chk = R\n";
    let html = report(&e, ws, &Default::default());
    let t = text(&html);
    assert!(t.contains("= 20"), "{t}");
    assert!(html.contains(r#"<var>R</var> = <span class="dvc"><var>U</var><span class="dvl"></span><var>I</var></span>"#), "formatted as a fraction: {html}");
    assert!(t.contains("for I ≠ 0"), "{t}");
    assert!(t.contains("chk = R = 100"), "R not changed: {t}");
    assert!(!t.contains("Error"), "{t}");
    // TEST 8: global R_1 = 100 Ω is not substituted.
    let mut g = calcpad_gui::globals::Globals::default();
    g.vars.push(calcpad_gui::globals::GlobalVar { id: 1, name: "R_1".into(), value: "100".into(), unit: "Ω".into(), description: String::new(), tolerance: None, origin: calcpad_gui::globals::Origin::Manual, edited: false });
    let html = report(&e, "#solve U = R_1 * I for I\n", &g);
    assert!(html.contains("<var>U</var><span class=\"dvl\"></span><var>R</var><sub>1</sub>"), "{html}");
    // Errors appear on their line and don't stop the worksheet.
    let html = report(&e, "#solve U = R*I for Q\nx = 1\n", &Default::default());
    assert!(html.contains("class=\"err\">#solve: Q does not occur"), "{html}");
    assert!(text(&html).contains("x = 1"));
    // Inserting a result gives an ordinary numerical line (undefined names → error).
    let inserted = report(&e, "#solve U = R * I for R\nR = U/I\n", &Default::default());
    assert!(text(&inserted).contains("Undefined"), "{inserted}");
    // Exports carry the formatted result (TEST 12).
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("s.html");
    calcpad_gui::export::export(&e, ws, 3, false, Format::Html, &out, None, &Default::default(), &Default::default()).unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().contains(r#"<span class="dvc"><var>U</var>"#));
    // Saved worksheets keep the directive as plain text (TEST 11).
    assert_eq!(calcpad_gui::globals::join_document(ws, &Default::default()), ws);
    let _ = engine_source;
}

#[test]
fn formula_library_is_dimensionally_consistent() {
    let Some(e) = engine() else { return };
    let mut lib = formulas::Library::default();
    formulas::parse(include_str!("../data/formulas/electrical.json"), "built-in", &mut lib);
    assert!(lib.problems.is_empty(), "{:?}", lib.problems);
    let all: Vec<&formulas::Formula> = lib.formulas.iter().collect();
    let bad = formulas::unit_check(&e, &all).unwrap();
    assert!(bad.is_empty(), "inconsistent formulas: {bad:?}");
    // The check finds a wrong unit.
    let mut wrong = lib.formulas.iter().find(|f| f.id == "ohms_law").unwrap().clone();
    wrong.variables[0].unit = "A".into();
    assert!(formulas::unit_check(&e, &[&wrong]).unwrap()[0].contains("ohms_law: units don't fit"));
}

#[test]
fn formula_library_parses_and_rearranges() {
    if !sympy_available() {
        return;
    }
    let mut lib = formulas::Library::default();
    formulas::parse(include_str!("../data/formulas/electrical.json"), "built-in", &mut lib);
    let lines: Vec<String> = lib.formulas.iter().map(|f| format!("#expand {}", f.formula)).collect();
    let bad: Vec<String> = symbolic::run(&lines).iter().zip(&lib.formulas).filter(|(r, _)| !r.ok).map(|(r, f)| format!("{}: {:?}", f.id, r.error)).collect();
    assert!(bad.is_empty(), "{bad:?}");
    // TEST 9: capacitor energy, solve for C.
    let f = lib.formulas.iter().find(|f| f.id == "capacitor_stored_energy").unwrap();
    let r = &symbolic::run(&[format!("#solve {} for C", f.formula)])[0];
    assert_eq!(r.items[0].calcpad, "C = 2*E/U^2");
}

#[test]
fn algebra_blocks() {
    let Some(e) = engine() else { return };
    if !sympy_available() {
        return;
    }
    let ws = "U = 10 V\n#algebra\neq1: U = R * I\neq2: P = U * I\n'derivation\neq3: #solve eq1 for I\neq4: #substitute eq3 into eq2\neq5: #simplify eq4\neq6: #solve eq9 for x\n#end algebra\nU_chk = U\n";
    let html = report(&e, ws, &Default::default());
    let t = text(&html);
    assert!(t.contains("eq3: I = U") || t.contains("eq3:I = U"), "{t}");
    assert!(t.contains("for R ≠ 0"), "{t}");
    assert!(t.contains("eq6") && t.contains("eq9 is not a label"), "{t}");
    assert!(t.contains("derivation"), "{t}");
    assert!(t.contains("chk = U = 10"), "numerical environment untouched: {t}");
    assert!(!t.contains("Undefined"), "block lines never reach the engine: {t}");
    // Results can be inserted (eq3 on 0-based line 5, eq4 on line 6).
    let r = symbolic::results(ws);
    assert_eq!(r.get(&5).unwrap(), &vec!["I = U/R".to_string()]);
    assert_eq!(r.get(&6).unwrap(), &vec!["P = U^2/R".to_string()]);
    // A block without its end line is reported, not fatal.
    let html = report(&e, "#algebra\neq1: x = 2*y\nz = 3\n", &Default::default());
    assert!(text(&html).contains("no \"#end algebra\""), "{html}");
    // A library formula inserted into a block is valid there.
    let f = formulas::load(std::path::Path::new("/nonexistent/settings.json"));
    let cap = f.formulas.iter().find(|x| x.formula.starts_with("E = 1/2*C")).expect("capacitor energy");
    let (ws2, _) = symbolic::insert_into_block("#algebra\neq1: P = U*I\n#end algebra", 1, &cap.formula);
    let ws2 = ws2.replace("#end algebra", "eq3: #solve eq2 for C\n#end algebra");
    let t = text(&report(&e, &ws2, &Default::default()));
    assert!(t.contains("C = 2"), "{t}");
}
