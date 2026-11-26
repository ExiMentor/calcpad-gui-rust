//! Calculation-related behaviour, checked against the frozen cases of the previous
//! GUI's test-suite. Intentional improvements are marked "IMPROVED".

use calcpad_gui::calc::{engine_source, fix_error_lines, postprocess_html};
use calcpad_gui::domain::{docx, expressions, numbers};
use calcpad_gui::settings::{clean_favorites, Settings};

// ---------------------------------------------------------------- normalisation

#[test]
fn normalization_frozen_cases() {
    let cases = [
        ("R=R1 || R2 || R3\n", "R=1 / (1 / (R1) + 1 / (R2) + 1 / (R3))\n"),
        (
            "' R1 || R2\n#if A || B\nx=2*(R1 || R2) ' || comment\n",
            "' R1 || R2\n#if A || B\nx=2*(1 / (1 / (R1) + 1 / (R2)))' || comment\n",
        ),
        ("a = || b\n(a || b\nx=a==b\n", "a = || b\n(a || b\nx=a==b\n"),
        ("V₁₂ = x¹² + y³\n", "V_12 = x^12 + y^3\n"),
    ];
    for (input, expected) in cases {
        assert_eq!(expressions::normalize(input), expected, "input: {input:?}");
    }
}

#[test]
fn normalization_micro_sign_and_superscript_minus() {
    // IMPROVED: the previous GUI produced "10⁻^3" (invalid for Calcpad).
    assert_eq!(expressions::normalize("C=4.7 µF\nx₁=U²+10⁻³"), "C=4.7 μF\nx_1=U^2+10^-3");
    assert_eq!(expressions::normalize("k = m⁻¹"), "k = m^-1");
}

#[test]
fn nested_parallel_groups() {
    assert_eq!(
        expressions::expand_parallel_resistors("R = (A || B) || C"),
        "R = 1 / (1 / ((1 / (1 / (A) + 1 / (B)))) + 1 / (C))"
    );
    // Inline comments and directives stay untouched.
    assert_eq!(expressions::expand_parallel_resistors("#if a || b\n"), "#if a || b\n");
    // '=' at the very beginning is not an assignment (same as before).
    assert_eq!(expressions::expand_parallel_resistors("=a || b"), "1 / (1 / (=a) + 1 / (b))");
}

#[test]
fn editor_text_is_never_changed_by_normalisation_of_plain_code() {
    let src = "' comment\nx = 2*3\n";
    assert_eq!(expressions::normalize(src), src);
}

// ---------------------------------------------------------------- formatting

#[test]
fn line_formatting_frozen_cases() {
    let cases = [
        ("  x=2+3*4", "  x = 2 + 3 * 4"),
        ("x=2+3 ' a+b", "x = 2 + 3' a+b"),
        ("x=-2.3e-4", "x = -2.3e - 4"),
        ("U₁=R₁*I₁", "U₁ = R₁ * I₁"),
        ("sin(x)==1", "sin(x) == 1"),
        ("x=2 \"comment=2\"", "x = 2\"comment=2\""),
    ];
    for (input, expected) in cases {
        assert_eq!(expressions::format_calcpad_line(input), expected, "input: {input:?}");
    }
}

// ---------------------------------------------------------------- numbers

#[test]
fn precision_limits_for_round_directive() {
    for (raw, expected) in [(-1, 0), (20, 15), (3, 3), (4, 4)] {
        assert_eq!(numbers::code_with_decimal_places("x=1", raw), format!("#round {expected}\nx=1"));
    }
}

#[test]
fn invalid_decimal_settings_fall_back_like_before() {
    for (json, expected) in [(r#"{"decimal_places": null}"#, 3), (r#"{"decimal_places": "oops"}"#, 3), (r#"{"decimal_places": "4"}"#, 4)] {
        assert_eq!(Settings::from_json(json).decimal_places, expected);
    }
}

#[test]
fn decimal_conversion_never_touches_tag_attributes() {
    let html = r#"<span style="width:1.25em" data-n="2.34">-1.25 &lt; 3.45</span>"#;
    assert_eq!(
        numbers::apply_decimal_comma_html(html),
        r#"<span style="width:1.25em" data-n="2.34">-1,25 &lt; 3,45</span>"#
    );
    assert_eq!(
        numbers::format_preview_numbers(html, 2, true, false),
        r#"<span style="width:1.25em" data-n="2.34">-1,25 &lt; 3,45</span>"#
    );
}

#[test]
fn fixed_decimal_places_like_previous_gui() {
    let body = r#"<p><span data-x="3.14159">3.14159 -2.71828 1.25e-3</span></p>"#;
    assert_eq!(
        numbers::format_preview_numbers(body, 0, false, false),
        r#"<p><span data-x="3.14159">3 -3 0</span></p>"#
    );
    assert_eq!(
        numbers::format_preview_numbers(body, 3, false, false),
        r#"<p><span data-x="3.14159">3.142 -2.718 0.001</span></p>"#
    );
    assert_eq!(numbers::format_preview_numbers("4.7 μF", 3, false, false), "4.700 μF");
    // Numbers glued to letters/identifiers are left alone.
    assert_eq!(numbers::format_preview_numbers("x1.25 1.25a", 1, false, false), "x1.25 1.25a");
}

#[test]
fn small_values_are_kept_readable() {
    // Previous GUI: 0.0002209 with 3 places became "0.000".
    assert_eq!(numbers::format_preview_numbers("0.0002209 s", 3, false, false), "0.000 s");
    // IMPROVED (default on): keep Calcpad's value when rounding would hide it.
    assert_eq!(numbers::format_preview_numbers("0.0002209 s", 3, false, true), "0.0002209 s");
    assert_eq!(numbers::format_preview_numbers("0.0002209 s", 3, true, true), "0,0002209 s");
    assert_eq!(numbers::format_preview_numbers("0.000 0.0", 3, false, true), "0.000 0.000");
}

#[test]
fn decimal_comma_and_fixed_places_combine() {
    // IMPROVED: previously the fixed decimals were skipped when the comma was on.
    let out = postprocess_html("<p>I = 4.893617 <i>A</i></p>", 3, true, true);
    assert_eq!(out, "<p>I = 4,894 <i>A</i></p>");
}

#[test]
fn engine_source_adds_round_and_normalises() {
    assert_eq!(engine_source("C = 4.7 µF\n", 3), "#round 3\nC = 4.7 μF\n");
}

#[test]
fn error_line_numbers_refer_to_the_worksheet() {
    let html = r##"<span class="err">Error in "b = a*" on line [<a href="#0" data-text="7">7</a>]: Incomplete expression.</span>"##;
    let fixed = fix_error_lines(html, 1);
    assert!(fixed.contains(r#"data-text="6">6</a>"#), "{fixed}");
}

// ---------------------------------------------------------------- Word / OMML

#[test]
fn ooxml_frozen_cases() {
    let cases: [(&str, bool, &str); 12] = [
        ("<m:oMath><m:r><m:t>1.25</m:t></m:r><m:r><m:t>μF</m:t></m:r></m:oMath>", false,
         "<m:oMath><m:r><m:t>1.25</m:t></m:r><m:r><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t>μF</m:t></m:r></m:oMath>"),
        ("<m:oMath><m:r><m:t>1.25</m:t></m:r><m:r><m:t>μF</m:t></m:r></m:oMath>", true,
         "<m:oMath><m:r><m:t>1,25</m:t></m:r><m:r><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t>μF</m:t></m:r></m:oMath>"),
        ("<m:r><w:rPr><w:color w:val=\"FF0000\" /></w:rPr><m:t>V</m:t></m:r>", false,
         "<m:r><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t>V</m:t></m:r>"),
        ("<m:r><w:rPr><w:color w:val=\"FF0000\" /></w:rPr><m:t>V</m:t></m:r>", true,
         "<m:r><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t>V</m:t></m:r>"),
        ("<m:r><w:rPr><w:b /></w:rPr><m:t>Ω</m:t></m:r>", false,
         "<m:r><w:rPr><w:color w:val=\"119911\" /><w:b /></w:rPr><m:t>Ω</m:t></m:r>"),
        ("<m:r><w:rPr><w:b /></w:rPr><m:t>Ω</m:t></m:r>", true,
         "<m:r><w:rPr><w:color w:val=\"119911\" /><w:b /></w:rPr><m:t>Ω</m:t></m:r>"),
        ("<m:r><m:t>variable</m:t></m:r><w:r><w:t>1.25 V</w:t></w:r>", false,
         "<m:r><m:t>variable</m:t></m:r><w:r><w:t>1.25 V</w:t></w:r>"),
        ("<m:r><m:t>variable</m:t></m:r><w:r><w:t>1.25 V</w:t></w:r>", true,
         "<m:r><m:t>variable</m:t></m:r><w:r><w:t>1.25 V</w:t></w:r>"),
        ("<m:r><m:t>3,14</m:t></m:r><m:r><m:t>m/s</m:t></m:r>", false,
         "<m:r><m:t>3.14</m:t></m:r><m:r><m:t>m/s</m:t></m:r>"),
        ("<m:r><m:t>3,14</m:t></m:r><m:r><m:t>m/s</m:t></m:r>", true,
         "<m:r><m:t>3,14</m:t></m:r><m:r><m:t>m/s</m:t></m:r>"),
        ("<m:r id=\"1\"><m:t xml:space=\"preserve\"> mA </m:t></m:r><m:r><m:brk /></m:r>", false,
         "<m:r id=\"1\"><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t xml:space=\"preserve\"> mA </m:t></m:r><m:r><m:brk /></m:r>"),
        ("<m:r id=\"1\"><m:t xml:space=\"preserve\"> mA </m:t></m:r><m:r><m:brk /></m:r>", true,
         "<m:r id=\"1\"><w:rPr><w:color w:val=\"119911\" /></w:rPr><m:t xml:space=\"preserve\"> mA </m:t></m:r><m:r><m:brk /></m:r>"),
    ];
    for (input, comma, expected) in cases {
        let out = docx::process_ooxml_formula_runs(input.as_bytes(), comma);
        assert_eq!(String::from_utf8(out).unwrap(), expected, "input: {input} comma={comma}");
    }
}

#[test]
fn docx_archive_keeps_other_parts_and_cleans_up() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("formula.docx");
    {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("word/document.xml", opts).unwrap();
        w.write_all(b"<m:oMath><m:r><m:t>1.25</m:t></m:r><m:r><m:t>V</m:t></m:r></m:oMath>").unwrap();
        for (name, data) in [("[Content_Types].xml", &b"<Types/>"[..]), ("word/media/picture.png", b"PNG\x00"), ("customXml/item.xml", b"<m:r><m:t>1.25</m:t></m:r>")] {
            w.start_file(name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }
    docx::postprocess_docx(&path, true).unwrap();
    let mut a = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut read = |name: &str| {
        let mut s = Vec::new();
        a.by_name(name).unwrap().read_to_end(&mut s).unwrap();
        s
    };
    let doc = String::from_utf8(read("word/document.xml")).unwrap();
    assert!(doc.contains("<m:oMath>") && doc.contains("1,25") && doc.contains("<w:color w:val=\"119911\" />"));
    assert_eq!(read("customXml/item.xml"), b"<m:r><m:t>1.25</m:t></m:r>");
    assert_eq!(read("word/media/picture.png"), b"PNG\x00");
    assert!(!dir.path().join("formula.docx.tmp").exists());
}

#[test]
fn docx_failure_keeps_original() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.docx");
    {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        w.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"<m:r><m:t>1.25</m:t></m:r>").unwrap();
        w.finish().unwrap();
    }
    let original = std::fs::read(&path).unwrap();
    let r = docx::postprocess_docx_with(&path, |_| Err(std::io::Error::other("bad data")));
    assert!(r.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!dir.path().join("f.docx.tmp").exists());
}

// ---------------------------------------------------------------- settings

#[test]
fn settings_schema_defaults_and_roundtrip() {
    let s = Settings::from_json("{}");
    assert_eq!(s.schema, 1);
    assert_eq!(s.decimal_places, 3);
    assert!(s.auto_refresh && s.keyboard_visible && !s.dark_preview && !s.decimal_comma);
    let loaded = Settings::from_json(r#"{"dark_preview": true, "decimal_places": 7, "keyboard_favorites": [{"label": "Ω", "action": "Ω"}], "unknown": 42}"#);
    assert!(loaded.dark_preview);
    assert_eq!(loaded.decimal_places, 7);
    let again = Settings::from_json(&loaded.to_json());
    assert_eq!(again, loaded);
    // Keys from other versions survive a save.
    assert!(loaded.to_json().contains("\"unknown\": 42"));
}

#[test]
fn bad_settings_files_give_defaults() {
    for content in ["[1,2]", "{invalid", "null", ""] {
        assert_eq!(Settings::from_json(content).decimal_places, 3);
    }
}

#[test]
fn favourites_are_cleaned_and_deduplicated() {
    let v: serde_json::Value = serde_json::from_str(
        r#"[{"label":"Ω","action":"Ω"},{"label":"Ω","action":"Ω"},{"label":"","action":"x"},"junk",{"label":"π","action":"π"}]"#,
    )
    .unwrap();
    let f = clean_favorites(&v);
    assert_eq!(f.len(), 2);
    assert_eq!(f[1].label, "π");
}

#[test]
fn recent_list_is_limited_and_unique() {
    let mut s = Settings::default();
    for i in 0..15 {
        s.add_recent(&format!("/f{i}.cpd"));
    }
    s.add_recent("/f3.cpd");
    assert_eq!(s.recent.len(), 10);
    assert_eq!(s.recent[0], "/f3.cpd");
    assert_eq!(s.recent.iter().filter(|p| *p == "/f3.cpd").count(), 1);
}
