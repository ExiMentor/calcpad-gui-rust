//! Main window: toolbar, editor, report, symbol keyboard, search, dialogs.
//!
//! * `actions` – files, exports, editing, shortcuts
//! * `panels`  – toolbar, search bar, status bar, keyboard, welcome view
//! * `windows` – modals, settings/help/symbol windows, title, screenshot mode

mod actions;
mod doc;
mod multiwin;
mod panels;
mod tabs;
mod windows;

use crate::data;
use crate::engine::{Engine, Format};
use crate::settings::{self, Settings};
use doc::Doc;
use std::collections::HashSet;
use egui::{Color32, Vec2, ViewportCommand};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

pub struct StartOptions {
    /// Worksheets to open, one tab each.
    pub files: Vec<PathBuf>,
    /// Temporary file whose content opens as an untitled tab (then deleted);
    /// used when a tab is moved into a new window.
    pub import: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
}

/// What to do once unsaved changes were saved or discarded.
#[derive(Clone, Debug, PartialEq)]
enum After {
    Nothing,
    Close,
    CloseTab(u64),
    CloseWindow(egui::ViewportId),
    #[allow(dead_code)]
    OpenDialog,
    OpenPath(PathBuf),
}

enum Modal {
    None,
    Unsaved(After),
    Message { title: String, text: String },
}

enum Msg {
    OpenPicked(Vec<PathBuf>),
    SavePicked(Option<PathBuf>, After),
    ExportPicked(Option<PathBuf>, Format),
    ExportDone(Result<String, String>),
    QuickDocxDone(Result<PathBuf, String>),
    EnginePicked(Option<PathBuf>),
    BrowserReady(Result<PathBuf, String>),
}

#[derive(Clone, Copy, PartialEq)]
enum KbdTab {
    Favorites,
    Basic,
    Functions,
    Greek,
}

const DEBOUNCE: Duration = Duration::from_millis(700);
const INITIAL_DELAY: Duration = Duration::from_millis(400);

pub struct App {
    settings: Settings,
    settings_path: PathBuf,
    /// The active worksheet (focused tab).
    d: Doc,
    /// All other open worksheets.
    others: Vec<Doc>,
    /// Dock of the window being drawn (see `multiwin`).
    dock: egui_dock::DockState<u64>,
    cur_win: egui::ViewportId,
    wins: Vec<multiwin::Win>,
    win_counter: u64,
    focused_win: egui::ViewportId,
    modal_win: Option<egui::ViewportId>,
    drag: Option<multiwin::TabDrag>,
    drop_target: Option<egui::ViewportId>,
    icon: std::sync::Arc<egui::IconData>,
    next_doc_id: u64,
    close_confirmed: HashSet<u64>,
    egui_ctx: egui::Context,
    engine: Result<Engine, String>,
    status: String,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    dialog_busy: bool,
    export_busy: bool,
    quick_busy: bool,
    modal: Modal,
    allow_close: bool,
    search_visible: bool,
    search_focus: bool,
    find_text: String,
    replace_text: String,
    symbols_open: bool,
    symbols_query: String,
    symbols_focus: bool,
    kbd_tab: KbdTab,
    greek_upper: bool,
    settings_open: bool,
    help_open: bool,
    doctor_text: Option<String>,
    font_report: Vec<String>,
    title: String,
    screenshot: Option<PathBuf>,
    frames: u32,
    screenshot_requested: bool,
    started: Instant,
    logo: Option<egui::TextureHandle>,
    /// An input-method composition (preedit) is in progress.
    ime_composing: bool,
}

/// The CalcpadCE logo (same artwork as the previous GUI).
pub const LOGO_PNG: &[u8] = include_bytes!("../../assets/calcpadce-logo.png");

/// Accent colour (system-style blue).
pub fn accent(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x0a, 0x84, 0xff)
    } else {
        Color32::from_rgb(0x00, 0x7a, 0xff)
    }
}


/// Decode a worksheet file: UTF-8 (BOM removed), otherwise Latin-1.
pub fn decode_worksheet(bytes: &[u8]) -> (String, bool) {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), false),
        Err(_) => (bytes.iter().map(|&b| b as char).collect(), true),
    }
}

/// Clean, macOS-like look: soft surfaces, rounded controls, hairline borders,
/// one blue accent for selection and the primary action.
pub fn setup_style(ctx: &egui::Context, dark: bool) {
    use egui::{CornerRadius, Shadow, Stroke};
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let accent = accent(dark);
    let r = CornerRadius::same(7);
    let (panel, window, field, faint) = if dark {
        (Color32::from_rgb(0x1c, 0x1c, 0x1e), Color32::from_rgb(0x2c, 0x2c, 0x2e), Color32::from_rgb(0x1e, 0x1e, 0x1e), Color32::from_rgb(0x26, 0x26, 0x28))
    } else {
        (Color32::from_rgb(0xf5, 0xf5, 0xf7), Color32::WHITE, Color32::WHITE, Color32::from_rgb(0xf0, 0xf0, 0xf3))
    };
    v.panel_fill = panel;
    v.window_fill = window;
    v.extreme_bg_color = field;
    v.faint_bg_color = faint;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(9);
    v.window_stroke = Stroke::new(0.5_f32, if dark { Color32::from_gray(0x48) } else { Color32::from_gray(0xd2) });
    v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if dark { 100 } else { 35 }) };
    v.selection.bg_fill = accent;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = accent;
    v.text_cursor.stroke = Stroke::new(2.0_f32, accent);

    let (idle, hover, press, border, text) = if dark {
        (Color32::from_rgb(0x3a, 0x3a, 0x3c), Color32::from_rgb(0x48, 0x48, 0x4a), Color32::from_rgb(0x58, 0x58, 0x5a), Color32::from_rgb(0x4a, 0x4a, 0x4c), Color32::from_gray(0xf2))
    } else {
        (Color32::WHITE, Color32::from_rgb(0xf2, 0xf2, 0xf5), Color32::from_rgb(0xe3, 0xe3, 0xe8), Color32::from_rgb(0xd2, 0xd2, 0xd7), Color32::from_rgb(0x1d, 0x1d, 0x1f))
    };
    let w = &mut v.widgets;
    w.noninteractive.corner_radius = r;
    w.noninteractive.bg_stroke = Stroke::new(0.5_f32, border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, text);
    for (wv, fill) in [(&mut w.inactive, idle), (&mut w.hovered, hover), (&mut w.active, press), (&mut w.open, hover)] {
        wv.corner_radius = r;
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(0.75_f32, border);
        wv.fg_stroke = Stroke::new(1.0_f32, text);
        wv.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(0.75_f32, border);
    w.active.bg_stroke = Stroke::new(1.0_f32, accent.gamma_multiply(0.6));
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.button_padding = Vec2::new(10.0, 4.0);
        s.spacing.item_spacing = Vec2::new(7.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
    });
}

/// Program icon: the CalcpadCE logo (simple fallback drawing if it cannot be decoded).
pub fn icon_data() -> egui::IconData {
    if let Ok(img) = image::load_from_memory(LOGO_PNG) {
        let img = img.to_rgba8();
        return egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() };
    }
    egui::IconData { rgba: vec![0x1f, 0x5f, 0xbf, 0xff], width: 1, height: 1 }
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("calcpad-logo", color, egui::TextureOptions::LINEAR))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: StartOptions) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (defs, font_report) = crate::fonts::build_fonts();
        ctx.set_fonts(defs);
        let settings_path = settings::settings_path();
        let settings = settings::load(&settings_path);
        setup_style(&ctx, settings.dark_preview);

        let engine = crate::engine::discover(settings.external_engine());
        let (tx, rx) = channel();
        let mut app = Self {
            settings,
            settings_path,
            d: Doc::new(1, &ctx),
            others: Vec::new(),
            dock: egui_dock::DockState::new(vec![1]),
            cur_win: egui::ViewportId::ROOT,
            wins: vec![multiwin::Win {
                vid: egui::ViewportId::ROOT,
                dock: multiwin::empty_dock(),
                active: 1,
                rect: None,
                start_pos: None,
                start_size: Vec2::new(1440.0, 900.0),
                closed: false,
            }],
            win_counter: 0,
            focused_win: egui::ViewportId::ROOT,
            modal_win: None,
            drag: None,
            drop_target: None,
            icon: multiwin::icon_arc(),
            next_doc_id: 2,
            close_confirmed: HashSet::new(),
            egui_ctx: ctx.clone(),
            engine,
            status: String::new(),
            tx,
            rx,
            dialog_busy: false,
            export_busy: false,
            quick_busy: false,
            modal: Modal::None,
            allow_close: false,
            search_visible: false,
            search_focus: false,
            find_text: String::new(),
            replace_text: String::new(),
            symbols_open: false,
            symbols_query: String::new(),
            symbols_focus: false,
            kbd_tab: KbdTab::Basic,
            greek_upper: false,
            settings_open: false,
            help_open: false,
            doctor_text: None,
            font_report,
            title: String::new(),
            screenshot: opts.screenshot.clone(),
            frames: 0,
            screenshot_requested: false,
            started: Instant::now(),
            logo: load_logo(&ctx),
            ime_composing: false,
        };
        app.status = match &app.engine {
            Ok(e) => format!("Ready. CLI: {}", e.description),
            Err(_) => "Calcpad.Cli not found - see report pane.".into(),
        };
        app.d.schedule(INITIAL_DELAY);
        if let Some(tmp) = &opts.import {
            if let Ok(bytes) = std::fs::read(tmp) {
                let (text, _) = decode_worksheet(&bytes);
                app.d.editor.set_text(text);
                app.d.update_dirty();
                app.d.schedule(Duration::ZERO);
            }
            let _ = std::fs::remove_file(tmp);
        }
        for f in &opts.files {
            app.open_path(f);
        }
        if opts.files.is_empty() && opts.import.is_none() && (app.screenshot.is_some() || std::env::var_os("CALCPAD_GUI_DEMO").is_some()) {
            app.load_demo();
        }
        if let Err(hint) = &app.engine {
            app.d.preview.set_message("Calcpad engine not found", hint, false);
        }
        app
    }

    /// Editor colour scheme for the current light/dark mode.
    fn syntax_colors(&self) -> crate::highlight::Colors {
        if self.settings.dark_preview {
            crate::highlight::Colors::by_name(&self.settings.syntax_dark, true)
        } else {
            crate::highlight::Colors::by_name(&self.settings.syntax_light, false)
        }
    }

    /// Some keyboard setups (XIM/IBus on X11, e.g. German AltGr+M → µ) deliver
    /// characters as an input-method "commit" without a composition first.
    /// egui's text fields ignore such commits, so turn them into typed text.
    fn fix_ime_text(&mut self, ctx: &egui::Context) {
        ctx.input_mut(|i| {
            for e in i.events.iter_mut() {
                match e {
                    egui::Event::Ime(egui::ImeEvent::Preedit(t)) => self.ime_composing = !t.is_empty(),
                    egui::Event::Ime(egui::ImeEvent::Commit(t)) => {
                        if !self.ime_composing && !t.is_empty() && t != "\n" && t != "\r" {
                            *e = egui::Event::Text(t.clone());
                        }
                        self.ime_composing = false;
                    }
                    _ => {}
                }
            }
        });
    }

    fn save_settings(&mut self) {
        // A screenshot run must never change the person's settings.
        if self.screenshot.is_some() {
            return;
        }
        if let Err(e) = settings::save(&self.settings_path, &self.settings) {
            self.status = format!("Could not save settings: {e}");
        }
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }

    fn update_dirty(&mut self) {
        self.d.update_dirty();
    }

    fn last_dir(&self) -> PathBuf {
        let d = PathBuf::from(&self.settings.last_dir);
        if d.is_dir() {
            d
        } else {
            dirs::home_dir().unwrap_or_default()
        }
    }

    fn load_demo(&mut self) {
        if !self.d.is_blank() {
            self.new_tab();
        }
        self.d.editor.set_text(data::DEFAULT_SAMPLE.to_string());
        self.d.saved_text = self.d.editor.text.clone();
        self.d.current_file = None;
        self.update_dirty();
        self.schedule_calc(Duration::ZERO);
    }

    fn schedule_calc(&mut self, delay: Duration) {
        self.d.schedule(delay);
    }

    fn run_calc(&mut self) {
        let status = self.d.run_calc(&self.engine, &self.settings);
        self.set_status(status);
    }

    /// Recalculate every open worksheet (e.g. after switching light/dark).
    fn recalc_all(&mut self) {
        self.d.schedule(Duration::ZERO);
        for d in &mut self.others {
            if !d.editor.text.trim().is_empty() {
                d.schedule(Duration::ZERO);
            }
        }
    }

    /// Poll all workers and run due calculations of all tabs.
    fn poll_calc(&mut self, ctx: &egui::Context) {
        if let Some(status) = self.d.poll() {
            if !self.d.calc.is_busy() {
                self.set_status(status);
            }
        }
        for d in &mut self.others {
            d.poll();
        }
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        if let Some(due) = self.d.calc_due {
            if now >= due {
                self.run_calc();
            } else {
                next = Some(due);
            }
        }
        for d in &mut self.others {
            if let Some(due) = d.calc_due {
                if now >= due {
                    d.run_calc(&self.engine, &self.settings);
                } else {
                    next = Some(next.map_or(due, |n: Instant| n.min(due)));
                }
            }
        }
        if let Some(due) = next {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    /// Everything one window shows and handles (main window and detached windows).
    fn frame_ui(&mut self, ctx: &egui::Context) {
        let vid = self.cur_win;
        let (rect, focused, close_req) =
            ctx.input(|i| (i.viewport().inner_rect, i.viewport().focused, i.viewport().close_requested()));
        if let Some(i) = self.win_index(vid) {
            if rect.is_some() {
                self.wins[i].rect = rect;
            }
        }
        if focused == Some(true) {
            self.focused_win = vid;
        }
        if self.win_index(self.focused_win).is_none() {
            self.focused_win = egui::ViewportId::ROOT;
        }
        self.fix_ime_text(ctx);
        if vid == self.focused_win {
            self.handle_messages(ctx);
        }
        if close_req && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !matches!(self.modal, Modal::Unsaved(_)) {
                self.close_confirmed.clear();
                self.request_close_window(vid);
            }
        }
        // Worksheets dropped onto a window open as new tabs there.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            self.open_path(&p);
        }
        if matches!(self.modal, Modal::None) {
            self.shortcuts(ctx);
        }
        self.panels(ctx);
        self.windows(ctx);
        if vid == egui::ViewportId::ROOT {
            self.update_title(ctx);
        }
    }

    /// Tool windows and the search bar appear in the window last used.
    fn is_tool_window(&self) -> bool {
        self.cur_win == self.focused_win
    }

    fn spawn<F: FnOnce() -> Msg + Send + 'static>(&self, ctx: &egui::Context, f: F) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if std::env::var_os("CALCPAD_GUI_DEBUG_KEYS").is_some() {
            ctx.input(|i| {
                for e in &i.raw.events {
                    if matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::PointerMoved(_)) {
                        eprintln!("event: {e:?}");
                    }
                }
            });
        }
        self.switch_to(egui::ViewportId::ROOT);
        self.poll_calc(ctx);
        self.frame_ui(ctx);
        self.draw_detached(ctx);
        self.screenshot_step(ctx);
    }
}
