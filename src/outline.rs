//! Outline of a worksheet: its headings (table of contents) and the
//! variables and functions it defines, each with its source line.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    pub line: usize,
    /// 1 = title (`"text` or `<h1>`), 2..6 = `<h2>`..`<h6>`.
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    pub line: usize,
    pub name: String,
    /// `f(x; y)` for functions, empty for variables.
    pub params: String,
    /// Expression on the right of `=` as written.
    pub expr: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    pub headings: Vec<Heading>,
    pub definitions: Vec<Definition>,
}

static HTML_HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<h([1-6])[^>]*>(.*?)</h[1-6]>").unwrap());
static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*([A-Za-zΑ-Ωα-ωµμ°_][A-Za-z0-9Α-Ωα-ωµμ_′″,.]*)\s*(\([^()=]*\))?\s*=(?:[^=]|$)").unwrap()
});

fn clean(s: &str) -> String {
    crate::preview::dom::decode_entities(&TAGS.replace_all(s, "")).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse(text: &str) -> Outline {
    let mut out = Outline::default();
    for (n, raw) in text.lines().enumerate() {
        let t = raw.trim();
        if let Some(h) = t.strip_prefix('"') {
            let h = clean(h.trim_end_matches('"'));
            if !h.is_empty() {
                out.headings.push(Heading { line: n, level: 1, text: h });
            }
            continue;
        }
        if t.starts_with('\'') {
            if let Some(c) = HTML_HEADING.captures(t) {
                let h = clean(&c[2]);
                if !h.is_empty() {
                    out.headings.push(Heading { line: n, level: c[1].parse().unwrap_or(2), text: h });
                }
            }
            continue;
        }
        if t.starts_with('#') || t.starts_with('$') || t.is_empty() {
            continue;
        }
        let code = &t[..t.find(['\'', '"']).unwrap_or(t.len())];
        if let Some(c) = DEFINITION.captures(code) {
            let whole = c.get(0).unwrap();
            // `whole` may include the first character after '='.
            let eq = code[..whole.end()].rfind('=').unwrap_or(whole.end());
            let expr = code[eq + 1..].trim().to_string();
            out.definitions.push(Definition {
                line: n,
                name: c[1].to_string(),
                params: c.get(2).map(|p| p.as_str().to_string()).unwrap_or_default(),
                expr,
            });
        }
    }
    out
}

/// The result part of a report line such as `c = √(a² + b²) = 5 m` → `5 m`.
pub fn result_of(report_line: &str) -> String {
    let t = report_line.replace('\u{a0}', " ");
    let t = t.trim();
    match t.rfind('=') {
        Some(i) => t[i + 1..].trim().to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_and_definitions() {
        let ws = "\"Beam <b>design</b>\n'<h2>1 Loads</h2>\nq = 12 kN/m 'line load\nL = ? {6} m\nf(x; y) = x + y\n'comment a = 1\n#if q == 12\nb == 3\nM = q*L^2/8\n'<h3>1.1 Detail</h3>\n";
        let o = parse(ws);
        assert_eq!(
            o.headings,
            vec![
                Heading { line: 0, level: 1, text: "Beam design".into() },
                Heading { line: 1, level: 2, text: "1 Loads".into() },
                Heading { line: 9, level: 3, text: "1.1 Detail".into() },
            ]
        );
        let names: Vec<&str> = o.definitions.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["q", "L", "f", "M"]);
        assert_eq!(o.definitions[0].expr, "12 kN/m");
        assert_eq!(o.definitions[2].params, "(x; y)");
        assert_eq!(o.definitions[3].line, 8);
    }

    #[test]
    fn result_part() {
        assert_eq!(result_of("c = √(a² + b²) = 5\u{a0}m"), "5 m");
        assert_eq!(result_of("no equation"), "");
    }
}

/// Draw the outline panel. Returns the 0-based line the reader clicked.
/// `value_of(line)` gives the calculated report text of a line, if any.
pub fn ui(ui: &mut egui::Ui, text: &str, id: egui::Id, value_of: impl Fn(usize) -> Option<String>) -> Option<usize> {
    let outline = parse(text);
    let mut filter: String = ui.data(|d| d.get_temp(id.with("filter"))).unwrap_or_default();
    let mut clicked = None;
    ui.add_space(4.0);
    ui.add(egui::TextEdit::singleline(&mut filter).hint_text("Filter").desired_width(f32::INFINITY));
    ui.data_mut(|d| d.insert_temp(id.with("filter"), filter.clone()));
    let f = filter.to_lowercase();
    egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]).show(ui, |ui| {
        egui::CollapsingHeader::new(egui::RichText::new("Contents").strong()).id_salt(id.with("toc")).default_open(true).show(ui, |ui| {
            if outline.headings.is_empty() {
                ui.label(egui::RichText::new("No headings. Lines starting with \" are headings.").small().weak());
            }
            for h in outline.headings.iter().filter(|h| f.is_empty() || h.text.to_lowercase().contains(&f)) {
                ui.horizontal(|ui| {
                    ui.add_space(10.0 * (h.level.saturating_sub(1)) as f32);
                    let t = if h.level <= 2 { egui::RichText::new(&h.text).strong() } else { egui::RichText::new(&h.text) };
                    if ui.add(egui::Label::new(t).sense(egui::Sense::click()).truncate()).on_hover_text(format!("Line {}", h.line + 1)).clicked() {
                        clicked = Some(h.line);
                    }
                });
            }
        });
        egui::CollapsingHeader::new(egui::RichText::new("Variables and functions").strong()).id_salt(id.with("vars")).default_open(true).show(ui, |ui| {
            if outline.definitions.is_empty() {
                ui.label(egui::RichText::new("No definitions yet.").small().weak());
            }
            egui::Grid::new(id.with("var-grid")).num_columns(2).striped(true).spacing([8.0, 2.0]).show(ui, |ui| {
                for d in outline.definitions.iter().filter(|d| f.is_empty() || d.name.to_lowercase().contains(&f)) {
                    let name = format!("{}{}", d.name, d.params);
                    let r = ui.add(egui::Label::new(egui::RichText::new(name).monospace()).sense(egui::Sense::click()));
                    let value = if d.params.is_empty() { value_of(d.line).map(|v| result_of(&v)).filter(|v| !v.is_empty()) } else { None };
                    let shown = value.clone().unwrap_or_else(|| d.expr.clone());
                    let r2 = ui.add(egui::Label::new(if value.is_some() { egui::RichText::new(shown) } else { egui::RichText::new(shown).weak() }).sense(egui::Sense::click()).truncate());
                    let hover = format!("Line {}: {} = {}", d.line + 1, d.name, d.expr);
                    if r.on_hover_text(&hover).clicked() || r2.on_hover_text(&hover).clicked() {
                        clicked = Some(d.line);
                    }
                    ui.end_row();
                }
            });
        });
    });
    clicked
}
