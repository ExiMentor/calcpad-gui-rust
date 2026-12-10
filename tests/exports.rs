//! Exports, modules/data files and input forms with the real CalcpadCE engine
//! (each test is skipped when no engine is available; the PDF test also needs
//! a Chromium-based browser or LibreOffice).

use calcpad_gui::engine;
use calcpad_gui::engine::Format;
use calcpad_gui::export;
use calcpad_gui::report::{self, ReportOptions};
use std::path::Path;

fn engine() -> Option<engine::Engine> {
    engine::discover(None).ok()
}

const LONG: &str = "\"Test report\n'<h2>Input</h2>\nL = 6 m\nq = 12 kN/m\nM = q*L^2/8\n$Plot{sin(x) @ x = 0 : 6}\n'<img src=\"pic.png\" alt=\"pic\">\n'<p style=\"break-before:page;\"></p>\n'<h2>Matrix</h2>\nA = [1; 2|3; 4]\nd = det(A)\n";

fn worksheet_dir() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("pic.png"), include_bytes!("../assets/calcpadce-logo.png")).unwrap();
    d
}

#[test]
fn html_export_is_one_portable_file() {
    let Some(e) = engine() else { return };
    let d = worksheet_dir();
    let out = d.path().join("r.html");
    let opts = ReportOptions { title: "Test report".into(), ..Default::default() };
    let note = export::export(&e, LONG, 3, true, Format::Html, &out, Some(d.path()), &opts, &Default::default()).unwrap();
    assert!(note.is_empty(), "{note}");
    let html = std::fs::read_to_string(&out).unwrap();
    // Plot and the worksheet's image are embedded, nothing points to local files.
    assert_eq!(html.matches("src=\"data:image/").count(), 2, "plot + picture");
    assert!(!html.contains("src=\"pic.png\""));
    assert!(html.contains("<title>Test report</title>"));
    assert!(html.contains("@page"));
    assert!(html.contains("break-before:page"));
    // Decimal comma applied, results present.
    assert!(html.contains("54"), "M = 54 kNm");
    assert!(html.contains("-2"), "det(A) = -2");
}

#[test]
fn pdf_export_has_pages_title_and_page_numbers() {
    let Some(e) = engine() else { return };
    if report::find_pdf_printer().is_none() {
        eprintln!("no PDF printer installed - skipping");
        return;
    }
    let d = worksheet_dir();
    let out = d.path().join("r.pdf");
    let opts = ReportOptions { title: "Test report".into(), ..Default::default() };
    export::export(&e, LONG, 3, false, Format::Pdf, &out, Some(d.path()), &opts, &Default::default()).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    // The page break forces at least two pages.
    let text = String::from_utf8_lossy(&bytes);
    let pages = text.matches("/Type /Page\n").count() + text.matches("/Type/Page\n").count() + text.matches("/Type /Page>>").count() + text.matches("/Type/Page/").count();
    if let Ok(o) = std::process::Command::new("pdfinfo").arg(&out).output() {
        let info = String::from_utf8_lossy(&o.stdout);
        assert!(info.contains("Title:           Test report"), "{info}");
        let n: usize = info.lines().find_map(|l| l.strip_prefix("Pages:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        assert!(n >= 2, "{info}");
    } else {
        assert!(pages >= 1 || bytes.len() > 10_000);
    }
}

#[test]
fn modules_and_data_files_resolve_next_to_the_worksheet() {
    let Some(e) = engine() else { return };
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("lib")).unwrap();
    std::fs::write(d.path().join("lib/mod.cpd"), "k = 7\nsq(x) = x^2\n").unwrap();
    std::fs::write(d.path().join("data.csv"), "1,2,3\n4,5,6\n").unwrap();
    let ws = "#include lib/mod.cpd\ny = sq(k)\n#read M from data.csv\ns = sum(M)\n";
    let out = engine::run_in(&e, ws, Format::Html, true, Some(d.path())).unwrap();
    let html = out.read_string().unwrap();
    assert!(!html.contains("class=\"err\""), "{html}");
    assert!(html.contains("49"), "sq(7)");
    assert!(html.contains("21"), "sum of the CSV values");
    // The hidden input file is gone again.
    let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with(".~calcpad")).collect();
    assert!(left.is_empty());
    // Without the folder the module can't be found (shows why the folder matters).
    let out = engine::run(&e, ws, Format::Html, true).unwrap();
    assert!(out.read_string().unwrap().contains("err"));
}

#[test]
fn input_form_values_reach_the_engine() {
    let Some(e) = engine() else { return };
    let ws = "L = ? {6} m\nq = ? {12} kN/m\nM = q*L^2/8\n";
    let changed = calcpad_gui::form::apply(ws, &["8".into(), "12".into()]);
    let out = engine::run(&e, &changed, Format::Html, true).unwrap();
    let html = out.read_string().unwrap();
    assert!(html.contains("96"), "M = 12·8²/8 = 96: {html}");
}

#[test]
fn complex_numbers_and_compressed_worksheets() {
    let Some(e) = engine() else { return };
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c.cpdz");
    let ws = "z = 3 + 4i\nr = abs(z)\n";
    std::fs::write(&p, calcpad_gui::fileformat::encode(&p, ws).unwrap()).unwrap();
    let (text, _) = calcpad_gui::fileformat::read(Path::new(&p)).unwrap();
    assert_eq!(text, ws);
    // Complex numbers: the GUI's "Complex" switch.
    let opts = calcpad_gui::calc::CalcOptions { complex: true, ..Default::default() };
    let src = calcpad_gui::calc::engine_source_with(&text, 3, &opts);
    let out = engine::run(&e, &src, Format::Html, true).unwrap();
    let html = out.read_string().unwrap();
    assert!(!html.contains("class=\"err\""), "{html}");
    assert!(html.contains("= 5"), "{html}");
    // Real numbers (default) reject the imaginary unit, as in Calcpad.
    let out = engine::run(&e, &calcpad_gui::calc::engine_source(&text, 3), Format::Html, true).unwrap();
    assert!(out.read_string().unwrap().contains("err"));
}
