//! HTML / PDF / Word export and the "quick Word export" workflow.
//! HTML and PDF are made from the stand-alone report of [`crate::report`].

use crate::calc::{engine_source_with, Inputs};
use crate::domain::{docx, numbers};
use crate::engine::{self, Engine, Format};
use crate::report;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

/// Move a file, falling back to copy + delete across file systems.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// The finished report as one stand-alone HTML page (styles, plots and
/// images embedded; print layout from `opts`). Missing image files are named
/// in the second value.
#[allow(clippy::too_many_arguments)]
pub fn report_html(
    engine: &Engine,
    text: &str,
    places: i64,
    comma: bool,
    base_dir: Option<&Path>,
    opts: &report::ReportOptions,
    inputs: &Inputs,
) -> Result<(String, Vec<String>), String> {
    let source = engine_source_with(text, places, &inputs.options);
    let out = engine::run_with(engine, &source, Format::Html, false, base_dir, &inputs.globals).map_err(|e| e.to_string())?;
    let (mut html, _) = crate::calc::extract_global_values(&out.read_string().map_err(|e| e.to_string())?);
    if !inputs.problems.is_empty() {
        let at = html.find("<body").and_then(|i| html[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
        html.insert_str(at, &crate::calc::problems_html(&inputs.problems));
    }
    if html.trim().is_empty() {
        return Err("Calcpad did not produce a report.".into());
    }
    html = crate::calc::fix_error_lines(&html, inputs.options.prefix_lines());
    if comma {
        html = numbers::apply_decimal_comma_html(&html);
    }
    Ok(report::standalone(&html, base_dir, opts))
}

/// Export the worksheet to `target` in the given format. Returns a note for
/// the status bar (for example images that could not be embedded).
#[allow(clippy::too_many_arguments)]
pub fn export(
    engine: &Engine,
    text: &str,
    places: i64,
    comma: bool,
    format: Format,
    target: &Path,
    base_dir: Option<&Path>,
    opts: &report::ReportOptions,
    inputs: &Inputs,
) -> Result<String, String> {
    let note = |missing: &[String]| {
        if missing.is_empty() {
            String::new()
        } else {
            format!(" (image not found: {})", missing.join(", "))
        }
    };
    match format {
        Format::Html => {
            let (html, missing) = report_html(engine, text, places, comma, base_dir, opts, inputs)?;
            write_new(target, html.as_bytes())?;
            Ok(note(&missing))
        }
        Format::Pdf => {
            let printer = report::find_pdf_printer().ok_or_else(|| report::NO_PDF_PRINTER.to_string())?;
            let (html, missing) = report_html(engine, text, places, comma, base_dir, opts, inputs)?;
            report::html_to_pdf(&html, target, &printer)?;
            Ok(note(&missing))
        }
        Format::Docx => {
            let source = engine_source_with(text, places, &inputs.options);
            let out = engine::run_with(engine, &source, format, false, base_dir, &inputs.globals).map_err(|e| e.to_string())?;
            if std::fs::metadata(&out.path).map(|m| m.len() == 0).unwrap_or(true) {
                return Err("Calcpad did not produce a DOCX file.".into());
            }
            docx::postprocess_docx(&out.path, comma).map_err(|e| format!("Word post-processing failed: {e}"))?;
            move_file(&out.path, target).map_err(|e| format!("Move failed: {e}"))?;
            Ok(String::new())
        }
    }
}

/// Write a file via a temporary file next to it (no half-written exports).
pub fn write_new(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = target.with_extension("partial");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
    std::fs::rename(&tmp, target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Cannot write {}: {e}", target.display())
    })
}

/// Folder for quick Word exports: `<Documents>/Calcpad Exports`.
pub fn quick_export_dir() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Documents"))
        .join("Calcpad Exports")
}

/// Reserve the next free `worksheet_N.docx` exclusively (never overwrites).
pub fn reserve_quick_docx(folder: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let mut highest = 0u64;
    for e in std::fs::read_dir(folder)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(n) = name.strip_prefix("worksheet_").and_then(|r| r.strip_suffix(".docx")) {
            if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                highest = highest.max(n.parse().unwrap_or(0));
            }
        }
    }
    let mut index = highest + 1;
    loop {
        let target = folder.join(format!("worksheet_{index}.docx"));
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(_) => return Ok(target),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => index += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Quick Word export: reserve, export, post-process. Removes the reservation on failure.
pub fn quick_docx(engine: &Engine, text: &str, places: i64, comma: bool, base_dir: Option<&Path>, inputs: &Inputs) -> Result<PathBuf, String> {
    let target = reserve_quick_docx(&quick_export_dir()).map_err(|e| format!("Cannot prepare Word export: {e}"))?;
    match export(engine, text, places, comma, Format::Docx, &target, base_dir, &report::ReportOptions::default(), inputs) {
        Ok(_) => Ok(target),
        Err(e) => {
            let _ = std::fs::remove_file(&target);
            Err(e)
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Open a document: ONLYOFFICE when installed (as before), else the desktop default.
pub fn open_document(path: &Path) -> io::Result<()> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")) {
        for name in ["onlyoffice-desktopeditors", "desktopeditors"] {
            if let Some(exe) = which(name) {
                std::process::Command::new(exe).arg(path).spawn()?;
                return Ok(());
            }
        }
    }
    open_with_default(path)
}

pub fn open_with_default(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .creation_flags(0x0800_0000)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_names_are_exclusive_and_increasing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("worksheet_7.docx"), b"x").unwrap();
        std::fs::write(dir.path().join("worksheet_x.docx"), b"x").unwrap();
        let a = reserve_quick_docx(dir.path()).unwrap();
        let b = reserve_quick_docx(dir.path()).unwrap();
        assert_eq!(a.file_name().unwrap(), "worksheet_8.docx");
        assert_eq!(b.file_name().unwrap(), "worksheet_9.docx");
        assert_eq!(std::fs::read(dir.path().join("worksheet_7.docx")).unwrap(), b"x");
    }
}
