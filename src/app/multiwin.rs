//! Real top-level windows (browser-style tabs).
//!
//! All worksheets live in one pool (`App::d` + `App::others`); every window owns
//! only a `DockState` of worksheet ids. Moving a tab between windows moves its id,
//! so a document is never duplicated or lost. `App::dock` always holds the dock
//! of the window that is being drawn (`App::cur_win`); the other docks are kept
//! in `App::wins`.

use super::doc::Doc;
use super::{After, App, Modal};
use egui::{Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use egui_dock::DockState;
use std::sync::Arc;

pub(super) struct Win {
    pub vid: ViewportId,
    /// Dock of this window (placeholder while the window is being drawn).
    pub dock: DockState<u64>,
    /// Worksheet focused in this window.
    pub active: u64,
    /// Last known inner rectangle on the desktop (points).
    pub rect: Option<Rect>,
    /// Initial placement of a new window.
    pub start_pos: Option<Pos2>,
    pub start_size: Vec2,
    pub closed: bool,
}

/// A tab drag that may leave its window.
#[derive(Clone, Copy)]
pub(super) struct TabDrag {
    pub tab: u64,
    pub from: ViewportId,
    /// Last pointer position in the source window (local points).
    pub local: Option<Pos2>,
}

pub(super) fn empty_dock() -> DockState<u64> {
    DockState::new(Vec::new())
}

pub(super) fn dock_tabs(d: &DockState<u64>) -> Vec<u64> {
    d.iter_all_tabs().map(|(_, t)| *t).collect()
}

impl App {
    pub(super) fn win_index(&self, vid: ViewportId) -> Option<usize> {
        self.wins.iter().position(|w| w.vid == vid && !w.closed)
    }

    /// Dock of any window.
    pub(super) fn dock_of(&mut self, vid: ViewportId) -> &mut DockState<u64> {
        if vid == self.cur_win {
            &mut self.dock
        } else {
            let i = self.wins.iter().position(|w| w.vid == vid).expect("window exists");
            &mut self.wins[i].dock
        }
    }

    /// Window that shows the tab `id`.
    pub(super) fn window_of(&self, id: u64) -> Option<ViewportId> {
        if self.dock.find_tab(&id).is_some() {
            return Some(self.cur_win);
        }
        self.wins.iter().find(|w| !w.closed && w.vid != self.cur_win && w.dock.find_tab(&id).is_some()).map(|w| w.vid)
    }

    /// Make `vid` the window being worked on (swap its dock and active worksheet in).
    pub(super) fn switch_to(&mut self, vid: ViewportId) {
        let same = vid == self.cur_win;
        if !same {
            let cur = self.cur_win;
            if let Some(i) = self.wins.iter().position(|w| w.vid == cur) {
                self.wins[i].active = self.d.id;
                std::mem::swap(&mut self.dock, &mut self.wins[i].dock);
            }
            if let Some(i) = self.wins.iter().position(|w| w.vid == vid) {
                std::mem::swap(&mut self.dock, &mut self.wins[i].dock);
            }
            self.cur_win = vid;
        }
        let want = if same { self.d.id } else { self.win_index(vid).map(|i| self.wins[i].active).unwrap_or(self.d.id) };
        let tabs = dock_tabs(&self.dock);
        let target = if tabs.contains(&want) { Some(want) } else { tabs.first().copied() };
        match target {
            Some(t) => self.swap_in(t),
            None if vid == ViewportId::ROOT => {
                // The main window always keeps one tab.
                let id = self.add_blank_doc();
                self.dock = DockState::new(vec![id]);
                self.swap_in(id);
            }
            None => {
                if let Some(i) = self.win_index(vid) {
                    self.wins[i].closed = true;
                }
            }
        }
    }

    /// Bring a pooled worksheet into `self.d` (no dock change).
    pub(super) fn swap_in(&mut self, id: u64) {
        if self.d.id != id {
            if let Some(i) = self.others.iter().position(|d| d.id == id) {
                std::mem::swap(&mut self.d, &mut self.others[i]);
                self.d.editor.mark = None;
            }
        }
    }

    /// New pooled worksheet (not yet in any dock).
    pub(super) fn add_blank_doc(&mut self) -> u64 {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        self.others.push(Doc::new(id, &self.egui_ctx));
        id
    }

    /// Remove a worksheet from the pool.
    pub(super) fn take_doc(&mut self, id: u64) {
        if self.d.id == id {
            match self.others.pop() {
                Some(n) => self.d = n,
                None => {
                    let nid = self.next_doc_id;
                    self.next_doc_id += 1;
                    self.d = Doc::new(nid, &self.egui_ctx);
                }
            }
        } else {
            self.others.retain(|d| d.id != id);
        }
    }

    /// Focus the window and tab showing `id`; returns that window.
    pub(super) fn focus_doc(&mut self, id: u64) -> ViewportId {
        let vid = self.window_of(id).unwrap_or(self.cur_win);
        if vid == self.cur_win {
            self.activate(id);
        } else {
            let dock = self.dock_of(vid);
            if let Some((s, n, t)) = dock.find_tab(&id) {
                dock.set_active_tab((s, n, t));
                dock.set_focused_node_and_surface((s, n));
            }
            if let Some(i) = self.win_index(vid) {
                self.wins[i].active = id;
            }
            self.egui_ctx.send_viewport_cmd_to(vid, ViewportCommand::Focus);
        }
        vid
    }

    fn new_win(&mut self, tab: u64, pos: Option<Pos2>, size: Vec2) -> ViewportId {
        self.win_counter += 1;
        let vid = ViewportId::from_hash_of(("calcpad-window", self.win_counter));
        self.wins.push(Win {
            vid,
            dock: DockState::new(vec![tab]),
            active: tab,
            rect: None,
            start_pos: pos,
            start_size: size,
            closed: false,
        });
        vid
    }

    fn current_size(&self) -> Vec2 {
        self.win_index(self.cur_win)
            .and_then(|i| self.wins[i].rect)
            .map(|r| r.size())
            .unwrap_or(Vec2::new(1200.0, 800.0))
    }

    /// Ctrl+N: a new window with an empty worksheet.
    pub(super) fn open_new_window(&mut self) {
        let id = self.add_blank_doc();
        let pos = self.win_index(self.cur_win).and_then(|i| self.wins[i].rect).map(|r| r.min + Vec2::splat(40.0));
        let size = self.current_size();
        self.new_win(id, pos, size);
        self.set_status("Opened new window.");
    }

    /// Take a tab out of the current window. Returns false when it is the
    /// window's only tab (then the whole window moves instead).
    fn remove_from_current(&mut self, tab: u64) -> bool {
        if dock_tabs(&self.dock).len() <= 1 {
            return false;
        }
        if let Some(loc) = self.dock.find_tab(&tab) {
            self.dock.remove_tab(loc);
        }
        if self.d.id == tab {
            if let Some(next) = dock_tabs(&self.dock).first().copied() {
                self.activate(next);
            }
        }
        true
    }

    /// Detach a tab into its own top-level window at `pos` (desktop points).
    pub(super) fn detach_tab(&mut self, tab: u64, pos: Pos2) {
        let origin = pos - Vec2::new(60.0, 50.0);
        if !self.remove_from_current(tab) {
            // Only tab: move the whole window, like a browser.
            self.egui_ctx.send_viewport_cmd_to(self.cur_win, ViewportCommand::OuterPosition(origin));
            return;
        }
        let size = self.current_size();
        let name = self.doc_name(tab);
        self.new_win(tab, Some(origin), size);
        self.set_status(format!("{name} now has its own window."));
    }

    /// Move a tab into another existing window.
    pub(super) fn move_tab_to_window(&mut self, tab: u64, target: ViewportId) {
        if target == self.cur_win || self.win_index(target).is_none() {
            return;
        }
        let name = self.doc_name(tab);
        let only_tab = !self.remove_from_current(tab);
        if only_tab {
            if let Some(loc) = self.dock.find_tab(&tab) {
                self.dock.remove_tab(loc);
            }
        }
        {
            let dock = self.dock_of(target);
            if dock_tabs(dock).is_empty() {
                *dock = DockState::new(vec![tab]);
            } else {
                dock.push_to_focused_leaf(tab);
            }
            if let Some((s, n, t)) = dock.find_tab(&tab) {
                dock.set_active_tab((s, n, t));
                dock.set_focused_node_and_surface((s, n));
            }
        }
        if let Some(i) = self.win_index(target) {
            self.wins[i].active = tab;
        }
        if only_tab {
            if self.cur_win == ViewportId::ROOT {
                // The main window cannot disappear: it takes over the target window.
                self.adopt_window(target);
            } else if let Some(i) = self.win_index(self.cur_win) {
                self.wins[i].closed = true;
            }
        } else {
            self.egui_ctx.send_viewport_cmd_to(target, ViewportCommand::Focus);
        }
        self.set_status(format!("Moved {name} to another window."));
    }

    /// The main window takes over the tabs, place and size of window `src`.
    fn adopt_window(&mut self, src: ViewportId) {
        let Some(i) = self.win_index(src) else { return };
        let dock = std::mem::replace(self.dock_of(src), empty_dock());
        let active = self.wins[i].active;
        let rect = self.wins[i].rect;
        self.wins[i].closed = true;
        *self.dock_of(ViewportId::ROOT) = dock;
        if let Some(r) = self.win_index(ViewportId::ROOT) {
            self.wins[r].active = active;
        }
        if self.cur_win == ViewportId::ROOT {
            self.swap_in(active);
        }
        if let Some(rect) = rect {
            let ctx = &self.egui_ctx;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::OuterPosition(rect.min - Vec2::new(0.0, 30.0)));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::InnerSize(rect.size()));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
    }

    pub(super) fn doc_name(&self, id: u64) -> String {
        std::iter::once(&self.d)
            .chain(self.others.iter())
            .find(|d| d.id == id)
            .map(|d| if d.dirty { format!("• {}", d.name()) } else { d.name() })
            .unwrap_or_default()
    }

    /// Other open windows (for "Move to window").
    pub(super) fn other_windows(&self) -> Vec<(ViewportId, String)> {
        self.wins
            .iter()
            .filter(|w| !w.closed && w.vid != self.cur_win)
            .map(|w| {
                let n = if w.vid == ViewportId::ROOT { "Main window".to_string() } else { "Window".to_string() };
                (w.vid, format!("{n}: {}", self.doc_name(w.active)))
            })
            .collect()
    }

    /// Close one window, asking about its unsaved worksheets first.
    pub(super) fn request_close_window(&mut self, vid: ViewportId) {
        let tabs = dock_tabs(self.dock_of(vid));
        let next = tabs.into_iter().find(|id| {
            !self.close_confirmed.contains(id)
                && std::iter::once(&self.d).chain(self.others.iter()).any(|d| d.id == *id && d.dirty)
        });
        match next {
            Some(id) => {
                let w = self.focus_doc(id);
                self.modal_win = Some(w);
                self.modal = Modal::Unsaved(After::CloseWindow(vid));
            }
            None => self.finalize_close_window(vid),
        }
    }

    fn finalize_close_window(&mut self, vid: ViewportId) {
        let others_open = self.wins.iter().any(|w| !w.closed && w.vid != ViewportId::ROOT);
        if vid == ViewportId::ROOT && !others_open {
            // Last window: quit (everything was confirmed).
            self.close_confirmed.clear();
            self.save_settings();
            // Clean exit: no crash copies needed any more.
            crate::recovery::remove_all_of(&self.recovery_dir, std::process::id());
            self.allow_close = true;
            self.egui_ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            return;
        }
        for id in dock_tabs(self.dock_of(vid)) {
            self.take_doc(id);
        }
        *self.dock_of(vid) = empty_dock();
        self.close_confirmed.clear();
        if vid == ViewportId::ROOT {
            if let Some(src) = self.wins.iter().find(|w| !w.closed && w.vid != ViewportId::ROOT).map(|w| w.vid) {
                self.adopt_window(src);
            }
        } else if let Some(i) = self.win_index(vid) {
            self.wins[i].closed = true;
        }
    }

    // ------------------------------------------------------------------ dragging

    /// Track a tab drag in the window being drawn; returns the drop result.
    pub(super) fn track_tab_drag(&mut self, ctx: &egui::Context, dragging: Option<u64>) {
        if let Some(tab) = dragging {
            if self.drag.is_none_or(|d| d.tab != tab) {
                self.drag = Some(TabDrag { tab, from: self.cur_win, local: None });
            }
        }
        let Some(mut drag) = self.drag else { return };
        if drag.from != self.cur_win {
            return;
        }
        // Pointer position, including the release position outside the window.
        let (latest, release) = ctx.input(|i| {
            let release = i.raw.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, .. } => Some(*pos),
                _ => None,
            });
            (i.pointer.latest_pos(), release)
        });
        if let Some(p) = latest {
            drag.local = Some(p);
        }
        let down = ctx.input(|i| i.pointer.primary_down());
        let local = release.or(drag.local);
        let win_rect = self.win_index(self.cur_win).and_then(|i| self.wins[i].rect);
        let global = match (local, win_rect) {
            (Some(l), Some(r)) => Some(r.min + l.to_vec2()),
            _ => None,
        };
        let target = global.and_then(|g| {
            self.wins
                .iter()
                .filter(|w| !w.closed && w.vid != self.cur_win)
                .find(|w| w.rect.is_some_and(|r| r.contains(g)))
                .map(|w| w.vid)
        });
        let outside = local.is_some_and(|l| !ctx.content_rect().expand(8.0).contains(l));
        if std::env::var_os("CALCPAD_GUI_DEBUG_KEYS").is_some() {
            eprintln!("drag tab={} down={down} release={release:?} local={local:?} win={win_rect:?} global={global:?} outside={outside} target={target:?}", drag.tab);
        }
        self.drop_target = if down && outside { target } else { None };
        if down && outside {
            self.status = match target {
                Some(_) => "Release to add the tab to that window.".into(),
                None => "Release to open the tab in a new window.".into(),
            };
            ctx.request_repaint();
        }
        if !down || release.is_some() {
            self.drag = None;
            self.drop_target = None;
            if outside {
                match (target, global) {
                    (Some(t), _) => self.move_tab_to_window(drag.tab, t),
                    (None, Some(g)) => self.detach_tab(drag.tab, g),
                    (None, None) => {
                        // Desktop position unknown (e.g. Wayland): still give it a window.
                        let p = win_rect.map(|r| r.min + Vec2::splat(60.0)).unwrap_or(Pos2::new(80.0, 80.0));
                        self.detach_tab(drag.tab, p);
                    }
                }
            }
        } else {
            self.drag = Some(drag);
        }
    }

    // ------------------------------------------------------------------ drawing

    /// Draw every detached window as its own native viewport.
    pub(super) fn draw_detached(&mut self, ctx: &egui::Context) {
        let list: Vec<(ViewportId, Option<Pos2>, Vec2)> = self
            .wins
            .iter()
            .filter(|w| !w.closed && w.vid != ViewportId::ROOT)
            .map(|w| (w.vid, w.start_pos, w.start_size))
            .collect();
        for (vid, pos, size) in list {
            let title = {
                let active = self.win_index(vid).map(|i| self.wins[i].active).unwrap_or(0);
                format!("{} - {}", self.doc_name(active), crate::data::APP_TITLE)
            };
            let mut builder = ViewportBuilder::default()
                .with_title(title)
                .with_app_id(crate::data::APP_ID)
                .with_inner_size(size)
                .with_min_inner_size([620.0, 420.0])
                .with_icon(self.icon.clone())
                .with_drag_and_drop(true);
            if let Some(p) = pos {
                builder = builder.with_position(p);
            }
            ctx.show_viewport_immediate(vid, builder, |vctx, _class| {
                self.switch_to(vid);
                if self.win_index(vid).is_some() {
                    self.frame_ui(vctx);
                }
            });
        }
        self.switch_to(ViewportId::ROOT);
        self.wins.retain(|w| !w.closed || w.vid == ViewportId::ROOT);
    }
}

pub(super) fn icon_arc() -> Arc<egui::IconData> {
    Arc::new(super::icon_data())
}
