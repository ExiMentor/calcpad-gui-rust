//! Input forms: Calcpad marks input values with `?`, optionally with a value
//! in braces (`L = ? {6} m`). In form mode the worksheet's source is
//! protected and only these fields can be changed; every change is written
//! back as `? {value}` (so saving keeps the values, as in Calcpad) and the
//! report is recalculated.
//!
//! Visibility: lines inside `#post` … blocks belong to the output only and
//! are not shown in the form; `#pre` blocks and everything else are.

use regex::Regex;
use std::sync::LazyLock;

/// One input field of the worksheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// 0-based source line.
    pub line: usize,
    /// Byte range of the `?` marker including an optional `{value}`.
    pub range: std::ops::Range<usize>,
    /// Current value ("" when none is given yet).
    pub value: String,
    /// Text before the marker on its line (e.g. `L =`).
    pub label: String,
    /// Text after the marker on its line (e.g. a unit).
    pub suffix: String,
}

/// What the form shows, in worksheet order.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Heading(String),
    Text(String),
    /// Index into the field list.
    Field(usize),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Form {
    pub fields: Vec<Field>,
    pub items: Vec<Item>,
}

static MARKER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\?(\s*\{([^{}\n]*)\})?").unwrap());
static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());

/// Where the code part of a line ends (start of a `'` or `"` comment).
fn code_end(line: &str) -> usize {
    line.find(['\'', '"']).unwrap_or(line.len())
}

fn strip_tags(s: &str) -> String {
    crate::preview::dom::decode_entities(&TAGS.replace_all(s, ""))
}

/// Find the input fields and the text around them.
pub fn parse(text: &str) -> Form {
    let mut form = Form::default();
    let mut offset = 0usize;
    let mut in_post = false;
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        let line = raw.trim_end_matches(['\n', '\r']);
        let t = line.trim_start();
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("#post") {
            in_post = true;
        } else if lower.starts_with("#pre") || lower.starts_with("#show") || lower.starts_with("#hide") {
            in_post = false;
        }
        if !in_post {
            if let Some(h) = t.strip_prefix('"') {
                let h = strip_tags(h.trim_end_matches('"')).trim().to_string();
                if !h.is_empty() {
                    form.items.push(Item::Heading(h));
                }
            } else if let Some(c) = t.strip_prefix('\'') {
                let c = strip_tags(c.trim_end_matches('\'')).trim().to_string();
                if !c.is_empty() {
                    form.items.push(Item::Text(c));
                }
            } else if !t.starts_with('#') && !t.starts_with('$') {
                let end = code_end(line);
                let lead = line.len() - t.len();
                let mut last = 0usize;
                for m in MARKER.captures_iter(&line[..end]) {
                    let whole = m.get(0).unwrap();
                    let value = m.get(2).map(|v| v.as_str().trim().to_string()).unwrap_or_default();
                    let label = line[last.max(lead)..whole.start()].trim().to_string();
                    form.fields.push(Field {
                        line: n,
                        range: offset + whole.start()..offset + whole.end(),
                        value,
                        label,
                        suffix: String::new(),
                    });
                    form.items.push(Item::Field(form.fields.len() - 1));
                    last = whole.end();
                }
                // The rest of the line after the last field (unit, comment).
                if last > 0 {
                    if let Some(f) = form.fields.last_mut() {
                        let rest = strip_tags(&line[last..].replace(['\'', '"'], " "));
                        f.suffix = rest.split_whitespace().collect::<Vec<_>>().join(" ");
                    }
                }
            }
        }
        offset += raw.len();
    }
    form
}

/// The worksheet with new field values written back as `? {value}`.
/// `values` has one entry per field of `parse(text)`.
pub fn apply(text: &str, values: &[String]) -> String {
    let form = parse(text);
    let mut out = String::with_capacity(text.len() + 16);
    let mut at = 0usize;
    for (f, v) in form.fields.iter().zip(values) {
        out.push_str(&text[at..f.range.start]);
        let v = v.replace(['{', '}', '\n', '\r'], "");
        if v.trim().is_empty() {
            out.push('?');
        } else {
            out.push_str(&format!("? {{{}}}", v.trim()));
        }
        at = f.range.end;
    }
    out.push_str(&text[at..]);
    out
}

pub fn has_fields(text: &str) -> bool {
    !parse(text).fields.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS: &str = "\"Beam\n'Span of the beam\nL = ? {6} m\nq = ?{12}kN/m ' line load\nb = ?\n#post\n'only in the output\nc = ? {1}\n#pre\nM = q*L^2/8\n";

    #[test]
    fn finds_fields_labels_and_values() {
        let f = parse(WS);
        assert_eq!(f.fields.len(), 3, "{f:?}");
        assert_eq!((f.fields[0].label.as_str(), f.fields[0].value.as_str(), f.fields[0].suffix.as_str()), ("L =", "6", "m"));
        assert_eq!((f.fields[1].label.as_str(), f.fields[1].value.as_str()), ("q =", "12"));
        assert_eq!(f.fields[1].suffix, "kN/m line load");
        assert_eq!(f.fields[2].value, "");
        assert_eq!(f.items[0], Item::Heading("Beam".into()));
        assert_eq!(f.items[1], Item::Text("Span of the beam".into()));
        assert!(!f.items.iter().any(|i| *i == Item::Text("only in the output".into())));
    }

    #[test]
    fn writes_values_back() {
        let out = apply(WS, &["7.5".into(), "".into(), "3".into()]);
        assert!(out.contains("L = ? {7.5} m\n"));
        assert!(out.contains("q = ?kN/m ' line load\n"));
        assert!(out.contains("b = ? {3}\n"));
        // Fields in #post blocks are kept as they are.
        assert!(out.contains("c = ? {1}\n"));
        assert_eq!(parse(&out).fields[0].value, "7.5");
    }

    #[test]
    fn question_marks_in_comments_are_not_fields() {
        assert!(!has_fields("'Is this right?\nx = 2 'why? {no}\n"));
        assert!(has_fields("x = ?\n"));
    }
}

/// Draw the form for `text`. Returns the new worksheet text when a value changed.
pub fn ui(ui: &mut egui::Ui, text: &str, id: egui::Id, font_size: f32) -> Option<String> {
    let form = parse(text);
    let mut values: Vec<String> = form.fields.iter().map(|f| f.value.clone()).collect();
    let mut changed = false;
    egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(8.0);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.label(egui::RichText::new("Input form").small().weak())
                .on_hover_text("The worksheet's source is protected. Change the input values; the report updates. F4 returns to the source.");
            if form.fields.is_empty() {
                ui.label("This worksheet has no input fields. Mark inputs with ?, for example:  L = ? {6} m");
            }
            for item in &form.items {
                match item {
                    Item::Heading(h) => {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(h).strong().size(font_size * 1.25));
                    }
                    Item::Text(t) => {
                        ui.label(egui::RichText::new(t).size(font_size * 0.95).weak());
                    }
                    Item::Field(i) => {
                        let f = &form.fields[*i];
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&f.label).monospace().size(font_size));
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut values[*i])
                                    .id(id.with(("field", *i)))
                                    .desired_width(110.0)
                                    .font(egui::FontId::monospace(font_size))
                                    .hint_text("value"),
                            );
                            if r.changed() {
                                changed = true;
                            }
                            if !f.suffix.is_empty() {
                                ui.label(egui::RichText::new(&f.suffix).size(font_size * 0.95).weak());
                            }
                        });
                    }
                }
            }
        });
    });
    changed.then(|| apply(text, &values))
}
