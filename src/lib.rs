//! CalcpadEng desktop GUI (native Rust) for the CalcpadCE engine.
//!
//! Module layout:
//! * `domain`   – pure text/number/DOCX transformations (no GUI)
//! * `engine`   – Calcpad command line engine discovery and process boundary
//! * `calc`     – background calculation worker
//! * `settings` – settings.json compatible with the previous GUI
//! * `preview`  – HTML parser + native layout of the calculation report
//! * `editor`, `highlight`, `fonts`, `app` – user interface
//! * `zoom`     – Ctrl+wheel zoom steps

pub mod app;
pub mod bom;
pub mod calc;
pub mod data;
pub mod domain;
pub mod editor;
pub mod engine;
pub mod export;
pub mod fileformat;
pub mod fonts;
pub mod globals;
pub mod form;
pub mod formulas;
pub mod highlight;
pub mod outline;
pub mod preview;
pub mod recovery;
pub mod report;
pub mod settings;
pub mod symbolic;
pub mod zoom;
