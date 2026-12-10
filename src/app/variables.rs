//! The Variables panel of a worksheet: global input variables (manual and
//! BOM), their generated tolerance limits, and the worksheet's own variables
//! for inspection; plus the dialog for creating and editing globals and the
//! list of imported BOM parts.

use super::doc::Doc;
use crate::globals::{fmt_num, plain_number, source_label, validate_name, GlobalVar, Globals, Origin, PartKind, VarType};
use egui::{Align, Color32, Layout, RichText, Sense};
use std::collections::HashMap;

/// What the panel asks the window to do.
pub enum PanelAction {
    ImportBom,
    Status(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum SourceFilter {
    #[default]
    All,
    Manual,
    Bom,
    Worksheet,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Variables,
    Parts,
}

#[derive(Clone, Default)]
struct EditForm {
    /// 0 = a new variable.
    id: u64,
    name: String,
    value: String,
    unit: String,
    tolerance: String,
    description: String,
    error: Option<String>,
    focus: bool,
}

#[derive(Clone, Default)]
struct PanelState {
    search: String,
    filter: SourceFilter,
    descending: bool,
    view: View,
    edit: Option<EditForm>,
    info: Option<u64>,
    confirm_delete: Option<u64>,
    comp_edit: Option<CompEdit>,
}

/// Editing an imported part: its kind (incl. Zener Diode) and, for diodes,
/// the electrical parameters (stored as BOM variables `<part>_<suffix>`).
#[derive(Clone, Default)]
struct CompEdit {
    bom: String,
    designator: String,
    kind: Option<PartKind>,
    params: std::collections::BTreeMap<String, String>,
    error: Option<String>,
}

/// What a table row shows.
#[derive(Clone)]
struct RowView {
    name: String,
    value: String,
    unit: String,
    kind: VarType,
    source: String,
    description: String,
    target: Target,
    conflict: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Global(u64),
    Limit(u64),
    Worksheet(usize),
}

/// `4.465kΩ` → (`4.465`, `kΩ`).
pub fn split_value(s: &str) -> (String, String) {
    let s = s.trim();
    let mut end = 0;
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let exp = (c == 'e' || c == 'E') && i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(|n| n.is_ascii_digit() || *n == '-' || *n == '+');
        if c.is_ascii_digit() || c == '.' || c == ',' || c == '-' || c == '+' || c == ' ' || c == '\u{a0}' || exp || c == '(' || c == ')' || c == 'i' && i > 0 {
            i += 1;
            end = i;
        } else {
            break;
        }
    }
    let num: String = b[..end].iter().collect::<String>().trim().to_string();
    let unit: String = b[end..].iter().collect::<String>().trim().to_string();
    (num, unit)
}

/// Unit → kind of part, for checking absolute tolerances of manual variables.
fn kind_of_unit(unit: &str) -> PartKind {
    match unit.chars().last() {
        Some('Ω') => PartKind::Resistor,
        Some('F') => PartKind::Capacitor,
        Some('H') => PartKind::Inductor,
        _ => PartKind::Other,
    }
}

fn rows(doc: &Doc) -> (Vec<RowView>, Vec<String>) {
    let g = &doc.globals;
    let ws = crate::outline::parse(&doc.editor.text);
    let ws_lines: HashMap<&str, &crate::outline::Definition> = ws.definitions.iter().filter(|d| d.params.is_empty()).map(|d| (d.name.as_str(), d)).collect();
    let mut diag = Vec::new();
    let mut out = Vec::new();
    let engine_value = |name: &str| doc.global_values.get(name).map(|v| split_value(v));
    for v in &g.vars {
        let src = source_label(&v.origin);
        let conflict_of = |name: &str| {
            ws_lines.get(name).map(|d| {
                format!(
                    "Conflict: {name} is a global variable ({} = {}, {src}) and is also defined in the worksheet on line {} ({name} = {}). The worksheet line reports an error until one of them is renamed or removed.",
                    name,
                    v.expr().unwrap_or_else(|_| v.value.clone()),
                    d.line + 1,
                    d.expr
                )
            })
        };
        let (val, unit) = engine_value(&v.name).unwrap_or_else(|| match plain_number(&v.value) {
            Some(n) => (n, v.unit.clone()),
            None => (v.value.clone(), v.unit.clone()),
        });
        let c = conflict_of(&v.name);
        if let Some(m) = &c {
            diag.push(m.clone());
        }
        out.push(RowView { name: v.name.clone(), value: val, unit, kind: v.var_type(), source: src.clone(), description: v.description.clone(), target: Target::Global(v.id), conflict: c });
        let limits = v.limit_values();
        for (k, (name, expr, _)) in v.limit_defs().into_iter().enumerate() {
            let (val, unit) = engine_value(&name).unwrap_or_else(|| match limits {
                Some((lo, hi)) => (fmt_num(if k == 0 { lo } else { hi }), v.unit.clone()),
                None => (expr.clone(), String::new()),
            });
            let c = conflict_of(&name);
            if let Some(m) = &c {
                diag.push(m.clone());
            }
            let t = v.tolerance.as_ref().map(|t| t.describe()).unwrap_or_default();
            out.push(RowView {
                name,
                value: val,
                unit,
                kind: VarType::Derived,
                source: src.clone(),
                description: format!("{} limit of {} ({t})", if k == 0 { "Lower" } else { "Upper" }, v.name),
                target: Target::Limit(v.id),
                conflict: c,
            });
        }
    }
    let global_names = g.names();
    for d in ws.definitions.iter().filter(|d| d.params.is_empty()) {
        if global_names.contains(&d.name) {
            continue; // shown (and flagged) as a global above
        }
        let report = doc.preview.line_text(d.line);
        let failed = report.as_deref().is_some_and(|t| t.trim_start().starts_with("Error"));
        let shown = report.map(|t| crate::outline::result_of(&t)).filter(|t| !t.is_empty());
        let (val, unit) = match shown {
            _ if failed => ("error".to_string(), String::new()),
            Some(t) => split_value(&t),
            None => (d.expr.clone(), String::new()),
        };
        out.push(RowView {
            name: d.name.clone(),
            value: val,
            unit,
            kind: VarType::Calculated,
            source: "Worksheet".into(),
            description: format!("Line {}: {} = {}", d.line + 1, d.name, d.expr),
            target: Target::Worksheet(d.line),
            conflict: None,
        });
    }
    diag.extend(g.prepare().problems);
    (out, diag)
}

/// The panel. `auto_calc`: the worksheet recalculates by itself (AutoRun).
pub fn panel(ui: &mut egui::Ui, doc: &mut Doc, auto_calc: bool, actions: &mut Vec<PanelAction>) {
    let sid = egui::Id::new(("variables-panel", doc.id));
    let mut st: PanelState = ui.data_mut(|d| d.get_temp_mut_or_default::<PanelState>(sid).clone());
    let mut changed_globals: Option<Globals> = None;

    // Header: title, view, search, filter, actions. Wraps on narrow windows.
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Variables").strong());
        ui.selectable_value(&mut st.view, View::Variables, "Variables");
        ui.selectable_value(&mut st.view, View::Parts, format!("BOM parts ({})", doc.globals.components.len()));
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text("Search").desired_width(140.0));
        if st.view == View::Variables {
            egui::ComboBox::from_id_salt(sid.with("filter"))
                .selected_text(match st.filter {
                    SourceFilter::All => "All sources",
                    SourceFilter::Manual => "Manual",
                    SourceFilter::Bom => "BOM",
                    SourceFilter::Worksheet => "Worksheet",
                })
                .width(110.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.filter, SourceFilter::All, "All sources");
                    ui.selectable_value(&mut st.filter, SourceFilter::Manual, "Manual");
                    ui.selectable_value(&mut st.filter, SourceFilter::Bom, "BOM");
                    ui.selectable_value(&mut st.filter, SourceFilter::Worksheet, "Worksheet");
                });
        }
        if ui.button("+ New").on_hover_text("New global variable").clicked() {
            st.edit = Some(EditForm { focus: true, ..Default::default() });
        }
        if ui.button("Import BOM…").on_hover_text("Import resistors, capacitors, inductors and diodes from a CSV or Excel BOM").clicked() {
            actions.push(PanelAction::ImportBom);
        }
        if doc.globals_outdated && !auto_calc {
            ui.label(RichText::new("⟳ Results outdated - press F5").color(Color32::from_rgb(0xd0, 0x80, 0x10)));
        }
    });

    // Rows are rebuilt only when the worksheet, the globals or the report changed.
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        doc.editor.text.hash(&mut h);
        doc.globals_rev.hash(&mut h);
        doc.preview.generation().hash(&mut h);
        doc.preview.laid_out_generation().hash(&mut h);
        h.finish()
    };
    let cache_id = sid.with("rows-cache");
    let cached: Option<std::sync::Arc<(u64, Vec<RowView>, Vec<String>)>> = ui.data(|d| d.get_temp(cache_id));
    let cache = match cached.filter(|c| c.0 == key) {
        Some(c) => c,
        None => {
            let (mut r, d) = rows(doc);
            r.sort_by(|a, b| natural_cmp(&a.name, &b.name));
            let c = std::sync::Arc::new((key, r, d));
            ui.data_mut(|d| d.insert_temp(cache_id, c.clone()));
            c
        }
    };
    let (all_rows, diagnostics) = (&cache.1, &cache.2);
    if !diagnostics.is_empty() {
        egui::CollapsingHeader::new(RichText::new(format!("⚠ {} problem(s)", diagnostics.len())).color(Color32::from_rgb(0xcc, 0x33, 0x33)))
            .id_salt(sid.with("diag"))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(80.0).id_salt(sid.with("diag-scroll")).show(ui, |ui| {
                    for d in diagnostics.iter() {
                        ui.label(RichText::new(d).color(Color32::from_rgb(0xcc, 0x33, 0x33)).small());
                    }
                });
            });
    }

    if st.view == View::Parts {
        if let Some(id) = parts_view(ui, doc, &st.search, sid) {
            let c = doc.globals.components.iter().find(|c| (c.bom.clone(), c.designator.clone()) == id).cloned().unwrap_or_default();
            let mut params = std::collections::BTreeMap::new();
            for v in &doc.globals.vars {
                if let Origin::Bom { bom, designator, parameter } = &v.origin {
                    if *bom == c.bom && *designator == c.designator && !parameter.is_empty() {
                        params.insert(parameter.clone(), v.display_value());
                    }
                }
            }
            st.comp_edit = Some(CompEdit { bom: c.bom, designator: c.designator, kind: c.kind, params, error: None });
        }
    } else {
        let q = st.search.to_lowercase();
        let mut shown: Vec<&RowView> = all_rows
            .iter()
            .filter(|r| match st.filter {
                SourceFilter::All => true,
                SourceFilter::Manual => r.source == "Manual",
                SourceFilter::Bom => r.source == "BOM",
                SourceFilter::Worksheet => r.source == "Worksheet",
            })
            .filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q) || r.description.to_lowercase().contains(&q))
            .collect();
        if st.descending {
            shown.reverse();
        }

        // Column widths: fixed minimums, description takes the rest.
        let avail = ui.available_width();
        let widths = [130.0, 110.0, 60.0, 80.0, 80.0, 230.0];
        let fixed: f32 = widths.iter().sum::<f32>() + 7.0 * 8.0;
        let desc_w = (avail - fixed).max(140.0);
        let total = fixed + desc_w;
        let row_h = 22.0;
        if shown.is_empty() {
            ui.label(
                RichText::new(if doc.globals.vars.is_empty() && all_rows.is_empty() {
                    "No variables yet. Create one with + New or import a BOM; worksheet variables appear here after calculating."
                } else {
                    "No variable matches the search or filter."
                })
                .weak(),
            );
        }
        egui::ScrollArea::horizontal().id_salt(sid.with("h")).show(ui, |ui| {
            ui.set_min_width(total);
            // Header.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let arrow = if st.descending { "▼" } else { "▲" };
                if ui.add_sized([widths[0], 18.0], egui::Button::new(RichText::new(format!("Name {arrow}")).strong()).frame(false)).on_hover_text("Sort by name").clicked() {
                    st.descending = !st.descending;
                }
                for (w, h) in [(widths[1], "Value"), (widths[2], "Unit"), (widths[3], "Type"), (widths[4], "Source"), (desc_w, "Description")] {
                    ui.add_sized([w, 18.0], egui::Label::new(RichText::new(h).strong()));
                }
            });
            ui.separator();
            let n = shown.len();
            egui::ScrollArea::vertical().id_salt(sid.with("v")).auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| {
                for r in &shown[range] {
                    ui.horizontal(|ui| {
                        ui.set_height(row_h);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let mut name = RichText::new(&r.name).monospace();
                        if r.conflict.is_some() {
                            name = name.color(Color32::from_rgb(0xcc, 0x33, 0x33));
                        }
                        let outdated = doc.globals_outdated && r.source != "Worksheet";
                        let cells = [
                            (widths[0], name),
                            (widths[1], if outdated { RichText::new(&r.value).weak().italics() } else { RichText::new(&r.value) }),
                            (widths[2], RichText::new(&r.unit)),
                            (widths[3], RichText::new(r.kind.label()).weak()),
                            (widths[4], RichText::new(&r.source).weak()),
                            (desc_w, RichText::new(&r.description).weak()),
                        ];
                        let mut double = false;
                        for (i, (w, t)) in cells.into_iter().enumerate() {
                            let resp = ui.add_sized([w, row_h], egui::Label::new(t).truncate().sense(Sense::click()));
                            let resp = if i == 0 { resp.on_hover_text(r.conflict.clone().unwrap_or_else(|| r.description.clone())) } else { resp };
                            double |= resp.double_clicked();
                        }
                        // Actions.
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if ui.small_button("Insert").on_hover_text("Insert the name at the cursor in the worksheet").clicked() {
                                doc.editor.insert_at_cursor(&r.name);
                                doc.editor.focus();
                                doc.update_dirty();
                                if auto_calc {
                                    doc.schedule(super::DEBOUNCE);
                                }
                            }
                            match r.target {
                                Target::Global(id) | Target::Limit(id) => {
                                    if ui.small_button("Edit").on_hover_text("Edit (or double-click the row)").clicked() || double {
                                        st.edit = doc.globals.var(id).map(form_of);
                                    }
                                    if doc.globals.var(id).is_some_and(GlobalVar::is_bom) && ui.small_button("BOM").on_hover_text("Original BOM data").clicked() {
                                        st.info = Some(id);
                                    }
                                    if matches!(r.target, Target::Global(_)) && ui.small_button("Delete").on_hover_text("Delete this global variable").clicked() {
                                        st.confirm_delete = Some(id);
                                    }
                                }
                                Target::Worksheet(line) => {
                                    if ui.small_button("Go to").on_hover_text("Go to the definition in the worksheet (or double-click the row)").clicked() || double {
                                        doc.editor.goto_line(line);
                                        doc.editor.focus();
                                        doc.preview.reveal_line(line);
                                    }
                                }
                            }
                        });
                    });
                }
            });
        });
    }

    // Delete confirmation.
    if let Some(id) = st.confirm_delete {
        let name = doc.globals.var(id).map(|v| v.name.clone()).unwrap_or_default();
        let mut keep = true;
        egui::Modal::new(sid.with("delete")).show(ui.ctx(), |ui| {
            ui.label(format!("Delete the global variable {name}?"));
            if doc.globals.var(id).is_some_and(|v| v.tolerance.is_some()) {
                ui.label(RichText::new(format!("Its limits {name}_min and {name}_max go with it.")).weak());
            }
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    let mut g = doc.globals.clone();
                    g.vars.retain(|v| v.id != id);
                    changed_globals = Some(g);
                    keep = false;
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        if !keep {
            st.confirm_delete = None;
        }
    }

    // Original BOM data of a variable.
    if let Some(id) = st.info {
        let mut open = true;
        if let Some(v) = doc.globals.var(id) {
            if let Origin::Bom { bom, designator, parameter } = &v.origin {
                let c = doc.globals.component(bom, designator).cloned().unwrap_or_default();
                egui::Window::new(format!("BOM data of {}", v.name)).id(sid.with("info")).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                    egui::Grid::new(sid.with("info-grid")).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        for (k, val) in [
                            ("Designator", c.designator.clone()),
                            ("Parameter", if parameter.is_empty() { "nominal value".into() } else { parameter.clone() }),
                            ("Original value", c.value.clone()),
                            ("Original tolerance", if c.tolerance.is_empty() { "none given".into() } else { c.tolerance.clone() }),
                            ("Description", c.description.clone()),
                            ("Manufacturer", c.manufacturer.clone()),
                            ("Manufacturer part number", c.mpn.clone()),
                            ("Footprint", c.footprint.clone()),
                            ("Quantity", c.quantity.clone()),
                            ("BOM", c.bom.clone()),
                            ("Source file", c.source_file.clone()),
                            ("Row in the file", c.row.to_string()),
                            ("Imported", c.imported_at.clone()),
                            ("Changed by hand", if v.edited { "yes".into() } else { "no".into() }),
                        ] {
                            ui.label(RichText::new(k).weak());
                            ui.label(val);
                            ui.end_row();
                        }
                        for (k, val) in &c.extra {
                            ui.label(RichText::new(k).weak());
                            ui.label(val);
                            ui.end_row();
                        }
                    });
                });
            }
        }
        if !open || doc.globals.var(id).is_none() {
            st.info = None;
        }
    }

    // Part dialog (kind, diode parameters).
    if let Some(mut f) = st.comp_edit.take() {
        let mut keep = true;
        egui::Modal::new(sid.with("comp-edit")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.heading(format!("Part {}", f.designator));
            egui::Grid::new(sid.with("comp-grid")).num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Kind");
                let current = f.kind.map(|k| k.label()).unwrap_or("unknown");
                egui::ComboBox::from_id_salt(sid.with("comp-kind")).selected_text(current).show_ui(ui, |ui| {
                    for k in PartKind::ALL {
                        ui.selectable_value(&mut f.kind, Some(k), k.label());
                    }
                });
                ui.label("");
                ui.end_row();
                let kind = f.kind.unwrap_or(PartKind::Other);
                for (suffix, base, label) in crate::bom::diode_params(kind) {
                    ui.label(*label);
                    let entry = f.params.entry(suffix.to_string()).or_default();
                    ui.add(egui::TextEdit::singleline(entry).desired_width(110.0).hint_text(*base));
                    ui.label(RichText::new(format!("{}_{suffix}", crate::bom::variable_name(&f.designator))).monospace().weak());
                    ui.end_row();
                }
            });
            if !f.kind.is_some_and(PartKind::is_diode) {
                ui.label(RichText::new("Value and tolerance of resistors, capacitors and inductors are edited in the variable list (Edit).").small().weak());
            } else {
                ui.label(RichText::new("Enter only known values; an empty field means no variable. Nothing is taken from the part number.").small().weak());
            }
            if let Some(e) = &f.error {
                ui.label(RichText::new(e).color(Color32::from_rgb(0xcc, 0x33, 0x33)));
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    match apply_component_edit(&doc.globals, &f) {
                        Ok(g) => {
                            changed_globals = Some(g);
                            keep = false;
                        }
                        Err(e) => f.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        if keep {
            st.comp_edit = Some(f);
        }
    }

    // Create / edit dialog.
    if let Some(mut f) = st.edit.take() {
        let mut keep = true;
        let is_bom = doc.globals.var(f.id).is_some_and(GlobalVar::is_bom);
        egui::Modal::new(sid.with("edit")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.heading(if f.id == 0 { "New global variable" } else { "Edit global variable" });
            ui.add_space(4.0);
            egui::Grid::new(sid.with("edit-grid")).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Name");
                let r = ui.add(egui::TextEdit::singleline(&mut f.name).hint_text("U_supply").desired_width(260.0));
                if f.focus {
                    r.request_focus();
                    f.focus = false;
                }
                ui.end_row();
                ui.label("Value");
                ui.add(egui::TextEdit::singleline(&mut f.value).hint_text("24   or an expression like R_1*2").desired_width(260.0));
                ui.end_row();
                ui.label("Unit");
                ui.add(egui::TextEdit::singleline(&mut f.unit).hint_text("V, kΩ, nF … (empty for expressions)").desired_width(260.0));
                ui.end_row();
                ui.label("Tolerance");
                ui.add(egui::TextEdit::singleline(&mut f.tolerance).hint_text("none, 1%, +5%/-2%, ±2 Ω").desired_width(260.0))
                    .on_hover_text("With a tolerance, NAME_min and NAME_max are created and follow the value.");
                ui.end_row();
                ui.label("Description");
                ui.add(egui::TextEdit::singleline(&mut f.description).desired_width(260.0));
                ui.end_row();
            });
            if is_bom {
                ui.label(RichText::new("Imported from a BOM. Changing value or tolerance marks it as changed by hand; a later BOM import asks before replacing it.").small().weak());
            }
            if let Some(e) = &f.error {
                ui.label(RichText::new(e).color(Color32::from_rgb(0xcc, 0x33, 0x33)));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Save").clicked() || enter {
                    match apply_form(&doc.globals, &f) {
                        Ok(g) => {
                            changed_globals = Some(g);
                            keep = false;
                        }
                        Err(e) => f.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        if keep {
            st.edit = Some(f);
        }
    }

    if let Some(g) = changed_globals {
        doc.set_globals(g);
        if auto_calc {
            doc.schedule(super::DEBOUNCE);
        }
        actions.push(PanelAction::Status(if auto_calc { "Global variables changed - recalculating.".into() } else { "Global variables changed - press F5 to recalculate.".into() }));
    }
    ui.data_mut(|d| d.insert_temp(sid, st));
}

fn form_of(v: &GlobalVar) -> EditForm {
    EditForm {
        id: v.id,
        name: v.name.clone(),
        value: v.value.clone(),
        unit: v.unit.clone(),
        tolerance: v.tolerance.as_ref().map(|t| t.text.clone()).unwrap_or_default(),
        description: v.description.clone(),
        error: None,
        focus: true,
    }
}

/// Validate the dialog and return the changed globals.
fn apply_form(g: &Globals, f: &EditForm) -> Result<Globals, String> {
    let name = f.name.trim().to_string();
    validate_name(&name)?;
    g.name_free(&name, f.id)?;
    let value = f.value.trim().to_string();
    if value.is_empty() {
        return Err("Enter a value (a number, or an expression using other global variables).".into());
    }
    let unit = f.unit.trim().to_string();
    if plain_number(&value).is_none() && !unit.is_empty() {
        return Err("A unit can only follow a number. For an expression, leave Unit empty and write units inside it (e.g. 2*R_1 or 5 V + U_0).".into());
    }
    if !unit.is_empty() {
        if let Some(bad) = unit.chars().find(|c| c.is_ascii_digit() && !unit.contains('^') || *c == '=') {
            return Err(format!("\"{unit}\" is not a unit (\"{bad}\")."));
        }
    }
    let tol_text = f.tolerance.trim();
    let tolerance = if tol_text.is_empty() || tol_text.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(crate::bom::values::parse_tolerance(tol_text, kind_of_unit(&unit), false).map_err(|e| format!("Tolerance: {e}"))?)
    };
    if tolerance.is_some() {
        let limit_min = format!("{name}_min");
        let limit_max = format!("{name}_max");
        g.name_free(&limit_min, f.id).map_err(|e| format!("The lower limit {limit_min} can't be created: {e}"))?;
        g.name_free(&limit_max, f.id).map_err(|e| format!("The upper limit {limit_max} can't be created: {e}"))?;
    }
    let mut out = g.clone();
    let numeric = plain_number(&value).unwrap_or(value.clone());
    if f.id == 0 {
        let id = out.new_id();
        out.vars.push(GlobalVar { id, name, value: numeric, unit, description: f.description.trim().to_string(), tolerance, origin: Origin::Manual, edited: false });
    } else if let Some(v) = out.vars.iter_mut().find(|v| v.id == f.id) {
        let value_changed = v.value != numeric || v.unit != unit || v.tolerance.as_ref().map(|t| &t.text) != tolerance.as_ref().map(|t| &t.text);
        if v.is_bom() && value_changed {
            v.edited = true;
        }
        v.name = name;
        v.value = numeric;
        v.unit = unit;
        v.tolerance = tolerance;
        v.description = f.description.trim().to_string();
    }
    Ok(out)
}

/// Natural order: R_2 before R_10.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let mut text = String::new();
        let mut num = String::new();
        for c in s.chars() {
            if c.is_ascii_digit() {
                num.push(c);
            } else {
                if !num.is_empty() {
                    out.push((std::mem::take(&mut text), num.parse().unwrap_or(0)));
                    num.clear();
                }
                text.push(c.to_ascii_lowercase());
            }
        }
        out.push((text, num.parse().unwrap_or(u64::MAX)));
        out
    };
    key(a).cmp(&key(b))
}

/// The list of imported parts; returns the (BOM, designator) whose Edit was pressed.
fn parts_view(ui: &mut egui::Ui, doc: &Doc, search: &str, sid: egui::Id) -> Option<(String, String)> {
    let mut edit = None;
    let q = search.to_lowercase();
    let mut comps: Vec<&crate::globals::Component> = doc
        .globals
        .components
        .iter()
        .filter(|c| {
            q.is_empty()
                || crate::bom::variable_name(&c.designator).to_lowercase().contains(&q)
                || [&c.designator, &c.value, &c.mpn, &c.description, &c.manufacturer].iter().any(|t| t.to_lowercase().contains(&q))
        })
        .collect();
    comps.sort_by(|a, b| natural_cmp(&a.designator, &b.designator));
    if comps.is_empty() {
        let msg = if doc.globals.components.is_empty() { "No BOM imported yet (Import BOM…)." } else { "No part matches the search." };
        ui.label(RichText::new(msg).weak());
        return None;
    }
    let cols = ["Designator", "Kind", "Value", "Tolerance", "Part number", "Manufacturer", "Description", "File", "Imported"];
    let widths = [80.0, 70.0, 90.0, 80.0, 140.0, 110.0, 180.0, 130.0, 150.0];
    egui::ScrollArea::horizontal().id_salt(sid.with("ph")).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([34.0, 18.0], egui::Label::new(""));
            for (w, h) in widths.iter().zip(cols) {
                ui.add_sized([*w, 18.0], egui::Label::new(RichText::new(h).strong()));
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt(sid.with("pv")).auto_shrink([false, false]).show_rows(ui, 22.0, comps.len(), |ui, range| {
            for c in &comps[range] {
                ui.horizontal(|ui| {
                    let kind = c.kind.map(|k| k.label()).unwrap_or("");
                    let file = std::path::Path::new(&c.source_file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui.small_button("Edit").on_hover_text("Kind and diode / Zener parameters").clicked() {
                        edit = Some((c.bom.clone(), c.designator.clone()));
                    }
                    for (w, t) in widths.iter().zip([c.designator.as_str(), kind, &c.value, &c.tolerance, &c.mpn, &c.manufacturer, &c.description, &file, &c.imported_at]) {
                        ui.add_sized([*w, 20.0], egui::Label::new(t).truncate());
                    }
                });
            }
        });
    });
    edit
}

/// Apply the part dialog: kind and diode parameters (as BOM variables,
/// marked as changed by hand so a re-import asks before replacing them).
fn apply_component_edit(g: &Globals, f: &CompEdit) -> Result<Globals, String> {
    let mut out = g.clone();
    let Some(c) = out.components.iter_mut().find(|c| c.bom == f.bom && c.designator == f.designator) else {
        return Err("The part no longer exists.".into());
    };
    c.kind = f.kind;
    let kind = f.kind.unwrap_or(PartKind::Other);
    let allowed: Vec<&str> = crate::bom::diode_params(kind).iter().map(|p| p.0).collect();
    let is_param_of = |v: &GlobalVar, suffix: Option<&str>| {
        matches!(&v.origin, Origin::Bom { bom, designator, parameter } if *bom == f.bom && *designator == f.designator && !parameter.is_empty() && suffix.is_none_or(|s| s == parameter))
    };
    // Parameters the kind doesn't have are removed (e.g. VR when it becomes a Zener diode).
    out.vars.retain(|v| !is_param_of(v, None) || matches!(&v.origin, Origin::Bom { parameter, .. } if allowed.contains(&parameter.as_str())));
    for (suffix, base, label) in crate::bom::diode_params(kind) {
        let text = f.params.get(*suffix).map(|t| t.trim().to_string()).unwrap_or_default();
        let pos = out.vars.iter().position(|v| is_param_of(v, Some(suffix)));
        if text.is_empty() {
            if let Some(i) = pos {
                out.vars.remove(i);
            }
            continue;
        }
        let q = crate::bom::values::parse_param(&text, base).map_err(|e| format!("{label}: {e}"))?;
        let (num, unit) = (fmt_num(q.value), q.unit.clone());
        match pos {
            Some(i) => {
                let v = &mut out.vars[i];
                if v.value != num || v.unit != unit {
                    v.value = num;
                    v.unit = unit;
                    v.edited = true;
                }
            }
            None => {
                let name = format!("{}_{suffix}", crate::bom::variable_name(&f.designator));
                validate_name(&name)?;
                out.name_free(&name, 0)?;
                let id = out.new_id();
                out.vars.push(GlobalVar {
                    id,
                    name,
                    value: num,
                    unit,
                    description: format!("{} {}", f.designator, label.to_lowercase()),
                    tolerance: None,
                    origin: Origin::Bom { bom: f.bom.clone(), designator: f.designator.clone(), parameter: suffix.to_string() },
                    edited: true,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_values_split() {
        assert_eq!(split_value("4.465kΩ"), ("4.465".into(), "kΩ".into()));
        assert_eq!(split_value("24V"), ("24".into(), "V".into()));
        assert_eq!(split_value("0.24 A"), ("0.24".into(), "A".into()));
        assert_eq!(split_value("-3"), ("-3".into(), "".into()));
        assert_eq!(split_value("1E-05F"), ("1E-05".into(), "F".into()));
    }

    #[test]
    fn dialog_validation() {
        let g = Globals::default();
        let f = |name: &str, value: &str, unit: &str, tol: &str| EditForm { name: name.into(), value: value.into(), unit: unit.into(), tolerance: tol.into(), ..Default::default() };
        let g1 = apply_form(&g, &f("U_supply", "24", "V", "")).unwrap();
        assert_eq!(g1.vars[0].display_value(), "24 V");
        assert!(apply_form(&g1, &f("U_supply", "12", "V", "")).unwrap_err().contains("already exists"), "duplicates rejected");
        assert!(apply_form(&g1, &f("2U", "12", "V", "")).unwrap_err().contains("letter"));
        assert!(apply_form(&g1, &f("x", "U_supply*2", "V", "")).unwrap_err().contains("unit can only follow a number"));
        let g2 = apply_form(&g1, &f("R_1", "100", "Ω", "+5%/-2%")).unwrap();
        assert!(g2.names().contains("R_1_min"));
        assert!(apply_form(&g2, &f("R_1_min", "1", "", "")).is_err(), "limit names are taken");
        assert!(apply_form(&g1, &f("C_x", "100", "nF", "±2 Ω")).unwrap_err().starts_with("Tolerance"));
        assert!(apply_form(&g1, &f("y", "", "", "")).is_err());
        let g3 = apply_form(&g1, &f("x", "4,7", "kΩ", "")).unwrap();
        assert_eq!(g3.vars[1].value, "4.7");
    }

    #[test]
    fn zener_parameters_from_the_part_dialog() {
        let mut g = Globals::default();
        g.components.push(crate::globals::Component { bom: "b".into(), designator: "D1".into(), kind: Some(PartKind::Diode), mpn: "KDZVTF6.2B".into(), ..Default::default() });
        let mut f = CompEdit { bom: "b".into(), designator: "D1".into(), kind: Some(PartKind::Zener), ..Default::default() };
        // Only the part number: nothing is invented.
        let g1 = apply_component_edit(&g, &f).unwrap();
        assert_eq!(g1.components[0].kind, Some(PartKind::Zener));
        assert!(g1.vars.is_empty());
        f.params.insert("Vz".into(), "6.2".into());
        let g2 = apply_component_edit(&g1, &f).unwrap();
        assert_eq!(g2.vars[0].name, "D_1_Vz");
        assert_eq!(g2.vars[0].display_value(), "6.2 V");
        f.params.insert("Vz".into(), "".into());
        assert!(apply_component_edit(&g2, &f).unwrap().vars.is_empty(), "empty field removes the variable");
        f.params.insert("Vz".into(), "abc".into());
        assert!(apply_component_edit(&g2, &f).is_err());
    }

    #[test]
    fn natural_sorting() {
        let mut v = vec!["R_10", "R_2", "C_1", "R_1_min", "R_1"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["C_1", "R_1", "R_1_min", "R_2", "R_10"]);
    }
}
