# Development notes

Technical background of CalcpadEng (formerly "CalcpadCE GUI"): how it was built, its architecture, the bundled engine and the release builds.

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
engine.rs          engine discovery ($CALCPAD_CLI → external engine if enabled → bundled engine → system)
export.rs          HTML/PDF/DOCX export, quick Word export, open with default app
report.rs          stand-alone report HTML, print layout, PDF printing (headless browser / LibreOffice)
form.rs            input forms (`?` fields)
outline.rs         headings and definitions for the outline panel
recovery.rs        crash-recovery copies
fileformat.rs      .cpd / .txt / .cpdz
zoom.rs            Ctrl+wheel zoom steps
globals.rs         global variables: model, limits, dependency order, saving in the .cpd
bom/               BOM import: table.rs (CSV/XLSX), values.rs (values, tolerances),
                   mod.rs (columns, parts, variables, re-import plan)
app/variables.rs   Variables panel and edit dialog
app/bom_wizard.rs  BOM import window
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

## Calculation engine

The CalcpadCE engine is developed in the fork **ExiMentor/CalcpadCE** and included
here as a Git submodule in `engine/CalcpadCE`, pinned to an exact commit (branch
`calcpad-gui`: upstream plus small CLI fixes). Releases bundle it as a
self-contained .NET application, so users need **no .NET runtime, no engine
download and no configuration**:

```
calcpadeng/                    (inside the AppImage: usr/lib/calcpadeng/)
├── calcpad-gui                GUI
├── engine/                    self-contained CalcpadCE CLI (single file, linux-x64)
│   ├── Cli, libSkiaSharp.so   engine and its plot/graphics library
│   ├── Settings.xml, doc/     report templates, help, third-party notices
│   ├── dotnet-runtime/        .NET runtime licence and notices
│   └── VERSION                engine version + exact commit
└── licenses/                  GUI licence (MIT), Rust notices, engine licence, index
```

Engine lookup order: `CALCPAD_CLI` (developers) → external engine (only when
*Settings → Advanced: external engine* is switched on) → **bundled engine** →
system installations. Debug builds also find `build/engine/<rid>/` from
`scripts/build-engine.sh`. `--doctor` shows the engine in use, its version and
checks a simple, a unit and a plot calculation.

The bundled engine is built without ICU (globalization-invariant), so it does not
depend on the system's ICU library. Report output is identical to a standard
build (verified on all example worksheets). Full HTML/Word exports always use a
decimal point; the GUI's *0,0* setting switches them to a decimal comma.

## Build, run, test

```sh
git submodule update --init          # engine sources
scripts/build-engine.sh              # self-contained engine -> build/engine/linux-x64
cargo build --release
./target/release/calcpad-gui [worksheet.cpd]
./target/release/calcpad-gui --doctor
cargo test                           # GUI tests (engine tests use build/engine in debug builds)
scripts/test-engine.sh               # engine unit tests + golden comparison on all examples
```

`scripts/ensure-dotnet-sdk.sh` downloads the exact .NET SDK pinned in the engine's
`global.json` into `~/.cache/calcpad-gui/` when it is not installed (checked
against Microsoft's published SHA-512). `CALCPAD_GUI_CONFIG=/path/settings.json`
uses a separate settings file.

## Debian package (.deb)

```sh
scripts/build-deb.sh                 # -> dist/calcpad-eng_<version>_amd64.deb (+ .sha256)
sudo apt install ./dist/calcpad-gui_<version>_amd64.deb
```

Same release binary and bundled engine as the AppImage. Package `calcpad-eng`
(Replaces/Breaks/Provides `calcpad-gui`, so it installs as an upgrade over the
earlier `calcpad-gui` packages), command `/usr/bin/calcpad-eng` (plus a
`calcpad-gui` link), launcher `org.community.calcpadeng.linuxgui.desktop`, icons
`calcpad-eng` (16-512 px and SVG). User settings in `~/.config/calcpad-gui/`
are never touched by the package. Layout: engine in `/usr/lib/calcpadeng/engine/`,
symbolic service in `/usr/lib/calcpadeng/symbolic/`, licences in
`/usr/lib/calcpadeng/licenses/`. Release notes: `packaging/deb/changelog`.

## Linux release (AppImage)

```sh
scripts/build-appimage.sh            # -> dist/CalcpadEng-<version>-linux-x86_64.AppImage (+ .sha256)
scripts/test-appimage.sh             # smoke tests of the AppImage itself
```

The build is reproducible from a commit: engine from the pinned submodule with the
pinned SDK; GUI built with `--locked` in a container pinned by digest (Ubuntu 22.04,
glibc 2.35, Rust from `rust-toolchain.toml`); appimagetool and the AppImage
runtime pinned by version and SHA-256; timestamps from the commit date
(`SOURCE_DATE_EPOCH`). Requirements: Docker, curl, python3, git, bubblewrap (tests).

The AppImage runs on x86_64 Linux with glibc 2.35 or newer (Ubuntu 22.04+,
Debian 12+, Linux Mint 21+, Fedora 36+). It does not contain Georgia Pro fonts,
example collections or wkhtmltopdf; PDF export is not available in this release
(engine 8.0 removed it; *Export ▾ → Open report in browser* can print to PDF).

The smoke tests run the AppImage in a bubblewrap sandbox without any .NET
installation, external engine, `CALCPAD_CLI` or user settings, and check start-up,
engine detection, simple/unit/plot calculations, `--doctor` version reporting,
that a stored external engine path does not override the bundled engine, the
normal FUSE start, and the presence of licences and absence of forbidden files.

## Windows release (portable ZIP and installer)

```sh
scripts/build-windows.sh   # -> dist/CalcpadEng-<version>-windows-x64-portable.zip
```

Cross-built on Linux: the CalcpadCE engine is published self-contained for
`win-x64` (a normal folder, not a single-file bundle), CalcpadEng is compiled for
`x86_64-pc-windows-gnu` with MinGW-w64 in a pinned container
(`packaging/windows/Dockerfile`, static C runtime; icon and version information
from `build.rs`). The ZIP holds `calcpad-eng.exe`, `engine\`, `symbolic\`,
`licenses\` and a `data\` folder (portable mode: settings and own formulas are
stored there; delete it to use `%APPDATA%\calcpad-gui`).

The installer `CalcpadEng-<version>-windows-x64-setup.exe` is made from the same
folder with Inno Setup 6 (`packaging/windows/calcpadeng.iss`; per-user or all
users, optional `.cpd` association, no `data\` folder):

```sh
iscc /DAppVersion=<version> /DSourceDir=..\..\build\windows\CalcpadEng /O..\..\dist packaging\windows\calcpadeng.iss
```

For 5.6.0 both were built this way (Inno Setup running under Wine) and checked
under Wine: the program starts, and the installed and portable copies
calculate a worksheet with the bundled engine.

`packaging/windows/github-release-workflow.yml` builds the same files natively
on a Windows runner (MSVC). Copy it to `.github/workflows/` to use it.
