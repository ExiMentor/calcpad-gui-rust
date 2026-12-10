//! Background calculation: one worker thread, newest request wins, results are
//! post-processed (decimal places / decimal comma) off the UI thread.

use crate::domain::{expressions, numbers};
use crate::engine::{self, Engine, Format};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

#[derive(Clone)]
pub struct Request {
    pub id: u64,
    pub engine: Engine,
    /// Raw editor text.
    pub text: String,
    pub decimal_places: i64,
    pub decimal_comma: bool,
    pub keep_small_values: bool,
    /// Folder of the worksheet (relative `#include`, `#read` and image paths).
    pub base_dir: Option<std::path::PathBuf>,
    pub inputs: Inputs,
}

pub enum Outcome {
    Html(String),
    Error(String),
}

pub struct Response {
    pub id: u64,
    pub text: String,
    pub outcome: Outcome,
    pub millis: u128,
    pub bytes: usize,
    /// Values of the global variables as the engine calculated them (`"100Ω"`).
    pub global_values: std::collections::HashMap<String, String>,
    /// Symbolic results per 0-based worksheet line (insertable CalcPad syntax).
    pub symbolic: std::collections::BTreeMap<usize, Vec<String>>,
}

/// Calculation switches of the original Calcpad window (number field,
/// angle unit, substitution), sent to the engine as a `#settings` line when
/// they differ from the engine's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CalcOptions {
    /// Complex numbers instead of real numbers.
    pub complex: bool,
    /// Angle unit of trigonometric functions: 0 = degrees, 1 = radians, 2 = grades.
    pub angle: u8,
    /// Don't substitute variable values into the formulas of the report.
    pub no_substitute: bool,
}

impl CalcOptions {
    fn directive(&self) -> Option<String> {
        if *self == CalcOptions::default() {
            return None;
        }
        Some(format!(
            "#settings {{\"Complex\": {}, \"Degrees\": {}, \"Substitute\": {}}}",
            self.complex,
            self.angle.min(2),
            !self.no_substitute
        ))
    }

    /// Lines the GUI puts in front of the worksheet.
    pub fn prefix_lines(&self) -> usize {
        numbers::ROUND_PREFIX_LINES + usize::from(self.directive().is_some())
    }
}

/// Worksheet for the engine with the calculation switches in front.
pub fn engine_source_with(text: &str, decimal_places: i64, opts: &CalcOptions) -> String {
    // Symbolic directives become result lines; the engine never sees them.
    let text = crate::symbolic::preprocess(text);
    match opts.directive() {
        Some(d) => format!("{d}\n{}", engine_source(&text, decimal_places)),
        None => engine_source(&text, decimal_places),
    }
}

/// Everything besides the worksheet text that a calculation needs: the
/// calculation switches and the global variables (prepared by
/// [`crate::globals::Globals::prepare`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inputs {
    pub options: CalcOptions,
    pub globals: Vec<(String, String)>,
    /// Problems with the global variables (cycles, invalid names...), shown at the top of the report.
    pub problems: Vec<String>,
}

impl Inputs {
    pub fn new(options: CalcOptions, g: &crate::globals::Globals) -> Self {
        let p = g.prepare();
        Self { options, globals: p.ordered, problems: p.problems }
    }
}

static GLOBAL_VALUES: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"<!--calcpad-globals (\{.*?\})-->\n?").unwrap());

/// Take the engine's evaluated global values out of the report.
pub fn extract_global_values(html: &str) -> (String, std::collections::HashMap<String, String>) {
    let mut values = std::collections::HashMap::new();
    if let Some(c) = GLOBAL_VALUES.captures(html) {
        if let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(&c[1]) {
            for (k, v) in m {
                if let Some(t) = v.as_str() {
                    values.insert(k, t.to_string());
                }
            }
        }
        return (GLOBAL_VALUES.replace(html, "").into_owned(), values);
    }
    (html.to_string(), values)
}

/// Problems with the global variables as report paragraphs.
pub fn problems_html(problems: &[String]) -> String {
    problems
        .iter()
        .map(|p| format!("<p><span class=\"err\">{}</span></p>\n", p.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")))
        .collect()
}

/// Text sent to the engine: normalised worksheet with Calcpad's `#round` directive.
pub fn engine_source(text: &str, decimal_places: i64) -> String {
    numbers::code_with_decimal_places(&expressions::normalize(text), decimal_places)
}

static ERROR_LINE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r#"data-text="(\d+)">(\d+)</a>"#).unwrap());

/// Error messages refer to lines of the engine input, which starts with the
/// GUI's `#round` line. Rewrite them to worksheet line numbers.
pub fn fix_error_lines(html: &str, prefix_lines: usize) -> String {
    ERROR_LINE
        .replace_all(html, |c: &regex::Captures| {
            let n: usize = c[1].parse().unwrap_or(0);
            let shown = n.saturating_sub(prefix_lines).max(1);
            if c[1] == c[2] {
                format!(r#"data-text="{shown}">{shown}</a>"#)
            } else {
                format!(r#"data-text="{shown}">{}</a>"#, &c[2])
            }
        })
        .into_owned()
}

/// Turn raw engine HTML into what the report shows.
pub fn postprocess_html(html: &str, places: i64, comma: bool, keep_small: bool) -> String {
    postprocess_html_with(html, numbers::ROUND_PREFIX_LINES, places, comma, keep_small)
}

/// [`postprocess_html`] for a worksheet with `prefix` added lines.
pub fn postprocess_html_with(html: &str, prefix: usize, places: i64, comma: bool, keep_small: bool) -> String {
    let html = fix_error_lines(html, prefix);
    // Fixed decimals first, then the decimal comma (so both settings apply together).
    let formatted = numbers::format_preview_numbers(&html, places, false, keep_small);
    if comma {
        numbers::apply_decimal_comma_html(&formatted)
    } else {
        formatted
    }
}

fn work(req: &Request) -> Response {
    let start = Instant::now();
    let source = engine_source_with(&req.text, req.decimal_places, &req.inputs.options);
    let mut global_values = std::collections::HashMap::new();
    let outcome = match engine::run_with(&req.engine, &source, Format::Html, true, req.base_dir.as_deref(), &req.inputs.globals) {
        Ok(out) => match out.read_string() {
            Ok(html) => {
                let (html, values) = extract_global_values(&html);
                global_values = values;
                let html = format!("{}{html}", problems_html(&req.inputs.problems));
                Outcome::Html(postprocess_html_with(&html, req.inputs.options.prefix_lines(), req.decimal_places, req.decimal_comma, req.keep_small_values))
            }
            Err(e) => Outcome::Error(format!("Read error: {e}")),
        },
        Err(e) => Outcome::Error(e.to_string()),
    };
    let bytes = match &outcome {
        Outcome::Html(h) => h.len(),
        Outcome::Error(_) => 0,
    };
    let symbolic = crate::symbolic::results(&req.text);
    Response { id: req.id, text: req.text.clone(), outcome, millis: start.elapsed().as_millis(), bytes, global_values, symbolic }
}

pub struct Calculator {
    tx: Sender<Request>,
    rx: Receiver<Response>,
    busy: bool,
    pending: Option<Request>,
    next_id: u64,
}

impl Calculator {
    pub fn new(repaint: impl Fn() + Send + 'static) -> Self {
        let (tx, wrx) = channel::<Request>();
        let (wtx, rx) = channel::<Response>();
        std::thread::Builder::new()
            .name("calcpad-worker".into())
            .spawn(move || {
                while let Ok(mut req) = wrx.recv() {
                    // Skip to the newest queued request.
                    while let Ok(newer) = wrx.try_recv() {
                        req = newer;
                    }
                    let resp = work(&req);
                    if wtx.send(resp).is_err() {
                        break;
                    }
                    repaint();
                }
            })
            .expect("spawn worker");
        Self { tx, rx, busy: false, pending: None, next_id: 1 }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Queue a calculation. While one is running, only the newest request is kept
    /// and started as soon as the current one finishes (no lost edits).
    pub fn submit(&mut self, mut req: Request) -> u64 {
        req.id = self.next_id;
        self.next_id += 1;
        let id = req.id;
        if self.busy {
            self.pending = Some(req);
        } else {
            self.busy = self.tx.send(req).is_ok();
        }
        id
    }

    pub fn poll(&mut self) -> Option<Response> {
        let resp = self.rx.try_recv().ok()?;
        self.busy = false;
        if let Some(p) = self.pending.take() {
            self.busy = self.tx.send(p).is_ok();
        }
        Some(resp)
    }
}

#[cfg(test)]
mod option_tests {
    use super::*;

    #[test]
    fn defaults_add_nothing() {
        let o = CalcOptions::default();
        assert_eq!(engine_source_with("x = 1\n", 3, &o), engine_source("x = 1\n", 3));
        assert_eq!(o.prefix_lines(), 1);
    }

    #[test]
    fn switches_become_one_settings_line() {
        let o = CalcOptions { complex: true, angle: 1, no_substitute: true };
        let src = engine_source_with("x = 1\n", 3, &o);
        assert!(src.starts_with("#settings {\"Complex\": true, \"Degrees\": 1, \"Substitute\": false}\n#round 3\n"), "{src}");
        assert_eq!(o.prefix_lines(), 2);
        // Error lines refer to the worksheet again.
        let html = r##"line [<a href="#0" data-text="4">4</a>]"##;
        assert!(postprocess_html_with(html, 2, 3, false, true).contains(r#"data-text="2">2</a>"#));
    }
}
