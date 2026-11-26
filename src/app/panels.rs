//! Toolbar, search bar, status bar, symbol keyboard, editor/report split.

use super::{setup_style, After, App, KbdTab, Modal};
use crate::data;
use crate::engine::Format;
use egui::{Align, Color32, Key, Layout, RichText};
use std::path::{Path, PathBuf};

impl App {
    pub(super) fn panels(&mut self, ctx: &egui::Context) {
        let panel_fill = ctx.style().visuals.panel_fill;
        egui::TopBottomPanel::top("toolbar")
            .frame(egui::Frame::new().fill(panel_fill).inner_margin(egui::Margin::symmetric(6, 5)))
            .show(ctx, |ui| self.toolbar(ctx, ui));
        if self.search_visible && self.is_tool_window() {
            egui::TopBottomPanel::top("search")
                .frame(egui::Frame::new().fill(panel_fill).inner_margin(egui::Margin::symmetric(8, 4)))
                .show(ctx, |ui| self.search_bar(ui));
        }
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::new().fill(panel_fill).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ctx, |ui| self.status_bar(ui));
        egui::TopBottomPanel::bottom("keyboard")
            .frame(egui::Frame::new().fill(panel_fill).inner_margin(egui::Margin::symmetric(6, 2)))
            .show_animated(ctx, self.settings.keyboard_visible, |ui| self.keyboard(ui));

        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| self.dock_ui(ctx, ui));
    }

    fn toolbar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new((logo.id(), egui::Vec2::splat(26.0)))).on_hover_text(format!("CalcpadCE {}", data::APP_VERSION));
                ui.add_space(4.0);
            }
            if ui.button("🗋 New").on_hover_text("New tab (Ctrl+T) · new window: Ctrl+N").clicked() {
                self.new_tab();
            }
            if ui.button("🗁 Open").on_hover_text("Open worksheet (Ctrl+O)").clicked() {
                self.request_open(ctx);
            }
            let recent = self.settings.recent.clone();
            ui.menu_button("Recent ▾", |ui| {
                if recent.is_empty() {
                    ui.add_enabled(false, egui::Button::new("(no recent files)"));
                }
                for p in &recent {
                    let name = Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
                    if ui.button(name).on_hover_text(p).clicked() {
                        self.request_open_path(PathBuf::from(p));
                        ui.close();
                    }
                }
                if !recent.is_empty() {
                    ui.separator();
                    if ui.button("Clear list").clicked() {
                        self.settings.recent.clear();
                        self.save_settings();
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Open recent");
            if ui.button("💾 Save").on_hover_text("Save (Ctrl+S)").clicked() {
                self.save(ctx, After::Nothing);
            }
            if ui.button("Save As…").on_hover_text("Save As (Ctrl+Shift+S)").clicked() {
                self.show_save_dialog(ctx, After::Nothing);
            }
            ui.separator();
            let calc_label = if self.d.calc.is_busy() { "⏳ Calculate" } else { "▶ Calculate" };
            let primary = egui::Button::new(RichText::new(calc_label).strong().color(Color32::WHITE))
                .fill(super::accent(self.settings.dark_preview))
                .stroke(egui::Stroke::NONE);
            if ui.add(primary).on_hover_text("Calculate (F5)").clicked() {
                self.run_calc();
            }
            if ui.button("Format").on_hover_text("Format current line (Ctrl+Shift+F)").clicked() {
                self.format_current_line();
            }
            ui.menu_button("Export ▾", |ui| {
                if ui.button("Export HTML…").clicked() {
                    self.request_export(ctx, Format::Html);
                    ui.close();
                }
                if ui.button("Export PDF…").clicked() {
                    self.request_export(ctx, Format::Pdf);
                    ui.close();
                }
                if ui.button("Quick export Word + open    Ctrl+Shift+E").clicked() {
                    self.quick_docx(ctx);
                    ui.close();
                }
                if ui.button("Export Word as…").clicked() {
                    self.request_export(ctx, Format::Docx);
                    ui.close();
                }
                ui.separator();
                if ui.button("Open report in browser").clicked() {
                    self.open_in_browser(ctx);
                    ui.close();
                }
            });
            let word = ui.add_enabled(!self.quick_busy, egui::Button::new("Word Quick Export"));
            if word.on_hover_text("Quick export Word + open (Ctrl+Shift+E)").clicked() {
                self.quick_docx(ctx);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(2.0);
                ui.menu_button("☰", |ui| {
                    if ui.button("Settings…   Ctrl+,").clicked() {
                        self.settings_open = true;
                        ui.close();
                    }
                    if ui.button("Keyboard shortcuts   F1").clicked() {
                        self.help_open = true;
                        ui.close();
                    }
                    if ui.button("Insert symbol…   Ctrl+G").clicked() {
                        self.symbols_open = true;
                        self.symbols_focus = true;
                        ui.close();
                    }
                    if ui.button("Load demo worksheet").clicked() {
                        if self.d.dirty {
                            self.modal = Modal::Message {
                                title: "Demo".into(),
                                text: "Save or discard your changes first (the demo replaces the editor content).".into(),
                            };
                        } else {
                            self.load_demo();
                        }
                        ui.close();
                    }
                    if ui.button("Run diagnostics").clicked() {
                        self.doctor_text = Some(self.diagnostics());
                        ui.close();
                    }
                });
                self.syntax_menu(ctx, ui);
                let mut recalc = false;
                if ui.selectable_label(self.settings.auto_refresh, "⟳ Auto").on_hover_text("Auto-refresh while typing").clicked() {
                    self.settings.auto_refresh = !self.settings.auto_refresh;
                    self.save_settings();
                }
                if ui.selectable_label(self.settings.dark_preview, "🌙 Dark").on_hover_text("Dark mode").clicked() {
                    self.settings.dark_preview = !self.settings.dark_preview;
                    setup_style(ctx, self.settings.dark_preview);
                    self.save_settings();
                    self.recalc_all();
                }
                if ui.selectable_label(self.settings.decimal_comma, "0,0").on_hover_text("Decimal: comma instead of dot").clicked() {
                    self.settings.decimal_comma = !self.settings.decimal_comma;
                    recalc = true;
                }
                let mut places = self.settings.decimal_places.clamp(0, 10);
                let r = ui
                    .add(egui::DragValue::new(&mut places).range(0..=10).speed(0.05).prefix("Decimals: "))
                    .on_hover_text("Number of decimal places");
                if r.changed() && places != self.settings.decimal_places {
                    self.settings.decimal_places = places;
                    recalc = true;
                }
                if recalc {
                    self.save_settings();
                    self.run_calc();
                }
                if ui.selectable_label(self.settings.keyboard_visible, "⌨ Keyboard").on_hover_text("Show/hide keyboard").clicked() {
                    self.settings.keyboard_visible = !self.settings.keyboard_visible;
                    self.save_settings();
                }
            });
        });
    }

    fn search_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Find:");
            let fw = ((ui.available_width() - 420.0) / 2.0).max(120.0);
            let f = ui.add(egui::TextEdit::singleline(&mut self.find_text).id(egui::Id::new("find-field")).desired_width(fw).hint_text("Find"));
            if self.search_focus {
                f.request_focus();
                self.search_focus = false;
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let shift = ui.input(|i| i.modifiers.shift);
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if f.lost_focus() && enter {
                self.find(shift);
                f.request_focus();
            }
            ui.label("Replace:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.replace_text).desired_width(fw).hint_text("Replace"));
            if r.lost_focus() && enter {
                self.replace_current();
                r.request_focus();
            }
            let mut close = escape && (f.has_focus() || r.has_focus() || f.lost_focus() || r.lost_focus());
            if ui.button("Prev").on_hover_text("Shift+Enter / Shift+F3").clicked() {
                self.find(true);
            }
            if ui.button("Next").on_hover_text("Enter / F3").clicked() {
                self.find(false);
            }
            if ui.button("Replace").clicked() {
                self.replace_current();
            }
            if ui.button("Replace all").clicked() {
                self.replace_all();
            }
            close |= ui.button("×").on_hover_text("Close search (Esc)").clicked();
            if close {
                self.search_visible = false;
                self.d.editor.mark = None;
                self.d.editor.focus();
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.status).size(12.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let z = format!(
                    "Editor {}% · Report {}%",
                    (self.settings.editor_zoom * 100.0).round(),
                    (self.settings.preview_zoom * 100.0).round()
                );
                ui.label(RichText::new(z).size(12.0).weak());
                ui.separator();
                if let Some(ms) = self.d.last_calc_ms {
                    ui.label(RichText::new(format!("{ms} ms")).size(12.0).weak()).on_hover_text("Duration of the last calculation");
                    ui.separator();
                }
                if self.d.calc.is_busy() {
                    ui.spinner();
                }
                let c = self.d.editor.cursor();
                let before: String = self.d.editor.text.chars().take(c).collect();
                let line = before.matches('\n').count() + 1;
                let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
                ui.label(RichText::new(format!("Ln {line}, Col {col}")).size(12.0));
            });
        });
    }

    fn keyboard_rows(&self) -> Vec<Vec<(String, String)>> {
        match self.kbd_tab {
            KbdTab::Favorites => self
                .settings
                .keyboard_favorites
                .chunks(10)
                .map(|c| c.iter().map(|f| (f.label.clone(), f.action.clone())).collect())
                .collect(),
            _ => {
                let range = match self.kbd_tab {
                    KbdTab::Basic => 0..10,
                    KbdTab::Functions => 10..18,
                    _ => 18..26,
                };
                let upper = self.kbd_tab == KbdTab::Greek && self.greek_upper;
                data::KEYBOARD_ROWS
                    .iter()
                    .map(|row| {
                        row[range.clone()]
                            .iter()
                            .map(|(l, a)| match data::greek_upper(l) {
                                Some(u) if upper => (u.to_string(), u.to_string()),
                                _ => (l.to_string(), a.to_string()),
                            })
                            .collect()
                    })
                    .collect()
            }
        }
    }

    fn keyboard(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // Segmented control.
            let (seg_w, seg_h) = (92.0, 24.0);
            let total = 4.0 * seg_w + 8.0;
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(total, seg_h + 4.0), egui::Sense::hover());
            let dark = self.settings.dark_preview;
            let track = if dark { Color32::from_rgb(0x2c, 0x2c, 0x2e) } else { Color32::from_rgb(0xe3, 0xe3, 0xe8) };
            let thumb = if dark { Color32::from_rgb(0x63, 0x63, 0x66) } else { Color32::WHITE };
            ui.painter().rect_filled(rect, 8.0, track);
            for (i, (tab, name)) in [
                (KbdTab::Favorites, "Favorites"),
                (KbdTab::Basic, "Basic"),
                (KbdTab::Functions, "Functions"),
                (KbdTab::Greek, "Greek"),
            ]
            .into_iter()
            .enumerate()
            {
                let r = egui::Rect::from_min_size(rect.min + egui::vec2(4.0 + i as f32 * seg_w, 2.0), egui::vec2(seg_w, seg_h));
                let resp = ui.interact(r, ui.id().with(("kbd-tab", i)), egui::Sense::click());
                let selected = self.kbd_tab == tab;
                if selected {
                    ui.painter().rect_filled(r.shrink(1.0), 6.0, thumb);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r.shrink(1.0), 6.0, thumb.gamma_multiply(0.35));
                }
                let color = ui.visuals().text_color();
                let font = egui::FontId::proportional(13.0);
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, name, font, color);
                if resp.clicked() {
                    self.kbd_tab = tab;
                }
            }
        });
        ui.add_space(3.0);
        let rows = self.keyboard_rows();
        if rows.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(14.0);
                ui.label(RichText::new("Right-click a button to add it to Favorites.").weak());
                ui.add_space(14.0);
            });
            return;
        }
        let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(1) as f32;
        let gap = 4.0;
        let w = ((ui.available_width() - 16.0 - gap * (ncols - 1.0)) / ncols).clamp(44.0, 150.0);
        let h = 28.0;
        let mut clicked: Option<String> = None;
        let mut fav: Option<(String, String)> = None;
        for row in rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let used = row.len() as f32 * w + (row.len() as f32 - 1.0) * gap;
                ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
                for (label, action) in row {
                    let mut text = RichText::new(&label).size(14.0);
                    if action == data::KBD_CLEAR {
                        text = text.color(Color32::from_rgb(0xcc, 0x44, 0x33)).strong();
                    }
                    let special = [data::KBD_CLEAR, data::KBD_BACKSPACE, data::KBD_CASE].contains(&action.as_str());
                    let tip = match action.as_str() {
                        data::KBD_CLEAR => "Clear editor (Ctrl+Z restores)".to_string(),
                        data::KBD_BACKSPACE => "Backspace".to_string(),
                        data::KBD_CASE => "Toggle Greek upper/lower case".to_string(),
                        a => format!("Insert {}\nRight-click: add/remove favorite", a.replace('\n', "↵")),
                    };
                    let b = ui.add_sized([w, h], egui::Button::new(text)).on_hover_text(tip);
                    if b.clicked() {
                        clicked = Some(action.clone());
                    }
                    if b.secondary_clicked() && !special {
                        fav = Some((label.clone(), action.clone()));
                    }
                }
            });
        }
        ui.add_space(3.0);
        if let Some(a) = clicked {
            match a.as_str() {
                data::KBD_CLEAR => {
                    let n = self.d.editor.text.chars().count();
                    self.d.editor.replace_range(0, n, "");
                    self.after_edit();
                }
                data::KBD_BACKSPACE => {
                    self.d.editor.backspace();
                    self.after_edit();
                }
                data::KBD_CASE => self.greek_upper = !self.greek_upper,
                other => {
                    let s = other.to_string();
                    self.insert(&s);
                }
            }
        }
        if let Some((l, a)) = fav {
            let added = self.settings.toggle_favorite(&l, &a);
            self.save_settings();
            self.set_status(if added { format!("Favorite added: {l}") } else { format!("Favorite removed: {l}") });
        }
    }

    fn syntax_menu(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let current = self.syntax_colors().name;
        ui.menu_button("🎨 Syntax ▾", |ui| {
            ui.set_min_width(210.0);
            for (dark, title, list) in [(false, "Light themes", crate::highlight::LIGHT_THEMES), (true, "Dark themes", crate::highlight::DARK_THEMES)] {
                ui.label(RichText::new(title).small().weak());
                for t in list {
                    let selected = t.dark == self.settings.dark_preview && t.name == current;
                    let resp = ui.horizontal(|ui| {
                        // Colour preview swatch.
                        let (r, _) = ui.allocate_exact_size(egui::vec2(34.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 3.0, t.background);
                        for (k, c) in [t.var, t.unit, t.func, t.comment].into_iter().enumerate() {
                            let cr = egui::Rect::from_min_size(r.min + egui::vec2(3.0 + k as f32 * 7.5, 4.0), egui::vec2(6.0, 6.0));
                            ui.painter().rect_filled(cr, 1.5, c);
                        }
                        ui.selectable_label(selected, t.name)
                    });
                    if resp.inner.clicked() {
                        if dark {
                            self.settings.syntax_dark = t.name.to_string();
                        } else {
                            self.settings.syntax_light = t.name.to_string();
                        }
                        if self.settings.dark_preview != dark {
                            self.settings.dark_preview = dark;
                            setup_style(ctx, dark);
                            self.recalc_all();
                        }
                        self.save_settings();
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            }
        })
        .response
        .on_hover_text("Editor colour theme");
    }
}
