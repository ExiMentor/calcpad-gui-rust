//! The BOM import window: file and worksheet, column mapping, preview of the
//! recognised parts and variables, warnings, the changes against the current
//! variables (re-import), and the reader's confirmation. Nothing changes in
//! the worksheet until "Import" is pressed.

use crate::bom::{self, table::Table, Change, Choices, Column, Correction, Mapping, Plan, Row};
use crate::globals::{Globals, PartKind};
use egui::{Color32, RichText};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct BomWizard {
    /// Worksheet (tab) the import is for.
    pub doc_id: u64,
    pub path: PathBuf,
    pub table: Table,
    pub sheet: usize,
    pub mapping: Mapping,
    /// The reader's corrections per BOM row (file line).
    pub corrections: HashMap<usize, Correction>,
    pub bom_name: String,
    pub choices: Choices,
    pub imported_at: String,
    // Results of the current settings.
    rows: Vec<Row>,
    plan: Plan,
    warnings: Vec<String>,
    error: Option<String>,
    dirty: bool,
}

/// What the window wants after a frame.
pub enum WizardResult {
    Open,
    Cancel,
    Import(Globals, String),
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let t = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", t / 3600, (t % 3600) / 60)
}

impl BomWizard {
    /// Read the file and prepare the first view. `existing`: the worksheet's globals.
    pub fn open(doc_id: u64, path: PathBuf, existing: &Globals) -> Result<Self, String> {
        let table = bom::table::read_file(&path)?;
        // Prefer a sheet with a recognisable header, else the first non-empty one.
        let sheet = (0..table.sheets.len())
            .find(|&i| bom::auto_mapping(&table.sheets[i]).header_row.is_some())
            .or_else(|| (0..table.sheets.len()).find(|&i| !table.sheets[i].rows.is_empty()))
            .unwrap_or(0);
        let mapping = bom::auto_mapping(&table.sheets[sheet]);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "BOM".into());
        // Re-import: when the worksheet already has exactly one BOM, update it.
        let mut boms: Vec<String> = existing.components.iter().map(|c| c.bom.clone()).collect();
        boms.sort();
        boms.dedup();
        let bom_name = if boms.len() == 1 { boms[0].clone() } else { stem };
        let mut w = BomWizard {
            doc_id,
            path,
            table,
            sheet,
            mapping,
            corrections: HashMap::new(),
            bom_name,
            choices: Choices::default(),
            imported_at: now_iso(),
            rows: Vec::new(),
            plan: Plan::default(),
            warnings: Vec::new(),
            error: None,
            dirty: true,
        };
        w.refresh(existing);
        Ok(w)
    }

    fn refresh(&mut self, existing: &Globals) {
        self.dirty = false;
        self.error = None;
        let sheet = &self.table.sheets[self.sheet];
        // Parts imported before keep the kind chosen then (e.g. Zener Diode), unless changed here.
        let mut effective = self.corrections.clone();
        let mut parsed = bom::parse_rows(sheet, &self.mapping, &effective);
        if let Ok(rows) = &parsed {
            let mut again = false;
            for r in rows {
                if effective.get(&r.line).and_then(|c| c.kind).is_some() {
                    continue;
                }
                if let Some(k) = r.designators.first().and_then(|d| existing.component(&self.bom_name, d)).and_then(|c| c.kind) {
                    if k != r.kind {
                        effective.entry(r.line).or_default().kind = Some(k);
                        again = true;
                    }
                }
            }
            if again {
                parsed = bom::parse_rows(sheet, &self.mapping, &effective);
            }
        }
        match parsed {
            Ok(rows) => {
                let file = self.path.display().to_string();
                let (parts, mut warnings) = bom::parts(&rows, &self.bom_name, &file, &self.imported_at);
                let mut all: Vec<String> = rows.iter().flat_map(|r| r.warnings.clone()).collect();
                all.append(&mut warnings);
                self.plan = bom::plan(existing, &self.bom_name, parts);
                all.extend(self.plan.blocked.clone());
                self.warnings = all;
                self.rows = rows;
            }
            Err(e) => {
                self.error = Some(e);
                self.rows.clear();
                self.plan = Plan::default();
                self.warnings.clear();
            }
        }
        // Choices only for what exists now.
        let removed = self.plan.removed.clone();
        self.choices.remove.retain(|d| removed.contains(d));
        let names: Vec<String> = self.plan.conflicts.iter().map(|c| c.name.clone()).collect();
        self.choices.take_bom.retain(|n| names.contains(n));
    }

    fn column_name(&self, i: usize) -> String {
        let letter = if i < 26 { ((b'A' + i as u8) as char).to_string() } else { format!("#{}", i + 1) };
        let sheet = &self.table.sheets[self.sheet];
        match self.mapping.header_row.and_then(|h| sheet.rows.get(h)).and_then(|r| r.get(i)) {
            Some(h) if !h.is_empty() => format!("{letter}: {h}"),
            _ => {
                let sample = sheet.rows.get(self.mapping.first_data_row()).and_then(|r| r.get(i)).cloned().unwrap_or_default();
                format!("{letter} (e.g. {sample})")
            }
        }
    }

    /// Draw the window. `existing` are the target worksheet's globals.
    pub fn ui(&mut self, ctx: &egui::Context, existing: &Globals) -> WizardResult {
        if self.dirty {
            self.refresh(existing);
        }
        let mut result = WizardResult::Open;
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new("Import BOM")
            .id(egui::Id::new("bom-wizard"))
            .open(&mut open)
            .collapsible(false)
            // Follows the program window, so it always fits (also small windows).
            .fixed_size([(screen.width() - 40.0).clamp(300.0, 1000.0), (screen.height() - 80.0).clamp(240.0, 820.0)])
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("bom-wizard-scroll").auto_shrink([false, false]).show(ui, |ui| self.contents(ui, &mut result));
            });
        if !open {
            result = WizardResult::Cancel;
        }
        if let WizardResult::Import(..) = &result {
            // Built from the current plan and choices in one step.
            let g = bom::apply(existing, &self.plan, &self.choices);
            let n_add = self.plan.count(|c| *c == Change::Added);
            let n_mod = self.plan.count(|c| matches!(c, Change::Modified(_)));
            let n_rem = self.choices.remove.len();
            return WizardResult::Import(g, format!("BOM imported: {n_add} added, {n_mod} updated, {n_rem} removed."));
        }
        result
    }

    fn contents(&mut self, ui: &mut egui::Ui, result: &mut WizardResult) {
        let mut changed = false;
        // 1-2: file, format, worksheet, header row.
        ui.heading("1  File");
        ui.label(RichText::new(self.path.display().to_string()).monospace());
        ui.label(RichText::new(&self.table.format).weak());
        ui.horizontal_wrapped(|ui| {
            if self.table.sheets.len() > 1 {
                ui.label("Worksheet:");
                let current = self.table.sheets[self.sheet].name.clone();
                egui::ComboBox::from_id_salt("bom-sheet").selected_text(current).show_ui(ui, |ui| {
                    for (i, s) in self.table.sheets.iter().enumerate() {
                        if ui.selectable_label(i == self.sheet, format!("{} ({} rows)", s.name, s.rows.len())).clicked() && i != self.sheet {
                            self.sheet = i;
                            self.mapping = bom::auto_mapping(&self.table.sheets[i]);
                            self.corrections.clear();
                            changed = true;
                        }
                    }
                });
            }
            let mut has_header = self.mapping.header_row.is_some();
            if ui.checkbox(&mut has_header, "First row with headers:").changed() {
                self.mapping.header_row = if has_header { Some(0) } else { None };
                changed = true;
            }
            if let Some(h) = self.mapping.header_row.as_mut() {
                let mut row = *h + 1;
                if ui.add(egui::DragValue::new(&mut row).range(1..=self.table.sheets[self.sheet].rows.len().max(1))).changed() {
                    *h = row - 1;
                    changed = true;
                }
            }
            ui.label(RichText::new(format!("{} rows", self.table.sheets[self.sheet].rows.len())).weak());
        });
        ui.add_space(6.0);

        // 3: column mapping.
        ui.heading("2  Columns");
        ui.label(RichText::new("Recognised automatically; change any column here. * = required.").weak());
        let ncols = self.table.sheets[self.sheet].rows.iter().map(Vec::len).max().unwrap_or(0);
        egui::Grid::new("bom-mapping").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
            for (k, c) in Column::ALL.into_iter().enumerate() {
                ui.label(c.label());
                let current = self.mapping.col(c).map(|i| self.column_name(i)).unwrap_or_else(|| "— not used —".into());
                egui::ComboBox::from_id_salt(("bom-col", k)).selected_text(current).width(210.0).show_ui(ui, |ui| {
                    if ui.selectable_label(self.mapping.col(c).is_none(), "— not used —").clicked() {
                        self.mapping.columns.remove(&c);
                        changed = true;
                    }
                    for i in 0..ncols {
                        let name = self.column_name(i);
                        if ui.selectable_label(self.mapping.col(c) == Some(i), name).clicked() {
                            self.mapping.columns.insert(c, i);
                            changed = true;
                        }
                    }
                });
                if k % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(6.0);
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(Color32::from_rgb(0xcc, 0x33, 0x33)).strong());
        }

        // 4: preview.
        ui.heading("3  Parts and variables");
        let usable: Vec<&Row> = self.rows.iter().filter(|r| r.usable()).collect();
        let ignored = self.rows.iter().filter(|r| r.kind == PartKind::Other).count();
        ui.label(format!(
            "{} rows: {} imported ({} parts), {} ignored (not R, C, L or D). Change the kind of a row to correct its classification.",
            self.rows.len(),
            usable.len(),
            usable.iter().map(|r| r.designators.len()).sum::<usize>(),
            ignored
        ));
        ui.label(RichText::new("Correct designators, kind, value, unit, tolerance and description directly in the table; the variables update at once. The BOM value column shows what the file says.").weak());
        let widths = [40.0, 110.0, 120.0, 100.0, 70.0, 60.0, 100.0, 150.0, 320.0];
        let red = Color32::from_rgb(0xcc, 0x33, 0x33);
        egui::ScrollArea::horizontal().id_salt("bom-prev-h").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (w, h) in widths.iter().zip(["Row", "Designators", "Kind", "BOM value", "Value", "Unit", "Tolerance", "Description", "Variables"]) {
                    ui.add_sized([*w, 18.0], egui::Label::new(RichText::new(h).strong()));
                }
            });
            egui::ScrollArea::vertical().id_salt("bom-prev-v").max_height(260.0).min_scrolled_height(170.0).auto_shrink([false, true]).show_rows(ui, 26.0, self.rows.len(), |ui, range| {
                for i in range {
                    let r = self.rows[i].clone();
                    let corr = self.corrections.get(&r.line).cloned().unwrap_or_default();
                    let mut edit: Option<Box<dyn FnOnce(&mut Correction)>> = None;
                    ui.horizontal(|ui| {
                        let bad = !r.warnings.is_empty();
                        ui.add_sized([widths[0], 22.0], egui::Label::new(RichText::new(r.line.to_string()).weak()));
                        // Text field for one corrected value; returns the new text when changed.
                        let field = |ui: &mut egui::Ui, key: &str, w: f32, mut text: String, hint: RichText| -> Option<String> {
                            let resp = ui.add_sized([w, 22.0], egui::TextEdit::singleline(&mut text).id(egui::Id::new(("bom-edit", r.line, key))).hint_text(hint));
                            resp.changed().then_some(text)
                        };
                        let des = corr.designators.clone().unwrap_or_else(|| r.designators.join(", "));
                        if let Some(t) = field(ui, "des", widths[1], des, RichText::new("missing").color(red)) {
                            edit = Some(Box::new(move |c| c.designators = Some(t)));
                        }
                        let mut kind = r.kind;
                        egui::ComboBox::from_id_salt(("bom-kind", r.line)).selected_text(if r.uncertain && corr.kind.is_none() { format!("{} ?", kind.label()) } else { kind.label().to_string() }).width(widths[2] - 8.0).show_ui(ui, |ui| {
                            for k in PartKind::ALL {
                                ui.selectable_value(&mut kind, k, k.label());
                            }
                        });
                        if kind != r.kind {
                            edit = Some(Box::new(move |c| c.kind = Some(kind)));
                        }
                        ui.add_sized([widths[3], 22.0], egui::Label::new(&r.value_text).truncate()).on_hover_text(format!("In the BOM: {}", r.value_text));
                        match r.kind {
                            PartKind::Resistor | PartKind::Capacitor | PartKind::Inductor => {
                                let missing = RichText::new("missing").color(red);
                                let v = corr.value.clone().unwrap_or_else(|| r.value.as_ref().map(|q| crate::globals::fmt_num(q.value)).unwrap_or_default());
                                if let Some(t) = field(ui, "value", widths[4], v, if r.value.is_none() { missing.clone() } else { RichText::new("") }) {
                                    edit = Some(Box::new(move |c| c.value = Some(t)));
                                }
                                let u = corr.unit.clone().unwrap_or_else(|| r.value.as_ref().map(|q| q.unit.clone()).unwrap_or_default());
                                let uh = if r.value.is_none() { RichText::new(r.kind.base_unit()).color(red) } else { RichText::new(r.kind.base_unit()) };
                                if let Some(t) = field(ui, "unit", widths[5], u, uh) {
                                    edit = Some(Box::new(move |c| c.unit = Some(t)));
                                }
                                let tol = corr.tolerance.clone().unwrap_or_else(|| r.tolerance_text.clone());
                                if let Some(t) = field(ui, "tol", widths[6], tol, RichText::new("none")) {
                                    edit = Some(Box::new(move |c| c.tolerance = Some(t)));
                                }
                            }
                            PartKind::Diode | PartKind::Zener => {
                                let n = r.params.len();
                                ui.allocate_ui(egui::vec2(widths[4] + widths[5] + widths[6] + 16.0, 22.0), |ui| {
                                    ui.menu_button(format!("Parameters ({n})…"), |ui| {
                                        ui.label(RichText::new("Only values you know; empty fields create no variable.").small().weak());
                                        egui::Grid::new(("bom-params", r.line)).num_columns(3).show(ui, |ui| {
                                            for (suffix, base, label) in bom::diode_params(r.kind) {
                                                ui.label(*label);
                                                let cur = corr.params.get(*suffix).cloned().unwrap_or_else(|| r.params.iter().find(|p| p.0 == *suffix).map(|p| p.2.clone()).unwrap_or_default());
                                                let mut text = cur.clone();
                                                ui.add(egui::TextEdit::singleline(&mut text).id(egui::Id::new(("bom-param", r.line, *suffix))).desired_width(80.0).hint_text(*base));
                                                if text != cur {
                                                    let key = suffix.to_string();
                                                    edit = Some(Box::new(move |c| {
                                                        c.params.insert(key, text);
                                                    }));
                                                }
                                                ui.label(RichText::new(format!("{}_{suffix}", r.designators.first().map(|d| bom::variable_name(d)).unwrap_or_default())).monospace().weak());
                                                ui.end_row();
                                            }
                                        });
                                    });
                                });
                            }
                            PartKind::Other => {
                                ui.add_sized([widths[4] + widths[5] + widths[6] + 16.0, 22.0], egui::Label::new(RichText::new("ignored").weak()));
                            }
                        }
                        let desc = corr.description.clone().unwrap_or_else(|| r.meta.description.clone());
                        if let Some(t) = field(ui, "desc", widths[7], desc, RichText::new("")) {
                            edit = Some(Box::new(move |c| c.description = Some(t)));
                        }
                        let vars = preview_vars(&r);
                        let mut t = RichText::new(&vars);
                        if bad {
                            t = t.color(Color32::from_rgb(0xc0, 0x70, 0x00));
                        }
                        ui.add_sized([widths[8], 22.0], egui::Label::new(t).truncate()).on_hover_text(if bad { r.warnings.join("\n") } else { vars.clone() });
                    });
                    if let Some(f) = edit {
                        f(self.corrections.entry(r.line).or_default());
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(6.0);

        // 5: warnings.
        ui.heading(format!("4  Warnings ({})", self.warnings.len()));
        if self.warnings.is_empty() {
            ui.label(RichText::new("No problems found.").weak());
        } else {
            egui::ScrollArea::vertical().id_salt("bom-warn").max_height(120.0).show(ui, |ui| {
                for w in &self.warnings {
                    ui.label(RichText::new(w).color(Color32::from_rgb(0xc0, 0x70, 0x00)));
                }
            });
        }
        ui.add_space(6.0);

        // 6: changes and confirmation.
        ui.heading("5  Changes");
        ui.horizontal_wrapped(|ui| {
            ui.label("BOM name:");
            if ui.add(egui::TextEdit::singleline(&mut self.bom_name).desired_width(180.0)).on_hover_text("Parts are matched by designator within this BOM when it is imported again.").changed() {
                changed = true;
            }
        });
        let added = self.plan.count(|c| *c == Change::Added);
        let modified: Vec<String> = self
            .plan
            .parts
            .iter()
            .filter_map(|(p, c)| if let Change::Modified(d) = c { Some(format!("{}: {}", p.component.designator, d.join(", "))) } else { None })
            .collect();
        let unchanged = self.plan.count(|c| *c == Change::Unchanged);
        ui.label(format!("{added} added · {} changed · {unchanged} unchanged · {} no longer in the BOM", modified.len(), self.plan.removed.len()));
        if !modified.is_empty() {
            egui::CollapsingHeader::new(format!("Changed parts ({})", modified.len())).id_salt("bom-mod").show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("bom-mod-s").max_height(120.0).show(ui, |ui| {
                    for m in &modified {
                        ui.label(m);
                    }
                });
            });
        }
        if !self.plan.removed.is_empty() {
            egui::CollapsingHeader::new(format!("Parts no longer in the BOM ({}) - kept unless you tick them", self.plan.removed.len())).id_salt("bom-rem").default_open(true).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("bom-rem-s").max_height(120.0).show(ui, |ui| {
                    for d in self.plan.removed.clone() {
                        let mut del = self.choices.remove.contains(&d);
                        if ui.checkbox(&mut del, format!("Remove {d} and its variables")).changed() {
                            if del {
                                self.choices.remove.insert(d);
                            } else {
                                self.choices.remove.remove(&d);
                            }
                        }
                    }
                });
            });
        }
        if !self.plan.conflicts.is_empty() {
            egui::CollapsingHeader::new(RichText::new(format!("Changed by hand ({}) - choose which value to keep", self.plan.conflicts.len())).color(Color32::from_rgb(0xc0, 0x70, 0x00)))
                .id_salt("bom-conf")
                .default_open(true)
                .show(ui, |ui| {
                    for c in self.plan.conflicts.clone() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&c.name).monospace());
                            let mut take = self.choices.take_bom.contains(&c.name);
                            ui.radio_value(&mut take, false, format!("keep mine ({})", c.mine));
                            ui.radio_value(&mut take, true, format!("use the BOM ({})", c.bom));
                            if take {
                                self.choices.take_bom.insert(c.name.clone());
                            } else {
                                self.choices.take_bom.remove(&c.name);
                            }
                        });
                    }
                });
        }
        ui.label(RichText::new("Manual variables are never changed by an import.").weak());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let can = self.error.is_none() && (!self.plan.parts.is_empty() || !self.choices.remove.is_empty());
            let n = self.plan.parts.len();
            if ui.add_enabled(can, egui::Button::new(RichText::new(format!("Import {n} part(s)")).strong())).clicked() {
                *result = WizardResult::Import(Globals::default(), String::new());
            }
            if ui.button("Cancel").clicked() {
                *result = WizardResult::Cancel;
            }
        });
        if changed {
            self.dirty = true;
            ui.ctx().request_repaint();
        }
    }
}

/// Variables a preview row will create.
fn preview_vars(r: &Row) -> String {
    if !r.warnings.is_empty() && !r.usable() {
        return r.warnings.first().cloned().unwrap_or_default();
    }
    if !r.usable() {
        return String::new();
    }
    let first = r.designators.first().map(|d| bom::variable_name(d)).unwrap_or_default();
    let more = if r.designators.len() > 1 { format!(" (+{} more parts)", r.designators.len() - 1) } else { String::new() };
    match (&r.value, &r.tolerance) {
        (Some(q), Some(t)) => format!("{first} = {}, {first}_min/_max = {}{more}", q.describe(), bom::limits_text(q, t)),
        (Some(q), None) => format!("{first} = {} (no tolerance given){more}", q.describe()),
        (None, _) if r.params.is_empty() && r.kind.is_diode() => format!("{} - part data kept, no values{more}", r.designators.first().cloned().unwrap_or_default()),
        (None, _) if r.params.is_empty() => format!("{first}: value missing{more}"),
        (None, _) => {
            let p: Vec<String> = r.params.iter().map(|(s, q, _)| format!("{first}_{s} = {}", q.describe())).collect();
            format!("{}{more}", p.join(", "))
        }
    }
}
