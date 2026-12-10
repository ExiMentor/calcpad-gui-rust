//! Worksheet tabs: create, activate, close, move to a new window, and the
//! docking area (drag tabs to reorder, split side by side, float them as
//! separate panels and drag them back in).

use super::doc::Doc;
use super::{After, App, Modal, DEBOUNCE};
use crate::highlight::Colors;
use crate::settings::Settings;
use egui::{Color32, RichText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{DockArea, NodeIndex, SurfaceIndex, TabViewer};

/// Things the tab area asks the window to do after drawing.
enum TabEvent {
    New,
    Dragging(u64),
    MoveToWindow(u64, egui::ViewportId),
    CloseRequested(u64),
    Closed(u64),
    LoadDemo(u64),
    ToNewWindow(u64),
    Status(String),
    Copy(String),
    ImportBom(u64),
}

struct Viewer<'a> {
    active: &'a mut Doc,
    others: &'a mut Vec<Doc>,
    settings: &'a mut Settings,
    colors: Colors,
    events: Vec<TabEvent>,
    windows: Vec<(egui::ViewportId, String)>,
}

impl Viewer<'_> {
    fn doc(&mut self, id: u64) -> Option<&mut Doc> {
        if self.active.id == id {
            Some(self.active)
        } else {
            self.others.iter_mut().find(|d| d.id == id)
        }
    }
}

impl TabViewer for Viewer<'_> {
    type Tab = u64;

    fn title(&mut self, tab: &mut u64) -> egui::WidgetText {
        match self.doc(*tab) {
            Some(d) => {
                let t = if d.dirty { format!("• {}", d.name()) } else { d.name() };
                t.into()
            }
            None => "?".into(),
        }
    }

    fn id(&mut self, tab: &mut u64) -> egui::Id {
        egui::Id::new(("cp-tab", *tab))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut u64) {
        let id = *tab;
        let colors = self.colors;
        let settings: &mut Settings = self.settings;
        let mut events = Vec::new();
        let is_active = self.active.id == id;
        let Some(doc) = (if is_active { Some(&mut *self.active) } else { self.others.iter_mut().find(|d| d.id == id) }) else {
            return;
        };
        if settings.variables_visible {
            let mut acts = Vec::new();
            let auto = settings.auto_refresh;
            let max_h = (ui.available_height() * 0.8).max(120.0);
            let r = egui::TopBottomPanel::bottom(egui::Id::new(("variables-panel", id)))
                .resizable(true)
                .default_height(settings.variables_height.min(max_h))
                .height_range(90.0..=max_h)
                .frame(egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(8, 4)))
                .show_inside(ui, |ui| super::variables::panel(ui, doc, auto, &mut acts));
            settings.variables_height = r.response.rect.height();
            for a in acts {
                match a {
                    super::variables::PanelAction::ImportBom => events.push(TabEvent::ImportBom(id)),
                    super::variables::PanelAction::Status(m) => events.push(TabEvent::Status(m)),
                }
            }
        }
        if settings.outline_visible {
            let mut jump = None;
            egui::SidePanel::left(egui::Id::new(("outline-panel", id)))
                .resizable(true)
                .default_width(230.0)
                .width_range(140.0..=420.0)
                .show_inside(ui, |ui| {
                    let preview = &doc.preview;
                    jump = crate::outline::ui(ui, &doc.editor.text, egui::Id::new(("outline", id)), |l| preview.line_text(l));
                });
            if let Some(l) = jump {
                doc.editor.goto_line(l);
                doc.editor.focus();
                doc.preview.reveal_line(l);
            }
        }
        let full = ui.available_rect_before_wrap();
        let editor_w = (full.width() * settings.split_ratio).clamp(160.0, (full.width() - 160.0).max(170.0));
        egui::SidePanel::left(egui::Id::new(("editor-panel", id)))
            .resizable(true)
            .default_width(editor_w)
            .width_range(160.0..=(full.width() - 160.0).max(170.0))
            .frame(egui::Frame::new())
            .show_inside(ui, |ui| {
                if ui.rect_contains_pointer(ui.max_rect()) {
                    let steps = crate::zoom::wheel_steps(ui, egui::Id::new(("editor-wheel-zoom", id)));
                    if steps != 0 {
                        settings.editor_zoom = crate::zoom::apply(settings.editor_zoom, steps);
                        events.push(TabEvent::Status(format!("Editor zoom: {}%", (settings.editor_zoom * 100.0).round())));
                    }
                }
                if doc.form_mode {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, ui.visuals().window_fill);
                    let size = (crate::editor::EDITOR_BASE_PX * settings.editor_zoom).round();
                    if let Some(new_text) = crate::form::ui(ui, &doc.editor.text, egui::Id::new(("input-form", id)), size) {
                        let n = doc.editor.text.chars().count();
                        doc.editor.replace_range(0, n, &new_text);
                        doc.update_dirty();
                        doc.schedule(DEBOUNCE);
                    }
                    return;
                }
                doc.editor.wrap = settings.word_wrap;
                // Completion knows the global variables (also after imports, renames, deletes, opening).
                if doc.editor.global_names_rev != Some(doc.globals_rev) {
                    let mut names: Vec<String> = doc.globals.names().into_iter().collect();
                    names.sort();
                    doc.editor.global_names = names;
                    doc.editor.global_names_rev = Some(doc.globals_rev);
                }
                let scroll = if settings.word_wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
                scroll.id_salt(("editor-scroll", id, settings.word_wrap)).auto_shrink([false, false]).show(ui, |ui| {
                    if doc.editor.ui(ui, settings.editor_zoom, &colors, true) {
                        doc.editor.mark = None;
                        doc.update_dirty();
                        if settings.auto_refresh {
                            doc.schedule(DEBOUNCE);
                        }
                    }
                });
            });

        let cursor_line = Some(doc.editor.cursor_line());
        let follow = settings.follow_cursor && doc.editor.has_focus;
        egui::CentralPanel::default().frame(egui::Frame::new()).show_inside(ui, |ui| {
            if !doc.preview.has_content() && doc.editor.text.trim().is_empty() {
                let rect = ui.available_rect_before_wrap();
                let bg = if settings.dark_preview { Color32::from_rgb(0x1e, 0x1e, 0x1e) } else { Color32::WHITE };
                ui.painter().rect_filled(rect, 0.0, bg);
                ui.add_space(30.0);
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Press Calculate (F5) or start typing...").size(20.0).color(Color32::from_gray(0x88)));
                        ui.add_space(14.0);
                        if ui.button("Load demo worksheet").clicked() {
                            events.push(TabEvent::LoadDemo(id));
                        }
                        ui.add_space(18.0);
                        ui.label(
                            RichText::new("Ctrl+O open · Ctrl+T new tab · F5 calculate · Ctrl+F find · F1 all shortcuts\nDrag a tab to move it, split the view or float it; drop .cpd files here to open them.")
                                .weak(),
                        );
                    });
                });
                return;
            }
            let out = doc.preview.ui(ui, settings.preview_zoom, settings.dark_preview, cursor_line, follow);
            if out.zoom_steps != 0 {
                settings.preview_zoom = crate::zoom::apply(settings.preview_zoom, out.zoom_steps);
                events.push(TabEvent::Status(format!("Report zoom: {}%", (settings.preview_zoom * 100.0).round())));
            }
            if let Some(l) = out.jump_to_line {
                doc.editor.goto_line(l);
            }
            if let Some(t) = out.copied {
                events.push(TabEvent::Copy(t));
            }
            if let Some((line, t)) = out.insert_after {
                doc.editor.insert_line_after(line, &t);
                doc.update_dirty();
                if settings.auto_refresh {
                    doc.schedule(DEBOUNCE);
                }
            }
        });
        self.events.extend(events);
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, tab: &mut u64, _surface: SurfaceIndex, _node: NodeIndex) {
        if ui.button("Move to new window").clicked() {
            self.events.push(TabEvent::ToNewWindow(*tab));
            ui.close();
        }
        if !self.windows.is_empty() {
            ui.menu_button("Move to window", |ui| {
                for (vid, name) in &self.windows {
                    if ui.button(name).clicked() {
                        self.events.push(TabEvent::MoveToWindow(*tab, *vid));
                        ui.close();
                    }
                }
            });
        }
        if ui.button("Close tab").clicked() {
            let dirty = self.doc(*tab).is_some_and(|d| d.dirty);
            self.events.push(if dirty { TabEvent::CloseRequested(*tab) } else { TabEvent::Closed(*tab) });
            ui.close();
        }
    }

    fn on_close(&mut self, tab: &mut u64) -> OnCloseResponse {
        let id = *tab;
        if self.doc(id).is_some_and(|d| d.dirty) {
            self.events.push(TabEvent::CloseRequested(id));
            OnCloseResponse::Ignore
        } else {
            self.events.push(TabEvent::Closed(id));
            OnCloseResponse::Close
        }
    }

    fn on_tab_button(&mut self, tab: &mut u64, response: &egui::Response) {
        if response.dragged() || response.ctx.is_being_dragged(response.id) {
            self.events.push(TabEvent::Dragging(*tab));
        }
    }

    /// No floating panels inside the window: tabs dragged out become real windows.
    fn allowed_in_windows(&self, _tab: &mut u64) -> bool {
        false
    }

    fn on_add(&mut self, _surface: SurfaceIndex, _node: NodeIndex) {
        self.events.push(TabEvent::New);
    }

    fn scroll_bars(&self, _tab: &u64) -> [bool; 2] {
        [false, false]
    }

    fn clear_background(&self, _tab: &u64) -> bool {
        false
    }
}

impl App {
    fn all_ids(&self) -> Vec<u64> {
        std::iter::once(self.d.id).chain(self.others.iter().map(|d| d.id)).collect()
    }

    /// Open a new, empty tab and make it active.
    pub(super) fn new_tab(&mut self) {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        let doc = Doc::new(id, &self.egui_ctx);
        let old = std::mem::replace(&mut self.d, doc);
        self.others.push(old);
        self.dock.push_to_focused_leaf(id);
        self.focus_in_dock(id);
        self.d.editor.focus();
    }

    fn focus_in_dock(&mut self, id: u64) {
        if let Some((s, n, t)) = self.dock.find_tab(&id) {
            self.dock.set_active_tab((s, n, t));
            self.dock.set_focused_node_and_surface((s, n));
        }
    }

    /// Make the tab with `id` the active worksheet.
    pub(super) fn activate(&mut self, id: u64) {
        if self.dock.find_tab(&id).is_none() && self.window_of(id).is_some() {
            // The worksheet lives in another window: bring that window forward.
            self.focus_doc(id);
            return;
        }
        self.swap_in(id);
        self.focus_in_dock(id);
    }

    /// Switch to the next/previous tab in tab-bar order.
    pub(super) fn cycle_tab(&mut self, forward: bool) {
        let order: Vec<u64> = self.dock.iter_all_tabs().map(|(_, t)| *t).collect();
        if order.len() < 2 {
            return;
        }
        let pos = order.iter().position(|&t| t == self.d.id).unwrap_or(0);
        let next = if forward { (pos + 1) % order.len() } else { (pos + order.len() - 1) % order.len() };
        self.activate(order[next]);
    }

    /// Tab already showing `path`, if any.
    pub(super) fn tab_for_path(&self, path: &std::path::Path) -> Option<u64> {
        std::iter::once(&self.d)
            .chain(self.others.iter())
            .find(|d| d.current_file.as_deref() == Some(path))
            .map(|d| d.id)
    }

    /// Remove a tab without asking (the caller handled unsaved changes).
    pub(super) fn close_tab(&mut self, id: u64) {
        let vid = self.window_of(id).unwrap_or(self.cur_win);
        {
            let dock = self.dock_of(vid);
            if let Some(loc) = dock.find_tab(&id) {
                dock.remove_tab(loc);
            }
        }
        self.take_doc(id);
        if vid == self.cur_win {
            // Picks another tab, or a fresh one in the main window, or closes a detached window.
            self.switch_to(vid);
            let id = self.d.id;
            self.focus_in_dock(id);
        } else if super::multiwin::dock_tabs(self.dock_of(vid)).is_empty() {
            if vid == egui::ViewportId::ROOT {
                let nid = self.add_blank_doc();
                *self.dock_of(vid) = egui_dock::DockState::new(vec![nid]);
                if let Some(i) = self.win_index(vid) {
                    self.wins[i].active = nid;
                }
            } else if let Some(i) = self.win_index(vid) {
                self.wins[i].closed = true;
            }
        }
    }

    /// Ask about unsaved tabs one after another, then close the window.
    pub(super) fn request_app_close(&mut self, ctx: &egui::Context) {
        let next = std::iter::once(&self.d)
            .chain(self.others.iter())
            .find(|d| d.dirty && !self.close_confirmed.contains(&d.id))
            .map(|d| d.id);
        match next {
            Some(id) => {
                let w = self.focus_doc(id);
                self.modal_win = Some(w);
                self.modal = Modal::Unsaved(After::Close);
            }
            None => {
                let _ = ctx;
                self.save_settings();
                self.allow_close = true;
                self.egui_ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        }
    }

    /// Move a tab into its own top-level window (context menu).
    fn move_to_new_window(&mut self, id: u64) {
        let base = self.win_index(self.cur_win).and_then(|i| self.wins[i].rect).map(|r| r.min).unwrap_or(egui::Pos2::new(40.0, 40.0));
        self.detach_tab(id, base + egui::vec2(120.0, 110.0));
    }

    /// Draw the tab area and apply what happened in it.
    pub(super) fn dock_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let colors = self.syntax_colors();
        let mut style = egui_dock::Style::from_egui(ctx.style().as_ref());
        let dark = self.settings.dark_preview;
        style.tab_bar.height = 30.0;
        style.tab_bar.bg_fill = ctx.style().visuals.panel_fill;
        style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
        style.tab.tab_body.inner_margin = egui::Margin::ZERO;
        style.tab.tab_body.stroke = egui::Stroke::NONE;
        let accent = super::accent(dark);
        style.tab.focused.outline_color = accent;
        style.tab.active.corner_radius = egui::CornerRadius::same(6);
        style.tab.focused.corner_radius = egui::CornerRadius::same(6);
        style.tab.inactive.corner_radius = egui::CornerRadius::same(6);
        style.tab.hovered.corner_radius = egui::CornerRadius::same(6);
        style.main_surface_border_stroke = egui::Stroke::NONE;

        let windows = self.other_windows();
        let dock_rect = ui.max_rect();
        let mut viewer = Viewer {
            active: &mut self.d,
            others: &mut self.others,
            settings: &mut self.settings,
            colors,
            events: Vec::new(),
            windows,
        };
        DockArea::new(&mut self.dock)
            .id(egui::Id::new(("worksheet-dock", self.cur_win)))
            .style(style)
            .show_add_buttons(true)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .window_bounds(ui.max_rect())
            .show_inside(ui, &mut viewer);
        let events = std::mem::take(&mut viewer.events);

        // Highlight this window while a tab from another window hovers over it.
        if self.drop_target == Some(self.cur_win) {
            let bar = egui::Rect::from_min_size(dock_rect.min, egui::vec2(dock_rect.width(), 30.0));
            let p = ui.painter();
            p.rect_filled(bar, 4.0, accent.gamma_multiply(0.18));
            p.rect_stroke(dock_rect.shrink(1.0), 4.0, egui::Stroke::new(2.0_f32, accent), egui::StrokeKind::Inside);
            p.text(bar.center(), egui::Align2::CENTER_CENTER, "Drop to add the tab here", egui::FontId::proportional(13.0), accent);
            ctx.request_repaint();
        }
        let dock_id = egui::Id::new(("worksheet-dock", self.cur_win));
        let dragging = events.iter().find_map(|e| if let TabEvent::Dragging(t) = e { Some(*t) } else { None }).or_else(|| {
            // Same id scheme egui_dock uses for its tab buttons.
            super::multiwin::dock_tabs(&self.dock).into_iter().find(|tab| {
                self.dock.find_tab(tab).is_some_and(|(s, n, t)| {
                    let id = dock_id.with((s, "surface")).with((n, "node")).with((t.0, "tab"));
                    ctx.is_being_dragged(id)
                })
            })
        });
        self.track_tab_drag(ctx, dragging);

        // Follow the focused tab.
        let focused = self.dock.find_active_focused().map(|(_, t)| *t);
        if let Some(id) = focused {
            if id != self.d.id {
                self.activate(id);
            }
        }
        // Tabs whose panel vanished (e.g. closed floating window) are closed too.
        let in_dock: Vec<u64> = self.dock.iter_all_tabs().map(|(_, t)| *t).collect();
        for id in self.all_ids() {
            // Only worksheets that belong to no window at all.
            if !in_dock.contains(&id)
                && self.window_of(id).is_none()
                && !events.iter().any(|e| matches!(e, TabEvent::CloseRequested(x) | TabEvent::Closed(x) if *x == id))
            {
                // Re-dock rather than lose a worksheet silently.
                self.dock.push_to_first_leaf(id);
            }
        }

        for e in events {
            match e {
                TabEvent::New => {
                    self.new_tab();
                }
                TabEvent::Closed(id) => self.close_tab(id),
                TabEvent::ImportBom(id) => self.request_bom_import(ctx, id),
                TabEvent::CloseRequested(id) => {
                    self.activate(id);
                    self.modal = Modal::Unsaved(After::CloseTab(id));
                }
                TabEvent::LoadDemo(id) => {
                    self.activate(id);
                    self.load_demo();
                }
                TabEvent::ToNewWindow(id) => self.move_to_new_window(id),
                TabEvent::MoveToWindow(id, vid) => {
                    self.activate(id);
                    self.move_tab_to_window(id, vid);
                }
                TabEvent::Dragging(_) => {}
                TabEvent::Status(s) => self.set_status(s),
                TabEvent::Copy(t) => {
                    ctx.copy_text(t);
                    self.set_status("Copied to clipboard.");
                }
            }
        }
    }
}
