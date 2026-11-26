# CalcpadCE GUI – native Rust edition (5.0)

A native desktop shell for the **CalcpadCE** calculation engine, rebuilding the
previous GTK 4 / GtkSourceView / WebKitGTK Python GUI (4.0.0) in Rust.

## What the investigation found (previous GUI 4.0.0)

* **Architecture**: one `Gtk.ApplicationWindow` composed of 13 mix-in classes
  (≈ 3 000 lines): editor (GtkSourceView), report (WebKitGTK + injected
  JavaScript for root drawing, scroll restore and clickable lines),
  CLI service, domain helpers (normalisation, number formatting, DOCX).
* **Calculation core**: the official Calcpad CLI (`Cli.dll` via `dotnet`, or the
  self-contained `Cli` binary). The GUI writes the worksheet to a temp file,
  prepends `#round N`, runs `<cli> in.cpd out.html -s [-b]` (60 s timeout,
  `DOTNET_CLI_UI_LANGUAGE=en`) and shows the resulting HTML.
* **Features kept**: open/save/save-as, recent list (10), dirty marker in the
  title and save/discard/cancel on close, new window, auto-refresh (700 ms
  debounce), F5, decimal places (0–10) and decimal comma, dark mode, Format
  line, find/replace (case-insensitive, wrap-around), completion (functions,
  directives, units, names defined above the cursor; Tab accepts), virtual
  keyboard (Favorites / Basic / Functions / Greek, right-click = favourite,
  AC, backspace, Greek case), Ctrl+Alt symbol hot-keys, Ctrl+wheel zoom
  (70–220 %), clicking report line numbers jumps to the editor, editor cursor
  scrolls the report, HTML/PDF/Word export, quick Word export to
  `Documents/Calcpad Exports/worksheet_N.docx` (exclusive names) + open with
  ONLYOFFICE or the default app, DOCX post-processing (OMML kept, units green,
  decimal separator), `--doctor`, settings in `~/.config/calcpad-gui/settings.json`.
* **Weaknesses found** (all fixed here):
  1. Report depends on WebKitGTK + ~400 lines of injected JavaScript; slow start, Linux-only.
  2. Report line numbers were *paragraph indices*, not source lines (wrong after `#if`, `#hide`, loops…).
  3. Error messages showed engine line numbers shifted by one (the added `#round` line).
  4. Fixed decimals turned small results into `0.000` (e.g. τ = 0.0002209 s).
  5. With the decimal comma on, fixed decimals were silently skipped.
  6. `10⁻³` was sent to Calcpad as `10⁻^3` (invalid).
  7. Edits made while a calculation was running were dropped until the next keystroke.
  8. `Ctrl+G` (symbol search) pointed at a widget that was never built.
  9. Non-UTF-8 files raised an uncaught exception; saves were not atomic.
  10. Unknown settings keys were discarded; a broken settings file was overwritten silently.
  11. Relative images in a worksheet could not be shown (report base was the temp folder).

## Framework choice: eframe / egui 0.33

* Pure Rust, maintained, runs on Linux (X11 + Wayland), Windows and macOS from one code base.
* Starts in well under a second, GPU-drawn, automatic high-DPI scaling, built-in light/dark themes.
* Immediate-mode UI keeps the window logic small and testable; no C GUI toolkit to install.
* The report is drawn **natively**: a small HTML parser for Calcpad's output plus a
  math layout engine (fractions, roots with index, sized brackets, matrices/vectors,
  sub/superscripts, units, tables, PNG/SVG plots). No browser engine needed.
* Native file dialogs through `rfd` (XDG portal on Linux, system dialogs on Windows/macOS).

## Architecture

```
main.rs            CLI arguments (--doctor, --screenshot, file), window setup
app/               window: mod (state, update loop), actions (files, exports,
                   editing, shortcuts), panels (toolbar, editor/report split,
                   keyboard, status), windows (dialogs, settings, help, screenshot)
editor.rs          code editor: highlighting, line numbers, completion, find helpers
highlight.rs       syntax colouring (same colours as before)
preview/           dom.rs (HTML parser), layout.rs (native math layout),
                   linemap.rs (report block → worksheet line), mod.rs (view widget)
calc.rs            background worker; newest request wins, pending edits are never lost
engine.rs          CLI discovery (setting → $CALCPAD_CLI → PATH → install dirs → local build)
export.rs          HTML/PDF/DOCX export, quick Word export, open with default app
domain/            pure logic: expressions, numbers, docx  (unit-tested)
settings.rs        settings.json compatible with 4.0.0 (+ new keys, unknown keys kept)
fonts.rs           system fonts (Roboto/Noto/Liberation/DejaVu/Cambria/Segoe), fallbacks
```

## Behaviour differences (intentional)

| Area | 4.0.0 | 5.0 |
|---|---|---|
| Report engine | WebKitGTK | native drawing; *Export ▾ → Open report in browser* for the engine's own HTML |
| Report line numbers | paragraph index | matched to worksheet lines (names, comments, errors) |
| Small values with fixed decimals | `0.000` | value kept (setting "Keep small values readable", default on) |
| Decimal comma + decimals | decimals ignored | both applied |
| `10⁻³` | `10⁻^3` | `10^-3` |
| Ctrl+G | did nothing | symbol picker |
| Search | focus jumped to editor | stays in the find field, match highlighted, F3/Shift+F3 |
| New | `gtk-launch` / Python module | starts this program again |
| Tabs | one worksheet per window | browser-style tabs (Ctrl+T, Ctrl+W, Ctrl+Tab): drag a tab out of the window → it becomes its own native window (any monitor); drag a tab onto another window → it joins that window's tabs; drag inside → reorder/split; right-click → Move to new window / Move to window; Ctrl+N opens a new window; all windows share one process, so a worksheet is moved, never copied |
| Extra | – | recalculation on light/dark switch, logo in toolbar and window icon, 12 editor colour themes (Syntax ▾), macOS-style controls, AltGr/IME characters (e.g. µ) work, drag & drop a file, Ctrl+, settings (engine path), F1 shortcut list, diagnostics window, report context menu (copy result / copy report), atomic saves |

Not carried over: the GtkSourceView language file install (not needed any more).

## Build, run, test

```sh
cargo build --release
./target/release/calcpad-gui [worksheet.cpd]
./target/release/calcpad-gui --doctor
cargo test            # 28 tests; two run the real engine when it is installed
```

The engine is found automatically; otherwise set `CALCPAD_CLI` or choose the file
in *☰ → Settings*. PDF export additionally needs `wkhtmltopdf` (a requirement of
the Calcpad engine). `CALCPAD_GUI_CONFIG=/path/settings.json` uses a separate
settings file.
