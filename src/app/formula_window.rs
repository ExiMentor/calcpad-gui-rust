//! The formula library window (F7): browse and search the electrical
//! engineering formulas, see them in report notation with variables, units,
//! assumptions and restrictions, rearrange them with the symbolic engine,
//! map their variables to global variables, insert them into the worksheet
//! or an algebra block, and manage the person's own formulas.

use crate::formulas::{self, Formula, Library, Variable};
use crate::globals::{GlobalVar, Globals};
use crate::preview::layout::ImageCache;
use crate::symbolic::{self, SymResult};
use egui::{Color32, RichText};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// What the window asks the program to do.
pub enum Action {
    None,
    Close,
    /// Insert this CalcPad line into the worksheet after the cursor line.
    InsertLine(String),
    /// Insert into the algebra block at the cursor (or a new block): the
    /// formula and, optionally, a `#solve … for <x>` step.
    InsertBlock(String, Option<String>),
    /// Rearrange in the background (the `#solve` line).
    Solve(String),
    PickImport,
    PickExport,
}

struct EditState {
    /// Id of the custom formula being edited; None for a new one.
    original: Option<String>,
    f: Formula,
    assumptions: String,
    restrictions: String,
    keywords: String,
    problems: Vec<String>,
}

pub struct FormulaWindow {
    lib: Library,
    settings_path: PathBuf,
    query: String,
    selected: Option<String>,
    target: String,
    mapping: HashMap<String, String>,
    pub solved: HashMap<String, SymResult>,
    pub pending: HashSet<String>,
    choice: usize,
    images: ImageCache,
    edit: Option<EditState>,
    confirm_delete: Option<String>,
    message: Option<(String, bool)>,
}

const OK: Color32 = Color32::from_rgb(0x2e, 0x9d, 0x4f);
const BAD: Color32 = Color32::from_rgb(0xd0, 0x40, 0x30);
const WARN: Color32 = Color32::from_rgb(0xd0, 0x80, 0x10);

impl FormulaWindow {
    pub fn open(ctx: &egui::Context) -> Self {
        let settings_path = crate::settings::settings_path();
        let lib = formulas::load(&settings_path);
        Self::start_rendering(ctx, &lib);
        let message = (!lib.problems.is_empty()).then(|| (format!("Some entries of your formula files were left out:\n{}", lib.problems.join("\n")), true));
        Self {
            lib,
            settings_path,
            query: String::new(),
            selected: None,
            target: String::new(),
            mapping: HashMap::new(),
            solved: HashMap::new(),
            pending: HashSet::new(),
            choice: 0,
            images: ImageCache::default(),
            edit: None,
            confirm_delete: None,
            message,
        }
    }

    /// Formula notation comes from the symbolic service, in the background.
    fn start_rendering(ctx: &egui::Context, lib: &Library) {
        let list: Vec<String> = lib.formulas.iter().map(|f| f.formula.clone()).filter(|f| symbolic::rendered(f).is_none()).collect();
        if list.is_empty() {
            return;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            symbolic::render_many(&list);
            ctx.request_repaint();
        });
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.lib = formulas::load(&self.settings_path);
        Self::start_rendering(ctx, &self.lib);
    }

    fn selected(&self) -> Option<&Formula> {
        self.selected.as_ref().and_then(|id| self.lib.formulas.iter().find(|f| &f.id == id))
    }

    /// The formula with the chosen global variables in place of its symbols.
    fn mapped(&self, f: &Formula) -> String {
        formulas::rename(&f.formula, &self.mapping_for(f))
    }

    fn mapping_for(&self, f: &Formula) -> HashMap<String, String> {
        f.variables.iter().filter_map(|v| self.mapping.get(&v.symbol).filter(|g| !g.is_empty()).map(|g| (v.symbol.clone(), g.clone()))).collect()
    }

    fn mapped_target(&self, f: &Formula) -> Option<String> {
        if self.target.is_empty() {
            return None;
        }
        Some(self.mapping_for(f).get(&self.target).cloned().unwrap_or_else(|| self.target.clone()))
    }

    /// Mapping problems (incompatible units) that block insertion.
    fn mapping_errors(&self, f: &Formula, globals: &Globals) -> Vec<String> {
        let mut errs = Vec::new();
        let mut used = HashSet::new();
        for v in &f.variables {
            if let Some(g) = self.mapping.get(&v.symbol).filter(|g| !g.is_empty()) {
                if !used.insert(g.clone()) {
                    errs.push(format!("{g} is chosen for two variables"));
                }
                if let Some(gv) = globals.vars.iter().find(|x| &x.name == g) {
                    if let Err(e) = formulas::unit_compatible(&v.unit, gv) {
                        errs.push(e);
                    }
                }
            }
        }
        // A kept symbol must not collide with a global used for another variable.
        for v in &f.variables {
            if self.mapping.get(&v.symbol).is_none_or(|g| g.is_empty()) && used.contains(&v.symbol) {
                errs.push(format!("{} is both a formula variable and the global chosen for another one", v.symbol));
            }
        }
        errs
    }

    pub fn import(&mut self, ctx: &egui::Context, path: &std::path::Path, engine: Option<&crate::engine::Engine>) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.message = Some((format!("{}: {e}", path.display()), true));
                return;
            }
        };
        match formulas::read_file(&text, &self.lib.formulas) {
            Err(e) => self.message = Some((format!("Nothing was imported: {e}"), true)),
            Ok((list, mut problems)) => {
                let mut ok: Vec<Formula> = Vec::new();
                for f in list {
                    match self.check_deep(&f, engine) {
                        Ok(()) => ok.push(f),
                        Err(e) => problems.extend(e),
                    }
                }
                let n = ok.len();
                if n > 0 {
                    let mut custom = self.lib.custom();
                    custom.extend(ok);
                    if let Err(e) = formulas::save_custom(&self.settings_path, &custom) {
                        self.message = Some((format!("Could not save your formulas: {e}"), true));
                        return;
                    }
                    self.reload(ctx);
                }
                let mut msg = format!("Imported {n} formula(s) from {}.", path.display());
                if !problems.is_empty() {
                    msg.push_str(&format!("\nNot imported ({}):\n{}", problems.len(), problems.join("\n")));
                }
                self.message = Some((msg, !problems.is_empty()));
            }
        }
    }

    pub fn export(&mut self, path: &std::path::Path) {
        let custom = self.lib.custom();
        self.message = Some(match std::fs::write(path, formulas::to_json(&custom)) {
            Ok(()) => (format!("Exported {} custom formula(s) to {}.", custom.len(), path.display()), false),
            Err(e) => (format!("Export failed: {e}"), true),
        });
    }

    /// Checks beyond the file structure: the algebra engine must read the
    /// equation, and CalcPad must find the units of both sides equal.
    fn check_deep(&self, f: &Formula, engine: Option<&crate::engine::Engine>) -> Result<(), Vec<String>> {
        formulas::validate(f).map_err(|e| vec![e])?;
        let r = symbolic::render(&f.formula);
        if !r.ok {
            let e = r.error.unwrap_or_default();
            // A missing SymPy is not the formula's fault.
            if !(e.contains("SymPy") || e.contains("Python") || e.contains("service")) {
                return Err(vec![format!("{}: {e}", f.id)]);
            }
        }
        if let Some(engine) = engine {
            match formulas::unit_check(engine, &[f]) {
                Ok(p) if !p.is_empty() => return Err(p),
                Err(e) => return Err(vec![format!("{}: the unit check could not run ({e})", f.id)]),
                _ => {}
            }
        }
        Ok(())
    }

    pub fn ui(&mut self, ctx: &egui::Context, globals: &Globals, engine: Option<&crate::engine::Engine>) -> Action {
        let mut action = Action::None;
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new("Formula library")
            .id(egui::Id::new("formula-library"))
            .open(&mut open)
            .collapsible(false)
            .default_size([(screen.width() - 60.0).clamp(320.0, 1050.0), (screen.height() - 100.0).clamp(260.0, 760.0)])
            .resizable(true)
            .max_size([screen.width() - 20.0, screen.height() - 60.0])
            .show(ctx, |ui| {
                if let Some((m, bad)) = self.message.clone() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(m).color(if bad { BAD } else { OK }));
                        if ui.small_button("✖").clicked() {
                            self.message = None;
                        }
                    });
                    ui.separator();
                }
                if self.edit.is_some() {
                    self.edit_ui(ui, ctx, engine);
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("🔍");
                    ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search name or keywords (e.g. capacitor energy)").desired_width(260.0));
                    if ui.button("➕ New formula").on_hover_text("Add your own formula").clicked() {
                        self.edit = Some(EditState::new(None, Formula { category: "My formulas".into(), subcategory: "General".into(), ..Default::default() }));
                    }
                    if ui.button("Import…").on_hover_text("Add formulas from a JSON file").clicked() {
                        action = Action::PickImport;
                    }
                    if ui.add_enabled(self.lib.formulas.iter().any(|f| f.custom), egui::Button::new("Export…")).on_hover_text("Save your own formulas as a JSON file").clicked() {
                        action = Action::PickExport;
                    }
                    ui.label(RichText::new(format!("{} formulas", self.lib.formulas.len())).weak());
                });
                ui.separator();
                let h = ui.available_height();
                ui.horizontal_top(|ui| {
                    let list_w = (ui.available_width() * 0.36).clamp(180.0, 340.0);
                    ui.allocate_ui_with_layout(egui::vec2(list_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        egui::ScrollArea::vertical().id_salt("formula-list").max_height(h).auto_shrink([false, false]).show(ui, |ui| self.list_ui(ui));
                    });
                    ui.separator();
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        egui::ScrollArea::vertical().id_salt("formula-detail").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                            let a = self.detail_ui(ui, ctx, globals);
                            if !matches!(a, Action::None) {
                                action = a;
                            }
                        });
                    });
                });
            });
        if !open {
            return Action::Close;
        }
        action
    }

    fn list_ui(&mut self, ui: &mut egui::Ui) {
        let q = self.query.trim().to_string();
        let shown: Vec<Formula> = self.lib.search(&q).into_iter().cloned().collect();
        if shown.is_empty() {
            ui.label(RichText::new("No formula matches.").weak());
            return;
        }
        let mut tree: BTreeMap<(String, String), Vec<&Formula>> = BTreeMap::new();
        for f in &shown {
            tree.entry((f.category.clone(), f.subcategory.clone())).or_default().push(f);
        }
        let mut cats: Vec<String> = tree.keys().map(|k| k.0.clone()).collect();
        cats.dedup();
        for cat in cats {
            let open = if q.is_empty() { None } else { Some(true) };
            egui::CollapsingHeader::new(RichText::new(&cat).strong()).id_salt(("fcat", &cat)).default_open(true).open(open).show(ui, |ui| {
                for ((c, sub), list) in tree.iter().filter(|(k, _)| k.0 == cat) {
                    let _ = c;
                    egui::CollapsingHeader::new(format!("{sub} ({})", list.len())).id_salt(("fsub", &cat, sub)).default_open(false).open(open).show(ui, |ui| {
                        for f in list {
                            let sel = self.selected.as_deref() == Some(f.id.as_str());
                            let label = if f.custom { format!("★ {}", f.name) } else { f.name.clone() };
                            if ui.selectable_label(sel, label).on_hover_text(&f.formula).clicked() && !sel {
                                self.selected = Some(f.id.clone());
                                self.target.clear();
                                self.mapping.clear();
                                self.choice = 0;
                                self.confirm_delete = None;
                            }
                        }
                    });
                }
            });
        }
    }

    fn detail_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, globals: &Globals) -> Action {
        let mut action = Action::None;
        let Some(f) = self.selected().cloned() else {
            ui.label(RichText::new("Choose a formula on the left.").weak());
            ui.add_space(6.0);
            ui.label("Formulas are inserted as ordinary CalcPad lines (numerical) or into an #algebra block (symbolic), where they can be solved, substituted and simplified.");
            return action;
        };
        ui.horizontal_wrapped(|ui| {
            ui.heading(&f.name);
            ui.label(RichText::new(format!("{} › {}", f.category, f.subcategory)).weak());
            if f.custom {
                ui.label(RichText::new("★ your formula").color(WARN));
            }
        });
        if !f.description.is_empty() {
            ui.label(&f.description);
        }
        ui.add_space(4.0);
        match symbolic::rendered(&f.formula) {
            Some(r) if r.ok => crate::preview::html_snippet(ui, &r.display, &mut self.images),
            Some(r) => {
                ui.label(RichText::new(&f.formula).monospace().size(16.0));
                ui.label(RichText::new(r.error.unwrap_or_default()).small().color(WARN));
            }
            None => {
                ui.label(RichText::new(&f.formula).monospace().size(16.0));
            }
        }
        ui.label(RichText::new(format!("CalcPad: {}", f.formula)).monospace().weak());
        ui.add_space(6.0);

        // Variables, units and mapping to global variables.
        ui.label(RichText::new("Variables").strong());
        let gnames: Vec<&GlobalVar> = globals.vars.iter().collect();
        egui::Grid::new(("fvars", &f.id)).striped(true).num_columns(4).show(ui, |ui| {
            ui.label(RichText::new("Symbol").weak());
            ui.label(RichText::new("Meaning").weak());
            ui.label(RichText::new("Unit").weak());
            ui.label(RichText::new("Use global variable").weak());
            ui.end_row();
            for v in &f.variables {
                ui.label(RichText::new(&v.symbol).monospace().strong());
                ui.label(&v.description);
                ui.label(if v.unit.is_empty() { "–".to_string() } else { v.unit.clone() });
                ui.horizontal(|ui| {
                    let cur = self.mapping.get(&v.symbol).cloned().unwrap_or_default();
                    let text = if cur.is_empty() { format!("keep {}", v.symbol) } else { format!("→ {cur}") };
                    ui.add_enabled_ui(!gnames.is_empty(), |ui| {
                        egui::ComboBox::from_id_salt(("fmap", &f.id, &v.symbol)).selected_text(text).width(130.0).show_ui(ui, |ui| {
                            if ui.selectable_label(cur.is_empty(), format!("keep {}", v.symbol)).clicked() {
                                self.mapping.remove(&v.symbol);
                            }
                            for g in &gnames {
                                let ok = formulas::unit_compatible(&v.unit, g);
                                let label = format!("{} = {} {}", g.name, g.value, g.unit);
                                let t = match &ok {
                                    Ok(None) => RichText::new(label),
                                    Ok(Some(_)) => RichText::new(label).color(WARN),
                                    Err(_) => RichText::new(label).color(BAD),
                                };
                                let r = ui.selectable_label(cur == g.name, t);
                                let r = match &ok {
                                    Ok(None) => r,
                                    Ok(Some(n)) | Err(n) => r.on_hover_text(n),
                                };
                                if r.clicked() {
                                    self.mapping.insert(v.symbol.clone(), g.name.clone());
                                }
                            }
                        });
                    });
                    if !cur.is_empty() {
                        if let Some(g) = globals.vars.iter().find(|g| g.name == cur) {
                            match formulas::unit_compatible(&v.unit, g) {
                                Ok(None) => {
                                    ui.label(RichText::new("✔").color(OK)).on_hover_text("Units fit");
                                }
                                Ok(Some(n)) => {
                                    ui.label(RichText::new("?").color(WARN)).on_hover_text(n);
                                }
                                Err(e) => {
                                    ui.label(RichText::new("✖").color(BAD)).on_hover_text(e);
                                }
                            }
                        } else {
                            ui.label(RichText::new("✖ not defined").color(BAD));
                        }
                    }
                });
                ui.end_row();
            }
        });
        if gnames.is_empty() {
            ui.label(RichText::new("No global variables in this worksheet (Σ Variables, F6) - symbols are inserted as they are.").weak().small());
        }
        for (title, list) in [("Assumptions", &f.assumptions), ("Restrictions", &f.restrictions)] {
            if !list.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(title).strong());
                for a in list {
                    ui.label(format!("•  {a}"));
                }
            }
        }
        if let Some(r) = &f.reference {
            ui.label(RichText::new(format!("Source: {r}")).weak());
        }
        if !f.keywords.is_empty() {
            ui.label(RichText::new(format!("Keywords: {}", f.keywords.join(", "))).weak().small());
        }
        ui.separator();

        // Rearranging.
        let mapped = self.mapped(&f);
        let errs = self.mapping_errors(&f, globals);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Solve for").strong());
            let text = if self.target.is_empty() { "as written".to_string() } else { self.target.clone() };
            egui::ComboBox::from_id_salt(("ftarget", &f.id)).selected_text(text).show_ui(ui, |ui| {
                if ui.selectable_label(self.target.is_empty(), "as written").clicked() {
                    self.target.clear();
                    self.choice = 0;
                }
                for v in &f.variables {
                    if ui.selectable_label(self.target == v.symbol, format!("{} – {}", v.symbol, v.description)).clicked() {
                        self.target = v.symbol.clone();
                        self.choice = 0;
                    }
                }
            });
        });
        let mut line_to_insert = Some(mapped.clone());
        if let Some(t) = self.mapped_target(&f) {
            let req = format!("#solve {mapped} for {t}");
            match self.solved.get(&req).cloned() {
                None => {
                    line_to_insert = None;
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Rearranging…");
                    });
                    if !self.pending.contains(&req) {
                        self.pending.insert(req.clone());
                        action = Action::Solve(req);
                    }
                }
                Some(r) if !r.ok => {
                    line_to_insert = None;
                    ui.label(RichText::new(r.error.unwrap_or_default()).color(BAD));
                }
                Some(r) => {
                    if r.items.len() > 1 {
                        ui.label(format!("{} solutions - choose the one to insert:", r.items.len()));
                    }
                    for (k, it) in r.items.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if r.items.len() > 1 {
                                ui.radio_value(&mut self.choice, k, "");
                            }
                            crate::preview::html_snippet(ui, &it.html, &mut self.images);
                        });
                    }
                    let mut notes: Vec<String> = Vec::new();
                    if !r.conditions.is_empty() {
                        notes.push(format!("for {}", r.conditions.join(", ")));
                    }
                    notes.extend(r.notes.iter().cloned());
                    if !notes.is_empty() {
                        ui.label(RichText::new(notes.join("; ")).italics().weak());
                    }
                    line_to_insert = r.items.get(self.choice.min(r.items.len().saturating_sub(1))).map(|it| it.calcpad.clone());
                }
            }
        }
        if !errs.is_empty() {
            for e in &errs {
                ui.label(RichText::new(format!("✖ {e}")).color(BAD));
            }
        }
        let can = errs.is_empty();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let ins = ui
                .add_enabled(can && line_to_insert.is_some(), egui::Button::new("⤵ Insert into worksheet"))
                .on_hover_text("Insert as a numerical CalcPad line after the cursor line");
            if ins.clicked() {
                if let Some(l) = &line_to_insert {
                    action = Action::InsertLine(l.clone());
                }
            }
            let blk = ui
                .add_enabled(can, egui::Button::new("⤵ Insert into algebra block"))
                .on_hover_text("Add as eqN: … to the #algebra block at the cursor (or a new block), with a #solve step when \"Solve for\" is set");
            if blk.clicked() {
                action = Action::InsertBlock(mapped.clone(), self.mapped_target(&f));
            }
            if ui.add_enabled(line_to_insert.is_some(), egui::Button::new("📋 Copy")).clicked() {
                ctx.copy_text(line_to_insert.clone().unwrap_or_default());
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if f.custom {
                if ui.button("✏ Edit").clicked() {
                    self.edit = Some(EditState::new(Some(f.id.clone()), f.clone()));
                }
                if self.confirm_delete.as_deref() == Some(f.id.as_str()) {
                    ui.label(RichText::new("Delete this formula?").color(BAD));
                    if ui.button("Yes, delete").clicked() {
                        let custom: Vec<Formula> = self.lib.custom().into_iter().filter(|g| g.id != f.id).collect();
                        match formulas::save_custom(&self.settings_path, &custom) {
                            Ok(()) => {
                                self.message = Some((format!("Deleted \"{}\".", f.name), false));
                                self.selected = None;
                                self.reload(ctx);
                            }
                            Err(e) => self.message = Some((format!("Could not save: {e}"), true)),
                        }
                        self.confirm_delete = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_delete = None;
                    }
                } else if ui.button("🗑 Delete").clicked() {
                    self.confirm_delete = Some(f.id.clone());
                }
            } else {
                ui.label(RichText::new("Built-in formula (read-only).").weak());
            }
            if ui.button("Duplicate as my formula").on_hover_text("Make an editable copy in your own formulas").clicked() {
                let mut c = f.clone();
                c.id = unique_id(&self.lib, &format!("{}_custom", f.id));
                c.name = format!("{} (copy)", f.name);
                c.category = "My formulas".into();
                c.custom = true;
                self.edit = Some(EditState::new(None, c));
            }
        });
        action
    }

    fn edit_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, engine: Option<&crate::engine::Engine>) {
        let Some(mut st) = self.edit.take() else { return };
        let mut keep = true;
        ui.heading(if st.original.is_some() { "Edit your formula" } else { "New formula" });
        egui::ScrollArea::vertical().id_salt("formula-edit").auto_shrink([false, false]).max_height(ui.available_height() - 40.0).show(ui, |ui| {
            egui::Grid::new("fedit").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                let w = (ui.available_width() - 110.0).max(200.0);
                for (label, value, hint) in [
                    ("Id", &mut st.f.id, "unique, e.g. my_led_resistor"),
                    ("Name", &mut st.f.name, "LED series resistor"),
                    ("Category", &mut st.f.category, "My formulas"),
                    ("Subcategory", &mut st.f.subcategory, "LEDs"),
                    ("Formula", &mut st.f.formula, "R = (U_s - U_F)/I_F"),
                    ("Description", &mut st.f.description, "what it calculates"),
                ] {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(w));
                    ui.end_row();
                }
                ui.label("Source");
                let mut r = st.f.reference.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut r).hint_text("optional").desired_width(w)).changed() {
                    st.f.reference = (!r.trim().is_empty()).then_some(r);
                }
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Variables").strong());
                if ui.button("Find in formula").on_hover_text("Add a row for every name used in the formula").clicked() {
                    for i in crate::globals::identifiers(&st.f.formula) {
                        if !formulas::FUNCTIONS.contains(&i.as_str()) && i != "π" && i != "e" && !st.f.variables.iter().any(|v| v.symbol == i) {
                            st.f.variables.push(Variable { symbol: i, ..Default::default() });
                        }
                    }
                }
                if ui.button("➕ Add").clicked() {
                    st.f.variables.push(Variable::default());
                }
            });
            let mut remove = None;
            egui::Grid::new("fedit-vars").num_columns(4).striped(true).show(ui, |ui| {
                ui.label(RichText::new("Symbol").weak());
                ui.label(RichText::new("Unit (CalcPad)").weak());
                ui.label(RichText::new("Meaning").weak());
                ui.label("");
                ui.end_row();
                for (k, v) in st.f.variables.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut v.symbol).desired_width(70.0));
                    ui.add(egui::TextEdit::singleline(&mut v.unit).hint_text("V, Ω, mA…").desired_width(80.0));
                    ui.add(egui::TextEdit::singleline(&mut v.description).desired_width(240.0));
                    if ui.small_button("🗑").clicked() {
                        remove = Some(k);
                    }
                    ui.end_row();
                }
            });
            if let Some(k) = remove {
                st.f.variables.remove(k);
            }
            ui.add_space(6.0);
            for (label, text) in [("Assumptions (one per line)", &mut st.assumptions), ("Restrictions (one per line)", &mut st.restrictions), ("Keywords (comma separated)", &mut st.keywords)] {
                ui.label(label);
                ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
            }
            for p in &st.problems {
                ui.label(RichText::new(format!("✖ {p}")).color(BAD));
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("💾 Save").clicked() {
                let f = st.result();
                let mut problems = Vec::new();
                if self.lib.formulas.iter().any(|g| g.id == f.id && Some(&g.id) != st.original.as_ref()) {
                    problems.push(format!("the id {} is already used", f.id));
                } else if let Err(e) = self.check_deep(&f, engine) {
                    problems = e;
                }
                if problems.is_empty() {
                    let mut custom = self.lib.custom();
                    match st.original.as_ref().and_then(|o| custom.iter().position(|g| &g.id == o)) {
                        Some(i) => custom[i] = f.clone(),
                        None => custom.push(f.clone()),
                    }
                    match formulas::save_custom(&self.settings_path, &custom) {
                        Ok(()) => {
                            self.message = Some((format!("Saved \"{}\" in {}.", f.name, formulas::custom_path(&self.settings_path).display()), false));
                            self.selected = Some(f.id.clone());
                            self.reload(ctx);
                            keep = false;
                        }
                        Err(e) => problems.push(format!("could not save: {e}")),
                    }
                }
                st.problems = problems;
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
            ui.label(RichText::new("Checked on saving: structure, names, functions, algebra syntax and units (with CalcPad).").weak().small());
        });
        if keep {
            self.edit = Some(st);
        }
    }
}

impl EditState {
    fn new(original: Option<String>, f: Formula) -> Self {
        Self {
            original,
            assumptions: f.assumptions.join("\n"),
            restrictions: f.restrictions.join("\n"),
            keywords: f.keywords.join(", "),
            f,
            problems: Vec::new(),
        }
    }

    fn result(&self) -> Formula {
        let lines = |s: &str| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>();
        let mut f = self.f.clone();
        for s in [&mut f.id, &mut f.name, &mut f.category, &mut f.subcategory, &mut f.formula, &mut f.description] {
            *s = s.trim().to_string();
        }
        for v in &mut f.variables {
            v.symbol = v.symbol.trim().to_string();
            v.unit = v.unit.trim().to_string();
            v.description = v.description.trim().to_string();
        }
        f.assumptions = lines(&self.assumptions);
        f.restrictions = lines(&self.restrictions);
        f.keywords = self.keywords.split(',').map(str::trim).filter(|k| !k.is_empty()).map(String::from).collect();
        f.custom = true;
        f
    }
}

fn unique_id(lib: &Library, base: &str) -> String {
    if !lib.formulas.iter().any(|f| f.id == base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}{n}")).find(|id| !lib.formulas.iter().any(|f| &f.id == id)).unwrap()
}

impl super::App {
    pub(super) fn toggle_formulas(&mut self) {
        if self.formulas.is_some() {
            self.formulas = None;
        } else {
            self.formulas = Some(FormulaWindow::open(&self.egui_ctx));
        }
    }

    /// Draw the formula window and carry out what it asks for.
    pub(super) fn formulas_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.formulas.take() else { return };
        let globals = self.d.globals.clone();
        let action = w.ui(ctx, &globals, self.engine.as_ref().ok());
        self.formulas = Some(w);
        match action {
            Action::None => {}
            Action::Close => self.formulas = None,
            Action::InsertLine(line) => {
                let at = self.d.editor.cursor_line();
                self.d.editor.insert_line_after(at, &line);
                self.d.schedule(super::DEBOUNCE);
                self.set_status(format!("Inserted: {line}"));
            }
            Action::InsertBlock(formula, target) => {
                let at = self.d.editor.cursor_line();
                let (mut text, mut line) = symbolic::insert_into_block(&self.d.editor.text, at, &formula);
                if let Some(t) = target {
                    let label = text.split('\n').nth(line).and_then(|l| l.split_once(':')).map(|(l, _)| l.trim().to_string()).unwrap_or_default();
                    (text, line) = symbolic::insert_into_block(&text, line, &format!("#solve {label} for {t}"));
                }
                let n = self.d.editor.text.chars().count();
                self.d.editor.replace_range(0, n, &text);
                self.d.editor.goto_line(line);
                self.d.schedule(super::DEBOUNCE);
                self.set_status("Inserted into the algebra block - edit it like any other line.");
            }
            Action::Solve(req) => {
                self.spawn(ctx, move || {
                    let r = symbolic::evaluate(std::slice::from_ref(&req)).into_iter().next().unwrap_or_default();
                    super::Msg::FormulaSolved(req, r)
                });
            }
            Action::PickImport | Action::PickExport => {
                if self.dialog_busy {
                    return;
                }
                self.dialog_busy = true;
                let dir = self.last_dir();
                let import = matches!(action, Action::PickImport);
                self.spawn(ctx, move || {
                    let d = rfd::FileDialog::new().add_filter("Formula library (*.json)", &["json", "JSON"]).set_directory(dir);
                    if import {
                        super::Msg::FormulaImport(d.set_title("Import formulas").pick_file())
                    } else {
                        super::Msg::FormulaExport(d.set_title("Export my formulas").set_file_name("my-formulas.json").save_file())
                    }
                });
            }
        }
    }
}
