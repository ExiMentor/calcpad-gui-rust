//! Modal dialogs, tool windows, window title and the screenshot mode.

use super::{setup_style, After, App, Modal, Msg};
use crate::data::{self, APP_TITLE};
use crate::engine::{self, Format};
use egui::{Color32, Key, RichText, ViewportCommand};
use std::time::{Duration, Instant};

impl App {
    pub(super) fn diagnostics(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("CalcpadEng {} (Rust, CalcpadCE engine)\n", data::APP_VERSION));
        s.push_str(&format!("Platform:  {} {}\n", std::env::consts::OS, std::env::consts::ARCH));
        s.push_str(&format!("Settings:  {}\n", self.settings_path.display()));
        match &self.engine {
            Ok(e) => {
                s.push_str(&format!("Engine:    {}\n", e.description));
                let t = Instant::now();
                match engine::run(e, "x = 6\ny = 7\nz = x*y\n", Format::Html, true) {
                    Ok(out) => {
                        let body = out.read_string().unwrap_or_default();
                        let verdict = if body.contains("42") { "OK, 6 * 7 = 42 found" } else { "UNCLEAR" };
                        s.push_str(&format!("Roundtrip: {verdict} ({} ms)\n", t.elapsed().as_millis()));
                    }
                    Err(err) => s.push_str(&format!("Roundtrip: FAILED: {err}\n")),
                }
            }
            Err(_) => s.push_str("Engine:    NOT FOUND\n"),
        }
        s.push_str("Fonts:\n");
        for f in &self.font_report {
            s.push_str(&format!("  {f}\n"));
        }
        s
    }

    fn modal_ui(&mut self, ctx: &egui::Context) {
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::None => {}
            Modal::Unsaved(after) => {
                let mut choice: Option<u8> = None;
                let (title, detail) = if after == After::Close {
                    ("Save changes before closing?", "Your unsaved edits will be lost otherwise.")
                } else {
                    ("Discard unsaved changes?", "The worksheet has unsaved edits.")
                };
                egui::Modal::new(egui::Id::new("unsaved-modal")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(title);
                    ui.add_space(4.0);
                    ui.label(detail);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            choice = Some(2);
                        }
                        if ui.button("Discard").clicked() {
                            choice = Some(0);
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            choice = Some(1);
                        }
                    });
                });
                match choice {
                    Some(0) => self.do_after(ctx, after),
                    Some(1) => {}
                    Some(_) => self.save(ctx, after),
                    None => self.modal = Modal::Unsaved(after),
                }
            }
            Modal::Recover(entries) => {
                let mut choice: Option<bool> = None;
                egui::Modal::new(egui::Id::new("recover-modal")).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.heading("Restore unsaved work?");
                    ui.add_space(4.0);
                    ui.label("CalcpadEng did not close normally. These worksheets had unsaved changes:");
                    ui.add_space(6.0);
                    for e in &entries {
                        let name = e.file.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| "[Untitled]".into());
                        let lines = e.text.lines().count();
                        ui.label(RichText::new(format!("• {name}  ({lines} lines)")).monospace());
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Restore").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            choice = Some(true);
                        }
                        if ui.button("Discard").clicked() {
                            choice = Some(false);
                        }
                    });
                });
                match choice {
                    Some(true) => self.restore_recovered(entries),
                    Some(false) => {
                        for e in &entries {
                            let _ = std::fs::remove_file(&e.path);
                        }
                    }
                    None => self.modal = Modal::Recover(entries),
                }
            }
            Modal::Message { title, text } => {
                let mut close = false;
                egui::Modal::new(egui::Id::new("message-modal")).show(ctx, |ui| {
                    ui.set_max_width(560.0);
                    ui.heading(&title);
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        ui.label(RichText::new(&text).monospace());
                    });
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
                        close = true;
                    }
                });
                if !close {
                    self.modal = Modal::Message { title, text };
                }
            }
        }
    }

    fn symbols_ui(&mut self, ctx: &egui::Context) {
        if !self.symbols_open {
            return;
        }
        let mut open = true;
        let mut insert: Option<String> = None;
        egui::Window::new("Insert symbol")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.symbols_query)
                        .hint_text("Search symbol (name, symbol or `trigger)")
                        .desired_width(330.0),
                );
                if self.symbols_focus {
                    r.request_focus();
                    self.symbols_focus = false;
                }
                let q = self.symbols_query.to_lowercase();
                let q = q.trim();
                let matches: Vec<&(&str, &str, &str)> = data::GREEK_TABLE
                    .iter()
                    .chain(data::SYMBOL_TABLE.iter())
                    .filter(|(ch, name, trig)| q.is_empty() || name.to_lowercase().contains(q) || ch.contains(q) || trig.contains(q))
                    .collect();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Some(m) = matches.first() {
                        insert = Some(m.0.to_string());
                    }
                }
                ui.add_space(4.0);
                egui::Grid::new("symbol-grid").spacing([4.0, 4.0]).show(ui, |ui| {
                    for (i, (ch, name, trig)) in matches.iter().enumerate() {
                        let tip = if trig.is_empty() { name.to_string() } else { format!("{name}   {trig}") };
                        if ui.add_sized([40.0, 30.0], egui::Button::new(RichText::new(*ch).size(17.0))).on_hover_text(tip).clicked() {
                            insert = Some(ch.to_string());
                        }
                        if i % 8 == 7 {
                            ui.end_row();
                        }
                    }
                });
                if matches.is_empty() {
                    ui.label(RichText::new("No symbol found.").weak());
                }
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            open = false;
            self.d.editor.focus();
        }
        if let Some(s) = insert {
            self.insert(&s);
        }
        self.symbols_open = open;
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Settings").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            ui.heading("Calculation engine");
            match &self.engine {
                Ok(e) => {
                    let what = match e.source {
                        engine::Source::Bundled => "Bundled engine".to_string(),
                        other => format!("{} engine", other.label()),
                    };
                    ui.label(RichText::new(format!("✔ {what} {}", e.version_text())).color(Color32::from_rgb(0x22, 0x99, 0x44)));
                    ui.label(RichText::new(e.file().display().to_string()).small().weak());
                }
                Err(_) => {
                    ui.label(RichText::new("✖ Not found").color(Color32::from_rgb(0xcc, 0x33, 0x33)));
                }
            };
            egui::CollapsingHeader::new("Advanced: external engine")
                .default_open(self.settings.engine_external)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Normally not needed: the engine shipped with this program is used automatically. For engine development, choose another engine here or set CALCPAD_CLI.")
                            .small()
                            .weak(),
                    );
                    if ui.checkbox(&mut self.settings.engine_external, "Use an external engine instead of the bundled one").changed() {
                        self.redetect_engine();
                    }
                    ui.add_enabled_ui(self.settings.engine_external, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Engine file:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.settings.cli_path)
                                    .hint_text("Cli, Cli.exe or Cli.dll")
                                    .desired_width(240.0),
                            );
                            if ui.button("Browse…").clicked() && !self.dialog_busy {
                                self.dialog_busy = true;
                                let dir = self.last_dir();
                                self.spawn(ctx, move || {
                                    Msg::EnginePicked(
                                        rfd::FileDialog::new()
                                            .set_title("Choose a CalcpadCE engine (Cli, Cli.exe or Cli.dll)")
                                            .set_directory(dir)
                                            .pick_file(),
                                    )
                                });
                            }
                        });
                    });
                    if ui.button("Detect again").clicked() {
                        self.redetect_engine();
                    }
                });
            ui.add_space(8.0);
            self.calc_switches_ui(ui);
            ui.add_space(8.0);
            ui.heading("Report");
            let mut changed = false;
            changed |= ui
                .checkbox(&mut self.settings.keep_small_values, "Keep small values readable")
                .on_hover_text("With fixed decimal places, show e.g. 0.0002209 as calculated instead of 0.000")
                .changed();
            if ui.checkbox(&mut self.settings.follow_cursor, "Report follows the editor cursor").changed() {
                self.save_settings();
            }
            changed |= ui.checkbox(&mut self.settings.decimal_comma, "Decimal comma").changed();
            if ui.checkbox(&mut self.settings.auto_refresh, "Auto-refresh while typing").changed() {
                self.save_settings();
            }
            if ui.checkbox(&mut self.settings.dark_preview, "Dark mode").changed() {
                setup_style(ctx, self.settings.dark_preview);
                self.save_settings();
                self.recalc_all();
            }
            if changed {
                self.save_settings();
                self.run_calc();
            }
            ui.add_space(8.0);
            ui.heading("Editor");
            if ui.checkbox(&mut self.settings.word_wrap, "Wrap long lines (Alt+Z)").changed() {
                self.save_settings();
            }
            if ui.checkbox(&mut self.settings.outline_visible, "Show outline: headings and variables (Ctrl+Shift+O)").changed() {
                self.save_settings();
            }
            ui.add_space(8.0);
            self.page_settings_ui(ui);
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Settings file: {}", self.settings_path.display())).small().weak());
        });
        if !open {
            self.save_settings();
        }
        self.settings_open = open;
    }

    fn help_ui(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        egui::Window::new("Keyboard shortcuts").open(&mut self.help_open).collapsible(false).resizable(false).show(ctx, |ui| {
            egui::Grid::new("shortcut-grid").striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
                for (k, d) in [
                    ("Ctrl+T", "New tab"),
                    ("Ctrl+W", "Close tab"),
                    ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
                    ("Drag a tab out of the window", "Open it in its own window"),
                    ("Drag a tab onto another window", "Add it to that window's tabs"),
                    ("Drag a tab inside the window", "Reorder or split side by side"),
                    ("Ctrl+N", "New window"),
                    ("Ctrl+O", "Open worksheet"),
                    ("Ctrl+S / Ctrl+Shift+S", "Save / Save As"),
                    ("F5", "Calculate"),
                    ("Ctrl+F, Ctrl+H", "Find / Replace"),
                    ("Enter / Shift+Enter, F3 / Shift+F3", "Next / previous match"),
                    ("Esc", "Close search, symbol window or completion"),
                    ("Ctrl+G", "Insert symbol"),
                    ("Ctrl+Shift+F", "Format current line"),
                    ("Ctrl+Shift+E", "Quick export Word + open"),
                    ("Ctrl+P", "Print the report (browser print dialog)"),
                    ("Ctrl+Shift+P", "Export PDF"),
                    ("Ctrl+Enter", "Calculate and show the cursor line in the report"),
                    ("Alt+Z", "Wrap long lines on/off"),
                    ("Ctrl+Shift+O", "Outline: headings and variables"),
                    ("F4", "Input form on/off (only ? fields editable)"),
                    ("F6", "Variables panel: global variables, BOM import"),
                    ("F7", "Formula library: electrical formulas, own formulas, insert into worksheet or #algebra block"),
                    ("Ctrl+Alt+O/M/P/A/B/D/T/L/S/G", "Ω μ π α β δ τ λ σ γ"),
                    ("Tab, ↑ ↓", "Accept / choose completion"),
                    ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
                    ("Ctrl+wheel", "Zoom editor or report"),
                    ("Ctrl+Plus / Ctrl+Minus / Ctrl+0", "Zoom the whole window"),
                    ("Click a report line number", "Jump to that editor line"),
                    ("Ctrl+,", "Settings"),
                ] {
                    ui.label(RichText::new(k).monospace());
                    ui.label(d);
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{APP_TITLE} {} · native Rust", data::APP_VERSION)).small().weak());
        });
    }

    /// Number field, angle unit and substitution (as in Calcpad's window).
    pub(super) fn calc_switches_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Calculation");
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Numbers:");
            changed |= ui.radio_value(&mut self.settings.calc_complex, false, "Real").changed();
            changed |= ui.radio_value(&mut self.settings.calc_complex, true, "Complex").changed();
        });
        ui.horizontal(|ui| {
            ui.label("Angles:");
            changed |= ui.radio_value(&mut self.settings.calc_angle, 0, "Degrees").changed();
            changed |= ui.radio_value(&mut self.settings.calc_angle, 1, "Radians").changed();
            changed |= ui.radio_value(&mut self.settings.calc_angle, 2, "Grades").changed();
        });
        changed |= ui
            .checkbox(&mut self.settings.calc_substitute, "Substitute values into formulas")
            .on_hover_text("Show formulas with the variables' values filled in (M = q·L²/8 = 12·6²/8 = 54)")
            .changed();
        if changed {
            self.save_settings();
            self.recalc_all();
        }
    }

    /// Page layout, header and footer of PDF, HTML and printed reports.
    pub(super) fn page_settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Report pages (PDF, HTML, print)");
        let mut changed = false;
        egui::Grid::new("page-settings").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label("Paper:");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("page-size").selected_text(self.settings.report_page_size.clone()).show_ui(ui, |ui| {
                    for p in crate::report::PAGE_SIZES {
                        changed |= ui.selectable_value(&mut self.settings.report_page_size, (*p).to_string(), *p).changed();
                    }
                });
                changed |= ui.checkbox(&mut self.settings.report_landscape, "Landscape").changed();
            });
            ui.end_row();
            ui.label("Margins:");
            changed |= ui.add(egui::DragValue::new(&mut self.settings.report_margin_mm).range(5.0..=50.0).speed(0.5).suffix(" mm")).changed();
            ui.end_row();
            ui.label("Header:");
            changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.report_header).desired_width(260.0).hint_text("{title}")).changed();
            ui.end_row();
            ui.label("Footer:");
            changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.report_footer).desired_width(260.0).hint_text("{date}")).changed();
            ui.end_row();
            ui.label("");
            changed |= ui.checkbox(&mut self.settings.report_page_numbers, "Page numbers (Page n of m)").changed();
            ui.end_row();
        });
        ui.label(RichText::new("{title} = first heading of the worksheet, {date} = today, {file} = file name. Leave empty for none.").small().weak());
        if changed {
            self.save_settings();
        }
    }

    fn page_setup_ui(&mut self, ctx: &egui::Context) {
        if !self.page_setup_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Page setup").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            self.page_settings_ui(ui);
        });
        if !open {
            self.save_settings();
        }
        self.page_setup_open = open;
    }

    fn doctor_ui(&mut self, ctx: &egui::Context) {
        let Some(text) = self.doctor_text.clone() else { return };
        let mut open = true;
        egui::Window::new("Diagnostics").open(&mut open).collapsible(false).show(ctx, |ui| {
            ui.label(RichText::new(&text).monospace());
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(text.clone());
            }
        });
        if !open {
            self.doctor_text = None;
        }
    }

    pub(super) fn windows(&mut self, ctx: &egui::Context) {
        // A dialog belongs to the window it was opened in.
        if matches!(self.modal, Modal::None) {
            self.modal_win = None;
        } else if self.modal_win.is_none_or(|w| self.win_index(w).is_none()) {
            self.modal_win = Some(self.cur_win);
        }
        if self.modal_win == Some(self.cur_win) {
            self.modal_ui(ctx);
        }
        if self.is_tool_window() {
            self.symbols_ui(ctx);
            self.settings_ui(ctx);
            self.page_setup_ui(ctx);
            self.bom_wizard_ui(ctx);
            self.formulas_ui(ctx);
            self.help_ui(ctx);
            self.doctor_ui(ctx);
        }
    }

    pub(super) fn update_title(&mut self, ctx: &egui::Context) {
        let name = self.d.name();
        let tabs = super::multiwin::dock_tabs(&self.dock).len().max(1);
        let name = if tabs > 1 { format!("{name} (+{} tabs)", tabs - 1) } else { name };
        let title = format!("{}{} - {}", if self.d.dirty { "• " } else { "" }, name, APP_TITLE);
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// `--screenshot`: draw ~120 frames (and wait for the first result), save a PNG, quit.
    pub(super) fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        let waited = self.started.elapsed() > Duration::from_secs(20);
        let ready = self.frames >= 120 && (self.d.had_result || self.engine.is_err() || waited) && !self.d.calc.is_busy();
        if ready && !self.screenshot_requested {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                let _ = std::fs::create_dir_all(parent);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|i| i.save(&path)) {
                Some(Ok(())) => {
                    eprintln!("Screenshot saved to {}", path.display());
                    // One-line summary for automated start-up tests.
                    match &self.engine {
                        Ok(e) => eprintln!("Engine: {} {} | Status: {}", e.source.label(), e.version_text(), self.status),
                        Err(_) => eprintln!("Engine: NOT FOUND | Status: {}", self.status),
                    }
                }
                Some(Err(e)) => eprintln!("Screenshot failed: {e}"),
                None => eprintln!("Screenshot failed: bad image size"),
            }
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
