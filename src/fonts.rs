//! Font setup: uses installed system fonts (no bundled font files) and falls back
//! to egui's built-in fonts, so the program always starts.

use egui::{FontData, FontDefinitions, FontFamily};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub const SANS: &str = "cp-sans";
pub const SANS_BOLD: &str = "cp-sans-bold";
pub const SERIF_ITALIC: &str = "cp-serif-italic";
pub const SERIF_BOLD_ITALIC: &str = "cp-serif-bold-italic";
pub const MONO: &str = "cp-mono";

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        dirs.push(windir.join("Fonts"));
        if let Some(local) = dirs::data_local_dir() {
            dirs.push(local.join(r"Microsoft\Windows\Fonts"));
        }
    } else {
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
        for d in [
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/truetype/liberation2",
            "/usr/share/fonts/truetype/noto",
            "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF",
            "/usr/share/fonts/truetype/msttcorefonts",
            "/usr/share/fonts/truetype/crosextra",
            "/usr/share/fonts/TTF",
            "/usr/share/fonts/dejavu",
            "/usr/share/fonts/dejavu-sans-fonts",
            "/usr/share/fonts/dejavu-serif-fonts",
            "/usr/share/fonts/dejavu-sans-mono-fonts",
            "/usr/share/fonts/liberation",
            "/usr/share/fonts/liberation-sans",
            "/usr/share/fonts/liberation-serif",
            "/usr/share/fonts/noto",
            "/usr/share/fonts/google-noto",
            "/Library/Fonts",
            "/System/Library/Fonts/Supplemental",
        ] {
            dirs.push(PathBuf::from(d));
        }
    }
    dirs
}

struct FontIndex {
    files: HashMap<String, PathBuf>,
}

impl FontIndex {
    fn scan() -> Self {
        let mut files = HashMap::new();
        for dir in font_dirs() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                files.entry(name).or_insert_with(|| entry.path());
            }
        }
        Self { files }
    }

    fn load(&self, candidates: &[&str]) -> Option<(String, Vec<u8>)> {
        candidates.iter().find_map(|c| {
            let p = self.files.get(&c.to_lowercase())?;
            std::fs::read(p).ok().map(|d| (c.to_string(), d))
        })
    }
}

/// Font roles and their candidate files, best first.
const ROLES: &[(&str, &[&str])] = &[
    (SANS, &["Roboto-Regular.ttf", "NotoSans-Regular.ttf", "LiberationSans-Regular.ttf", "segoeui.ttf", "DejaVuSans.ttf", "Arial.ttf"]),
    (SANS_BOLD, &["Roboto-Bold.ttf", "NotoSans-Bold.ttf", "LiberationSans-Bold.ttf", "segoeuib.ttf", "DejaVuSans-Bold.ttf", "Arial Bold.ttf"]),
    (SERIF_ITALIC, &["cambriai.ttf", "LiberationSerif-Italic.ttf", "NotoSerif-Italic.ttf", "DejaVuSerif-Italic.ttf", "timesi.ttf", "Times New Roman Italic.ttf"]),
    (SERIF_BOLD_ITALIC, &["cambriaz.ttf", "LiberationSerif-BoldItalic.ttf", "NotoSerif-BoldItalic.ttf", "DejaVuSerif-BoldItalic.ttf", "timesbi.ttf"]),
    (MONO, &["DejaVuSansMono.ttf", "LiberationMono-Regular.ttf", "NotoSansMono-Regular.ttf", "consola.ttf", "Menlo.ttc"]),
];

/// Wide-coverage fallbacks for math symbols and Greek letters.
const SYMBOL_FALLBACKS: &[&str] = &["DejaVuSans.ttf", "seguisym.ttf", "NotoSansMath-Regular.ttf", "NotoSansSymbols2-Regular.ttf"];

/// Build font definitions. Returns the definitions and a short report.
pub fn build_fonts() -> (FontDefinitions, Vec<String>) {
    let index = FontIndex::scan();
    let mut defs = FontDefinitions::default();
    let mut report = Vec::new();
    let defaults_prop = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let defaults_mono = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let mut fallbacks = Vec::new();
    for f in SYMBOL_FALLBACKS {
        if let Some((name, data)) = index.load(&[f]) {
            let key = format!("fallback:{name}");
            defs.font_data.insert(key.clone(), Arc::new(FontData::from_owned(data)));
            fallbacks.push(key);
            break;
        }
    }

    for (role, candidates) in ROLES {
        let mut family = Vec::new();
        if let Some((name, data)) = index.load(candidates) {
            defs.font_data.insert(role.to_string(), Arc::new(FontData::from_owned(data)));
            family.push(role.to_string());
            report.push(format!("{role}: {name}"));
        } else {
            report.push(format!("{role}: built-in"));
        }
        family.extend(fallbacks.iter().cloned());
        if *role == MONO {
            family.extend(defaults_mono.iter().cloned());
        } else {
            family.extend(defaults_prop.iter().cloned());
        }
        defs.families.insert(FontFamily::Name((*role).into()), family);
    }

    // UI text uses the sans role; code uses the mono role.
    let mut prop = vec![SANS.to_string()];
    prop.extend(defs.families[&FontFamily::Name(SANS.into())].iter().skip(1).cloned());
    if defs.font_data.contains_key(SANS) {
        defs.families.insert(FontFamily::Proportional, prop);
    } else {
        let mut p = fallbacks.clone();
        p.extend(defaults_prop);
        defs.families.insert(FontFamily::Proportional, p);
    }
    let mono = defs.families[&FontFamily::Name(MONO.into())].clone();
    let mono: Vec<String> = mono.into_iter().filter(|k| defs.font_data.contains_key(k)).collect();
    defs.families.insert(FontFamily::Monospace, mono);
    // Make sure every named family only references loaded data.
    for fam in defs.families.values_mut() {
        fam.retain(|k| defs.font_data.contains_key(k));
    }
    (defs, report)
}

pub fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}
