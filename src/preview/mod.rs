//! Native calculation report view.

pub mod dom;
pub mod layout;
pub mod linemap;

use crate::fonts::MONO;
use egui::{Align, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use layout::{Document, ImageCache, Layouter, Palette};
use std::path::PathBuf;

/// Base font size of the report at 100 % zoom (points).
pub const BASE_SIZE: f32 = 15.0;

#[derive(Default)]
pub struct Preview {
    nodes: Vec<dom::Node>,
    source: String,
    prefix_lines: usize,
    base_dir: Option<PathBuf>,
    doc: Option<Document>,
    layout_key: Option<(u64, u32, u32, bool, u32)>,
    generation: u64,
    images: ImageCache,
    last_scrolled_line: Option<usize>,
    /// Line to show once now and once more after the next result arrives (Ctrl+Enter).
    reveal: Option<usize>,
    reveal_after_update: Option<usize>,
    /// Symbolic results per 0-based source line (for "Insert into worksheet").
    pub symbolic: std::collections::BTreeMap<usize, Vec<String>>,
    /// Collapsible report sections the reader opened (kept across recalculations).
    open_folds: std::collections::HashSet<u64>,
}

pub struct PreviewOutput {
    /// 0-based editor line to jump to.
    pub jump_to_line: Option<usize>,
    /// Ctrl+wheel zoom steps (5 % each, + in / - out).
    pub zoom_steps: i32,
    /// Text copied by the context menu.
    pub copied: Option<String>,
    /// Insert this CalcPad text as a new line after this 0-based line.
    pub insert_after: Option<(usize, String)>,
}

impl Preview {
    /// Show a report. `source` is the worksheet text used to align blocks with lines.
    pub fn set_html(&mut self, html: &str, source: &str, prefix_lines: usize, base_dir: Option<PathBuf>) {
        self.nodes = dom::parse(html);
        self.source = source.to_string();
        self.prefix_lines = prefix_lines;
        self.base_dir = base_dir;
        self.generation += 1;
        self.layout_key = None;
        if let Some(l) = self.reveal_after_update.take() {
            self.reveal = Some(l);
        }
    }

    /// Scroll the report to the block of editor line `line` (0-based), now and
    /// again when the calculation that is running delivers its result.
    pub fn reveal_line(&mut self, line: usize) {
        self.reveal = Some(line);
        self.reveal_after_update = Some(line);
    }

    /// The report as plain text: one line per paragraph, heading or table row.
    pub fn plain_text(&self) -> String {
        fn walk(nodes: &[dom::Node], out: &mut String) {
            const BLOCK: &[&str] = &["p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "li", "pre", "br", "table", "ul", "ol", "blockquote"];
            for n in nodes {
                match n {
                    dom::Node::Text(t) => out.push_str(&t.replace(['\u{2002}', '\u{200a}', '\u{2009}', '\u{a0}'], " ")),
                    dom::Node::Element(e) if e.tag == "td" || e.tag == "th" => {
                        walk(&e.children, out);
                        out.push('\t');
                    }
                    dom::Node::Element(e) => {
                        let block = BLOCK.contains(&e.tag.as_str());
                        if block && !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        walk(&e.children, out);
                        if block && !out.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                    dom::Node::Svg(_) => out.push_str("[drawing]\n"),
                }
            }
        }
        let mut out = String::new();
        walk(&self.nodes, &mut out);
        let lines: Vec<String> = out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        let mut text = lines.join("\n");
        while text.contains("\n\n\n") {
            text = text.replace("\n\n\n", "\n\n");
        }
        text.trim().to_string()
    }

    /// Show a plain message (errors, hints).
    pub fn set_message(&mut self, title: &str, body: &str, is_error: bool) {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut html = String::new();
        if !title.is_empty() {
            html.push_str(&format!("<h3>{}</h3>", esc(title)));
        }
        if is_error {
            for line in body.lines() {
                html.push_str(&format!("<p><span class=\"err\">{}</span></p>", esc(line)));
            }
        } else {
            html.push_str(&format!("<pre>{}</pre>", esc(body)));
        }
        self.set_html(&html, "", 0, None);
    }

    pub fn has_content(&self) -> bool {
        !self.nodes.is_empty()
    }

    fn relayout(&mut self, ctx: &egui::Context, width: f32, zoom: f32, palette: Palette, dark: bool) {
        let key = (self.generation, width.round() as u32, (zoom * 100.0).round() as u32, dark, (ctx.pixels_per_point() * 100.0) as u32);
        if self.layout_key == Some(key) && self.doc.is_some() {
            return;
        }
        self.images.begin_layout();
        let mut lay = Layouter::new(ctx, palette, BASE_SIZE * zoom, &mut self.images, self.base_dir.clone());
        lay.open_folds = self.open_folds.clone();
        let mut doc = lay.layout_document(&self.nodes, width);
        self.images.end_layout();
        let sigs: Vec<_> = doc.blocks.iter().map(|b| b.signature.clone()).collect();
        let lines = linemap::map_blocks_to_lines(&self.source, &sigs, self.prefix_lines);
        for (b, l) in doc.blocks.iter_mut().zip(lines) {
            b.source_line = l;
        }
        // Only the first block of a run mapped to the same line shows the number.
        self.doc = Some(doc);
        self.layout_key = Some(key);
        // Views that read the laid-out report (Variables panel) catch up next frame.
        ctx.request_repaint();
    }

    /// Changes whenever a new report is shown.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Generation of the report that is laid out (what `line_text` reads).
    pub fn laid_out_generation(&self) -> Option<u64> {
        self.layout_key.map(|k| k.0)
    }

    /// Report text of the first block calculated from source line `line`.
    pub fn line_text(&self, line: usize) -> Option<String> {
        self.doc.as_ref()?.blocks.iter().find(|b| b.source_line == Some(line)).map(|b| b.plain_text.clone())
    }

    /// Rectangle (document coordinates) of the first block mapped to `line`.
    fn block_rect_for_line(&self, line: usize, gutter: f32) -> Option<Rect> {
        let doc = self.doc.as_ref()?;
        let b = doc
            .blocks
            .iter()
            .find(|b| b.source_line == Some(line))
            .or_else(|| doc.blocks.iter().rev().find(|b| b.source_line.is_some_and(|l| l < line)))?;
        Some(Rect::from_min_size(Pos2::new(gutter, b.y), Vec2::new(b.w.max(10.0), b.h.max(4.0))))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        zoom: f32,
        dark: bool,
        cursor_line: Option<usize>,
        follow_cursor: bool,
    ) -> PreviewOutput {
        let palette = if dark { Palette::dark() } else { Palette::light() };
        let mut out = PreviewOutput { jump_to_line: None, zoom_steps: 0, copied: None, insert_after: None };
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, palette.background);

        // Ctrl+wheel zooms the report.
        if ui.rect_contains_pointer(rect) {
            out.zoom_steps = crate::zoom::wheel_steps(ui, ui.id().with("preview-wheel-zoom"));
        }

        let gutter = 3.4 * BASE_SIZE * zoom.max(0.7);
        let margin = 0.9 * BASE_SIZE;
        let content_w = (rect.width() - gutter - 2.0 * margin).max(120.0);
        self.relayout(ui.ctx(), content_w, zoom, palette, dark);

        let scroll_target = if let Some(l) = self.reveal.take() {
            self.last_scrolled_line = Some(l);
            self.block_rect_for_line(l, gutter + margin)
        } else {
            match (follow_cursor, cursor_line) {
                (true, Some(l)) if self.last_scrolled_line != Some(l) => {
                    self.last_scrolled_line = Some(l);
                    self.block_rect_for_line(l, gutter + margin)
                }
                _ => None,
            }
        };

        let mut toggled_fold: Option<u64> = None;
        let doc = self.doc.as_ref().expect("layout");
        let highlight_line = cursor_line;
        egui::ScrollArea::both()
            .id_salt("preview-scroll")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let size = Vec2::new(
                    (doc.width + gutter + 2.0 * margin).max(ui.available_width()),
                    doc.height + 2.0 * margin,
                );
                let (resp_rect, response) = ui.allocate_exact_size(size, Sense::click());
                let origin = resp_rect.min + Vec2::new(gutter + margin, margin);
                if let Some(target) = scroll_target {
                    let r = target.translate(resp_rect.min.to_vec2() + Vec2::new(0.0, margin));
                    ui.scroll_to_rect(r, Some(Align::Center));
                }
                let painter = ui.painter();
                let visible = viewport.translate(resp_rect.min.to_vec2());
                let line_font = FontId::new((11.5 * zoom.max(0.8)).round(), crate::fonts::family(MONO));
                let hover = ui.input(|i| i.pointer.hover_pos());
                let mut prev_line: Option<usize> = None;
                let mut gutter_hits: Vec<(Rect, usize)> = Vec::new();
                let mut clicked_block: Option<usize> = None;
                for (bi, b) in doc.blocks.iter().enumerate() {
                    let top = origin.y + b.y;
                    let first_of_line = b.source_line.is_some() && b.source_line != prev_line;
                    prev_line = b.source_line.or(prev_line);
                    if top > visible.max.y + 50.0 || top + b.h < visible.min.y - 50.0 {
                        continue;
                    }
                    let block_origin = Pos2::new(origin.x, top);
                    if highlight_line.is_some() && b.source_line == highlight_line && first_of_line {
                        let r = Rect::from_min_size(block_origin - Vec2::new(6.0, 4.0), Vec2::new(b.w + 12.0, b.h + 8.0));
                        painter.rect_stroke(r, 3.0, Stroke::new(1.5_f32, palette.highlight.gamma_multiply(0.8)), egui::StrokeKind::Outside);
                    }
                    for s in &b.shapes {
                        painter.add(s.to_shape(block_origin));
                    }
                    if first_of_line {
                        let l = b.source_line.unwrap();
                        let pos = Pos2::new(resp_rect.min.x + gutter - 0.4 * BASE_SIZE, top + 1.0);
                        let galley = painter.layout_no_wrap(format!("{}", l + 1), line_font.clone(), palette.line_no);
                        let r = Rect::from_min_size(Pos2::new(pos.x - galley.size().x, pos.y), galley.size());
                        let hovered = hover.is_some_and(|h| r.expand(3.0).contains(h));
                        let color = if hovered { palette.link } else { palette.line_no };
                        painter.galley(r.min, galley, color);
                        if hovered {
                            painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, color));
                        }
                        gutter_hits.push((r.expand(3.0), l));
                    }
                    if let Some(h) = hover {
                        let br = Rect::from_min_size(block_origin, Vec2::new(b.w, b.h));
                        if br.contains(h) {
                            clicked_block = Some(bi);
                        }
                    }
                }

                // Hover cursor over clickable things.
                if let Some(h) = hover {
                    let over_fold = doc.blocks.iter().any(|b| b.fold.is_some() && Rect::from_min_size(Pos2::new(origin.x, origin.y + b.y), Vec2::new(b.w, b.h)).contains(h));
                    let over_link = over_fold || gutter_hits.iter().any(|(r, _)| r.contains(h))
                        || doc.blocks.iter().any(|b| {
                            b.links.iter().any(|(r, _)| r.translate(Vec2::new(origin.x, origin.y + b.y)).contains(h))
                        });
                    if over_link && response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }

                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos() {
                        let fold = clicked_block.and_then(|i| doc.blocks.get(i)).and_then(|b| b.fold);
                        if let Some(key) = fold {
                            toggled_fold = Some(key);
                        } else if let Some((_, l)) = gutter_hits.iter().find(|(r, _)| r.contains(p)) {
                            out.jump_to_line = Some(*l);
                        } else {
                            for b in &doc.blocks {
                                for (r, line) in &b.links {
                                    if r.translate(Vec2::new(origin.x, origin.y + b.y)).contains(p) {
                                        out.jump_to_line = line.checked_sub(1 + self.prefix_lines);
                                    }
                                }
                            }
                        }
                    }
                }
                if response.double_clicked() {
                    if let Some(b) = clicked_block.and_then(|i| doc.blocks.get(i)) {
                        out.jump_to_line = b.source_line;
                    }
                }
                let menu_id = ui.id().with("preview-context-block");
                if response.secondary_clicked() {
                    ui.data_mut(|d| d.insert_temp(menu_id, clicked_block));
                }
                let ctx_block: Option<usize> = ui.data(|d| d.get_temp(menu_id)).flatten();
                response.context_menu(|ui| {
                    let block = ctx_block.and_then(|i| doc.blocks.get(i));
                    if let Some(b) = block {
                        if let Some(sym) = b.source_line.and_then(|l| self.symbolic.get(&l).map(|v| (l, v))) {
                            for t in sym.1 {
                                if ui.button(format!("Insert into worksheet:  {t}")).on_hover_text("Adds it as a normal (numerical) line below the directive").clicked() {
                                    out.insert_after = Some((sym.0, t.clone()));
                                    ui.close();
                                }
                                if ui.button(format!("Copy:  {t}")).clicked() {
                                    out.copied = Some(t.clone());
                                    ui.close();
                                }
                            }
                            ui.separator();
                        }
                        if ui.button("Copy this result").clicked() {
                            out.copied = Some(b.plain_text.trim().replace('\u{a0}', " "));
                            ui.close();
                        }
                        if let Some(l) = b.source_line {
                            if ui.button(format!("Go to line {}", l + 1)).clicked() {
                                out.jump_to_line = Some(l);
                                ui.close();
                            }
                        }
                    }
                    if ui.button("Copy whole report as text").clicked() {
                        let all: Vec<String> = doc.blocks.iter().map(|b| b.plain_text.trim().replace('\u{a0}', " ")).collect();
                        out.copied = Some(all.join("\n"));
                        ui.close();
                    }
                });
            });
        if let Some(key) = toggled_fold {
            if !self.open_folds.remove(&key) {
                self.open_folds.insert(key);
            }
            self.layout_key = None;
            ui.ctx().request_repaint();
        }
        let _ = Color32::TRANSPARENT;
        out
    }
}

/// Paint a small HTML fragment (e.g. a formula `<span class="eq">…</span>`)
/// with the report renderer, so it looks like the calculation report.
pub fn html_snippet(ui: &mut egui::Ui, html: &str, images: &mut ImageCache) {
    let palette = if ui.visuals().dark_mode { Palette::dark() } else { Palette::light() };
    let nodes = dom::parse(&format!("<p>{html}</p>"));
    let width = ui.available_width().max(100.0);
    let doc = Layouter::new(ui.ctx(), palette, BASE_SIZE, images, None).layout_document(&nodes, width);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(doc.width.max(1.0), doc.height.max(1.0)), Sense::hover());
    let painter = ui.painter_at(rect.expand(4.0));
    for b in &doc.blocks {
        for s in &b.shapes {
            painter.add(s.to_shape(Pos2::new(rect.min.x, rect.min.y + b.y)));
        }
    }
}
