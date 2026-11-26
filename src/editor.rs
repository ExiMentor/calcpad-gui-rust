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
    focus_request: bool,
    completion: Completion,
    /// Set for one frame when the user (or a helper) changed the text.
    pub changed: bool,
    pub has_focus: bool,
    pub vocabulary: Vec<String>,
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
    // A complete existing name must not reopen completion (I_spark / I_spark_permitted).
    if unique.iter().any(|i| i.to_lowercase() == p) {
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
            focus_request: true,
            completion: Completion::default(),
            changed: false,
            has_focus: false,
            vocabulary: crate::data::AUTOCOMPLETE_ITEMS.iter().map(|s| s.to_string()).collect(),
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
        let mut items = completion_items(&prefix, &self.vocabulary, &self.text[..b]);
        items.truncate(12);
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
            let job = highlight::layout_job(text, &runs, font_l.clone(), &colors, wrap_width);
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
            let line_rect = Rect::from_min_max(
                Pos2::new(rect.min.x + gutter - 6.0, cursor_rect.min.y),
                Pos2::new(rect.max.x, cursor_rect.max.y),
            );
            shapes.push(Shape::rect_filled(line_rect, 0.0, colors.current_line));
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
        let mut line_no = 0usize;
        let mut starts_line = true;
        for row in &galley.rows {
            let y = gpos.y + row.pos.y;
            if starts_line {
                if y + row.size.y >= clip.min.y && y <= clip.max.y {
                    let color = if line_no == cur_line { cur_color } else { num_color };
                    let g = painter.layout_no_wrap(format!("{}", line_no + 1), font.clone(), color);
                    let x = rect.min.x + gutter - 12.0 - g.size().x;
                    painter.galley(Pos2::new(x, y + (row.size.y - g.size().y) / 2.0), g, color);
                }
                line_no += 1;
            }
            starts_line = row.ends_with_newline;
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(completion_items("I_spark", &vocab, above).is_empty());
        assert_eq!(completion_items("I_sp", &vocab, above), vec!["I_spark".to_string(), "I_spark_permitted".to_string()]);
    }
}
