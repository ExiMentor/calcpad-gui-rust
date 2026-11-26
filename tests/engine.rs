//! End-to-end checks with the real CalcpadCE engine (skipped when it is not installed)
//! and parsing of real engine output.

use calcpad_gui::calc::{engine_source, postprocess_html};
use calcpad_gui::engine::{self, Format};
use calcpad_gui::preview::dom::{self, Node};
use calcpad_gui::preview::linemap::{block_signature, map_blocks_to_lines, Signature};

const SAMPLE_OUTPUT: &str = r##"<div class="calcpad-output"><p> CalcpadCE Demo </p>
<p><span class="eq"><var>U</var> = 230 <i>V</i></span></p>
<p><span class="eq"><var>I</var> = <span class="dvc"><var>U</var><span class="dvl"></span><var>R</var></span> = 4.893617 <i>A</i></span></p>
<p>&nbsp;</p>
<p><span class="eq"><var>C</var><sub>15pF</sub> = 31.5 <i>pF</i></span></p>
<p><span class="err">Error in "b = a*" on line [<a href="#0" data-text="7">7</a>]: Incomplete expression.</span></p>
</div>"##;

fn blocks(nodes: &[Node]) -> Vec<&dom::Element> {
    let mut out = Vec::new();
    for n in nodes {
        if let Node::Element(e) = n {
            if e.tag == "div" {
                out.extend(blocks(&e.children));
            } else {
                out.push(e);
            }
        }
    }
    out
}

#[test]
fn parses_engine_output_and_maps_lines() {
    let nodes = dom::parse(SAMPLE_OUTPUT);
    let b = blocks(&nodes);
    assert_eq!(b.len(), 6);
    let sigs: Vec<Signature> = b.iter().map(|e| block_signature(e)).collect();
    assert_eq!(sigs[1], Signature::Ident("U".into()));
    assert_eq!(sigs[3], Signature::Blank);
    assert_eq!(sigs[4], Signature::Ident("C_15pF".into()));
    assert_eq!(sigs[5], Signature::ErrorLine(7));
    let source = "' CalcpadCE Demo\nU = 230 V\nR = 47 Ω\nI = U / R\n\nC_15pF = 2*15pF*1.05\nb = a*\n";
    let lines = map_blocks_to_lines(source, &sigs, 0);
    assert_eq!(lines, vec![Some(0), Some(1), Some(3), Some(4), Some(5), Some(6)]);
}

#[test]
fn entities_and_whitespace() {
    assert_eq!(dom::decode_entities("a&nbsp;b &lt;c&gt; &#8722;1 &hairsp;&unknown;"), "a\u{a0}b <c> −1 \u{200a}&unknown;");
    let nodes = dom::parse("<p>x<img src='a.png'>y<br>z</p><svg width='10'><svg></svg></svg><p>after");
    assert_eq!(nodes.len(), 3);
    assert!(matches!(&nodes[1], Node::Svg(s) if s.ends_with("</svg>")));
}

#[test]
fn real_engine_demo_roundtrip() {
    let Ok(engine) = engine::discover(None) else {
        eprintln!("CalcpadCE engine not installed - skipping");
        return;
    };
    let text = calcpad_gui::data::DEFAULT_SAMPLE;
    let out = engine::run(&engine, &engine_source(text, 3), Format::Html, true).expect("engine run");
    let html = postprocess_html(&out.read_string().unwrap(), 3, false, true);
    assert!(html.contains("calcpad-output"));
    assert!(html.contains("4.894"), "{html}");
    assert!(html.contains("1125.532"), "{html}");
    // Micro sign typed on a German keyboard still works (µ → μ).
    let out = engine::run(&engine, &engine_source("C = 4.7 µF\n", 3), Format::Html, true).unwrap();
    assert!(!out.read_string().unwrap().contains("err"));
}

#[test]
fn real_engine_reports_errors_with_worksheet_lines() {
    let Ok(engine) = engine::discover(None) else { return };
    let out = engine::run(&engine, &engine_source("a = 1\nb = a*\n", 3), Format::Html, true).unwrap();
    let html = postprocess_html(&out.read_string().unwrap(), 3, false, true);
    assert!(html.contains(r#"data-text="2">2</a>"#), "{html}");
}
