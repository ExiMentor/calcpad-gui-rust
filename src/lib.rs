//! CalcpadCE desktop GUI (native Rust).
//!
//! Module layout:
//! * `domain`   – pure text/number/DOCX transformations (no GUI)
//! * `engine`   – Calcpad command line engine discovery and process boundary
//! * `calc`     – background calculation worker
//! * `settings` – settings.json compatible with the previous GUI
//! * `preview`  – HTML parser + native layout of the calculation report
//! * `editor`, `highlight`, `fonts`, `app` – user interface

pub mod app;
pub mod calc;
pub mod data;
pub mod domain;
pub mod editor;
pub mod engine;
pub mod export;
pub mod fonts;
pub mod highlight;
pub mod preview;
pub mod settings;
