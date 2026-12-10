//! Calcpad syntax highlighting for the editor (same colours and rules as the
//! previous GUI; additionally inline comments after code are coloured).

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Plain,
    Var,
    Unit,
    Func,
    Op,
    Bracket,
    Keyword,
    Comment,
}

/// Editor colour scheme (syntax colours plus editor background).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub name: &'static str,
    pub dark: bool,
    pub background: egui::Color32,
    pub gutter_bg: egui::Color32,
    pub gutter_fg: egui::Color32,
    pub current_line: egui::Color32,
    pub plain: egui::Color32,
    pub var: egui::Color32,
    pub unit: egui::Color32,
    pub func: egui::Color32,
    pub op: egui::Color32,
    pub bracket: egui::Color32,
    pub keyword: egui::Color32,
    pub comment: egui::Color32,
}

const fn hex(v: u32) -> egui::Color32 {
    egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[allow(clippy::too_many_arguments)]
const fn theme(
    name: &'static str,
    dark: bool,
    bg: u32,
    gutter_bg: u32,
    gutter_fg: u32,
    current: u32,
    plain: u32,
    var: u32,
    unit: u32,
    func: u32,
    op: u32,
    bracket: u32,
    keyword: u32,
    comment: u32,
) -> Colors {
    Colors {
        name,
        dark,
        background: hex(bg),
        gutter_bg: hex(gutter_bg),
        gutter_fg: hex(gutter_fg),
        current_line: hex(current),
        plain: hex(plain),
        var: hex(var),
        unit: hex(unit),
        func: hex(func),
        op: hex(op),
        bracket: hex(bracket),
        keyword: hex(keyword),
        comment: hex(comment),
    }
}

/// Light editor themes (first one is the default, same colours as before).
pub const LIGHT_THEMES: &[Colors] = &[
    theme("Calcpad Classic", false, 0xffffff, 0xf5f5f7, 0x9a9aa0, 0xf2f4f8, 0x202020, 0x0066dd, 0x119911, 0x7a3db8, 0xc08030, 0xcc0088, 0xcc0088, 0x006400),
    theme("GitHub Light", false, 0xffffff, 0xf6f8fa, 0x8c959f, 0xf6f8fa, 0x24292f, 0x0550ae, 0x116329, 0x8250df, 0xcf222e, 0x953800, 0xcf222e, 0x6e7781),
    theme("One Light", false, 0xfafafa, 0xf0f0f1, 0x9d9d9f, 0xeef0f3, 0x383a42, 0x4078f2, 0x50a14f, 0xa626a4, 0x0184bc, 0x986801, 0xa626a4, 0xa0a1a7),
    theme("Solarized Light", false, 0xfdf6e3, 0xeee8d5, 0x93a1a1, 0xeee8d5, 0x586e75, 0x268bd2, 0x859900, 0x6c71c4, 0xcb4b16, 0xd33682, 0xb58900, 0x93a1a1),
    theme("Xcode Light", false, 0xffffff, 0xf7f7f7, 0xa6a6a6, 0xecf5ff, 0x000000, 0x3900a0, 0x1c00cf, 0x326d74, 0x262626, 0x262626, 0x9b2393, 0x5d6c79),
];

/// Dark editor themes (first one is the default, same colours as before).
pub const DARK_THEMES: &[Colors] = &[
    theme("Calcpad Classic Dark", true, 0x1e1e1e, 0x252525, 0x8a8a8a, 0x262a30, 0xe6e6e6, 0x75b7ff, 0x7ec987, 0xc792ea, 0xff9f43, 0xf78cbe, 0xf78cbe, 0xffd866),
    theme("Monokai", true, 0x272822, 0x2f302a, 0x90908a, 0x3e3d32, 0xf8f8f2, 0x66d9ef, 0xae81ff, 0xa6e22e, 0xf92672, 0xf8f8f2, 0xf92672, 0x75715e),
    theme("Dracula", true, 0x282a36, 0x21222c, 0x6272a4, 0x44475a, 0xf8f8f2, 0x8be9fd, 0xbd93f9, 0x50fa7b, 0xff79c6, 0xf8f8f2, 0xff79c6, 0x6272a4),
    theme("One Dark", true, 0x282c34, 0x21252b, 0x636d83, 0x2c313c, 0xabb2bf, 0x61afef, 0x98c379, 0xc678dd, 0x56b6c2, 0xd19a66, 0xc678dd, 0x7f848e),
    theme("Solarized Dark", true, 0x002b36, 0x073642, 0x586e75, 0x073642, 0x93a1a1, 0x268bd2, 0x859900, 0x6c71c4, 0xcb4b16, 0xd33682, 0xb58900, 0x586e75),
    theme("Nord", true, 0x2e3440, 0x2a2f3a, 0x616e88, 0x3b4252, 0xd8dee9, 0x88c0d0, 0xa3be8c, 0x8fbcbb, 0x81a1c1, 0xeceff4, 0x81a1c1, 0x616e88),
    theme("Xcode Dark", true, 0x1f1f24, 0x1b1b1f, 0x747478, 0x23252b, 0xdfdfe0, 0x67b7a4, 0xd0bf69, 0xa167e6, 0xfc5fa3, 0xdfdfe0, 0xfc5fa3, 0x7f8c98),
];

impl Colors {
    /// Theme by name for the given mode; unknown names fall back to the default.
    pub fn by_name(name: &str, dark: bool) -> Colors {
        let list = if dark { DARK_THEMES } else { LIGHT_THEMES };
        *list.iter().find(|t| t.name == name).unwrap_or(&list[0])
    }

    pub fn of(&self, c: Class) -> egui::Color32 {
        match c {
            Class::Plain => self.plain,
            Class::Var => self.var,
            Class::Unit => self.unit,
            Class::Func => self.func,
            Class::Op => self.op,
            Class::Bracket => self.bracket,
            Class::Keyword => self.keyword,
            Class::Comment => self.comment,
        }
    }
}

const ID: &str = "A-Za-z0-9_Α-Ωα-ωµμ";

static DEFINED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^[ \t]*([A-Za-z_Α-Ωα-ωµμ][A-Za-z0-9_Α-Ωα-ωµμ]*)[ \t]*=").unwrap());
static FUNC: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(
        r"(?i)\b(?:sin|cos|tan|asin|acos|atan|atan2|sinh|cosh|tanh|sqrt|root|root2|ln|log|exp|abs|min|max|round|trunc|floor|ceiling|random|sign|conj|re|im|phase|area|slope|sup|inf)\b(?=\s*\()",
    )
    .unwrap()
});
static UNIT: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(r"(?<![A-Za-z_])(?:MΩ|kΩ|Ω|µF|μF|uF|mF|nF|pF|µH|μH|uH|mH|nH|µV|μV|uV|mV|kV|V|µA|μA|uA|mA|A|mW|kW|W|µJ|μJ|uJ|mJ|kJ|J|MHz|kHz|Hz|MPa|kPa|Pa|mm|cm|km|ms|°C|K|m|s)(?![A-Za-z_])").unwrap()
});
static OP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\|\||[+\-*/^=<>≤≥≠%∑∏√·×]").unwrap());
static BRACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[()\[\]{}]").unwrap());
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?mi)^\s*#(?:if|else|end\s+if|for|repeat|loop|break|include|hide|show|pre|post|solve|simplify|expand|factor|substitute|algebra|end\s+algebra)\b").unwrap()
});

/// Classify every byte of `text`; returns (byte range, class) runs.
pub fn highlight(text: &str) -> Vec<(std::ops::Range<usize>, Class)> {
    let mut cls = vec![Class::Plain; text.len()];
    let set = |r: std::ops::Range<usize>, c: Class, cls: &mut Vec<Class>| {
        for x in &mut cls[r] {
            *x = c;
        }
    };

    // Comment ranges: whole comment lines, and the tail after ' or " on code lines.
    let mut comments: Vec<std::ops::Range<usize>> = Vec::new();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let trimmed = content.trim_start_matches([' ', '\t']);
        let lead = content.len() - trimmed.len();
        if trimmed.starts_with(['"', '\'', '“', '‘']) {
            comments.push(offset + lead..offset + content.len());
        } else if !trimmed.starts_with('#') && !trimmed.starts_with('$') {
            if let Some(q) = content.find(['\'', '"']) {
                comments.push(offset + q..offset + content.len());
            }
        }
        offset += line.len();
    }
    let in_comment = |pos: usize| comments.iter().any(|r| r.contains(&pos));

    // Variables defined on the left of '=' anywhere in the document.
    let mut names: Vec<&str> = DEFINED
        .captures_iter(text)
        .filter_map(|c| c.get(1))
        .filter(|m| !in_comment(m.start()))
        .map(|m| m.as_str())
        .collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names.dedup();
    for name in names {
        let pat = format!("(?<![{ID}]){}(?![{ID}])", fancy_regex::escape(name));
        if let Ok(re) = FancyRegex::new(&pat) {
            for m in re.find_iter(text).flatten() {
                if !in_comment(m.start()) {
                    set(m.range(), Class::Var, &mut cls);
                }
            }
        }
    }
    for m in UNIT.find_iter(text).flatten() {
        if !in_comment(m.start()) {
            set(m.range(), Class::Unit, &mut cls);
        }
    }
    for m in FUNC.find_iter(text).flatten() {
        if !in_comment(m.start()) {
            set(m.range(), Class::Func, &mut cls);
        }
    }
    for m in OP.find_iter(text) {
        if !in_comment(m.start()) {
            set(m.range(), Class::Op, &mut cls);
        }
    }
    for m in BRACKET.find_iter(text) {
        if !in_comment(m.start()) {
            set(m.range(), Class::Bracket, &mut cls);
        }
    }
    for m in KEYWORD.find_iter(text) {
        if !in_comment(m.start()) {
            set(m.range(), Class::Keyword, &mut cls);
        }
    }
    for r in &comments {
        set(r.clone(), Class::Comment, &mut cls);
    }

    // Compress into runs on char boundaries.
    let mut runs: Vec<(std::ops::Range<usize>, Class)> = Vec::new();
    for (i, _) in text.char_indices() {
        let c = cls[i];
        match runs.last_mut() {
            Some((r, rc)) if *rc == c => r.end = i + text[i..].chars().next().map_or(1, char::len_utf8),
            _ => runs.push((i..i + text[i..].chars().next().map_or(1, char::len_utf8), c)),
        }
    }
    runs
}

/// Build an egui layout job for the editor.
pub fn layout_job(text: &str, runs: &[(std::ops::Range<usize>, Class)], font: egui::FontId, colors: &Colors, wrap_width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob { text: text.to_string(), ..Default::default() };
    let line_height = Some((font.size * 1.45).round());
    for (r, c) in runs {
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: r.clone(),
            format: egui::TextFormat {
                font_id: font.clone(),
                color: colors.of(*c),
                line_height,
                valign: egui::Align::Center,
                ..Default::default()
            },
        });
    }
    if job.sections.is_empty() {
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: 0..0,
            format: egui::TextFormat { font_id: font, color: colors.plain, line_height, ..Default::default() },
        });
    }
    job.wrap.max_width = wrap_width;
    job
}
