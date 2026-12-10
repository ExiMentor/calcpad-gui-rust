//! Native layout of Calcpad report HTML: text, fractions, roots, brackets,
//! matrices, sub/superscripts, tables, images and inline SVG.
//!
//! Layout produces positioned blocks with pre-built shapes, so painting is a
//! cheap translate + cull per frame.

use super::dom::{Element, Node};
use super::linemap::{block_signature, Signature};
use crate::fonts::{self, MONO, SANS, SANS_BOLD, SERIF_BOLD_ITALIC, SERIF_ITALIC};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Galley, Pos2, Rect, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: Color32,
    pub text: Color32,
    pub var: Color32,
    pub unit: Color32,
    pub err_fg: Color32,
    pub err_bg: Color32,
    pub ok: Color32,
    pub cond: Color32,
    pub link: Color32,
    pub heading: Color32,
    pub rule: Color32,
    pub line_no: Color32,
    pub highlight: Color32,
    pub input_bg: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            background: Color32::WHITE,
            text: Color32::from_rgb(0x20, 0x20, 0x20),
            var: Color32::from_rgb(0x00, 0x66, 0xdd),
            unit: Color32::from_rgb(0x11, 0x99, 0x11),
            err_fg: Color32::from_rgb(0xc0, 0x10, 0x30),
            err_bg: Color32::from_rgb(0xff, 0xec, 0xec),
            ok: Color32::from_rgb(0x10, 0x88, 0x30),
            cond: Color32::from_rgb(0x99, 0x22, 0xaa),
            link: Color32::from_rgb(0x00, 0x55, 0xcc),
            heading: Color32::from_rgb(0x10, 0x10, 0x10),
            rule: Color32::from_rgb(0xb0, 0xb0, 0xb0),
            line_no: Color32::from_rgb(0x99, 0x99, 0x99),
            highlight: Color32::from_rgb(0x66, 0x99, 0xe6),
            input_bg: Color32::from_rgb(0xff, 0xff, 0xe0),
        }
    }

    pub fn dark() -> Self {
        Self {
            background: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            text: Color32::from_rgb(0xe6, 0xe6, 0xe6),
            var: Color32::from_rgb(0x75, 0xb7, 0xff),
            unit: Color32::from_rgb(0x7e, 0xc9, 0x87),
            err_fg: Color32::from_rgb(0xff, 0x7b, 0x7b),
            err_bg: Color32::from_rgb(0x40, 0x22, 0x24),
            ok: Color32::from_rgb(0x7e, 0xd9, 0x8f),
            cond: Color32::from_rgb(0xd9, 0x9c, 0xf0),
            link: Color32::from_rgb(0x8c, 0xc4, 0xff),
            heading: Color32::from_rgb(0xf2, 0xf2, 0xf2),
            rule: Color32::from_rgb(0x55, 0x55, 0x55),
            line_no: Color32::from_rgb(0x80, 0x80, 0x80),
            highlight: Color32::from_rgb(0x4a, 0x7c, 0xc8),
            input_bg: Color32::from_rgb(0x3a, 0x38, 0x22),
        }
    }
}

#[derive(Clone, Debug)]
struct Style {
    font: &'static str,
    size: f32,
    color: Color32,
    bg: Option<Color32>,
    link: Option<usize>,
    in_eq: bool,
    underline: bool,
    preserve_ws: bool,
}

impl Style {
    fn bold(&self) -> Self {
        let mut s = self.clone();
        s.font = match self.font {
            SERIF_ITALIC | SERIF_BOLD_ITALIC => SERIF_BOLD_ITALIC,
            _ => SANS_BOLD,
        };
        s
    }
    fn italic(&self) -> Self {
        let mut s = self.clone();
        s.font = match self.font {
            SANS_BOLD | SERIF_BOLD_ITALIC => SERIF_BOLD_ITALIC,
            _ => SERIF_ITALIC,
        };
        s
    }
    fn scaled(&self, f: f32) -> Self {
        let mut s = self.clone();
        s.size *= f;
        s
    }
}

/// A paint primitive relative to some origin.
#[derive(Clone)]
pub enum PShape {
    Text { pos: Vec2, galley: Arc<Galley>, color: Color32 },
    Seg { a: Vec2, b: Vec2, width: f32, color: Color32 },
    Poly { pts: Vec<Vec2>, width: f32, color: Color32 },
    Fill { min: Vec2, max: Vec2, color: Color32 },
    Image { min: Vec2, max: Vec2, texture: egui::TextureId },
}

impl PShape {
    fn offset(&mut self, d: Vec2) {
        match self {
            PShape::Text { pos, .. } => *pos += d,
            PShape::Seg { a, b, .. } => {
                *a += d;
                *b += d;
            }
            PShape::Poly { pts, .. } => pts.iter_mut().for_each(|p| *p += d),
            PShape::Fill { min, max, .. } | PShape::Image { min, max, .. } => {
                *min += d;
                *max += d;
            }
        }
    }

    pub fn to_shape(&self, origin: Pos2) -> egui::Shape {
        let o = origin.to_vec2();
        match self {
            PShape::Text { pos, galley, color } => egui::Shape::galley(Pos2::ZERO + *pos + o, galley.clone(), *color),
            PShape::Seg { a, b, width, color } => {
                egui::Shape::line_segment([Pos2::ZERO + *a + o, Pos2::ZERO + *b + o], Stroke::new(*width, *color))
            }
            PShape::Poly { pts, width, color } => egui::Shape::line(
                pts.iter().map(|p| Pos2::ZERO + *p + o).collect(),
                Stroke::new(*width, *color),
            ),
            PShape::Fill { min, max, color } => egui::Shape::rect_filled(
                Rect::from_min_max(Pos2::ZERO + *min + o, Pos2::ZERO + *max + o),
                2.0,
                *color,
            ),
            PShape::Image { min, max, texture } => egui::Shape::image(
                *texture,
                Rect::from_min_max(Pos2::ZERO + *min + o, Pos2::ZERO + *max + o),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            ),
        }
    }
}

/// Inline box; origin is at the left end of the baseline, y grows downwards.
#[derive(Clone, Default)]
struct LBox {
    w: f32,
    asc: f32,
    desc: f32,
    shapes: Vec<PShape>,
    links: Vec<(Rect, usize)>,
    /// Stretchy bracket: (char, color, size)
    stretch: Option<(char, Color32, f32)>,
    spacer: bool,
}

impl LBox {
    fn append(&mut self, other: LBox, d: Vec2) {
        for mut s in other.shapes {
            s.offset(d);
            self.shapes.push(s);
        }
        for (r, l) in other.links {
            self.links.push((r.translate(d), l));
        }
    }
}

enum Item {
    Atom(LBox),
    Glue { w: f32, bg: Option<Color32> },
    Break,
}

/// A laid-out block (paragraph, heading, table, image...).
pub struct Block {
    pub y: f32,
    pub h: f32,
    pub w: f32,
    pub shapes: Vec<PShape>,
    /// Clickable areas (block-relative) jumping to a 1-based engine line.
    pub links: Vec<(Rect, usize)>,
    pub signature: Signature,
    pub source_line: Option<usize>,
    pub plain_text: String,
    pub heading: bool,
    /// Title of a collapsible section (`<div class="fold">`): clicking it
    /// opens or closes the section with this key.
    pub fold: Option<u64>,
}

pub struct Document {
    pub blocks: Vec<Block>,
    pub height: f32,
    pub width: f32,
}

/// Decoded images/SVGs kept across layouts (keyed by content hash and scale).
#[derive(Default)]
pub struct ImageCache {
    textures: HashMap<u64, Option<(TextureHandle, Vec2)>>,
    fontdb: Option<Arc<resvg::usvg::fontdb::Database>>,
    used: std::collections::HashSet<u64>,
}

impl ImageCache {
    pub fn begin_layout(&mut self) {
        self.used.clear();
    }
    /// Drop textures not used by the latest layout.
    pub fn end_layout(&mut self) {
        let used = std::mem::take(&mut self.used);
        self.textures.retain(|k, _| used.contains(k));
        self.used = used;
    }
}

fn hash_of(parts: &[&[u8]]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    h.finish()
}

pub struct Layouter<'a> {
    pub ctx: &'a egui::Context,
    pub palette: Palette,
    pub base_size: f32,
    pub images: &'a mut ImageCache,
    pub base_dir: Option<PathBuf>,
    /// Keys of collapsible sections the reader opened.
    pub open_folds: std::collections::HashSet<u64>,
    metrics: HashMap<(&'static str, u32), (f32, f32, f32)>,
}

const P_SPACING: f32 = 0.45;

impl<'a> Layouter<'a> {
    pub fn new(ctx: &'a egui::Context, palette: Palette, base_size: f32, images: &'a mut ImageCache, base_dir: Option<PathBuf>) -> Self {
        Self { ctx, palette, base_size, images, base_dir, open_folds: Default::default(), metrics: HashMap::new() }
    }

    fn base_style(&self) -> Style {
        Style {
            font: SANS,
            size: self.base_size,
            color: self.palette.text,
            bg: None,
            link: None,
            in_eq: false,
            underline: false,
            preserve_ws: false,
        }
    }

    fn galley(&self, text: String, st: &Style) -> Arc<Galley> {
        let mut fmt = TextFormat {
            font_id: FontId::new(st.size, fonts::family(st.font)),
            color: st.color,
            ..Default::default()
        };
        if st.underline {
            fmt.underline = Stroke::new((st.size / 14.0).max(1.0), st.color);
        }
        let job = LayoutJob::single_section(text, fmt);
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }

    /// (ascent, descent, space width) of a font.
    fn font_metrics(&mut self, st: &Style) -> (f32, f32, f32) {
        let key = (st.font, (st.size * 100.0) as u32);
        if let Some(m) = self.metrics.get(&key) {
            return *m;
        }
        let g = self.galley("M".into(), st);
        let (asc, h) = galley_ascent(&g, st.size);
        let space = self.galley("M M".into(), st).size().x - 2.0 * g.size().x;
        let m = (asc, h - asc, space.max(st.size * 0.25));
        self.metrics.insert(key, m);
        m
    }

    fn text_box(&mut self, text: &str, st: &Style) -> LBox {
        let g = self.galley(text.to_string(), st);
        let (asc, h) = galley_ascent(&g, st.size);
        let w = g.size().x;
        let mut b = LBox { w, asc, desc: h - asc, ..Default::default() };
        if let Some(bg) = st.bg {
            b.shapes.push(PShape::Fill { min: Vec2::new(0.0, -asc), max: Vec2::new(w, h - asc), color: bg });
        }
        b.shapes.push(PShape::Text { pos: Vec2::new(0.0, -asc), galley: g, color: st.color });
        if let Some(l) = st.link {
            b.links.push((Rect::from_min_max(Pos2::new(0.0, -asc), Pos2::new(w, h - asc)), l));
        }
        b
    }

    fn spacer(&mut self, w: f32, st: &Style) -> LBox {
        let (asc, desc, _) = self.font_metrics(st);
        let mut b = LBox { w, asc, desc, spacer: true, ..Default::default() };
        if let Some(bg) = st.bg {
            if w > 0.0 {
                b.shapes.push(PShape::Fill { min: Vec2::new(0.0, -asc), max: Vec2::new(w, desc), color: bg });
            }
        }
        b
    }

    // ------------------------------------------------------------------ inline flow

    fn flow(&mut self, nodes: &[Node], st: &Style, items: &mut Vec<Item>) {
        for n in nodes {
            match n {
                Node::Text(t) => self.flow_text(t, st, items),
                Node::Element(e) => self.flow_element(e, st, items),
                Node::Svg(raw) => {
                    if let Some(b) = self.svg_box(raw, None) {
                        items.push(Item::Atom(b));
                    }
                }
            }
        }
    }

    fn flow_text(&mut self, text: &str, st: &Style, items: &mut Vec<Item>) {
        let (_, _, space) = self.font_metrics(st);
        let mut word = String::new();
        let flush = |this: &mut Self, word: &mut String, items: &mut Vec<Item>| {
            if !word.is_empty() {
                let b = this.text_box(word, st);
                items.push(Item::Atom(b));
                word.clear();
            }
        };
        for ch in text.chars() {
            match ch {
                '\n' if st.preserve_ws => {
                    flush(self, &mut word, items);
                    items.push(Item::Break);
                }
                ' ' | '\n' | '\t' | '\r' => {
                    if st.preserve_ws && ch != '\r' {
                        word.push(' ');
                        continue;
                    }
                    flush(self, &mut word, items);
                    if !matches!(items.last(), Some(Item::Glue { .. }) | None) {
                        items.push(Item::Glue { w: space, bg: st.bg });
                    }
                }
                '\u{a0}' => {
                    flush(self, &mut word, items);
                    let b = self.spacer(space, st);
                    items.push(Item::Atom(b));
                }
                '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{200a}' | '\u{2006}' | '\u{2005}' => {
                    flush(self, &mut word, items);
                    let em = st.size;
                    let w = match ch {
                        '\u{2002}' => 0.5 * em,
                        '\u{2003}' => em,
                        '\u{2009}' | '\u{2006}' => 0.17 * em,
                        '\u{2005}' => 0.25 * em,
                        _ => 0.08 * em,
                    };
                    let b = self.spacer(w, st);
                    items.push(Item::Atom(b));
                }
                '\u{200b}' => flush(self, &mut word, items),
                _ => word.push(ch),
            }
        }
        flush(self, &mut word, items);
    }

    fn flow_element(&mut self, e: &Element, st: &Style, items: &mut Vec<Item>) {
        let mut st = st.clone();
        if let Some(c) = e.attr("style").and_then(parse_css_color) {
            st.color = c;
        }
        if is_numbered_class(e.class(), 'b') {
            if let Some(b) = self.sized_bracket(e, &st) {
                items.push(Item::Atom(b));
                return;
            }
        }
        match e.tag.as_str() {
            "br" => items.push(Item::Break),
            "var" => {
                let mut s = st.italic();
                s.color = self.palette.var;
                self.flow(&e.children, &s, items);
            }
            "i" => {
                let mut s = st.italic();
                if st.in_eq {
                    s.color = self.palette.unit;
                }
                self.flow(&e.children, &s, items);
            }
            "em" | "cite" | "dfn" => {
                let s = st.italic();
                self.flow(&e.children, &s, items);
            }
            "b" | "strong" => {
                let s = st.bold();
                self.flow(&e.children, &s, items);
            }
            "u" | "ins" => {
                let mut s = st.clone();
                s.underline = true;
                if st.in_eq {
                    // Input values (marked with ? in the worksheet).
                    s.bg = Some(self.palette.input_bg);
                }
                self.flow(&e.children, &s, items);
            }
            "small" => {
                let s = st.scaled(0.85);
                self.flow(&e.children, &s, items);
            }
            "code" | "tt" | "kbd" | "samp" => {
                let mut s = st.clone();
                s.font = MONO;
                s.size *= 0.92;
                self.flow(&e.children, &s, items);
            }
            "sup" | "sub" => {
                let nth = e.has_class("nth");
                let factor = if nth { 0.6 } else { 0.72 };
                let child = st.scaled(factor);
                let b = self.row(&e.children, &child);
                let dy = if nth {
                    -0.55 * st.size
                } else if e.has_class("raised") {
                    -0.95 * st.size
                } else if e.tag == "sup" {
                    -0.42 * st.size
                } else {
                    0.2 * st.size
                };
                let shifted = shift_box(b, dy);
                items.push(Item::Atom(shifted));
                if nth {
                    let back = self.spacer(-0.22 * st.size, &st);
                    items.push(Item::Atom(LBox { shapes: vec![], ..back }));
                }
            }
            "a" => {
                let mut s = st.clone();
                if let Some(line) = e.attr("data-text").and_then(|v| v.trim().parse::<usize>().ok()) {
                    s.link = Some(line);
                    s.color = self.palette.link;
                    s.underline = true;
                }
                self.flow(&e.children, &s, items);
            }
            "option" | "optgroup" | "datalist" | "noscript" | "template" => {}
            "select" => {
                // Show the selected entry like a read-only drop-down.
                let opts: Vec<&Element> = e.child_elements().filter(|o| o.tag == "option").collect();
                let chosen = opts.iter().find(|o| o.attr("selected").is_some()).or(opts.first());
                let text = chosen.map(|o| o.text().trim().to_string()).unwrap_or_default();
                let mut s = st.bold();
                s.bg = None;
                let mut b = self.text_box(&format!("{text} ▾"), &s);
                let (pad, h0, h1) = (0.3 * st.size, -b.asc - 0.1 * st.size, b.desc + 0.1 * st.size);
                let mut framed = LBox { w: b.w + 2.0 * pad, asc: b.asc + 0.1 * st.size, desc: b.desc + 0.1 * st.size, ..Default::default() };
                framed.shapes.push(PShape::Poly {
                    pts: vec![
                        Vec2::new(0.0, h0),
                        Vec2::new(framed.w, h0),
                        Vec2::new(framed.w, h1),
                        Vec2::new(0.0, h1),
                        Vec2::new(0.0, h0),
                    ],
                    width: 1.0,
                    color: self.palette.rule,
                });
                b.links.clear();
                framed.append(b, Vec2::new(pad, 0.0));
                items.push(Item::Atom(framed));
            }
            "input" => {
                let v = e.attr("value").unwrap_or("").to_string();
                if !v.is_empty() {
                    let mut s = st.clone();
                    s.underline = true;
                    self.flow_text(&v, &s, items);
                }
            }
            "img" => {
                if let Some(b) = self.image_box(e) {
                    items.push(Item::Atom(b));
                }
            }
            "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "table" | "tr" => {
                items.push(Item::Break);
                self.flow(&e.children, &st, items);
                items.push(Item::Break);
            }
            "td" | "th" => {
                self.flow(&e.children, &st, items);
                items.push(Item::Glue { w: st.size, bg: None });
            }
            _ => self.flow_span(e, &st, items),
        }
    }

    fn flow_span(&mut self, e: &Element, st: &Style, items: &mut Vec<Item>) {
        let class = e.class();
        match class {
            "eq" => {
                let mut s = st.clone();
                s.in_eq = true;
                self.flow(&e.children, &s, items);
            }
            "dvc" | "dvr" | "dvs" if e.child_elements().any(|c| c.has_class("dvl")) => {
                let b = self.fraction(e, st);
                items.push(Item::Atom(b));
            }
            "dvs" => {
                let b = self.vstack(&e.children, st);
                items.push(Item::Atom(b));
            }
            "dvl" => {}
            "matrix" | "vector" => {
                let b = self.matrix(e, st);
                items.push(Item::Atom(b));
            }
            "err" => {
                let mut s = st.clone();
                s.color = self.palette.err_fg;
                s.bg = Some(self.palette.err_bg);
                self.flow(&e.children, &s, items);
            }
            "ok" => {
                let mut s = st.clone();
                s.color = self.palette.ok;
                self.flow(&e.children, &s, items);
            }
            "cond" => {
                let mut s = st.clone();
                s.color = self.palette.cond;
                self.flow(&e.children, &s, items);
            }
            c if is_numbered_class(c, 'o') && e.child_elements().any(is_radical) => {
                // Drop the positioning spaces Calcpad puts before a radical.
                while matches!(items.last(), Some(Item::Atom(b)) if b.spacer && b.w > 0.0) {
                    items.pop();
                }
                let b = self.root(e, st);
                items.push(Item::Atom(b));
            }
            c if is_numbered_class(c, 'b') => {
                if let Some(b) = self.sized_bracket(e, st) {
                    items.push(Item::Atom(b));
                } else {
                    self.flow(&e.children, st, items);
                }
            }
            "vec" => {
                // Vector arrow drawn above the following letter.
                let em = st.size;
                let y = -0.98 * em;
                let (x0, x1) = (0.08 * em, 0.52 * em);
                let width = (em * 0.06).max(1.0);
                let b = LBox {
                    w: 0.0,
                    asc: -y + 0.1 * em,
                    desc: 0.0,
                    shapes: vec![
                        PShape::Seg { a: Vec2::new(x0, y), b: Vec2::new(x1, y), width, color: st.color },
                        PShape::Poly {
                            pts: vec![Vec2::new(x1 - 0.12 * em, y - 0.08 * em), Vec2::new(x1, y), Vec2::new(x1 - 0.12 * em, y + 0.08 * em)],
                            width,
                            color: st.color,
                        },
                    ],
                    ..Default::default()
                };
                items.push(Item::Atom(b));
            }
            _ => self.flow(&e.children, st, items),
        }
    }

    /// Calcpad bracket span `bN`: level 0 is a slightly enlarged glyph, higher
    /// levels are drawn as vector brackets growing with the level.
    fn sized_bracket(&mut self, e: &Element, st: &Style) -> Option<LBox> {
        let text = e.text();
        let mut chars = text.trim().chars();
        let ch = match (chars.next(), chars.next()) {
            (Some(ch), None) if "()[]{}|‖".contains(ch) => ch,
            _ => return None,
        };
        let level: f32 = e.class()[1..].parse().unwrap_or(0.0);
        if level < 1.0 {
            let mut s = st.clone();
            s.font = SANS;
            s.size *= 1.15;
            let mut b = self.text_box(&ch.to_string(), &s);
            // Center the bigger glyph on the math axis.
            let shift = 0.06 * st.size;
            let mut out = LBox { w: b.w, asc: b.asc - shift, desc: b.desc + shift, ..Default::default() };
            b.links.clear();
            out.append(b, Vec2::new(0.0, shift));
            return Some(out);
        }
        let h = st.size * (1.2 + 1.25 * level);
        let axis = self.axis(st);
        let (top, bottom) = (axis - h / 2.0, axis + h / 2.0);
        let w = bracket_width(ch, st.size) * (1.0 + 0.15 * level);
        Some(LBox {
            w,
            asc: -top,
            desc: bottom,
            shapes: bracket_shapes(ch, 0.0, w, top, bottom, st.color, st.size),
            ..Default::default()
        })
    }

    /// Lay out nodes on one line (no wrapping).
    fn row(&mut self, nodes: &[Node], st: &Style) -> LBox {
        let mut items = Vec::new();
        self.flow(nodes, st, &mut items);
        let (asc, desc, _) = self.font_metrics(st);
        let lines = self.break_lines(items, f32::INFINITY);
        if lines.len() <= 1 {
            let line = lines.into_iter().next().unwrap_or_default();
            return self.finish_line(line, asc, desc);
        }
        // Multiple explicit lines: stack them.
        let boxes: Vec<LBox> = lines.into_iter().map(|l| self.finish_line(l, asc, desc)).collect();
        stack_boxes(boxes, self.axis(st), 0.15 * st.size, true)
    }

    fn vstack(&mut self, nodes: &[Node], st: &Style) -> LBox {
        let b = self.row(nodes, st);
        b
    }

    fn axis(&self, st: &Style) -> f32 {
        -0.3 * st.size
    }

    fn fraction(&mut self, e: &Element, st: &Style) -> LBox {
        let split = e.children.iter().position(|n| matches!(n, Node::Element(c) if c.has_class("dvl")));
        let (num_nodes, den_nodes) = match split {
            Some(i) => (&e.children[..i], &e.children[i + 1..]),
            None => (&e.children[..], &[][..]),
        };
        let num = self.row(num_nodes, st);
        let den = self.row(den_nodes, st);
        let pad = 0.18 * st.size;
        let gap = 0.12 * st.size;
        let thick = (st.size * 0.055).max(1.0);
        let w = num.w.max(den.w) + 2.0 * pad;
        let axis = self.axis(st);
        let num_base = axis - thick / 2.0 - gap - num.desc;
        let den_base = axis + thick / 2.0 + gap + den.asc;
        let mut b = LBox { w, asc: -(num_base - num.asc), desc: den_base + den.desc, ..Default::default() };
        let (nw, dw) = (num.w, den.w);
        b.append(num, Vec2::new((w - nw) / 2.0, num_base));
        b.append(den, Vec2::new((w - dw) / 2.0, den_base));
        b.shapes.push(PShape::Seg {
            a: Vec2::new(pad * 0.4, axis),
            b: Vec2::new(w - pad * 0.4, axis),
            width: thick,
            color: st.color,
        });
        b
    }

    fn root(&mut self, e: &Element, st: &Style) -> LBox {
        let content: Vec<Node> = e
            .children
            .iter()
            .filter(|n| !matches!(n, Node::Element(c) if is_radical(c)))
            .cloned()
            .collect();
        let inner = self.row(&content, st);
        let pad = 0.14 * st.size;
        let thick = (st.size * 0.06).max(1.0);
        let top = -(inner.asc + pad);
        let bottom = inner.desc + 0.05 * st.size;
        let h = bottom - top;
        let rw = (0.5 * st.size).max(0.22 * h).min(1.2 * st.size);
        let mid = top + 0.6 * h;
        let pts = vec![
            Vec2::new(0.02 * rw, mid + 0.06 * st.size),
            Vec2::new(0.25 * rw, mid - 0.02 * st.size),
            Vec2::new(0.58 * rw, bottom),
            Vec2::new(rw, top),
            Vec2::new(rw + inner.w + 0.12 * st.size, top),
        ];
        let w = rw + inner.w + 0.2 * st.size;
        let mut b = LBox { w, asc: -top + thick, desc: bottom.max(inner.desc), ..Default::default() };
        let iw = rw + 0.04 * st.size;
        b.append(inner, Vec2::new(iw, 0.0));
        b.shapes.push(PShape::Poly { pts, width: thick, color: st.color });
        b
    }

    fn matrix(&mut self, e: &Element, st: &Style) -> LBox {
        let mut rows: Vec<Vec<LBox>> = Vec::new();
        let row_els: Vec<&Element> = e.child_elements().filter(|r| r.has_class("tr")).collect();
        let mut cells_text: Vec<Vec<String>> = Vec::new();
        for r in &row_els {
            let tds: Vec<&Element> = r.child_elements().filter(|c| c.has_class("td")).collect();
            cells_text.push(tds.iter().map(|c| c.text().trim().to_string()).collect());
        }
        // Calcpad emits empty first/last cells that only carry the bracket borders.
        let trim_first = !cells_text.is_empty() && cells_text.iter().all(|r| r.len() > 1 && r[0].is_empty());
        let trim_last = !cells_text.is_empty() && cells_text.iter().all(|r| r.len() > 1 && r[r.len() - 1].is_empty());
        for r in &row_els {
            let tds: Vec<&Element> = r.child_elements().filter(|c| c.has_class("td")).collect();
            let start = usize::from(trim_first);
            let end = tds.len().saturating_sub(usize::from(trim_last)).max(start);
            let row: Vec<LBox> = tds[start..end].iter().map(|c| self.row(&c.children, st)).collect();
            rows.push(row);
        }
        if rows.is_empty() {
            return self.row(&e.children, st);
        }
        let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let mut col_w = vec![0.0f32; ncols];
        for r in &rows {
            for (i, c) in r.iter().enumerate() {
                col_w[i] = col_w[i].max(c.w);
            }
        }
        let (fasc, fdesc, _) = self.font_metrics(st);
        let hpad = 0.45 * st.size;
        let vgap = 0.15 * st.size;
        let row_metrics: Vec<(f32, f32)> = rows
            .iter()
            .map(|r| {
                let a = r.iter().map(|c| c.asc).fold(fasc, f32::max);
                let d = r.iter().map(|c| c.desc).fold(fdesc, f32::max);
                (a, d)
            })
            .collect();
        let total_h: f32 = row_metrics.iter().map(|(a, d)| a + d).sum::<f32>() + vgap * (rows.len() as f32 - 1.0).max(0.0);
        let bw = bracket_width('[', st.size);
        let inner_w: f32 = col_w.iter().sum::<f32>() + hpad * (ncols as f32 + 1.0);
        let w = inner_w + 2.0 * bw;
        let top = self.axis(st) - total_h / 2.0;
        let mut b = LBox { w, asc: -top + 0.1 * st.size, desc: top + total_h + 0.1 * st.size, ..Default::default() };
        let mut y = top;
        for (r, (a, d)) in rows.into_iter().zip(row_metrics) {
            let base = y + a;
            let mut x = bw + hpad;
            for (i, c) in r.into_iter().enumerate() {
                let cw = c.w;
                b.append(c, Vec2::new(x + (col_w[i] - cw) / 2.0, base));
                x += col_w[i] + hpad;
            }
            y += a + d + vgap;
        }
        let (t, bt) = (top - 0.08 * st.size, top + total_h + 0.08 * st.size);
        b.shapes.extend(bracket_shapes('[', 0.0, bw, t, bt, st.color, st.size));
        b.shapes.extend(bracket_shapes(']', w - bw, bw, t, bt, st.color, st.size));
        b
    }

    fn image_box(&mut self, e: &Element) -> Option<LBox> {
        let src = e.attr("src")?.trim();
        let (bytes, is_svg) = if let Some(data) = src.strip_prefix("data:") {
            let (meta, payload) = data.split_once(',')?;
            let is_svg = meta.contains("svg");
            let bytes = if meta.ends_with(";base64") {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD
                    .decode(payload.trim().as_bytes())
                    .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(payload.trim().as_bytes()))
                    .ok()?
            } else {
                percent_decode(payload).into_bytes()
            };
            (bytes, is_svg)
        } else {
            let path = src.strip_prefix("file://").unwrap_or(src);
            let mut p = PathBuf::from(path);
            if p.is_relative() {
                p = self.base_dir.clone()?.join(p);
            }
            let bytes = std::fs::read(&p).ok()?;
            let is_svg = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg"));
            (bytes, is_svg)
        };
        let css_w = e.attr("style").and_then(|s| css_length(s, "width")).or_else(|| e.attr("width").and_then(parse_length));
        let css_h = e.attr("style").and_then(|s| css_length(s, "height")).or_else(|| e.attr("height").and_then(parse_length));
        if is_svg {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return self.svg_box(&text, css_w.map(|w| (w, css_h)));
        }
        let key = hash_of(&[&bytes]);
        self.images.used.insert(key);
        let entry = self.images.textures.entry(key).or_insert_with(|| {
            let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            let tex = self.ctx.load_texture(format!("cp-img-{key}"), color, egui::TextureOptions::LINEAR);
            Some((tex, Vec2::new(size[0] as f32, size[1] as f32)))
        });
        let (tex, natural) = entry.as_ref()?.clone();
        let scale = self.base_size / 15.0;
        let size = sized(natural, css_w, css_h) * scale;
        Some(image_lbox(tex.id(), size))
    }

    fn svg_box(&mut self, raw: &str, css: Option<(f32, Option<f32>)>) -> Option<LBox> {
        use resvg::{tiny_skia, usvg};
        let ppp = self.ctx.pixels_per_point();
        let scale = self.base_size / 15.0;
        let key = hash_of(&[raw.as_bytes(), &((ppp * scale * 100.0) as u32).to_le_bytes()]);
        self.images.used.insert(key);
        if !self.images.textures.contains_key(&key) {
            let db = self
                .images
                .fontdb
                .get_or_insert_with(|| {
                    let mut db = usvg::fontdb::Database::new();
                    db.load_system_fonts();
                    Arc::new(db)
                })
                .clone();
            let opt = usvg::Options { fontdb: db, resources_dir: self.base_dir.clone(), ..Default::default() };
            let value = (|| {
                let tree = usvg::Tree::from_str(raw, &opt).ok()?;
                let natural = Vec2::new(tree.size().width(), tree.size().height());
                let px = ppp * scale;
                let w = (natural.x * px).ceil().clamp(1.0, 8192.0) as u32;
                let h = (natural.y * px).ceil().clamp(1.0, 8192.0) as u32;
                let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
                resvg::render(&tree, tiny_skia::Transform::from_scale(w as f32 / natural.x, h as f32 / natural.y), &mut pixmap.as_mut());
                let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data());
                let tex = self.ctx.load_texture(format!("cp-svg-{key}"), img, egui::TextureOptions::LINEAR);
                Some((tex, natural))
            })();
            self.images.textures.insert(key, value);
        }
        let (tex, natural) = self.images.textures.get(&key)?.as_ref()?.clone();
        let size = match css {
            Some((w, h)) => sized(natural, Some(w), h),
            None => natural,
        } * scale;
        Some(image_lbox(tex.id(), size))
    }

    // ------------------------------------------------------------------ line breaking

    fn break_lines(&mut self, items: Vec<Item>, max_w: f32) -> Vec<Vec<Item>> {
        let mut lines: Vec<Vec<Item>> = vec![Vec::new()];
        let mut x = 0.0f32;
        // Width of the trailing unbreakable run (atoms since last glue).
        for item in items {
            match item {
                Item::Break => {
                    lines.push(Vec::new());
                    x = 0.0;
                }
                Item::Glue { w, bg } => {
                    let cur = lines.last_mut().unwrap();
                    if !cur.is_empty() {
                        cur.push(Item::Glue { w, bg });
                        x += w;
                    }
                }
                Item::Atom(b) => {
                    let cur = lines.last_mut().unwrap();
                    if x + b.w > max_w && !cur.is_empty() {
                        // Move the trailing unbreakable run (after the last glue) to a new line.
                        let split = cur.iter().rposition(|i| matches!(i, Item::Glue { .. }));
                        if let Some(gi) = split {
                            let tail: Vec<Item> = cur.drain(gi + 1..).collect();
                            cur.pop(); // the glue itself
                            x = tail.iter().map(item_width).sum();
                            lines.push(tail);
                        }
                    }
                    x += b.w;
                    lines.last_mut().unwrap().push(Item::Atom(b));
                }
            }
        }
        for l in &mut lines {
            while matches!(l.last(), Some(Item::Glue { .. })) {
                l.pop();
            }
        }
        lines
    }

    /// Position a line's items; stretch brackets to the line's height.
    fn finish_line(&mut self, items: Vec<Item>, min_asc: f32, min_desc: f32) -> LBox {
        let mut asc = min_asc;
        let mut desc = min_desc;
        for it in &items {
            if let Item::Atom(b) = it {
                if b.stretch.is_none() && !b.spacer {
                    asc = asc.max(b.asc);
                    desc = desc.max(b.desc);
                }
            }
        }
        let mut out = LBox { asc, desc, ..Default::default() };
        let mut x = 0.0f32;
        for it in items {
            match it {
                Item::Glue { w, bg } => {
                    if let Some(c) = bg {
                        out.shapes.insert(0, PShape::Fill { min: Vec2::new(x, -min_asc), max: Vec2::new(x + w, min_desc), color: c });
                    }
                    x += w;
                }
                Item::Atom(b) => {
                    if let Some((ch, color, size)) = b.stretch {
                        let (fa, fd) = (min_asc, min_desc);
                        let (top, bottom) = if asc + desc > (fa + fd) * 1.15 { (-asc, desc) } else { (-fa, fd) };
                        if bottom - top > (fa + fd) * 1.15 {
                            out.shapes.extend(bracket_shapes(ch, x, b.w, top, bottom, color, size).into_iter());
                        } else {
                            let st = Style {
                                font: SANS,
                                size,
                                color,
                                bg: None,
                                link: None,
                                in_eq: false,
                                underline: false,
                                preserve_ws: false,
                            };
                            let t = self.text_box(&ch.to_string(), &st);
                            out.append(t, Vec2::new(x + (b.w - self.galley(ch.to_string(), &st).size().x) / 2.0, 0.0));
                        }
                        x += b.w;
                    } else {
                        let w = b.w;
                        out.append(b, Vec2::new(x, 0.0));
                        x += w;
                    }
                }
                Item::Break => {}
            }
        }
        out.w = x.max(0.0);
        out
    }

    // ------------------------------------------------------------------ blocks

    /// Lay out a whole report.
    pub fn layout_document(&mut self, nodes: &[Node], width: f32) -> Document {
        let mut blocks = Vec::new();
        let st = self.base_style();
        let mut y = 0.0f32;
        self.blocks(nodes, &st, width.max(50.0), 0.0, &mut y, &mut blocks);
        let w = blocks.iter().map(|b| b.w).fold(0.0, f32::max);
        Document { blocks, height: y, width: w }
    }

    fn blocks(&mut self, nodes: &[Node], st: &Style, width: f32, indent: f32, y: &mut f32, out: &mut Vec<Block>) {
        let mut pending: Vec<Node> = Vec::new();
        for n in nodes {
            let is_block = match n {
                Node::Element(e) => is_block_tag(&e.tag),
                _ => false,
            };
            if !is_block {
                // Skip pure whitespace between blocks.
                if let Node::Text(t) = n {
                    if t.trim().is_empty() && pending.is_empty() {
                        continue;
                    }
                }
                pending.push(n.clone());
                continue;
            }
            self.flush_anonymous(&mut pending, st, width, indent, y, out);
            let Node::Element(e) = n else { continue };
            self.block_element(e, st, width, indent, y, out);
        }
        self.flush_anonymous(&mut pending, st, width, indent, y, out);
    }

    fn flush_anonymous(&mut self, pending: &mut Vec<Node>, st: &Style, width: f32, indent: f32, y: &mut f32, out: &mut Vec<Block>) {
        if pending.is_empty() {
            return;
        }
        let nodes = std::mem::take(pending);
        if nodes.iter().all(|n| matches!(n, Node::Text(t) if t.trim().is_empty())) {
            return;
        }
        let el = Element { tag: "p".into(), attrs: vec![], children: nodes };
        let sig = block_signature(&el);
        let text = el.text();
        self.paragraph(&el.children, st, width, indent, y, out, sig, text, false);
    }

    fn block_element(&mut self, e: &Element, st: &Style, width: f32, indent: f32, y: &mut f32, out: &mut Vec<Block>) {
        let mut st = st.clone();
        if let Some(c) = e.attr("style").and_then(parse_css_color) {
            st.color = c;
        }
        match e.tag.as_str() {
            "p" => {
                let sig = block_signature(e);
                self.paragraph(&e.children, &st, width, indent, y, out, sig, e.text(), false);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let f = match e.tag.as_str() {
                    "h1" => 1.75,
                    "h2" => 1.45,
                    "h3" => 1.25,
                    "h4" => 1.1,
                    _ => 1.0,
                };
                let mut s = st.bold().scaled(f);
                s.color = self.palette.heading;
                *y += 0.35 * st.size;
                let sig = block_signature(e);
                self.paragraph(&e.children, &s, width, indent, y, out, sig, e.text(), true);
            }
            "pre" => {
                let mut s = st.clone();
                s.font = MONO;
                s.size *= 0.92;
                s.preserve_ws = true;
                self.paragraph(&e.children, &s, f32::INFINITY, indent, y, out, Signature::Unknown, e.text(), false);
            }
            "hr" => {
                let h = 0.8 * st.size;
                out.push(Block {
                    y: *y,
                    h,
                    w: width,
                    shapes: vec![PShape::Seg {
                        a: Vec2::new(indent, h / 2.0),
                        b: Vec2::new(indent + width, h / 2.0),
                        width: 1.0,
                        color: self.palette.rule,
                    }],
                    links: vec![],
                    signature: Signature::Unknown,
                    source_line: None,
                    plain_text: String::new(),
                    heading: false,
                    fold: None,
                });
                *y += h;
            }
            "ul" | "ol" => {
                let ordered = e.tag == "ol";
                let mut k = 0;
                for li in e.child_elements() {
                    k += 1;
                    let bullet = if ordered { format!("{k}.") } else { "•".to_string() };
                    let mut children = vec![Node::Text(format!("{bullet}\u{a0}\u{a0}"))];
                    children.extend(li.children.iter().cloned());
                    let ind = indent + 1.2 * st.size;
                    self.paragraph(&children, &st, width - 1.2 * st.size, ind, y, out, Signature::Text(String::new()), li.text(), false);
                }
            }
            "table" => self.table(e, &st, width, indent, y, out),
            "img" => {
                let sig = Signature::Plot;
                self.paragraph(std::slice::from_ref(&Node::Element(e.clone())), &st, width, indent, y, out, sig, String::new(), false);
            }
            "blockquote" => self.blocks(&e.children, &st, width - 1.5 * st.size, indent + 1.5 * st.size, y, out),
            "div" if e.has_class("fold") || e.has_class("unfold") => {
                // Collapsible section: the first child is its title.
                let mut kids = e.children.iter().filter(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()));
                let Some(first) = kids.next().cloned() else { return };
                let key = fold_key(&first);
                let open = self.open_folds.contains(&key) != e.has_class("unfold");
                let marker = if open { " ▲" } else { " … ▼" };
                let title = match first {
                    Node::Element(mut t) => {
                        t.children.push(Node::Text(marker.into()));
                        t
                    }
                    other => Element { tag: "p".into(), attrs: vec![], children: vec![other, Node::Text(marker.into())] },
                };
                let before = out.len();
                let mut tst = st.clone();
                tst.color = self.palette.link;
                self.block_element(&title, &tst, width, indent, y, out);
                for b in &mut out[before..] {
                    b.fold = Some(key);
                }
                if open {
                    let rest: Vec<Node> = kids.cloned().collect();
                    self.blocks(&rest, &st, width, indent, y, out);
                }
            }
            _ => self.blocks(&e.children, &st, width, indent, y, out),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paragraph(
        &mut self,
        nodes: &[Node],
        st: &Style,
        width: f32,
        indent: f32,
        y: &mut f32,
        out: &mut Vec<Block>,
        signature: Signature,
        plain_text: String,
        heading: bool,
    ) {
        let mut items = Vec::new();
        self.flow(nodes, st, &mut items);
        // Scale down images wider than the column.
        for it in &mut items {
            if let Item::Atom(b) = it {
                if b.w > width && b.shapes.len() == 1 && matches!(b.shapes[0], PShape::Image { .. }) {
                    let f = width / b.w;
                    if let PShape::Image { min, max, .. } = &mut b.shapes[0] {
                        *min *= f;
                        *max *= f;
                    }
                    b.w *= f;
                    b.asc *= f;
                }
            }
        }
        let (asc, desc, _) = self.font_metrics(st);
        let lines = self.break_lines(items, width);
        let mut block = Block {
            y: *y,
            h: 0.0,
            w: 0.0,
            shapes: Vec::new(),
            links: Vec::new(),
            signature,
            source_line: None,
            plain_text,
            heading,
            fold: None,
        };
        let leading = 0.3 * st.size;
        let mut ly = 0.0f32;
        let n = lines.len();
        for (i, l) in lines.into_iter().enumerate() {
            let lb = self.finish_line(l, asc, desc);
            let base = ly + lb.asc;
            block.w = block.w.max(indent + lb.w);
            ly += lb.asc + lb.desc + if i + 1 < n { leading } else { 0.0 };
            let mut tmp = LBox::default();
            tmp.append(lb, Vec2::new(indent, base));
            block.shapes.extend(tmp.shapes);
            block.links.extend(tmp.links);
        }
        block.h = ly;
        *y += ly + P_SPACING * st.size;
        out.push(block);
    }

    /// Lay out a cell's content as blocks; returns (shapes, links, width, height).
    fn cell_blocks(&mut self, nodes: &[Node], st: &Style, width: f32) -> (Vec<PShape>, Vec<(Rect, usize)>, f32, f32) {
        let mut blocks = Vec::new();
        let mut y = 0.0f32;
        self.blocks(nodes, st, width.max(20.0), 0.0, &mut y, &mut blocks);
        let mut shapes = Vec::new();
        let mut links = Vec::new();
        let mut w = 0.0f32;
        let mut h = 0.0f32;
        for b in blocks {
            w = w.max(b.w);
            h = h.max(b.y + b.h);
            let d = Vec2::new(0.0, b.y);
            for mut sh in b.shapes {
                sh.offset(d);
                shapes.push(sh);
            }
            links.extend(b.links.into_iter().map(|(r, l)| (r.translate(d), l)));
        }
        (shapes, links, w, h)
    }

    fn table(&mut self, e: &Element, st: &Style, width: f32, indent: f32, y: &mut f32, out: &mut Vec<Block>) {
        fn collect_rows<'e>(e: &'e Element, acc: &mut Vec<&'e Element>) {
            for c in e.child_elements() {
                match c.tag.as_str() {
                    "tr" => acc.push(c),
                    "thead" | "tbody" | "tfoot" => collect_rows(c, acc),
                    _ => {}
                }
            }
        }
        let mut trs = Vec::new();
        collect_rows(e, &mut trs);
        let rows: Vec<Vec<&Element>> = trs
            .iter()
            .map(|tr| tr.child_elements().filter(|c| c.tag == "td" || c.tag == "th").collect())
            .collect();
        let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if ncols == 0 {
            return;
        }
        // Layout tables (cells holding paragraphs/headings) are drawn without borders.
        let has_blocks = rows.iter().flatten().any(|c| {
            c.children.iter().any(|n| matches!(n, Node::Element(x) if is_block_tag(&x.tag)))
        });
        // Same rule as Calcpad's report template: borders only for "bordered" tables.
        let bordered = e.attr("border").is_some_and(|b| b != "0") || e.has_class("bordered");
        let _ = has_blocks;
        let pad = if bordered { 0.4 * st.size } else { 0.6 * st.size };
        let avail = if width.is_finite() { width } else { 2000.0 };
        let cell_avail = ((avail - 2.0 * pad * ncols as f32) / ncols as f32).max(60.0);

        // Pass 1: natural widths with an equal share of the width.
        let mut col_w = vec![0.0f32; ncols];
        for r in &rows {
            for (i, c) in r.iter().enumerate() {
                let s = if c.tag == "th" { st.bold() } else { st.clone() };
                let (_, _, w, _) = self.cell_blocks(&c.children, &s, cell_avail);
                col_w[i] = col_w[i].max(w.min(cell_avail) + 2.0 * pad);
            }
        }
        let total_w: f32 = col_w.iter().sum();
        let mut block = Block {
            y: *y,
            h: 0.0,
            w: indent + total_w,
            shapes: vec![],
            links: vec![],
            signature: Signature::Unknown,
            source_line: None,
            plain_text: e.text(),
            heading: false,
            fold: None,
        };
        let rule = self.palette.rule;
        let mut ty = 0.0f32;
        for r in rows {
            let mut cells = Vec::new();
            let mut row_h = 0.0f32;
            for (i, c) in r.iter().enumerate() {
                let s = if c.tag == "th" { st.bold() } else { st.clone() };
                let cell = self.cell_blocks(&c.children, &s, col_w[i] - 2.0 * pad);
                row_h = row_h.max(cell.3);
                cells.push(cell);
            }
            let vpad = if bordered { 0.3 * st.size } else { 0.1 * st.size };
            let h = row_h + 2.0 * vpad;
            let mut x = indent;
            for (i, (shapes, links, _, _)) in cells.into_iter().enumerate() {
                let d = Vec2::new(x + pad, ty + vpad);
                for mut sh in shapes {
                    sh.offset(d);
                    block.shapes.push(sh);
                }
                block.links.extend(links.into_iter().map(|(rc, l)| (rc.translate(d), l)));
                if bordered {
                    block.shapes.push(PShape::Poly {
                        pts: vec![
                            Vec2::new(x, ty),
                            Vec2::new(x + col_w[i], ty),
                            Vec2::new(x + col_w[i], ty + h),
                            Vec2::new(x, ty + h),
                            Vec2::new(x, ty),
                        ],
                        width: 1.0,
                        color: rule,
                    });
                }
                x += col_w[i];
            }
            ty += h;
        }
        block.h = ty;
        *y += ty + P_SPACING * st.size;
        out.push(block);
    }
}

fn item_width(i: &Item) -> f32 {
    match i {
        Item::Atom(b) => b.w,
        Item::Glue { w, .. } => *w,
        Item::Break => 0.0,
    }
}

fn galley_ascent(g: &Galley, size: f32) -> (f32, f32) {
    let h = g.size().y.max(size);
    let asc = g
        .rows
        .first()
        .and_then(|r| r.glyphs.first().map(|gl| r.pos.y + gl.pos.y))
        .unwrap_or(h * 0.78);
    (asc, h)
}

fn shift_box(b: LBox, dy: f32) -> LBox {
    let mut out = LBox { w: b.w, asc: (b.asc - dy).max(0.0), desc: (b.desc + dy).max(0.0), ..Default::default() };
    out.append(b, Vec2::new(0.0, dy));
    out
}

fn stack_boxes(boxes: Vec<LBox>, axis: f32, gap: f32, center: bool) -> LBox {
    let total: f32 = boxes.iter().map(|b| b.asc + b.desc).sum::<f32>() + gap * (boxes.len() as f32 - 1.0).max(0.0);
    let w = boxes.iter().map(|b| b.w).fold(0.0, f32::max);
    let top = axis - total / 2.0;
    let mut out = LBox { w, asc: -top, desc: top + total, ..Default::default() };
    let mut y = top;
    for b in boxes {
        let x = if center { (w - b.w) / 2.0 } else { 0.0 };
        let base = y + b.asc;
        y += b.asc + b.desc + gap;
        out.append(b, Vec2::new(x, base));
    }
    out
}

fn image_lbox(tex: egui::TextureId, size: Vec2) -> LBox {
    LBox {
        w: size.x,
        asc: size.y,
        desc: 0.0,
        shapes: vec![PShape::Image { min: Vec2::new(0.0, -size.y), max: Vec2::new(size.x, 0.0), texture: tex }],
        ..Default::default()
    }
}

fn sized(natural: Vec2, w: Option<f32>, h: Option<f32>) -> Vec2 {
    let aspect = if natural.x > 0.0 { natural.y / natural.x } else { 1.0 };
    match (w, h) {
        (Some(w), Some(h)) => Vec2::new(w, h),
        (Some(w), None) => Vec2::new(w, w * aspect),
        (None, Some(h)) => Vec2::new(if aspect > 0.0 { h / aspect } else { h }, h),
        (None, None) => natural,
    }
}

fn bracket_width(ch: char, size: f32) -> f32 {
    match ch {
        '|' => 0.3 * size,
        '‖' => 0.45 * size,
        '{' | '}' => 0.45 * size,
        _ => 0.38 * size,
    }
}

fn bracket_shapes(ch: char, x: f32, w: f32, top: f32, bottom: f32, color: Color32, size: f32) -> Vec<PShape> {
    let width = (size * 0.06).max(1.0);
    let mid = (top + bottom) / 2.0;
    let (l, r) = (x + 0.2 * w, x + 0.8 * w);
    let pts: Vec<Vec<Vec2>> = match ch {
        '[' => vec![vec![Vec2::new(r, top), Vec2::new(l, top), Vec2::new(l, bottom), Vec2::new(r, bottom)]],
        ']' => vec![vec![Vec2::new(l, top), Vec2::new(r, top), Vec2::new(r, bottom), Vec2::new(l, bottom)]],
        '|' => vec![vec![Vec2::new(x + w / 2.0, top), Vec2::new(x + w / 2.0, bottom)]],
        '‖' => vec![
            vec![Vec2::new(x + 0.35 * w, top), Vec2::new(x + 0.35 * w, bottom)],
            vec![Vec2::new(x + 0.65 * w, top), Vec2::new(x + 0.65 * w, bottom)],
        ],
        '(' | ')' => {
            let (outer, inner) = if ch == '(' { (r, l) } else { (l, r) };
            let n = 16;
            vec![(0..=n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    // Quadratic Bezier: outer-top → inner-mid (control) → outer-bottom.
                    let cx = inner - (outer - inner) * 0.35;
                    let px = (1.0 - t) * (1.0 - t) * outer + 2.0 * (1.0 - t) * t * cx + t * t * outer;
                    let py = (1.0 - t) * (1.0 - t) * top + 2.0 * (1.0 - t) * t * mid + t * t * bottom;
                    Vec2::new(px, py)
                })
                .collect()]
        }
        '{' | '}' => {
            let (outer, inner) = if ch == '{' { (r, l) } else { (l, r) };
            let c = (outer + inner) / 2.0;
            vec![vec![
                Vec2::new(outer, top),
                Vec2::new(c, top + 0.08 * (bottom - top)),
                Vec2::new(c, mid - 0.06 * (bottom - top)),
                Vec2::new(inner, mid),
                Vec2::new(c, mid + 0.06 * (bottom - top)),
                Vec2::new(c, bottom - 0.08 * (bottom - top)),
                Vec2::new(outer, bottom),
            ]]
        }
        _ => vec![],
    };
    pts.into_iter().map(|p| PShape::Poly { pts: p, width, color }).collect()
}

/// Radical sign element: `span.r` (small roots, contains √) or `span.r0`…`span.r3`
/// (tall roots, empty, drawn by CSS in Calcpad's own report).
fn is_radical(e: &Element) -> bool {
    let c = e.class();
    c == "r" || is_numbered_class(c, 'r')
}

fn is_numbered_class(c: &str, prefix: char) -> bool {
    let mut it = c.chars();
    it.next() == Some(prefix) && c.len() > 1 && it.all(|d| d.is_ascii_digit())
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" | "ul" | "ol" | "pre" | "hr" | "blockquote" | "section" | "article" | "header" | "footer" | "center"
    )
}

fn parse_length(v: &str) -> Option<f32> {
    let v = v.trim();
    let (num, unit) = v.split_at(v.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(v.len()));
    let n: f32 = num.parse().ok()?;
    Some(match unit.trim() {
        "pt" => n * 96.0 / 72.0,
        "em" => n * 15.0,
        "%" => return None,
        _ => n,
    })
}

fn css_length(style: &str, prop: &str) -> Option<f32> {
    style.split(';').find_map(|decl| {
        let (k, v) = decl.split_once(':')?;
        (k.trim().eq_ignore_ascii_case(prop)).then(|| parse_length(v)).flatten()
    })
}

fn parse_css_color(style: &str) -> Option<Color32> {
    style.split(';').find_map(|decl| {
        let (k, v) = decl.split_once(':')?;
        if !k.trim().eq_ignore_ascii_case("color") {
            return None;
        }
        let v = v.trim();
        let hex = v.strip_prefix('#')?;
        let parse = |s: &str| u8::from_str_radix(s, 16).ok();
        match hex.len() {
            6 => Some(Color32::from_rgb(parse(&hex[0..2])?, parse(&hex[2..4])?, parse(&hex[4..6])?)),
            3 => {
                let d = |i: usize| parse(&hex[i..i + 1].repeat(2));
                Some(Color32::from_rgb(d(0)?, d(1)?, d(2)?))
            }
            _ => None,
        }
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Stable key of a collapsible section: its title text.
pub fn fold_key(title: &Node) -> u64 {
    let mut t = String::new();
    crate::preview::dom::collect_text(std::slice::from_ref(title), &mut t);
    hash_of(&[t.trim().as_bytes()])
}
