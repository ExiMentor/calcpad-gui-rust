//! Worksheet editor: syntax highlighting, line numbers, current-line marker,
//! completion popup and programmatic editing helpers.

use crate::fonts::{family, MONO};
use crate::highlight::{self, Class, Colors};
use egui::text::{CCursor, CCursorRange};
use egui::{Align, Color32, FontId, Key, Modifiers, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use regex::Regex;
use std::sync::{Arc, LazyLock};

pub const EDITOR_BASE_PX: f32 = 15.0;

#[derive(Default)]
struct Completion {
    visible: bool,
    prefix: String,
    items: Vec<String>,
    index: usize,
    /// Screen position (below the cursor).
    anchor: Pos2,
}

pub struct Editor {
    pub text: String,
    id: egui::Id,
    hl_cache: Option<(u64, Arc<Vec<(std::ops::Range<usize>, Class)>>)>,
    /// Last known selection (char indices: primary/secondary).
    sel: (usize, usize),
    pending_sel: Option<(usize, usize)>,
    pending_scroll: bool,
    /// Last pointer position during a drag selection (kept when the pointer
    /// briefly leaves the window).
    drag_pos: Option<Pos2>,
    focus_request: bool,
    completion: Completion,
    /// Set for one frame when the user (or a helper) changed the text.
    pub changed: bool,
    pub has_focus: bool,
    /// Wrap long lines at the editor's width (otherwise scroll sideways).
    pub wrap: bool,
    pub vocabulary: Vec<String>,
    /// Names of the worksheet's global variables (Variables panel, BOM,
    /// tolerance limits), kept up to date by the tab; offered by completion.
    pub global_names: Vec<String>,
    /// Revision of the globals `global_names` was taken from.
    pub global_names_rev: Option<u64>,
    /// Highlighted search match (char range), visible even when unfocused.
    pub mark: Option<(usize, usize)>,
}

static PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([#A-Za-z_Α-Ωα-ωµμΩ][#A-Za-z0-9_Α-Ωα-ωµμΩ]*)$").unwrap());
static DOC_ASSIGN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*([A-Za-z_Α-Ωα-ωµμ][A-Za-z0-9_Α-Ωα-ωµμ]*)\s*=").unwrap());
static DOC_FUNC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*([A-Za-z_Α-Ωα-ωµμ][A-Za-z0-9_Α-Ωα-ωµμ]*)\s*\(").unwrap());

pub fn char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b)
}

pub fn byte_to_char(s: &str, bi: usize) -> usize {
    s[..bi.min(s.len())].chars().count()
}

fn hash_str(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Completion prefix for the text left of the cursor on the current line.
pub fn completion_prefix(line_before_cursor: &str) -> String {
    let stripped = line_before_cursor.trim_start();
    if stripped.starts_with(['\'', '"', '“', '‘']) || line_before_cursor.contains(['\'', '"', '“', '‘']) {
        return String::new();
    }
    PREFIX.captures(line_before_cursor).map(|c| c[1].to_string()).unwrap_or_default()
}

/// Suggestions for `prefix`: vocabulary plus names defined above the cursor.
pub fn completion_items(prefix: &str, vocabulary: &[String], text_above: &str) -> Vec<String> {
    let mut symbols: Vec<String> = DOC_ASSIGN.captures_iter(text_above).map(|c| c[1].to_string()).collect();
    symbols.extend(DOC_FUNC.captures_iter(text_above).map(|c| format!("{}(", &c[1])));
    symbols.sort_by_key(|s| s.to_lowercase());
    symbols.dedup();
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<String> = vocabulary
        .iter()
        .cloned()
        .chain(symbols)
        .filter(|i| seen.insert(i.to_lowercase()))
        .collect();
    let p = prefix.to_lowercase();
    // A complete name with nothing longer to offer closes completion; when
    // longer names exist (R_1 → R_1_min, R_1_max) they are offered with it.
    if unique.iter().any(|i| i.to_lowercase() == p) && !unique.iter().any(|i| i.to_lowercase().starts_with(&p) && i.to_lowercase() != p) {
        return Vec::new();
    }
    let mut starts: Vec<String> = unique.iter().filter(|i| i.to_lowercase().starts_with(&p)).cloned().collect();
    let mut contains: Vec<String> = unique
        .iter()
        .filter(|i| {
            let l = i.to_lowercase();
            l.contains(&p) && !l.starts_with(&p)
        })
        .cloned()
        .collect();
    starts.sort_by_key(|s| s.to_lowercase());
    contains.sort_by_key(|s| s.to_lowercase());
    starts.extend(contains);
    starts
}

/// Case-insensitive search on chars; returns char range of the match.
pub fn find_ci(text: &str, needle: &str, from: usize, backwards: bool) -> Option<(usize, usize)> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let hay: Vec<char> = text.chars().map(lower).collect();
    let nd: Vec<char> = needle.chars().map(lower).collect();
    if nd.is_empty() || nd.len() > hay.len() {
        return None;
    }
    let last = hay.len() - nd.len();
    let at = |i: usize| hay[i..i + nd.len()] == nd[..];
    if backwards {
        (0..=last).rev().find(|&i| i + nd.len() <= from && at(i)).map(|i| (i, i + nd.len()))
    } else {
        (from.min(last + 1)..=last).find(|&i| at(i)).map(|i| (i, i + nd.len()))
    }
}

impl Editor {
    pub fn new(text: String) -> Self {
        Self::with_id(text, egui::Id::new("calcpad-editor"))
    }

    pub fn with_id(text: String, id: egui::Id) -> Self {
        Self {
            text,
            id,
            hl_cache: None,
            sel: (0, 0),
            pending_sel: None,
            pending_scroll: false,
            drag_pos: None,
            wrap: true,
            focus_request: true,
            completion: Completion::default(),
            changed: false,
            has_focus: false,
            vocabulary: crate::data::AUTOCOMPLETE_ITEMS.iter().map(|s| s.to_string()).collect(),
            global_names: Vec::new(),
            global_names_rev: None,
            mark: None,
        }
    }

    pub fn id(&self) -> egui::Id {
        self.id
    }

    /// Cursor position (char index).
    pub fn cursor(&self) -> usize {
        self.sel.0
    }

    /// Ordered selection (start, end) in chars.
    pub fn selection(&self) -> (usize, usize) {
        (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1))
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.selection();
        self.text.chars().skip(a).take(b - a).collect()
    }

    pub fn cursor_line(&self) -> usize {
        let b = char_to_byte(&self.text, self.cursor());
        self.text[..b].matches('\n').count()
    }

    /// Char range (start, end before the line break) of the cursor's line.
    pub fn current_line_chars(&self) -> (usize, usize) {
        let b = char_to_byte(&self.text, self.cursor());
        let start_b = self.text[..b].rfind('\n').map_or(0, |p| p + 1);
        let end_b = self.text[b..].find('\n').map_or(self.text.len(), |p| b + p);
        (byte_to_char(&self.text, start_b), byte_to_char(&self.text, end_b))
    }

    pub fn line_count(&self) -> usize {
        self.text.matches('\n').count() + 1
    }

    pub fn focus(&mut self) {
        self.focus_request = true;
    }

    /// Select chars `a..b`, scroll there and focus the editor.
    pub fn select(&mut self, a: usize, b: usize) {
        self.pending_sel = Some((a, b));
        self.sel = (b, a);
        self.pending_scroll = true;
        self.focus_request = true;
    }

    /// Put the cursor at the start of a 0-based line.
    /// Insert `text` as a new line after 0-based `line` and put the cursor on it.
    pub fn insert_line_after(&mut self, line: usize, text: &str) {
        let mut ci = 0usize;
        for (n, l) in self.text.split_inclusive('\n').enumerate() {
            ci += l.trim_end_matches('\n').chars().count();
            if n == line {
                break;
            }
            ci += 1;
        }
        self.replace_range(ci, ci, &format!("\n{text}"));
        self.focus();
    }

    pub fn goto_line(&mut self, line: usize) {
        let mut ci = 0usize;
        for (n, l) in self.text.split_inclusive('\n').enumerate() {
            if n == line {
                break;
            }
            ci += l.chars().count();
        }
        self.select(ci, ci);
    }

    /// Replace chars `a..b` with `s` and put the cursor after the insertion.
    pub fn replace_range(&mut self, a: usize, b: usize, s: &str) {
        let (ba, bb) = (char_to_byte(&self.text, a), char_to_byte(&self.text, b));
        self.text.replace_range(ba..bb, s);
        let end = a + s.chars().count();
        self.select(end, end);
        self.changed = true;
        self.completion.visible = false;
    }

    /// Insert at the cursor, replacing the selection (µ is stored as Greek μ).
    pub fn insert_at_cursor(&mut self, s: &str) {
        let s = s.replace('µ', "μ");
        let (a, b) = self.selection();
        self.replace_range(a, b, &s);
    }

    pub fn backspace(&mut self) {
        let (a, b) = self.selection();
        if a != b {
            self.replace_range(a, b, "");
        } else if a > 0 {
            self.replace_range(a - 1, a, "");
        }
    }

    pub fn set_text(&mut self, text: String) {
        self.text = text;
        self.select(0, 0);
        self.changed = true;
        self.completion = Completion::default();
    }

    /// Char range of the current line (without the newline).
    pub fn current_line_range(&self) -> (usize, usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let c = self.cursor().min(chars.len());
        let start = chars[..c].iter().rposition(|&ch| ch == '\n').map_or(0, |p| p + 1);
        let end = chars[c..].iter().position(|&ch| ch == '\n').map_or(chars.len(), |p| c + p);
        (start, end)
    }

    fn update_completion(&mut self) {
        let c = self.cursor();
        let b = char_to_byte(&self.text, c);
        let line_start = self.text[..b].rfind('\n').map_or(0, |p| p + 1);
        let prefix = completion_prefix(&self.text[line_start..b]);
        if prefix.chars().count() < 2 {
            self.completion.visible = false;
            return;
        }
        let vocabulary: Vec<String> = self.vocabulary.iter().chain(self.global_names.iter()).cloned().collect();
        let mut items = completion_items(&prefix, &vocabulary, &self.text[..b]);
        items.truncate(200);
        if items.is_empty() {
            self.completion.visible = false;
            return;
        }
        self.completion = Completion { visible: true, prefix, items, index: 0, anchor: self.completion.anchor };
    }

    fn accept_completion(&mut self) {
        let Some(item) = self.completion.items.get(self.completion.index).cloned() else { return };
        let prefix_len = self.completion.prefix.chars().count();
        let c = self.cursor();
        // Reject a stale popup.
        let b = char_to_byte(&self.text, c);
        let line_start = self.text[..b].rfind('\n').map_or(0, |p| p + 1);
        if completion_prefix(&self.text[line_start..b]) != self.completion.prefix || c < prefix_len {
            self.completion.visible = false;
            return;
        }
        self.replace_range(c - prefix_len, c, &item);
        self.completion.visible = false;
    }

    /// Auto-scroll while a mouse selection is dragged to or past the top or
    /// bottom edge of the visible editor area.
    ///
    /// The selection anchor stays where the drag started; only the moving end
    /// follows, placed on the line at the edge of what is visible after the
    /// scroll (at the pointer's x), so what the person sees selected is what
    /// is selected. Scrolling stops as soon as the button is released or the
    /// pointer is back inside the area.
    fn autoscroll_selection(&mut self, ui: &mut egui::Ui, output: &egui::text_edit::TextEditOutput, font_px: f32) {
        let ctx = ui.ctx().clone();
        let (down, pos, dt) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.stable_dt));
        if !(down && ctx.is_being_dragged(self.id)) {
            self.drag_pos = None;
            return;
        }
        if pos.is_some() {
            self.drag_pos = pos;
        }
        let Some(pointer) = self.drag_pos else { return };
        let visible = ui.clip_rect();
        let Some(dir) = autoscroll_overshoot(pointer.y, visible.min.y, visible.max.y) else { return };
        let line_h = (font_px * 1.25).max(8.0);
        let delta = dir.signum() * autoscroll_speed(dir.abs(), line_h) * dt.clamp(0.001, 1.0 / 30.0);

        // Content outside the document can't be scrolled to.
        let rect = output.response.rect;
        let delta = if delta > 0.0 { delta.min((rect.max.y - visible.max.y).max(0.0)) } else { delta.max((rect.min.y - visible.min.y).min(0.0)) };

        // Replace the text field's own "keep the cursor visible" scroll (it
        // would jump to the pointer) with a steady scroll by `delta`.
        ui.scroll_to_rect_animation(visible.shrink(2.0), None, egui::style::ScrollAnimation::none());
        if delta != 0.0 {
            ui.scroll_with_delta_animation(Vec2::new(0.0, -delta), egui::style::ScrollAnimation::none());
        }

        // Move the selection's free end to the last (first) line that is
        // completely visible after the scroll, clear of the text margin, so
        // releasing the button causes no further scroll.
        let row_h = output.galley.rows.first().map_or(line_h, |r| r.size.y).max(1.0);
        let edge_y = if dir > 0.0 { visible.max.y + delta - row_h - 8.0 } else { visible.min.y + delta + row_h + 8.0 };
        let x = pointer.x.clamp(visible.min.x, visible.max.x);
        let gpos = output.galley_pos;
        let primary = output.galley.cursor_from_pos(Vec2::new(x - gpos.x, edge_y - gpos.y));
        if let Some(mut state) = egui::TextEdit::load_state(&ctx, self.id) {
            if let Some(mut range) = state.cursor.char_range() {
                range.primary = primary;
                state.cursor.set_char_range(Some(range));
                state.store(&ctx, self.id);
                self.sel = (range.primary.index, range.secondary.index);
            }
        }
        ctx.request_repaint();
    }

    /// Draw the editor. Returns true when the text changed this frame.
    pub fn ui(&mut self, ui: &mut egui::Ui, zoom: f32, colors: &Colors, highlight_current_line: bool) -> bool {
        let dark = colors.dark;
        let colors = *colors;
        self.changed = false;
        let ctx = ui.ctx().clone();
        let font = FontId::new((EDITOR_BASE_PX * zoom).round(), family(MONO));
        let focused = ctx.memory(|m| m.has_focus(self.id));

        // Completion keyboard handling (before the text field sees the keys).
        let mut accept = false;
        if self.completion.visible && focused {
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    self.completion.visible = false;
                } else if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    self.completion.index = (self.completion.index + 1) % self.completion.items.len();
                } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    let n = self.completion.items.len();
                    self.completion.index = (self.completion.index + n - 1) % n;
                } else if i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    accept = true;
                } else if i.key_pressed(Key::Enter) || i.key_pressed(Key::Space) {
                    self.completion.visible = false;
                }
            });
        }
        if accept {
            self.accept_completion();
        }

        // Enter keeps the indentation of the current line (one level deeper
        // after #if, #for, #while, #repeat, #def …).
        if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.completion.visible = false;
            let c = self.selection().0;
            let b = char_to_byte(&self.text, c);
            let line_start = self.text[..b].rfind('\n').map_or(0, |p| p + 1);
            let indent = indent_after(&self.text[line_start..b]);
            self.insert_at_cursor(&format!("\n{indent}"));
            self.pending_scroll = true;
        }

        if let Some((a, b)) = self.pending_sel.take() {
            let mut state = egui::TextEdit::load_state(&ctx, self.id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            state.store(&ctx, self.id);
        }
        if self.focus_request {
            ctx.memory_mut(|m| m.request_focus(self.id));
            self.focus_request = false;
        }

        let line_digits = (self.line_count().max(10) as f32).log10().floor() as usize + 1;
        let char_w = ctx.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter = (char_w * line_digits as f32 + 18.0).round().min(127.0);

        let bg_idx = ui.painter().add(Shape::Noop);
        let hl_cache = &mut self.hl_cache;
        let font_l = font.clone();
        let wrap = self.wrap;
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let text = buf.as_str();
            let h = hash_str(text);
            let runs = match hl_cache {
                Some((hh, r)) if *hh == h => r.clone(),
                _ => {
                    let r = Arc::new(highlight::highlight(text));
                    *hl_cache = Some((h, r.clone()));
                    r
                }
            };
            let job = highlight::layout_job(text, &runs, font_l.clone(), &colors, if wrap { wrap_width } else { f32::INFINITY });
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let avail = ui.available_size();
        let before = self.text.len();
        let output = egui::TextEdit::multiline(&mut self.text)
            .id(self.id)
            .frame(false)
            .code_editor()
            .font(font.clone())
            .lock_focus(true)
            .desired_width(f32::INFINITY)
            .min_size(Vec2::new(avail.x, avail.y))
            .margin(egui::Margin { left: gutter.min(127.0) as i8, right: 6, top: 6, bottom: 6 })
            .layouter(&mut layouter)
            .show(ui);
        let _ = before;

        self.has_focus = output.response.has_focus();
        let text_changed = output.response.changed();
        if let Some(r) = output.cursor_range {
            let new_sel = (r.primary.index, r.secondary.index);
            if new_sel != self.sel && !text_changed {
                self.completion.visible = false;
            }
            self.sel = new_sel;
        }
        if text_changed {
            self.changed = true;
            self.update_completion();
        }
        if !self.has_focus {
            self.completion.visible = false;
        }

        self.autoscroll_selection(ui, &output, font.size);

        // Background, current line and gutter.
        let rect = output.response.rect;
        let galley = &output.galley;
        let gpos = output.galley_pos;
        let painter = ui.painter();
        let bg = colors.background;
        let gutter_bg = colors.gutter_bg;
        let mut shapes = vec![
            Shape::rect_filled(rect, 0.0, bg),
            Shape::rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.min.x + gutter - 6.0, rect.max.y)), 0.0, gutter_bg),
        ];
        let cursor_rect = galley.pos_from_cursor(CCursor::new(self.cursor())).translate(gpos.to_vec2());
        if highlight_current_line {
            // The whole logical line, also when it is wrapped over several rows.
            let (ls, le) = self.current_line_chars();
            let top = galley.pos_from_cursor(CCursor::new(ls)).translate(gpos.to_vec2()).min.y.min(cursor_rect.min.y);
            let bottom = galley.pos_from_cursor(CCursor::new(le)).translate(gpos.to_vec2()).max.y.max(cursor_rect.max.y);
            let line_rect = Rect::from_min_max(Pos2::new(rect.min.x + gutter - 6.0, top), Pos2::new(rect.max.x, bottom));
            shapes.push(Shape::rect_filled(line_rect, 0.0, colors.current_line));
        }
        if let Some((a, b)) = matching_brackets(&self.text, self.cursor()) {
            let c = if dark { Color32::from_rgba_unmultiplied(0x80, 0xb0, 0xff, 70) } else { Color32::from_rgba_unmultiplied(0x30, 0x80, 0xff, 60) };
            for i in [a, b] {
                let r1 = galley.pos_from_cursor(CCursor::new(i)).translate(gpos.to_vec2());
                let r2 = galley.pos_from_cursor(CCursor::new(i + 1)).translate(gpos.to_vec2());
                if (r1.min.y - r2.min.y).abs() < 1.0 {
                    shapes.push(Shape::rect_filled(Rect::from_min_max(r1.min, Pos2::new(r2.max.x, r1.max.y)), 2.0, c));
                }
            }
        }
        if let Some((a, b)) = self.mark {
            let ra = galley.pos_from_cursor(CCursor::new(a)).translate(gpos.to_vec2());
            let rb = galley.pos_from_cursor(CCursor::new(b)).translate(gpos.to_vec2());
            let r = if (ra.min.y - rb.min.y).abs() < 1.0 {
                Rect::from_min_max(ra.min, Pos2::new(rb.max.x, ra.max.y))
            } else {
                Rect::from_min_max(ra.min, Pos2::new(rect.max.x, ra.max.y))
            };
            let c = if dark { Color32::from_rgba_unmultiplied(0xd0, 0xa0, 0x20, 90) } else { Color32::from_rgba_unmultiplied(0xff, 0xd0, 0x40, 140) };
            shapes.push(Shape::rect_filled(r.expand2(Vec2::new(1.0, 0.0)), 2.0, c));
        }
        painter.set(bg_idx, Shape::Vec(shapes));

        let clip = ui.clip_rect();
        let num_color = colors.gutter_fg;
        let cur_color = colors.plain;
        let cur_line = self.cursor_line();
        // Line numbers come from the text itself: a visual row gets a number
        // only when the character before its first character is a line break,
        // so a wrapped line keeps exactly one number however many rows it takes.
        let counts: Vec<usize> = galley.rows.iter().map(|r| r.char_count_including_newline()).collect();
        let numbers = row_line_numbers(&self.text, &counts);
        for (row, number) in galley.rows.iter().zip(numbers) {
            let Some(line_no) = number else { continue };
            let y = gpos.y + row.pos.y;
            if y + row.size.y >= clip.min.y && y <= clip.max.y {
                let color = if line_no == cur_line { cur_color } else { num_color };
                let g = painter.layout_no_wrap(format!("{}", line_no + 1), font.clone(), color);
                let x = rect.min.x + gutter - 12.0 - g.size().x;
                painter.galley(Pos2::new(x, y + (row.size.y - g.size().y) / 2.0), g, color);
            }
        }
        let _ = Stroke::NONE;

        if self.pending_scroll {
            self.pending_scroll = false;
            ui.scroll_to_rect(cursor_rect.expand(20.0), Some(Align::Center));
        }

        // Completion popup.
        if self.completion.visible {
            self.completion.anchor = cursor_rect.left_bottom() + Vec2::new(0.0, 2.0);
            let mut clicked: Option<usize> = None;
            egui::Area::new(self.id.with("completion"))
                .order(egui::Order::Foreground)
                .fixed_pos(self.completion.anchor)
                .interactable(true)
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(160.0);
                        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for (i, item) in self.completion.items.iter().enumerate() {
                            let selected = i == self.completion.index;
                            let r = ui.add(egui::Button::selectable(selected, egui::RichText::new(item).font(font.clone())).sense(Sense::click()));
                            if selected {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                clicked = Some(i);
                            }
                        }
                        });
                        ui.label(egui::RichText::new("Tab accept · Esc close").small().weak());
                    });
                });
            if let Some(i) = clicked {
                self.completion.index = i;
                self.accept_completion();
            }
        }
        self.changed
    }
}

/// Indentation for a new line after `line` (the text before the cursor):
/// the same leading whitespace, plus four spaces after a block opener.
pub fn indent_after(line: &str) -> String {
    let lead: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let t = line.trim().to_ascii_lowercase();
    let opener = ["#if ", "#else if ", "#for ", "#while ", "#repeat"].iter().any(|k| t.starts_with(k))
        || t == "#else"
        || t == "#repeat"
        || (t.starts_with("#def ") && !t.contains('='));
    if opener {
        format!("{lead}    ")
    } else {
        lead
    }
}

/// The bracket pair next to the cursor (char indices), if the character
/// before or at the cursor is a bracket with a partner on the same nesting level.
pub fn matching_brackets(text: &str, cursor: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let pair = |c: char| match c {
        '(' => Some((')', true)),
        '[' => Some((']', true)),
        '{' => Some(('}', true)),
        ')' => Some(('(', false)),
        ']' => Some(('[', false)),
        '}' => Some(('{', false)),
        _ => None,
    };
    let at = [cursor.checked_sub(1), Some(cursor)].into_iter().flatten().find(|&i| chars.get(i).is_some_and(|c| pair(*c).is_some()))?;
    let open = chars[at];
    let (close, forward) = pair(open)?;
    let mut depth = 0i32;
    if forward {
        for (i, &c) in chars.iter().enumerate().skip(at) {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((at, i));
                }
            }
        }
    } else {
        for i in (0..=at).rev() {
            let c = chars[i];
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((i, at));
                }
            }
        }
    }
    None
}

/// Line number (0-based) of every visual row that starts a logical line,
/// `None` for continuation rows of a wrapped line. `row_chars` is the number
/// of characters of each row including its line break.
pub fn row_line_numbers(text: &str, row_chars: &[usize]) -> Vec<Option<usize>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(row_chars.len());
    let mut at = 0usize;
    let mut line = 0usize;
    for (i, &n) in row_chars.iter().enumerate() {
        let starts = i == 0 || (at > 0 && chars.get(at - 1) == Some(&'\n'));
        if starts {
            if i > 0 {
                line += 1;
            }
            out.push(Some(line));
        } else {
            out.push(None);
        }
        at += n;
    }
    out
}

/// Band at the inside of the top and bottom edge where dragging already
/// scrolls (points), so it also works when the window touches the screen edge.
pub const AUTOSCROLL_EDGE: f32 = 6.0;

/// How far the pointer is into the auto-scroll zone: negative above the top
/// edge, positive below the bottom edge, `None` when it is inside the area.
pub fn autoscroll_overshoot(y: f32, top: f32, bottom: f32) -> Option<f32> {
    if bottom - top < 4.0 * AUTOSCROLL_EDGE {
        return None;
    }
    if y >= bottom - AUTOSCROLL_EDGE {
        Some(y - (bottom - AUTOSCROLL_EDGE) + 1.0)
    } else if y <= top + AUTOSCROLL_EDGE {
        Some(y - (top + AUTOSCROLL_EDGE) - 1.0)
    } else {
        None
    }
}

/// Auto-scroll speed in points per second: about 10 lines/s at the edge,
/// faster the farther the pointer is outside, at most 80 lines/s.
pub fn autoscroll_speed(distance: f32, line_h: f32) -> f32 {
    let lines_per_s = (10.0 + distance.max(0.0) / 4.0).min(80.0);
    lines_per_s * line_h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_lines_get_one_number() {
        // "aaaa bbbb\n" wrapped into two rows, an empty line, a line in one row, a last empty row.
        let text = "aaaa bbbb\n\ncc\n";
        let rows = [5, 5, 1, 3, 0];
        assert_eq!(row_line_numbers(text, &rows), vec![Some(0), None, Some(1), Some(2), Some(3)]);
        // Windows line endings: the \r stays on its row, the number follows the \n.
        let text = "ab\r\ncdef\r\n";
        assert_eq!(row_line_numbers(text, &[4, 2, 4, 0]), vec![Some(0), Some(1), None, Some(2)]);
        // A line wrapped into many rows keeps one number.
        let long = format!("{}\nx", "w ".repeat(50));
        let mut rows = vec![10; 10];
        rows[9] = 11;
        rows.push(1);
        let n = row_line_numbers(&long, &rows);
        assert_eq!(n.iter().filter(|x| x.is_some()).count(), 2);
        assert_eq!(n[10], Some(1));
    }

    #[test]
    fn indentation() {
        assert_eq!(indent_after("    x = 1"), "    ");
        assert_eq!(indent_after("#if a > b"), "    ");
        assert_eq!(indent_after("    #for i = 1 : 3"), "        ");
        assert_eq!(indent_after("#else"), "    ");
        assert_eq!(indent_after("#def f$ = 1"), "");
        assert_eq!(indent_after("#def block$"), "    ");
        assert_eq!(indent_after("\t#end if"), "\t");
    }

    #[test]
    fn bracket_pairs() {
        let t = "f(x; (a + b)) = [1; 2]";
        assert_eq!(matching_brackets(t, 2), Some((1, 12)), "after the opening bracket");
        assert_eq!(matching_brackets(t, 12), Some((5, 11)));
        assert_eq!(matching_brackets(t, 13), Some((1, 12)));
        assert_eq!(matching_brackets(t, 16), Some((16, 21)));
        assert_eq!(matching_brackets("x = 1", 2), None);
        assert_eq!(matching_brackets("((a)", 1), None);
    }

    #[test]
    fn autoscroll_zone() {
        // Area from y=100 to y=500.
        assert_eq!(autoscroll_overshoot(300.0, 100.0, 500.0), None);
        assert_eq!(autoscroll_overshoot(110.0, 100.0, 500.0), None);
        assert!(autoscroll_overshoot(498.0, 100.0, 500.0).unwrap() > 0.0, "at the bottom edge");
        assert!(autoscroll_overshoot(700.0, 100.0, 500.0).unwrap() > 0.0, "below the area");
        assert!(autoscroll_overshoot(101.0, 100.0, 500.0).unwrap() < 0.0, "at the top edge");
        assert!(autoscroll_overshoot(-50.0, 100.0, 500.0).unwrap() < 0.0, "above the area");
        // Too small an area never auto-scrolls.
        assert_eq!(autoscroll_overshoot(0.0, 0.0, 10.0), None);
    }

    #[test]
    fn autoscroll_gets_faster_but_stays_bounded() {
        let near = autoscroll_speed(1.0, 20.0);
        let far = autoscroll_speed(150.0, 20.0);
        assert!(near >= 200.0 && near < 260.0, "{near}");
        assert!(far > 2.0 * near);
        assert_eq!(autoscroll_speed(10_000.0, 20.0), 80.0 * 20.0);
    }

    #[test]
    fn find_wraps_case_insensitive() {
        assert_eq!(find_ci("Abc abc", "ABC", 1, false), Some((4, 7)));
        assert_eq!(find_ci("Abc abc", "abc", 4, true), Some((0, 3)));
        assert_eq!(find_ci("μF μf", "ΜF", 0, false), Some((0, 2)));
    }

    #[test]
    fn completion_rules() {
        let vocab: Vec<String> = vec!["sin(".into(), "sqrt(".into()];
        assert_eq!(completion_prefix("x = sq"), "sq");
        assert_eq!(completion_prefix("' comment sq"), "");
        assert_eq!(completion_items("sq", &vocab, ""), vec!["sqrt(".to_string()]);
        // Existing full name closes completion.
        let above = "I_spark = 1\nI_spark_permitted = 2\n";
        assert_eq!(completion_items("I_spark", &vocab, above), vec!["I_spark".to_string(), "I_spark_permitted".to_string()]);
        assert!(completion_items("I_spark_permitted", &vocab, above).is_empty());
        // Global variables (from the Variables panel) are offered like worksheet names.
        let globals: Vec<String> = ["R_1", "R_1_min", "R_1_max", "R_2", "R_2_min", "R_2_max"].iter().map(|s| s.to_string()).collect();
        assert_eq!(completion_items("R_", &globals, "").len(), 6);
        assert_eq!(completion_items("R_1", &globals, ""), vec!["R_1".to_string(), "R_1_max".to_string(), "R_1_min".to_string()]);
        assert_eq!(completion_items("I_sp", &vocab, above), vec!["I_spark".to_string(), "I_spark_permitted".to_string()]);
    }
}
