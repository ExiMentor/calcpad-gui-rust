//! Settings persistence, compatible with the previous GUI's `settings.json`.
//!
//! Same location (`<config>/calcpad-gui/settings.json`), same keys and defaults.
//! Values of the wrong type fall back to defaults, unknown keys written by other
//! versions are preserved, and saving is atomic.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Favorite {
    pub label: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub recent: Vec<String>,
    pub dark_preview: bool,
    pub auto_refresh: bool,
    pub last_dir: String,
    pub schema: i64,
    pub decimal_comma: bool,
    pub decimal_places: i64,
    pub keyboard_favorites: Vec<Favorite>,
    pub keyboard_visible: bool,
    // ---- additions of the Rust version (ignored by the previous GUI)
    /// Path of an external engine (advanced; used only when `engine_external`).
    pub cli_path: String,
    /// Use the external engine instead of the bundled one (advanced option).
    pub engine_external: bool,
    pub editor_zoom: f32,
    pub preview_zoom: f32,
    pub keep_small_values: bool,
    pub follow_cursor: bool,
    pub split_ratio: f32,
    pub syntax_light: String,
    pub syntax_dark: String,
    /// Wrap long editor lines at the window edge.
    pub word_wrap: bool,
    /// Outline panel (headings and variables) next to the editor.
    pub outline_visible: bool,
    /// Variables panel (global variables, BOM import) under the worksheet.
    pub variables_visible: bool,
    pub variables_height: f32,
    // ---- calculation switches (as in Calcpad)
    pub calc_complex: bool,
    /// 0 = degrees, 1 = radians, 2 = grades.
    pub calc_angle: i64,
    pub calc_substitute: bool,
    // ---- report export / print layout
    pub report_header: String,
    pub report_footer: String,
    pub report_page_size: String,
    pub report_landscape: bool,
    pub report_margin_mm: f32,
    pub report_page_numbers: bool,
    /// Keys this version does not know, kept as-is.
    pub extra: Map<String, Value>,
}

pub const MAX_RECENT: usize = 10;

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            dark_preview: false,
            auto_refresh: true,
            last_dir: dirs::home_dir().map(|p| p.display().to_string()).unwrap_or_default(),
            schema: 1,
            decimal_comma: false,
            decimal_places: 3,
            keyboard_favorites: Vec::new(),
            keyboard_visible: true,
            cli_path: String::new(),
            engine_external: false,
            editor_zoom: 1.0,
            preview_zoom: 1.0,
            keep_small_values: true,
            follow_cursor: true,
            split_ratio: 0.48,
            syntax_light: "Calcpad Classic".into(),
            syntax_dark: "Calcpad Classic Dark".into(),
            word_wrap: true,
            outline_visible: false,
            variables_visible: false,
            variables_height: 240.0,
            calc_complex: false,
            calc_angle: 0,
            calc_substitute: true,
            report_header: "{title}".into(),
            report_footer: "{date}".into(),
            report_page_size: "A4".into(),
            report_landscape: false,
            report_margin_mm: 18.0,
            report_page_numbers: true,
            extra: Map::new(),
        }
    }
}

/// `int()`-like conversion used by the previous GUI: ints, numeric strings,
/// floats (truncated) and booleans are accepted.
fn lenient_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

fn lenient_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0),
        Value::String(s) => Some(!s.is_empty()),
        Value::Null => Some(false),
        _ => None,
    }
}

fn lenient_f32(v: &Value) -> Option<f32> {
    v.as_f64().map(|f| f as f32).filter(|f| f.is_finite())
}

const KNOWN: &[&str] = &[
    "recent", "dark_preview", "auto_refresh", "last_dir", "schema", "decimal_comma", "decimal_places",
    "keyboard_favorites", "keyboard_visible", "cli_path", "engine_external", "editor_zoom", "preview_zoom",
    "keep_small_values", "follow_cursor", "split_ratio", "syntax_light", "syntax_dark", "word_wrap",
    "outline_visible", "report_header", "report_footer", "report_page_size", "report_landscape",
    "report_margin_mm", "report_page_numbers", "calc_complex", "calc_angle", "calc_substitute",
    "variables_visible", "variables_height",
];

impl Settings {
    pub fn from_json(text: &str) -> Self {
        let mut s = Settings::default();
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
            return s;
        };
        for (k, v) in &map {
            match k.as_str() {
                "recent" => {
                    if let Some(a) = v.as_array() {
                        s.recent = a.iter().filter_map(|x| x.as_str().map(String::from)).take(MAX_RECENT).collect();
                    }
                }
                "dark_preview" => s.dark_preview = lenient_bool(v).unwrap_or(s.dark_preview),
                "auto_refresh" => s.auto_refresh = lenient_bool(v).unwrap_or(s.auto_refresh),
                "last_dir" => {
                    if let Some(d) = v.as_str() {
                        s.last_dir = d.to_string();
                    }
                }
                "schema" => s.schema = lenient_int(v).unwrap_or(1),
                "decimal_comma" => s.decimal_comma = lenient_bool(v).unwrap_or(false),
                "decimal_places" => s.decimal_places = lenient_int(v).unwrap_or(3),
                "keyboard_favorites" => s.keyboard_favorites = clean_favorites(v),
                "keyboard_visible" => s.keyboard_visible = lenient_bool(v).unwrap_or(true),
                "cli_path" => s.cli_path = v.as_str().unwrap_or_default().to_string(),
                "engine_external" => s.engine_external = lenient_bool(v).unwrap_or(false),
                "editor_zoom" => s.editor_zoom = lenient_f32(v).unwrap_or(1.0).clamp(0.7, 2.2),
                "preview_zoom" => s.preview_zoom = lenient_f32(v).unwrap_or(1.0).clamp(0.7, 2.2),
                "keep_small_values" => s.keep_small_values = lenient_bool(v).unwrap_or(true),
                "follow_cursor" => s.follow_cursor = lenient_bool(v).unwrap_or(true),
                "split_ratio" => s.split_ratio = lenient_f32(v).unwrap_or(0.48).clamp(0.15, 0.85),
                "syntax_light" => {
                    if let Some(t) = v.as_str() {
                        s.syntax_light = t.to_string();
                    }
                }
                "syntax_dark" => {
                    if let Some(t) = v.as_str() {
                        s.syntax_dark = t.to_string();
                    }
                }
                "word_wrap" => s.word_wrap = lenient_bool(v).unwrap_or(true),
                "outline_visible" => s.outline_visible = lenient_bool(v).unwrap_or(false),
                "report_header" => s.report_header = v.as_str().map(String::from).unwrap_or(s.report_header),
                "report_footer" => s.report_footer = v.as_str().map(String::from).unwrap_or(s.report_footer),
                "report_page_size" => {
                    if let Some(p) = v.as_str().filter(|p| crate::report::PAGE_SIZES.contains(p)) {
                        s.report_page_size = p.to_string();
                    }
                }
                "report_landscape" => s.report_landscape = lenient_bool(v).unwrap_or(false),
                "report_margin_mm" => s.report_margin_mm = lenient_f32(v).unwrap_or(18.0).clamp(5.0, 50.0),
                "report_page_numbers" => s.report_page_numbers = lenient_bool(v).unwrap_or(true),
                "calc_complex" => s.calc_complex = lenient_bool(v).unwrap_or(false),
                "calc_angle" => s.calc_angle = lenient_int(v).unwrap_or(0).clamp(0, 2),
                "calc_substitute" => s.calc_substitute = lenient_bool(v).unwrap_or(true),
                "variables_visible" => s.variables_visible = lenient_bool(v).unwrap_or(false),
                "variables_height" => s.variables_height = lenient_f32(v).unwrap_or(240.0).clamp(80.0, 2000.0),
                _ => {
                    s.extra.insert(k.clone(), v.clone());
                }
            }
        }
        s
    }

    pub fn to_json(&self) -> String {
        let mut map = self.extra.clone();
        let favs: Vec<Value> = self
            .keyboard_favorites
            .iter()
            .map(|f| json!({"label": f.label, "action": f.action}))
            .collect();
        let pairs: Vec<(&str, Value)> = vec![
            ("recent", json!(self.recent)),
            ("dark_preview", json!(self.dark_preview)),
            ("auto_refresh", json!(self.auto_refresh)),
            ("last_dir", json!(self.last_dir)),
            ("schema", json!(self.schema)),
            ("decimal_comma", json!(self.decimal_comma)),
            ("decimal_places", json!(self.decimal_places)),
            ("keyboard_favorites", Value::Array(favs)),
            ("keyboard_visible", json!(self.keyboard_visible)),
            ("cli_path", json!(self.cli_path)),
            ("engine_external", json!(self.engine_external)),
            ("editor_zoom", json!(round2(self.editor_zoom))),
            ("preview_zoom", json!(round2(self.preview_zoom))),
            ("keep_small_values", json!(self.keep_small_values)),
            ("follow_cursor", json!(self.follow_cursor)),
            ("split_ratio", json!(round2(self.split_ratio))),
            ("syntax_light", json!(self.syntax_light)),
            ("syntax_dark", json!(self.syntax_dark)),
            ("word_wrap", json!(self.word_wrap)),
            ("outline_visible", json!(self.outline_visible)),
            ("report_header", json!(self.report_header)),
            ("report_footer", json!(self.report_footer)),
            ("report_page_size", json!(self.report_page_size)),
            ("report_landscape", json!(self.report_landscape)),
            ("report_margin_mm", json!(round2(self.report_margin_mm))),
            ("report_page_numbers", json!(self.report_page_numbers)),
            ("calc_complex", json!(self.calc_complex)),
            ("calc_angle", json!(self.calc_angle)),
            ("calc_substitute", json!(self.calc_substitute)),
            ("variables_visible", json!(self.variables_visible)),
            ("variables_height", json!(round2(self.variables_height))),
        ];
        debug_assert_eq!(pairs.len(), KNOWN.len());
        for (k, v) in pairs {
            map.insert(k.to_string(), v);
        }
        serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_else(|_| "{}".into())
    }

    pub fn calc_options(&self) -> crate::calc::CalcOptions {
        crate::calc::CalcOptions { complex: self.calc_complex, angle: self.calc_angle.clamp(0, 2) as u8, no_substitute: !self.calc_substitute }
    }

    /// Report layout for a document called `title` (file `file_name`).
    pub fn report_options(&self, title: &str, file_name: &str) -> crate::report::ReportOptions {
        crate::report::ReportOptions {
            title: title.to_string(),
            header: self.report_header.clone(),
            footer: self.report_footer.clone(),
            page_size: self.report_page_size.clone(),
            landscape: self.report_landscape,
            margin_mm: self.report_margin_mm,
            page_numbers: self.report_page_numbers,
            file_name: file_name.to_string(),
        }
    }

    /// External engine path, only when the advanced option is switched on.
    pub fn external_engine(&self) -> Option<&str> {
        (self.engine_external && !self.cli_path.trim().is_empty()).then_some(self.cli_path.as_str())
    }

    /// Add a file to the front of the recent list (max. 10, no duplicates).
    pub fn add_recent(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(MAX_RECENT);
    }

    /// Toggle a keyboard favourite; returns true when it was added.
    pub fn toggle_favorite(&mut self, label: &str, action: &str) -> bool {
        if let Some(i) = self.keyboard_favorites.iter().position(|f| f.label == label && f.action == action) {
            self.keyboard_favorites.remove(i);
            false
        } else {
            self.keyboard_favorites.push(Favorite { label: label.into(), action: action.into() });
            true
        }
    }
}

fn round2(f: f32) -> f64 {
    (f as f64 * 100.0).round() / 100.0
}

/// Keep only well-formed, unique `{label, action}` favourites.
pub fn clean_favorites(v: &Value) -> Vec<Favorite> {
    let mut out: Vec<Favorite> = Vec::new();
    for item in v.as_array().into_iter().flatten() {
        let Some(obj) = item.as_object() else { continue };
        let to_s = |x: Option<&Value>| match x {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let label = to_s(obj.get("label"));
        let action = to_s(obj.get("action"));
        if label.is_empty() || action.is_empty() {
            continue;
        }
        if out.iter().any(|f| f.label == label && f.action == action) {
            continue;
        }
        out.push(Favorite { label, action });
    }
    out
}

/// Settings file location: `<config dir>/calcpad-gui/settings.json` (the
/// folder keeps its old name, so settings of earlier versions stay).
///
/// Portable mode: when a folder named `data` is next to the program (the
/// portable Windows ZIP ships one), settings and own formulas live there
/// instead. Delete that folder to use the normal location again.
pub fn settings_path() -> PathBuf {
    if let Some(p) = std::env::var_os("CALCPAD_GUI_CONFIG") {
        return PathBuf::from(p);
    }
    if let Some(dir) = portable_dir() {
        return dir.join("settings.json");
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("calcpad-gui").join("settings.json")
}

/// `<program folder>/data` when it exists (portable mode).
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = exe.parent()?.join("data");
    dir.is_dir().then_some(dir)
}

pub fn load(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let parsed = serde_json::from_str::<Value>(&text);
            if !matches!(parsed, Ok(Value::Object(_))) {
                // Keep a copy of an unreadable file instead of silently overwriting it.
                let _ = std::fs::copy(path, path.with_extension("json.bak"));
            }
            Settings::from_json(&text)
        }
        Err(_) => Settings::default(),
    }
}

/// Atomic save (write temp file, then rename).
pub fn save(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, s.to_json())?;
    std::fs::rename(&tmp, path)
}
