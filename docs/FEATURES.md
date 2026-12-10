# Feature matrix: CalcpadCE GUI 5.2 compared with Calcpad

Legend: **yes** = available in the GUI and tested; **engine** = provided by the
bundled CalcpadCE engine (the GUI passes the worksheet through unchanged and
shows/exports the result); **partial** = see note; **no** = not available.
Tests: U = automated unit test, I = automated integration test (real engine),
M = checked by hand in the running program (5.1.0, Linux).

## Editor and operation

| Calcpad feature | Status | Test | Notes |
|---|---|---|---|
| Syntax highlighting | yes | U, M | 10 colour themes (light/dark) |
| Automatic indentation | yes (new) | U, M | Enter keeps the indent; one level deeper after `#if`, `#else`, `#for`, `#while`, `#repeat`, `#def` |
| Auto-complete | yes | U, M | functions, keywords, `$` commands, units, names defined above |
| Bracket matching | yes (new) | U, M | pair next to the cursor is highlighted |
| Find and replace | yes | M | Ctrl+F / Ctrl+H, next/previous, replace all |
| Undo / redo | yes | M | Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y |
| Line numbers | yes (fixed) | U, M | one number per logical line, taken from the text, also with wrapping, CRLF, zoom |
| Optional line wrap | yes (new) | M | Alt+Z, ☰ menu, Settings |
| Several documents (tabs, windows) | yes | M | drag tabs, split, separate windows |
| Keyboard shortcuts | yes | M | F1 lists them |
| Table of contents | yes (new) | U, M | Outline panel (Ctrl+Shift+O), click jumps to the line |
| Variable list | yes (new) | U, M | Outline panel: variables with calculated values, functions |
| Insert helpers: functions, units, Greek, code | yes (extended) | M | keyboard tabs Basic, Functions, Greek, **Units**, **Code**; symbol window Ctrl+G; Ctrl+Alt hot keys |
| F5 calculate | yes | M | |
| Ctrl+Enter synchronise | yes (new) | M | calculates and scrolls the report to the cursor line |
| AutoRun | yes | M | "Auto" button |
| Source ↔ result position sync | yes | M | report follows the cursor; click report line numbers to jump back |
| Ctrl+mouse-wheel zoom | yes | U, M | 5 % per notch (5.0.1) |

## Files

| Calcpad feature | Status | Test | Notes |
|---|---|---|---|
| New, Open, Save, Save As | yes | M | |
| `.cpd`, `.txt` | yes | U | UTF-8, Latin-1 read |
| `.cpdz` (compressed worksheet) | yes (new) | U | read and write; opens as protected input form when it has input fields |
| Unsaved-changes detection | yes | M | title •, tab •, prompt on close |
| Crash recovery | yes (new) | U, M | copies every 15 s while unsaved; offered at the next start |
| Recent files | yes | M | |
| Modules (`#include`) and data files relative to the worksheet | yes (fixed) | I | the engine now runs in the worksheet's folder when needed |

## Calculation and language (engine)

Real and complex numbers, constants, variables, operators, multi-parameter
functions, SI/Imperial/USCS and custom units, vectors and matrices,
mathematical/statistical/special/financial functions, search/sort/lookup/
aggregate functions, `$Root`, `$Find`, `$Sup`, `$Inf`, `$Integral`, `$Area`,
`$Derivative`, `$Slope`, `$Sum`, `$Product`, `$Repeat`, `$While`, `#if/#else`,
`#for/#while/#repeat/#loop`, `#include`, `#def` macros, `#read/#write/#append`
(CSV, TXT, Excel xlsx), strings and tables: **engine**, unchanged behaviour;
checked with the engine test suite and integration tests (I).

## Output and reporting

| Calcpad feature | Status | Test | Notes |
|---|---|---|---|
| Professional HTML result view | yes | M | native renderer of the engine's HTML |
| Variable substitution, rounding, number format | engine + GUI | U | decimals, decimal comma, small values kept readable |
| Headings, comments, Markdown/HTML/CSS in comments | engine | M | |
| Tables, images | yes | I, M | images next to the worksheet are embedded in exports |
| Function plots, data charts, SVG drawings | engine | I, M | |
| Show/hide output (`#hide`, `#show`, `#pre`, `#post`, `#val`, `#equ`, `#noc`) | engine | M | `#pre`/`#post` also respected by the input form |
| Collapsible content (`<div class="fold">`) | yes (new) | M | click the title in the report; exported HTML toggles too; printing shows all |
| Print | yes (new) | U | Ctrl+P: browser print dialog with preview and printer choice |
| Clipboard | yes | M | copy a result, copy the whole report as text |
| HTML export | yes (improved) | U, I, M | one file, images embedded, works offline |
| PDF export | yes (new) | I, M | headless Chromium/Chrome/Edge/Brave; LibreOffice fallback; page size, margins, header, footer, page numbers |
| Word export | yes | I | DOCX from the engine |
| LaTeX export | no | – | the engine produces HTML layout, not formula structure; a converter would give unreliable LaTeX. Word (editable formulas) and PDF cover the use cases |
| Configurable page header/footer and report settings | yes (new) | U | Page setup: paper, landscape, margins, header, footer, page numbers |

## Input forms

| Calcpad feature | Status | Test | Notes |
|---|---|---|---|
| Input fields from `?` markers | yes (new) | U, M | `L = ? {6} m` |
| Protected input-form mode | yes (new) | M | F4 / "Form": source hidden, only values editable |
| Visibility of input/output | yes (new) | U | `#post` blocks are not shown in the form |
| Recalculation after changes | yes (new) | M | values written back as `? {value}`, report updates |

## Window

| Feature | Status | Test | Notes |
|---|---|---|---|
| Responsive toolbar | yes (new) | M | items move into ☰ by priority; checked at 1280, 1000, 800, 640, 560 px |
| Minimum size | 560 × 420 | M | the symbol keyboard steps aside in low windows |
| Light/dark theme, high-DPI | yes | M | |

## Global variables and BOM import (5.2, not part of Calcpad)

| Feature | Status | Test | Notes |
|---|---|---|---|
| Global variables available in the whole worksheet | yes | I, M | evaluated by the engine before line 1 |
| Variables panel: create, edit, delete, search, filter, sort, insert | yes | U, M | F6 |
| Conflict worksheet ↔ global | yes | I, M | error on the worksheet line, listed in the panel |
| Circular references | yes | U, I | reported, left out |
| BOM import CSV/XLSX, mapping, preview, warnings | yes | U, I, M | |
| R, C, L values and tolerance limits | yes | U, I, M | limits follow value and tolerance |
| Diodes | yes | U, I | metadata kept, only given parameters imported |
| Grouped designators, ranges | yes | U, I | |
| Re-import with change preview | yes | U, I, M | removed parts kept unless chosen, manual values protected |
| Saved in the worksheet file | yes | U, I, M | no BOM file needed to reopen |
| 1,200-part BOM | yes | I, M | import 0.1 s, calculation about 0.3-1.2 s |

## Symbolic algebra and formula library (5.4, not part of Calcpad)

| Feature | Status |
|---|---|
| `#solve … for x`, `#simplify`, `#expand`, `#factor` (SymPy service, restricted parser, 15 s limit) | done |
| Conditions, multiple solutions, no-solution / identity / no-closed-form messages | done |
| `#algebra` … `#end algebra` blocks with labels, `#solve eqK for x`, `#substitute eqA into eqB`, transforms on labels | done |
| Insert results (context menu), formula display in report, HTML and PDF | done |
| Formula library window (F7): 168 built-in formulas, 13 subcategories, search, notation, variables/units, assumptions/restrictions | done |
| Solve for any variable, choose among several solutions, insert into worksheet or algebra block | done |
| Map formula variables to global variables with unit check | done |
| Own formulas: add/edit/delete/duplicate, own categories, import/export JSON (schema_version 1), validation incl. CalcPad unit check | done |

