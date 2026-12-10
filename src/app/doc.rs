//! One open worksheet (a tab): editor, report, its own calculation worker.

use crate::calc::{self, Calculator, Outcome};
use crate::editor::Editor;
use crate::engine::Engine;
use crate::preview::Preview;
use crate::settings::Settings;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Doc {
    pub id: u64,
    pub editor: Editor,
    pub preview: Preview,
    pub calc: Calculator,
    pub current_file: Option<PathBuf>,
    pub saved_text: String,
    pub dirty: bool,
    pub calc_due: Option<Instant>,
    pub last_calc_ms: Option<u128>,
    pub had_result: bool,
    /// Input form mode: source protected, only `?` fields editable.
    pub form_mode: bool,
    /// Global input variables of this worksheet (saved with it) and their
    /// state at the last save.
    pub globals: crate::globals::Globals,
    pub saved_globals: crate::globals::Globals,
    /// Values of the globals from the latest calculation (engine output).
    pub global_values: std::collections::HashMap<String, String>,
    /// A global changed after the latest calculation: shown values are outdated.
    pub globals_outdated: bool,
    /// Counts every change of `globals` (cheap change detection for views).
    pub globals_rev: u64,
}

fn fmt_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Doc {
    pub fn new(id: u64, ctx: &egui::Context) -> Self {
        let repaint = ctx.clone();
        Self {
            id,
            editor: Editor::with_id(String::new(), egui::Id::new(("calcpad-editor", id))),
            preview: Preview::default(),
            calc: Calculator::new(move || repaint.request_repaint()),
            current_file: None,
            saved_text: String::new(),
            dirty: false,
            calc_due: None,
            last_calc_ms: None,
            had_result: false,
            form_mode: false,
            globals: Default::default(),
            saved_globals: Default::default(),
            global_values: Default::default(),
            globals_outdated: false,
            globals_rev: 0,
        }
    }

    /// Tab / window title part: file name or `[Untitled]`.
    pub fn name(&self) -> String {
        self.current_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "[Untitled]".into())
    }

    /// An untouched, unnamed, empty tab (reused when opening a file).
    pub fn is_blank(&self) -> bool {
        self.current_file.is_none() && self.editor.text.is_empty() && !self.dirty
    }

    pub fn update_dirty(&mut self) {
        self.dirty = self.editor.text != self.saved_text || self.globals != self.saved_globals;
    }

    pub fn doc_dir(&self) -> Option<PathBuf> {
        self.current_file.as_ref().and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub fn schedule(&mut self, delay: Duration) {
        self.calc_due = Some(Instant::now() + delay);
    }

    /// Start a calculation; returns the status text.
    pub fn run_calc(&mut self, engine: &Result<Engine, String>, settings: &Settings) -> String {
        self.calc_due = None;
        let engine = match engine {
            Ok(e) => e.clone(),
            Err(hint) => {
                self.preview.set_message("Calcpad engine not found", hint, false);
                return "Calcpad.Cli not found - see report pane.".into();
            }
        };
        if self.editor.text.trim().is_empty() {
            self.preview = Preview::default();
            return "Empty worksheet.".into();
        }
        self.calc.submit(calc::Request {
            id: 0,
            engine,
            text: self.editor.text.clone(),
            decimal_places: settings.decimal_places,
            decimal_comma: settings.decimal_comma,
            keep_small_values: settings.keep_small_values,
            base_dir: self.doc_dir(),
            inputs: crate::calc::Inputs::new(settings.calc_options(), &self.globals),
        });
        "Calculating...".into()
    }

    /// Take finished results; returns a status text when something arrived.
    pub fn poll(&mut self) -> Option<String> {
        let mut status = None;
        while let Some(resp) = self.calc.poll() {
            self.had_result = true;
            self.last_calc_ms = Some(resp.millis);
            match resp.outcome {
                Outcome::Html(html) => {
                    self.global_values = resp.global_values;
                    self.preview.symbolic = resp.symbolic;
                    self.globals_rev += 1;
                    self.globals_outdated = false;
                    let dir = self.doc_dir();
                    self.preview.set_html(&html, &resp.text, 0, dir);
                    status = Some(format!("OK - {} bytes of output, {} ms.", fmt_thousands(resp.bytes), resp.millis));
                }
                Outcome::Error(msg) => {
                    self.preview.set_message("Calculation failed", &msg, true);
                    status = Some("Error - see report pane.".into());
                }
            }
        }
        status
    }
}

impl Doc {
    /// The worksheet as it is written to its file: text plus global variables.
    pub fn file_text(&self) -> String {
        crate::globals::join_document(&self.editor.text, &self.globals)
    }

    /// Replace the global variables (one undoable unit for the caller) and
    /// mark results as outdated.
    pub fn set_globals(&mut self, g: crate::globals::Globals) {
        if g != self.globals {
            self.globals = g;
            self.globals_rev += 1;
            self.globals_outdated = true;
            self.update_dirty();
        }
    }
}
