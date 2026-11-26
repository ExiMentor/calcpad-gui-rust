//! File, export, editing and keyboard-shortcut actions.

use super::{decode_worksheet, After, App, Modal, Msg, DEBOUNCE};
use crate::data;
use crate::domain::expressions;
use crate::editor;
use crate::engine::{self, Format};
use crate::export;
use egui::{Key, KeyboardShortcut, Modifiers};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Write a file atomically (temp file in the same folder, then rename).
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut tmp = tempfile::Builder::new().prefix(".calcpad-save-").tempfile_in(dir)?;
    std::io::Write::write_all(&mut tmp, text.as_bytes())?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(tmp.path(), meta.permissions());
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

impl App {
    // ------------------------------------------------------------------ files

    pub(super) fn request_open(&mut self, ctx: &egui::Context) {
        // Files open in new tabs, so nothing has to be discarded.
        self.show_open_dialog(ctx);
    }

    pub(super) fn request_open_path(&mut self, path: PathBuf) {
        if self.d.dirty {
            self.modal = Modal::Unsaved(After::OpenPath(path));
        } else {
            self.open_path(&path);
        }
    }

    pub(super) fn show_open_dialog(&mut self, ctx: &egui::Context) {
        if self.dialog_busy {
            return;
        }
        self.dialog_busy = true;
        let dir = self.last_dir();
        self.spawn(ctx, move || {
            let p = rfd::FileDialog::new()
                .set_title("Open Calcpad worksheet")
                .add_filter("Calcpad (*.cpd, *.txt)", &["cpd", "CPD", "txt", "TXT"])
                .add_filter("All files", &["*"])
                .set_directory(dir)
                .pick_files()
                .unwrap_or_default();
            Msg::OpenPicked(p)
        });
    }

    pub fn open_path(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Open failed: {e}"));
                self.modal = Modal::Message { title: "Open failed".into(), text: format!("{}\n\n{e}", path.display()) };
                return;
            }
        };
        let (text, converted) = decode_worksheet(&bytes);
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(id) = self.tab_for_path(&path) {
            self.activate(id);
            self.set_status(format!("Already open: {}", path.display()));
            return;
        }
        if !self.d.is_blank() {
            self.new_tab();
        }
        self.d.editor.set_text(text);
        self.d.saved_text = self.d.editor.text.clone();
        self.d.current_file = Some(path.clone());
        self.update_dirty();
        if let Some(dir) = path.parent() {
            self.settings.last_dir = dir.display().to_string();
        }
        self.settings.add_recent(&path.display().to_string());
        self.save_settings();
        self.set_status(if converted {
            format!("Opened {} (not UTF-8; read as Latin-1, will be saved as UTF-8)", path.display())
        } else {
            format!("Opened {}", path.display())
        });
        self.schedule_calc(Duration::ZERO);
    }

    pub(super) fn save(&mut self, ctx: &egui::Context, after: After) {
        match self.d.current_file.clone() {
            Some(p) => {
                if self.write_to(&p) {
                    self.do_after(ctx, after);
                }
            }
            None => self.show_save_dialog(ctx, after),
        }
    }

    pub(super) fn show_save_dialog(&mut self, ctx: &egui::Context, after: After) {
        if self.dialog_busy {
            return;
        }
        self.dialog_busy = true;
        let dir = self.last_dir();
        let base = self.file_stem("worksheet");
        self.spawn(ctx, move || {
            let p = rfd::FileDialog::new()
                .set_title("Save worksheet")
                .add_filter("Calcpad (*.cpd)", &["cpd"])
                .add_filter("Text (*.txt)", &["txt"])
                .set_directory(dir)
                .set_file_name(format!("{base}.cpd"))
                .save_file();
            Msg::SavePicked(p, after)
        });
    }

    fn file_stem(&self, default: &str) -> String {
        self.d.current_file
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| default.into())
    }

    fn write_to(&mut self, path: &Path) -> bool {
        match write_atomic(path, &self.d.editor.text) {
            Ok(()) => {
                self.d.saved_text = self.d.editor.text.clone();
                self.d.current_file = Some(path.to_path_buf());
                self.update_dirty();
                if let Some(dir) = path.parent() {
                    self.settings.last_dir = dir.display().to_string();
                }
                self.settings.add_recent(&path.display().to_string());
                self.save_settings();
                self.set_status(format!("Saved: {}", path.display()));
                true
            }
            Err(e) => {
                self.set_status(format!("Save failed: {e}"));
                self.modal = Modal::Message { title: "Save failed".into(), text: format!("{}\n\n{e}", path.display()) };
                false
            }
        }
    }

    pub(super) fn do_after(&mut self, ctx: &egui::Context, after: After) {
        match after {
            After::Nothing => {}
            After::Close => {
                self.close_confirmed.insert(self.d.id);
                self.request_app_close(ctx);
            }
            After::CloseTab(id) => self.close_tab(id),
            After::CloseWindow(vid) => {
                self.close_confirmed.insert(self.d.id);
                self.request_close_window(vid);
            }
            After::OpenDialog => self.show_open_dialog(ctx),
            After::OpenPath(p) => self.open_path(&p),
        }
    }

    // ------------------------------------------------------------------ exports

    pub(super) fn request_export(&mut self, ctx: &egui::Context, format: Format) {
        if self.engine.is_err() {
            self.modal = Modal::Message { title: "Export".into(), text: engine::NOT_FOUND_HINT.into() };
            return;
        }
        if self.dialog_busy || self.export_busy {
            return;
        }
        self.dialog_busy = true;
        let dir = self.last_dir();
        let base = self.file_stem("report");
        let ext = format.ext();
        self.spawn(ctx, move || {
            let p = rfd::FileDialog::new()
                .set_title(format!("Export as {}", ext.to_uppercase()))
                .add_filter(ext.to_uppercase(), &[ext])
                .set_directory(dir)
                .set_file_name(format!("{base}.{ext}"))
                .save_file();
            Msg::ExportPicked(p, format)
        });
    }

    fn start_export(&mut self, ctx: &egui::Context, target: PathBuf, format: Format) {
        let Ok(engine) = self.engine.clone() else { return };
        self.export_busy = true;
        self.set_status(format!("Exporting {}...", format.ext().to_uppercase()));
        let text = self.d.editor.text.clone();
        let (places, comma) = (self.settings.decimal_places, self.settings.decimal_comma);
        if let Some(dir) = target.parent() {
            self.settings.last_dir = dir.display().to_string();
            self.save_settings();
        }
        self.spawn(ctx, move || {
            let r = export::export(&engine, &text, places, comma, format, &target)
                .map(|_| format!("Exported -> {}", target.display()));
            Msg::ExportDone(r)
        });
    }

    pub(super) fn quick_docx(&mut self, ctx: &egui::Context) {
        if self.quick_busy {
            self.set_status("Word export is already running.");
            return;
        }
        let engine = match self.engine.clone() {
            Ok(e) => e,
            Err(h) => {
                self.modal = Modal::Message { title: "Word export".into(), text: h };
                return;
            }
        };
        self.quick_busy = true;
        self.set_status("Exporting Word document...");
        let text = self.d.editor.text.clone();
        let (places, comma) = (self.settings.decimal_places, self.settings.decimal_comma);
        self.spawn(ctx, move || Msg::QuickDocxDone(export::quick_docx(&engine, &text, places, comma)));
    }

    pub(super) fn open_in_browser(&mut self, ctx: &egui::Context) {
        let Ok(engine) = self.engine.clone() else { return };
        let text = self.d.editor.text.clone();
        let (places, comma) = (self.settings.decimal_places, self.settings.decimal_comma);
        self.set_status("Preparing report for the browser...");
        self.spawn(ctx, move || {
            let r = (|| {
                let dir = std::env::temp_dir().join("calcpad-gui-reports");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let target = dir.join(format!("report-{stamp}.html"));
                export::export(&engine, &text, places, comma, Format::Html, &target)?;
                export::open_with_default(&target).map_err(|e| e.to_string())?;
                Ok(target)
            })();
            Msg::BrowserReady(r)
        });
    }

    pub(super) fn handle_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::OpenPicked(paths) => {
                    self.dialog_busy = false;
                    for p in paths {
                        self.open_path(&p);
                    }
                }
                Msg::SavePicked(p, after) => {
                    self.dialog_busy = false;
                    if let Some(mut p) = p {
                        if p.extension().is_none() {
                            p.set_extension("cpd");
                        }
                        if self.write_to(&p) {
                            self.do_after(ctx, after);
                        }
                    }
                }
                Msg::ExportPicked(p, f) => {
                    self.dialog_busy = false;
                    if let Some(p) = p {
                        self.start_export(ctx, p, f);
                    }
                }
                Msg::ExportDone(r) => {
                    self.export_busy = false;
                    match r {
                        Ok(s) => self.set_status(s),
                        Err(e) => {
                            self.set_status("Export error.");
                            self.modal = Modal::Message { title: "Export failed".into(), text: e };
                        }
                    }
                }
                Msg::QuickDocxDone(r) => {
                    self.quick_busy = false;
                    match r {
                        Ok(target) => match export::open_document(&target) {
                            Ok(()) => self.set_status(format!("Exported and opening -> {}", target.display())),
                            Err(e) => self.set_status(format!("Saved -> {}; could not open: {e}", target.display())),
                        },
                        Err(e) => {
                            self.set_status(format!("Word export failed: {e}"));
                            self.modal = Modal::Message { title: "Word export failed".into(), text: e };
                        }
                    }
                }
                Msg::EnginePicked(p) => {
                    self.dialog_busy = false;
                    if let Some(p) = p {
                        self.settings.cli_path = p.display().to_string();
                        self.settings.engine_external = true;
                        self.redetect_engine();
                    }
                }
                Msg::BrowserReady(r) => match r {
                    Ok(p) => self.set_status(format!("Opened report in browser: {}", p.display())),
                    Err(e) => self.modal = Modal::Message { title: "Open in browser failed".into(), text: e },
                },
            }
        }
    }

    pub(super) fn redetect_engine(&mut self) {
        self.engine = engine::discover(self.settings.external_engine());
        self.save_settings();
        match &self.engine {
            Ok(e) => {
                let d = e.description.clone();
                self.set_status(format!("CLI: {d}"));
                self.schedule_calc(Duration::ZERO);
            }
            Err(h) => {
                let h = h.clone();
                self.d.preview.set_message("Calcpad engine not found", &h, false);
                self.set_status("Calcpad.Cli not found - see report pane.");
            }
        }
    }

    // ------------------------------------------------------------------ editing

    pub(super) fn format_current_line(&mut self) {
        let (a, b) = self.d.editor.current_line_range();
        let line: String = self.d.editor.text.chars().skip(a).take(b - a).collect();
        let formatted = expressions::format_calcpad_line(&line);
        if formatted != line {
            self.d.editor.replace_range(a, b, &formatted);
            self.after_edit();
        }
    }

    pub(super) fn after_edit(&mut self) {
        self.update_dirty();
        if self.settings.auto_refresh {
            self.schedule_calc(DEBOUNCE);
        }
    }

    pub(super) fn find(&mut self, backwards: bool) -> bool {
        if self.find_text.is_empty() {
            return false;
        }
        let (a, _) = self.d.editor.selection();
        let text = &self.d.editor.text;
        let res = if backwards {
            editor::find_ci(text, &self.find_text, a, true).or_else(|| editor::find_ci(text, &self.find_text, usize::MAX, true))
        } else {
            editor::find_ci(text, &self.find_text, a + 1, false).or_else(|| editor::find_ci(text, &self.find_text, 0, false))
        };
        match res {
            Some((s, e)) => {
                self.d.editor.select(s, e);
                self.d.editor.mark = Some((s, e));
                let line = self.d.editor.text.chars().take(s).filter(|&c| c == '\n').count() + 1;
                self.set_status(format!("Found: {} (line {line})", self.find_text));
                true
            }
            None => {
                self.d.editor.mark = None;
                self.set_status(format!("No match: {}", self.find_text));
                false
            }
        }
    }

    pub(super) fn replace_current(&mut self) {
        if self.find_text.is_empty() {
            return;
        }
        let (a, b) = self.d.editor.selection();
        let sel: String = self.d.editor.text.chars().skip(a).take(b - a).collect();
        if sel.to_lowercase() != self.find_text.to_lowercase() {
            self.find(false);
            return;
        }
        let rep = self.replace_text.clone();
        self.d.editor.replace_range(a, b, &rep);
        self.after_edit();
        self.set_status("Replaced");
        self.find(false);
    }

    pub(super) fn replace_all(&mut self) {
        if self.find_text.is_empty() {
            return;
        }
        let text = self.d.editor.text.clone();
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut count = 0;
        let mut from = 0usize;
        while let Some((s, e)) = editor::find_ci(&text, &self.find_text, from, false) {
            out.extend(&chars[from..s]);
            out.push_str(&self.replace_text);
            from = e;
            count += 1;
        }
        if count > 0 {
            out.extend(&chars[from..]);
            self.d.editor.replace_range(0, chars.len(), &out);
            self.d.editor.select(0, 0);
            self.d.editor.mark = None;
            self.after_edit();
        }
        self.set_status(format!("Replaced {count} occurrence(s)"));
    }

    pub(super) fn show_search(&mut self) {
        let sel = self.d.editor.selected_text();
        if !sel.is_empty() && !sel.contains('\n') {
            self.find_text = sel;
        }
        self.search_visible = true;
        self.search_focus = true;
    }

    pub(super) fn insert(&mut self, s: &str) {
        self.d.editor.insert_at_cursor(s);
        self.after_edit();
    }

    // ------------------------------------------------------------------ shortcuts

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let ca = Modifiers::COMMAND | Modifiers::ALT;
        let mut quick: Option<&'static str> = None;
        let mut actions: Vec<&'static str> = Vec::new();
        ctx.input_mut(|i| {
            for (k, sym) in data::QUICK_HOTKEYS {
                if let Some(key) = Key::from_name(&k.to_ascii_uppercase().to_string()) {
                    if i.consume_shortcut(&KeyboardShortcut::new(ca, key)) {
                        quick = Some(sym);
                    }
                }
            }
            if quick.is_some() {
                // AltGr on some layouts also produces text (e.g. µ); drop it.
                i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
            }
            let table: [(Modifiers, Key, &'static str); 19] = [
                (cs, Key::Tab, "prev_tab"),
                (cmd, Key::Tab, "next_tab"),
                (cmd, Key::T, "new_tab"),
                (cmd, Key::W, "close_tab"),
                (cs, Key::S, "save_as"),
                (cs, Key::F, "format"),
                (cs, Key::E, "quick_docx"),
                (cmd, Key::N, "new"),
                (cmd, Key::O, "open"),
                (cmd, Key::S, "save"),
                (cmd, Key::F, "find"),
                (cmd, Key::H, "find"),
                (cmd, Key::G, "symbols"),
                (cmd, Key::Comma, "settings"),
                (Modifiers::NONE, Key::F5, "calc"),
                (Modifiers::SHIFT, Key::F3, "find_prev"),
                (Modifiers::NONE, Key::F3, "find_next"),
                (Modifiers::NONE, Key::F1, "help"),
                (cmd, Key::Q, "quit"),
            ];
            for (m, k, name) in table {
                if i.consume_shortcut(&KeyboardShortcut::new(m, k)) {
                    actions.push(name);
                }
            }
        });
        if let Some(sym) = quick {
            self.insert(sym);
        }
        for a in actions {
            match a {
                "save_as" => self.show_save_dialog(ctx, After::Nothing),
                "format" => self.format_current_line(),
                "quick_docx" => self.quick_docx(ctx),
                "new" => self.open_new_window(),
                "new_tab" => self.new_tab(),
                "close_tab" => {
                    let id = self.d.id;
                    if self.d.dirty {
                        self.modal = Modal::Unsaved(After::CloseTab(id));
                    } else {
                        self.close_tab(id);
                    }
                }
                "next_tab" | "prev_tab" => self.cycle_tab(a == "next_tab"),
                "open" => self.request_open(ctx),
                "save" => self.save(ctx, After::Nothing),
                "find" => self.show_search(),
                "symbols" => {
                    self.symbols_open = true;
                    self.symbols_focus = true;
                }
                "settings" => self.settings_open = true,
                "calc" => self.run_calc(),
                "find_next" => {
                    self.find(false);
                }
                "find_prev" => {
                    self.find(true);
                }
                "help" => self.help_open = true,
                "quit" => {
                    self.close_confirmed.clear();
                    self.request_app_close(ctx);
                }
                _ => {}
            }
        }
    }
}
