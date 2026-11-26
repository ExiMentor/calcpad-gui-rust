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
    let html = fix_error_lines(html, numbers::ROUND_PREFIX_LINES);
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
    let source = engine_source(&req.text, req.decimal_places);
    let outcome = match engine::run(&req.engine, &source, Format::Html, true) {
        Ok(out) => match out.read_string() {
            Ok(html) => Outcome::Html(postprocess_html(&html, req.decimal_places, req.decimal_comma, req.keep_small_values)),
            Err(e) => Outcome::Error(format!("Read error: {e}")),
        },
        Err(e) => Outcome::Error(e.to_string()),
    };
    let bytes = match &outcome {
        Outcome::Html(h) => h.len(),
        Outcome::Error(_) => 0,
    };
    Response { id: req.id, text: req.text.clone(), outcome, millis: start.elapsed().as_millis(), bytes }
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
