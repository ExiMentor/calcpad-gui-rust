//! Finished calculation reports: a stand-alone HTML file (styles, plots and
//! images embedded, works offline) with print layout (page size, margins,
//! header, footer, page numbers), and PDF made from it.
//!
//! PDF is printed by a Chromium-based browser in headless mode (Chromium,
//! Google Chrome, Microsoft Edge, Brave), which renders the engine's HTML
//! exactly like the browser view, including formulas, SVG/PNG plots, tables
//! and `break-before: page` page breaks. LibreOffice is the fallback.

use base64::Engine as _;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Page and header/footer settings of exported and printed reports.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportOptions {
    /// Document title (window/tab title of the HTML, PDF title).
    pub title: String,
    /// Left header text ("" = none). `{title}`, `{date}` and `{file}` are replaced.
    pub header: String,
    /// Left footer text ("" = none), same placeholders.
    pub footer: String,
    /// "A4", "A3", "A5", "Letter" or "Legal".
    pub page_size: String,
    pub landscape: bool,
    /// Page margin in millimetres (all sides).
    pub margin_mm: f32,
    /// "Page n of m" at the bottom right.
    pub page_numbers: bool,
    /// File name shown for `{file}`.
    pub file_name: String,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            title: "Calculation report".into(),
            header: "{title}".into(),
            footer: "{date}".into(),
            page_size: "A4".into(),
            landscape: false,
            margin_mm: 18.0,
            page_numbers: true,
            file_name: String::new(),
        }
    }
}

pub const PAGE_SIZES: &[&str] = &["A4", "A3", "A5", "Letter", "Legal"];

fn today() -> String {
    // Local date without extra dependencies: days since the epoch -> civil date (UTC).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

impl ReportOptions {
    fn expand(&self, s: &str) -> String {
        s.replace("{title}", &self.title).replace("{date}", &today()).replace("{file}", &self.file_name)
    }
}

/// Text as a CSS string literal.
fn css_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            '<' => out.push_str("\\3C "),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Print layout added to the report's `<head>`.
pub fn print_css(o: &ReportOptions) -> String {
    let size = format!("{}{}", o.page_size, if o.landscape { " landscape" } else { "" });
    let m = o.margin_mm.clamp(5.0, 50.0);
    let mut boxes = String::new();
    let small = "font-family: 'Segoe UI', 'Arial Nova', Helvetica, Arial, sans-serif; font-size: 8pt; color: #555;";
    let header = o.expand(&o.header);
    if !header.trim().is_empty() {
        boxes.push_str(&format!("  @top-left {{ content: {}; {small} vertical-align: bottom; padding-bottom: 3mm; }}\n", css_string(header.trim())));
    }
    let footer = o.expand(&o.footer);
    if !footer.trim().is_empty() {
        boxes.push_str(&format!("  @bottom-left {{ content: {}; {small} vertical-align: top; padding-top: 3mm; }}\n", css_string(footer.trim())));
    }
    if o.page_numbers {
        boxes.push_str(&format!(
            "  @bottom-right {{ content: \"Page \" counter(page) \" of \" counter(pages); {small} vertical-align: top; padding-top: 3mm; }}\n"
        ));
    }
    format!(
        r#"<style id="calcpad-gui-print">
@page {{
  size: {size};
  margin: {m}mm;
{boxes}}}
@media print {{
  html, body {{ background: white !important; }}
  body {{ margin: 0 !important; max-width: none !important; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
  img, svg, table, .eq, pre, figure {{ break-inside: avoid; }}
  h1, h2, h3, h4, h5, h6 {{ break-after: avoid; }}
  img, svg {{ max-width: 100% !important; height: auto; }}
  a {{ color: inherit; text-decoration: none; }}
  .fold {{ height: auto !important; overflow: visible !important; }}
  .fold > :first-child::after {{ content: "" !important; }}
}}
</style>
"#
    )
}

static IMG_SRC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(<img\b[^>]*?\bsrc\s*=\s*)(["'])([^"']*)(["'])"#).unwrap());
static STYLESHEET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<link\b[^>]*\brel\s*=\s*["']?stylesheet["']?[^>]*>"#).unwrap());
static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#).unwrap());
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<title>.*?</title>").unwrap());

fn mime_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// Resolve a link of the report to a local file (relative to `base_dir`).
fn local_file(link: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let l = link.trim();
    if l.is_empty() || l.starts_with("data:") || l.starts_with('#') {
        return None;
    }
    let lower = l.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") {
        return None;
    }
    let path = if let Some(rest) = l.strip_prefix("file://") {
        PathBuf::from(percent_decode(rest))
    } else {
        let p = PathBuf::from(percent_decode(l));
        if p.is_absolute() {
            p
        } else {
            base_dir?.join(p)
        }
    };
    path.is_file().then_some(path)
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

/// Make the engine's report a single portable file: local images become
/// `data:` URLs, linked local style sheets are copied in, the title is set
/// and the print layout is added. Returns the new HTML and the links that
/// could not be embedded (missing files).
pub fn standalone(html: &str, base_dir: Option<&Path>, opts: &ReportOptions) -> (String, Vec<String>) {
    let mut missing = Vec::new();
    let html = IMG_SRC.replace_all(html, |c: &regex::Captures| {
        let link = &c[3];
        match local_file(link, base_dir).and_then(|p| Some((mime_for(&p)?, std::fs::read(&p).ok()?))) {
            Some((mime, bytes)) => {
                format!("{}{}data:{mime};base64,{}{}", &c[1], &c[2], base64::engine::general_purpose::STANDARD.encode(bytes), &c[4])
            }
            None => {
                if !link.starts_with("data:") && !link.to_ascii_lowercase().starts_with("http") {
                    missing.push(link.to_string());
                }
                c[0].to_string()
            }
        }
    });
    let html = STYLESHEET.replace_all(&html, |c: &regex::Captures| {
        let tag = &c[0];
        HREF.captures(tag)
            .and_then(|h| local_file(&h[1], base_dir))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|css| format!("<style>\n{css}\n</style>"))
            .unwrap_or_else(|| tag.to_string())
    });
    let title = format!("<title>{}</title>", html_escape(&opts.title));
    let mut html = if TITLE.is_match(&html) { TITLE.replace(&html, title.as_str()).into_owned() } else { html.into_owned() };
    let extra = format!("<meta name=\"generator\" content=\"CalcpadEng {}\">\n{}{FOLD_SCRIPT}\n", crate::data::APP_VERSION, print_css(opts));
    match html.find("</head>") {
        Some(i) => html.insert_str(i, &extra),
        None => html = format!("<!DOCTYPE html><html><head><meta charset=\"UTF-8\">{title}{extra}</head><body>{html}</body></html>"),
    }
    (html, missing)
}

/// Clicking the title of a collapsible section (`<div class="fold">`) opens
/// and closes it, as in Calcpad; printing shows every section open.
const FOLD_SCRIPT: &str = "<script>document.addEventListener('click',function(e){var t=e.target;while(t&&t.parentElement){var p=t.parentElement;if((p.classList.contains('fold')||p.classList.contains('unfold'))&&p.firstElementChild===t){p.classList.toggle('fold');p.classList.toggle('unfold');return;}t=p;}});</script>";

/// Add a script that opens the browser's print dialog when the page loaded.
pub fn with_print_dialog(html: &str) -> String {
    let script = "<script>window.addEventListener('load',function(){setTimeout(function(){window.print();},300);});</script>";
    match html.rfind("</body>") {
        Some(i) => format!("{}{script}{}", &html[..i], &html[i..]),
        None => format!("{html}{script}"),
    }
}

// ------------------------------------------------------------------ PDF

/// A program that can turn HTML into PDF.
#[derive(Debug, Clone, PartialEq)]
pub enum PdfPrinter {
    /// Chromium-based browser (headless printing).
    Chromium(PathBuf),
    /// LibreOffice (`soffice --convert-to pdf`).
    LibreOffice(PathBuf),
}

impl PdfPrinter {
    pub fn describe(&self) -> String {
        match self {
            PdfPrinter::Chromium(p) | PdfPrinter::LibreOffice(p) => p.display().to_string(),
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) { vec![format!("{name}.exe"), name.to_string()] } else { vec![name.to_string()] };
    std::env::split_paths(&path).find_map(|d| names.iter().map(|n| d.join(n)).find(|p| p.is_file()))
}

/// Find a PDF printer: `CALCPAD_PDF_BROWSER`, then Chromium-based browsers,
/// then LibreOffice.
pub fn find_pdf_printer() -> Option<PdfPrinter> {
    // CALCPAD_PDF_PRINTER=libreoffice skips the browsers (for testing or preference).
    let force_lo = std::env::var("CALCPAD_PDF_PRINTER").is_ok_and(|v| v.eq_ignore_ascii_case("libreoffice"));
    if force_lo {
        return ["soffice", "libreoffice"].iter().find_map(|n| which(n)).map(PdfPrinter::LibreOffice);
    }
    if let Some(p) = std::env::var_os("CALCPAD_PDF_BROWSER").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(PdfPrinter::Chromium(p));
    }
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "microsoft-edge",
        "microsoft-edge-stable",
        "brave-browser",
        "vivaldi",
        "msedge",
        "chrome",
    ] {
        if let Some(p) = which(name) {
            return Some(PdfPrinter::Chromium(p));
        }
    }
    let mut fixed: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles(x86)", "ProgramFiles", "LocalAppData"] {
            if let Some(base) = std::env::var_os(var).map(PathBuf::from) {
                fixed.push(base.join("Microsoft/Edge/Application/msedge.exe"));
                fixed.push(base.join("Google/Chrome/Application/chrome.exe"));
            }
        }
    } else if cfg!(target_os = "macos") {
        fixed.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
        fixed.push("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge".into());
        fixed.push("/Applications/Chromium.app/Contents/MacOS/Chromium".into());
    }
    if let Some(p) = fixed.into_iter().find(|p| p.is_file()) {
        return Some(PdfPrinter::Chromium(p));
    }
    for name in ["soffice", "libreoffice"] {
        if let Some(p) = which(name) {
            return Some(PdfPrinter::LibreOffice(p));
        }
    }
    if cfg!(windows) {
        if let Some(base) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            let p = base.join("LibreOffice/program/soffice.exe");
            if p.is_file() {
                return Some(PdfPrinter::LibreOffice(p));
            }
        }
    }
    None
}

pub const NO_PDF_PRINTER: &str = "PDF export needs a Chromium-based browser (Chromium, Google Chrome, \
Microsoft Edge or Brave) or LibreOffice to print the report.\nInstall one of them \
(Linux Mint: sudo apt install chromium) and try again, or export HTML and print it from your browser.";

/// Folder for print jobs. Under the user's cache folder (not /tmp) so that
/// sandboxed browsers (snap/flatpak) can read it.
fn work_dir() -> std::io::Result<tempfile::TempDir> {
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("calcpad-gui").join("print");
    std::fs::create_dir_all(&base)?;
    tempfile::Builder::new().prefix("job-").tempdir_in(base)
}

fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn run_with_timeout(mut cmd: Command, limit: Duration) -> Result<String, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Cannot start the PDF printer: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The PDF printer did not finish in time.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Print stand-alone report HTML to `target` as PDF.
pub fn html_to_pdf(html: &str, target: &Path, printer: &PdfPrinter) -> Result<(), String> {
    let job = work_dir().map_err(|e| format!("Cannot create a print folder: {e}"))?;
    let page = job.path().join("report.html");
    std::fs::write(&page, html).map_err(|e| e.to_string())?;
    let produced = match printer {
        PdfPrinter::Chromium(exe) => {
            let out = job.path().join("report.pdf");
            let profile = job.path().join("profile");
            let mut cmd = Command::new(exe);
            cmd.arg("--headless=new")
                .arg("--disable-gpu")
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg("--disable-extensions")
                .arg("--disable-background-networking")
                .arg("--disable-sync")
                .arg("--run-all-compositor-stages-before-draw")
                .arg("--virtual-time-budget=10000")
                .arg("--no-pdf-header-footer")
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg(format!("--print-to-pdf={}", out.display()))
                .arg(file_url(&page));
            let log = run_with_timeout(cmd, Duration::from_secs(120))?;
            if !out.is_file() {
                return Err(format!("The browser did not create the PDF.\n{}", log.lines().rev().take(6).collect::<Vec<_>>().join("\n")));
            }
            out
        }
        PdfPrinter::LibreOffice(exe) => {
            let profile = job.path().join("lo-profile");
            let mut cmd = Command::new(exe);
            cmd.arg(format!("-env:UserInstallation={}", file_url(&profile)))
                .arg("--headless")
                .arg("--convert-to")
                .arg("pdf:writer_web_pdf_Export")
                .arg("--outdir")
                .arg(job.path())
                .arg(&page);
            let log = run_with_timeout(cmd, Duration::from_secs(180))?;
            let out = job.path().join("report.pdf");
            if !out.is_file() {
                return Err(format!("LibreOffice did not create the PDF.\n{log}"));
            }
            out
        }
    };
    let bytes = std::fs::read(&produced).map_err(|e| e.to_string())?;
    if !bytes.starts_with(b"%PDF") {
        return Err("The printer produced no valid PDF.".into());
    }
    crate::export::move_file(&produced, target).map_err(|e| format!("Cannot write {}: {e}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_embedded_and_title_set() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pic.png"), [0x89, b'P', b'N', b'G']).unwrap();
        std::fs::write(dir.path().join("s.css"), "body{color:red}").unwrap();
        let html = r#"<html><head><title>Created with CalcpadCE</title><link rel="stylesheet" href="s.css"></head><body><img src="pic.png" alt="x"><img src="data:image/png;base64,AAAA"><img src="missing.png"><img src="https://example.com/a.png"></body></html>"#;
        let opts = ReportOptions { title: "Beam <1>".into(), ..Default::default() };
        let (out, missing) = standalone(html, Some(dir.path()), &opts);
        assert!(out.contains("src=\"data:image/png;base64,iVBORw==\""), "{out}");
        assert!(out.contains("data:image/png;base64,AAAA"));
        assert!(out.contains("body{color:red}"));
        assert!(!out.contains("<link"));
        assert!(out.contains("<title>Beam &lt;1&gt;</title>"));
        assert!(out.contains("@page"));
        assert_eq!(missing, vec!["missing.png".to_string()]);
    }

    #[test]
    fn print_css_has_page_setup() {
        let o = ReportOptions {
            title: "T".into(),
            header: "Project \"X\" - {title}".into(),
            footer: "".into(),
            page_size: "Letter".into(),
            landscape: true,
            margin_mm: 12.0,
            page_numbers: true,
            file_name: "a.cpd".into(),
        };
        let css = print_css(&o);
        assert!(css.contains("size: Letter landscape;"));
        assert!(css.contains("margin: 12mm;"));
        assert!(css.contains(r#"content: "Project \"X\" - T""#), "{css}");
        assert!(!css.contains("@bottom-left"));
        assert!(css.contains("counter(pages)"));
    }

    #[test]
    fn file_urls_and_percent_decoding() {
        assert_eq!(file_url(Path::new("/tmp/a b/r.html")), "file:///tmp/a%20b/r.html");
        assert_eq!(percent_decode("a%20b.png"), "a b.png");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn today_is_a_date() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
    }
}
