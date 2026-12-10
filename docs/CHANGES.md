# Version history

## 5.6.0: first public release

- Final icon: the CalcpadCE logo rotated by 180°.
- Windows x64 builds: portable ZIP (portable mode with a `data` folder) and an
  installer; Linux .deb and AppImage.

##  5.5: CalcpadEng

The program is now called **CalcpadEng** (formerly "CalcpadCE GUI"). It still
uses the CalcpadCE calculation engine, unchanged.

- Window title, About, launcher ("CalcpadEng"), package `calcpad-eng`
  (replaces `calcpad-gui`), command `calcpad-eng`; `calcpad-gui` still starts it.
- Icon: the CalcpadCE logo, unchanged in colour, shape and proportions, with a
  small yellow core in the centre hole (`assets/calcpadeng-logo.svg`, made from
  the original SVG; PNGs 16–512 px and a scalable SVG in `assets/icons/`).
- Compatible: `.cpd` worksheets, settings (`~/.config/calcpad-gui/`), own
  formulas and global-variable lines are read and written exactly as before.

A native desktop shell for the **CalcpadCE** calculation engine, rebuilding the
previous GTK 4 / GtkSourceView / WebKitGTK Python GUI (4.0.0) in Rust.

##  5.4: symbolic algebra and the formula library

- **Symbolic algebra** (needs `python3-sympy`; the package depends on it):
  `#solve U = R*I for R`, `#simplify …`, `#expand …`, `#factor …` on their own
  lines show the result formatted like the report, with conditions
  (`for I ≠ 0`) and all solutions (`U = ±√(2E/C)`). Results never define or
  change numerical variables; right-click a result to insert it as a line.
- **Algebra blocks** for derivations with labelled steps:

  ```
  #algebra
  eq1: U = R * I
  eq2: P = U * I
  eq3: #solve eq1 for I
  eq4: #substitute eq3 into eq2
  eq5: #simplify eq4
  #end algebra
  ```

  Errors (unknown label, a step with several solutions used in
  `#substitute`, missing `#end algebra`) appear on their own line.
- **Formula library** (F7, "ƒ Formulas"): 168 checked electrical engineering
  formulas in 13 subcategories (fundamentals, resistor networks, capacitors,
  inductors, AC circuits, filters, semiconductors, thermal, magnetics,
  transformers, three-phase systems, electrical measurements, general
  intrinsic-safety physics). Search by name or keyword, see notation,
  variables, units, assumptions and restrictions, solve for any variable,
  map variables to global variables (unit check), insert into the worksheet
  or into an `#algebra` block (as `eqN: …`, with a `#solve` step).
- **Own formulas**: add, edit, delete, "duplicate as my formula", own
  categories, JSON import/export (`schema_version` 1). They are stored in
  `~/.config/calcpad-gui/formulas/custom.json` (kept on updates); built-in
  formulas are read-only. Every entry is validated (structure, unique id,
  names, supported functions, algebra syntax, units via CalcPad) and is never
  changed automatically.
- Limitations: symbolic trigonometry works in radians; formula notation in
  the library shows SymPy's term order (e.g. `E = C·U²/2`).

##  5.3

* **Editable BOM preview**: designators, kind, value, unit, tolerance and
  description can be corrected in the import table (the BOM value stays
  visible); the generated variables update at once and the corrections are
  what is imported (marked "changed by hand"). Missing values are shown in red.
  Tolerances use the same parser as the variable editor (10 %, ±5 %, +5 % / -2 %, ±2 Ω).
  Values followed by notes are read (`27p 50V` → 27 pF, `10u 6V3` → 10 µF).
* **Zener Diode** is a kind of its own (import preview and the part dialog in
  "BOM parts" → Edit) with nominal/min/max Zener voltage, forward voltage,
  maximum current and power rating as variables `D_1_Vz`, `D_1_Vz_min`,
  `D_1_Vz_max`, `D_1_Vf`, `D_1_I_max`, `D_1_P_max`. Nothing is taken from part
  numbers. The kind is kept on saving and on re-import.
* **Autocomplete** offers all global variables (manual, BOM, tolerance limits)
  next to worksheet names and functions, and updates on every change; typing
  `R_1` also offers `R_1_min` and `R_1_max`.

##  5.2: global variables and electronic BOM import

* **Variables panel** (F6 or "Σ Variables"): global input variables of the
  worksheet in a table (name, value, unit, type Input/Derived/Calculated,
  source Manual/BOM/Worksheet, description) with search, source filter,
  sorting, "+ New", edit (double-click), delete, "Insert" (name at the cursor)
  and "Go to" for worksheet variables. Resizable; wraps and scrolls in small windows.
* **Engine integration**: globals are evaluated by the CalcpadCE engine itself
  (its parser and units) before the first worksheet line, so they work in
  expressions, functions, conditions, loops and plots without being defined in
  the worksheet. The GUI passes `name = expression` lines in a file named by
  the `CALCPAD_GLOBALS` environment variable; the engine reports the values back.
* **Rules**: a worksheet line that assigns a global name is an error
  ("Conflict: R_1 is a global variable …"), so neither definition is silently
  replaced; the panel lists the conflict too. Globals may use other globals
  (`R_2 = R_1*2`); they are ordered by dependency, and circular references are
  reported and left out. Names follow Calcpad's identifier rules.
* **Tolerances**: `NAME_min` / `NAME_max` are generated from the nominal value
  and its tolerance (symmetric `1%`, asymmetric `+5%/-2%`, absolute `±2 Ω`),
  never stored separately, so they follow every change. No tolerance → no limits.
* **BOM import** (CSV in UTF-8/UTF-16/Windows-1252 with `,` `;` or tab, decimal
  commas; XLSX with sheet choice): automatic header and column recognition
  with manual override, preview of parts and generated variables, per-row kind
  override, warnings with row numbers, change preview and confirmation.
  Resistors, capacitors, inductors and diodes are imported (others ignored);
  values like `100R`, `4R7`, `4k7`, `1M`, `100n`, `4u7`, `10µF`, `4m7H` are read,
  ambiguous or malformed values are reported, never set to zero. `R1, R2`,
  `R1-R4` become separate parts `R_1`, `R_2`, … Diodes keep their data; only
  explicitly given parameters (Vf, Vz, VR, I_max, P_max) become variables.
* **Re-import**: parts are matched by designator within the BOM name; the preview
  shows added, changed, unchanged and removed parts. Removed parts are kept
  unless ticked, values changed by hand ask "keep mine / use the BOM", manual
  variables are never touched, and everything is applied in one step.
* **Saved with the worksheet**: one comment line at the end of the `.cpd`
  (`'<!--calcpad-gui-variables v1 …-->`, base64 JSON) with all variables, tolerances
  and BOM data (file, designator, original value and tolerance, import time,
  part number…). Calcpad treats it as an invisible comment; files without
  globals are written byte for byte as before. The BOM file is not needed again.
* `calcpad-gui --import-bom FILE` opens the import window at start.

##  5.1

* **PDF export** of the finished report (Export ▾ → Export PDF…, Ctrl+Shift+P):
  formulas, units, plots, tables, images, headings, comments and page breaks
  (`'<p style="break-before:page;"></p>`), with **Page setup** (paper size,
  landscape, margins, header, footer, "Page n of m"). Printed by a
  Chromium-based browser in headless mode (Chromium, Google Chrome, Microsoft
  Edge, Brave); LibreOffice is the fallback. Without either, the program says so.
* **HTML export** as one portable file: styles, plots and the worksheet's images
  embedded; works offline; collapsible sections toggle; print layout included.
* **Print** (Ctrl+P): the report opens in the browser's print dialog.
* **Line numbers** come from the text itself: one number per logical line, also
  with wrapped lines, Windows line endings and any zoom. **Line wrap** on/off (Alt+Z).
* **Responsive window**: toolbar items move into the ☰ menu by priority when the
  window narrows; minimum size 560 × 420; the symbol keyboard steps aside in low windows.
* **Outline panel** (Ctrl+Shift+O): table of contents and variables with their
  calculated values; click to jump.
* **Input forms** (F4 / "Form"): `?` fields (`L = ? {6} m`) as a protected form;
  values are written back as `? {value}` and the report recalculates. `#post`
  blocks stay out of the form. `.cpdz` worksheets with fields open as a form.
* **Collapsible report sections** (`'<div class="fold">` … `'</div>`).
* **Calculation switches** as in Calcpad: real/complex numbers, degrees/radians/grades,
  substitution on/off (Settings or ☰ → Calculation).
* **Editor**: automatic indentation after `#if`, `#for`, `#while`, `#repeat`, `#def`;
  bracket-pair highlighting; Ctrl+Enter calculates and shows the cursor line in the report.
* **Keyboard tabs** Units and Code (program flow, modules, data files, output
  control, numerical methods); more auto-complete entries.
* **Files**: compressed `.cpdz` read and written; crash recovery (unsaved
  worksheets are kept every 15 s and offered after a crash); `#include`,
  `#read`/`#write` and images now resolve relative to the worksheet.
* Command line: `calcpad-gui --export out.pdf|out.html|out.docx worksheet.cpd`.

The full comparison with Calcpad, with test status, is in `docs/FEATURES.md`.

