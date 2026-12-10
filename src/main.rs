//! CalcpadEng desktop GUI entry point.
//!
//! Usage: calcpad-eng [worksheet.cpd] [--doctor] [--screenshot out.png]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use calcpad_gui::app::{App, StartOptions};
use calcpad_gui::data::{APP_ID, APP_TITLE, APP_VERSION};
use std::path::PathBuf;

fn usage() {
    println!("{APP_TITLE} {APP_VERSION} - native desktop GUI for the CalcpadCE engine\n");
    println!("Usage: calcpad-eng [OPTIONS] [FILE.cpd ...]   (each file opens in its own tab)\n");
    println!("Options:");
    println!("  --doctor               Diagnose the environment and exit");
    println!("  --screenshot <FILE>    Start, draw ~120 frames, save a PNG of the window and exit");
    println!("  --import-bom <FILE>    Open the BOM import (CSV/XLSX) for the first worksheet at start");
    println!("  --export <OUT>         Calculate FILE.cpd and write the report to OUT (.pdf, .html or .docx), then exit");
    println!("  -h, --help             Show this help");
    println!("  -V, --version          Show the version");
}

fn icon() -> egui::IconData {
    calcpad_gui::app::icon_data()
}

fn main() -> eframe::Result<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut import: Option<PathBuf> = None;
    let mut screenshot: Option<PathBuf> = None;
    let mut doctor = false;
    let mut export_to: Option<PathBuf> = None;
    let mut bom: Option<PathBuf> = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_string_lossy().as_ref() {
            "--doctor" => doctor = true,
            "--import" => import = args.next().map(PathBuf::from),
            "--import-bom" => match args.next() {
                Some(p) => bom = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--import-bom needs a CSV or XLSX file");
                    std::process::exit(2);
                }
            },
            "--export" => match args.next() {
                Some(p) => export_to = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--export needs an output file name");
                    std::process::exit(2);
                }
            },
            "--screenshot" => match args.next() {
                Some(p) => screenshot = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--screenshot needs a file name");
                    std::process::exit(2);
                }
            },
            "-h" | "--help" => {
                usage();
                return Ok(());
            }
            "-V" | "--version" => {
                println!("{APP_TITLE} {APP_VERSION}");
                return Ok(());
            }
            s if s.starts_with("--") => {
                eprintln!("Unknown option: {s}");
                usage();
                std::process::exit(2);
            }
            _ => files.push(PathBuf::from(a)),
        }
    }

    if doctor {
        let path = calcpad_gui::settings::settings_path();
        let s = calcpad_gui::settings::load(&path);
        std::process::exit(calcpad_gui::engine::doctor(s.external_engine(), &path));
    }

    if let Some(out) = export_to {
        std::process::exit(cli_export(&files, &out));
    }

    let shot = screenshot.is_some();
    // Checks may start the picture run without a display variable; use the
    // local X server then (only for --screenshot, never for normal starts).
    #[cfg(all(unix, not(target_os = "macos")))]
    if shot && std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() && std::path::Path::new("/tmp/.X11-unix/X0").exists() {
        std::env::set_var("DISPLAY", ":0");
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_app_id(APP_ID)
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([560.0, 420.0])
        .with_icon(icon())
        .with_drag_and_drop(true);
    if shot {
        // Never steal focus from the person while a check takes a picture.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, centered: !shot, ..Default::default() };
    #[cfg(target_os = "macos")]
    if shot {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_activate_ignoring_other_apps(false);
        }));
    }
    if shot {
        // Keep drawing while the window is unfocused or covered.
        options.run_and_return = true;
    }

    eframe::run_native(APP_TITLE, options, Box::new(move |cc| Ok(Box::new(App::new(cc, StartOptions { files, import, screenshot, bom })))))
}

/// `--export OUT FILE`: report of one worksheet, with the person's settings
/// (decimal places, decimal comma, page layout).
fn cli_export(files: &[PathBuf], out: &std::path::Path) -> i32 {
    use calcpad_gui::engine::Format;
    let [file] = files else {
        eprintln!("--export needs exactly one worksheet");
        return 2;
    };
    let format = match out.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
        Some("pdf") => Format::Pdf,
        Some("html") | Some("htm") => Format::Html,
        Some("docx") => Format::Docx,
        _ => {
            eprintln!("--export: the output must end in .pdf, .html or .docx");
            return 2;
        }
    };
    let text = match calcpad_gui::app::read_worksheet(file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Cannot read {}: {e}", file.display());
            return 1;
        }
    };
    let (text, globals, problem) = calcpad_gui::globals::split_document(&text);
    if let Some(p) = problem {
        eprintln!("Warning: {p}");
    }
    let s = calcpad_gui::settings::load(&calcpad_gui::settings::settings_path());
    let engine = match calcpad_gui::engine::discover(s.external_engine()) {
        Ok(e) => e,
        Err(h) => {
            eprintln!("{h}");
            return 1;
        }
    };
    let stem = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let title = text
        .lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix('"').map(|t| t.trim_end_matches('"').trim().to_string()))
        .filter(|t| !t.is_empty())
        .unwrap_or(stem);
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let opts = s.report_options(&title, &name);
    let base = file.canonicalize().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    match calcpad_gui::export::export(&engine, &text, s.decimal_places, s.decimal_comma, format, out, base.as_deref(), &opts, &calcpad_gui::calc::Inputs::new(s.calc_options(), &globals)) {
        Ok(note) => {
            println!("Exported -> {}{note}", out.display());
            0
        }
        Err(e) => {
            eprintln!("Export failed: {e}");
            1
        }
    }
}
