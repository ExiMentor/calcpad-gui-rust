//! HTML / PDF / Word export and the "quick Word export" workflow.

use crate::calc::engine_source;
use crate::domain::{docx, numbers};
use crate::engine::{self, Engine, Format};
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

/// Export the worksheet to `target` in the given format.
pub fn export(engine: &Engine, text: &str, places: i64, comma: bool, format: Format, target: &Path) -> Result<(), String> {
    let source = engine_source(text, places);
    let out = engine::run(engine, &source, format, false).map_err(|e| {
        let msg = e.to_string();
        if format == Format::Pdf && msg.contains("PDF export is not currently available") {
            "PDF export is not available with this version of the CalcpadCE engine.\n\
             Use Export ▾ → Open report in browser and print to PDF from there,\n\
             or export a Word document."
                .to_string()
        } else if msg.contains("wkhtmltopdf") {
            "PDF export needs the program wkhtmltopdf, which Calcpad uses to print PDFs.\n\
             Install it (Debian/Ubuntu/Mint: sudo apt install wkhtmltopdf) and try again,\n\
             or use Export ▾ → Open report in browser and print to PDF from there."
                .to_string()
        } else {
            msg
        }
    })?;
    if std::fs::metadata(&out.path).map(|m| m.len() == 0).unwrap_or(true) {
        return Err(format!("Calcpad did not produce a {} file.", format.ext().to_uppercase()));
    }
    match format {
        Format::Docx => {
            docx::postprocess_docx(&out.path, comma).map_err(|e| format!("Word post-processing failed: {e}"))?;
        }
        Format::Html if comma => {
            let html = out.read_string().map_err(|e| e.to_string())?;
            std::fs::write(&out.path, numbers::apply_decimal_comma_html(&html)).map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    move_file(&out.path, target).map_err(|e| format!("Move failed: {e}"))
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
pub fn quick_docx(engine: &Engine, text: &str, places: i64, comma: bool) -> Result<PathBuf, String> {
    let target = reserve_quick_docx(&quick_export_dir()).map_err(|e| format!("Cannot prepare Word export: {e}"))?;
    match export(engine, text, places, comma, Format::Docx, &target) {
        Ok(()) => Ok(target),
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
