//! CalcpadCE desktop GUI entry point.
//!
//! Usage: calcpad-gui [worksheet.cpd] [--doctor] [--screenshot out.png]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use calcpad_gui::app::{App, StartOptions};
use calcpad_gui::data::{APP_ID, APP_TITLE, APP_VERSION};
use std::path::PathBuf;

fn usage() {
    println!("{APP_TITLE} {APP_VERSION} - native desktop GUI for the CalcpadCE engine\n");
    println!("Usage: calcpad-gui [OPTIONS] [FILE.cpd ...]   (each file opens in its own tab)\n");
    println!("Options:");
    println!("  --doctor               Diagnose the environment and exit");
    println!("  --screenshot <FILE>    Start, draw ~120 frames, save a PNG of the window and exit");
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
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_string_lossy().as_ref() {
            "--doctor" => doctor = true,
            "--import" => import = args.next().map(PathBuf::from),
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

    let shot = screenshot.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_app_id(APP_ID)
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([760.0, 480.0])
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

    eframe::run_native(APP_TITLE, options, Box::new(move |cc| Ok(Box::new(App::new(cc, StartOptions { files, import, screenshot })))))
}
