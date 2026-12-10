<p align="center">
  <img src="assets/calcpadeng-logo.png" width="128" alt="CalcpadEng icon">
</p>

<h1 align="center">CalcpadEng</h1>

<p align="center">
  An open-source engineering calculation environment with symbolic algebra,
  formula management and electronic BOM integration.
</p>

<p align="center">
  <a href="https://github.com/ExiMentor/calcpad-gui-rust/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/ExiMentor/calcpad-gui-rust?label=release"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows-lightgrey">
  <img alt="Rust" src="https://img.shields.io/badge/made%20with-Rust-orange">
</p>

CalcpadEng is a native desktop application (Rust, egui) for writing engineering
calculations as readable worksheets. You type formulas with units; CalcpadEng
calculates them with the bundled **CalcpadCE** engine and shows a formatted
report next to the editor, ready to export as HTML, PDF or Word.

![Main window: worksheet and live report](docs/screenshots/main.png)

## Features

**Calculations**
- Worksheets in the Calcpad language (`.cpd`): variables, functions, units,
  conditions, loops, vectors, matrices, plots and tables (CalcpadCE engine).
- Units and dimensional checks: `R = 4.7 kΩ`, `U = 24 V`, results like `I|mA`.
- Live report beside the editor with syntax highlighting, line numbers,
  click-to-source, collapsible sections, input forms and a symbol keyboard.
- Several worksheets in tabs, split views and separate windows.
- Export to HTML, PDF and Word; printing.

**Symbolic algebra** (needs Python 3 with SymPy)
- `#solve U = R*I for R`, `#simplify`, `#expand`, `#factor` – results are
  formatted like the report, with the conditions under which they hold
  (`for I ≠ 0`) and every solution (`U = ±√(2E/C)`).
- Algebra blocks for step-by-step derivations with labelled equations,
  `#solve eq1 for I` and `#substitute eq3 into eq2`.
- Symbolic results never change numerical variables; insert them as normal
  lines with a right click.

**Electrical engineering formula library**
- 168 checked formulas in 13 groups: fundamentals, resistor networks,
  capacitors, inductors, AC circuits, filters, semiconductors, thermal,
  magnetics, transformers, three-phase systems, electrical measurements and
  general physics used in intrinsic-safety work.
- Search, readable notation, variables with units, assumptions and limits.
- Solve any formula for any variable, map its variables to your global
  variables (with unit check) and insert it into the worksheet or an algebra
  block.
- Your own formulas: add, edit, duplicate, delete, own categories, JSON
  import/export. Every formula is validated, including a unit check.

**Global variables and electronic BOM import**
- Variables shared by a worksheet, kept in the `.cpd` file in a way Calcpad
  itself ignores.
- Import a bill of materials (CSV or Excel): designators, values with SI
  prefixes (`4k7`, `100n`), tolerances, diodes and Zener diodes. Preview and
  correct every row before importing.
- Tolerances give `_min` / `_max` variables for worst-case calculations.

## Screenshots

| Symbolic algebra | Formula library |
|---|---|
| ![Symbolic algebra](docs/screenshots/symbolic-algebra.png) | ![Formula library](docs/screenshots/formula-library.png) |

| BOM import | Global variables from a BOM |
|---|---|
| ![BOM import](docs/screenshots/bom-import.png) | ![Variables panel](docs/screenshots/variables.png) |

## Installation

Downloads: **[latest release](https://github.com/ExiMentor/calcpad-gui-rust/releases/latest)**.
The CalcpadCE engine is included in every package; no .NET runtime is needed.

### Debian, Ubuntu, Linux Mint (x86-64)

```sh
sudo apt install ./calcpad-eng_<version>_amd64.deb
```

This installs SymPy for symbolic algebra, adds CalcpadEng to the menu and
replaces an earlier `calcpad-gui` package. Settings are kept.

### Linux AppImage (portable, x86-64)

```sh
chmod +x CalcpadEng-<version>-linux-x86_64.AppImage
./CalcpadEng-<version>-linux-x86_64.AppImage
```

No installation and no administrator rights. For symbolic algebra install
SymPy once: `sudo apt install python3-sympy`.

### Windows 10/11 (x64)

- **Portable:** unzip `CalcpadEng-<version>-windows-x64-portable.zip` and start
  `calcpad-eng.exe`. Settings and your formulas are stored in the `data` folder
  next to it.
- **Installer:** run `CalcpadEng-<version>-windows-x64-setup.exe` (no
  administrator rights needed for a per-user installation).

For symbolic algebra install Python 3 and then `py -m pip install sympy`.
Everything else works without Python.

## Usage examples

**Engineering calculation with units**

```
"Voltage divider
U_in = 24 V
R_1 = 10 kΩ
R_2 = 4.7 kΩ
U_out = U_in*R_2/(R_1 + R_2)
I = U_in/(R_1 + R_2)|mA
```

**Solving an equation symbolically**

```
#solve E = 1/2*C*U^2 for U
```

shows `U = ±√(2·E/C)` (for C ≠ 0).

**Algebra block**

```
#algebra
eq1: U = R*I
eq2: P = U*I
eq3: #solve eq1 for I
eq4: #substitute eq3 into eq2
#end algebra
```

gives `eq4: P = U²/R` (for R ≠ 0).

**BOM variables**: open *Σ Variables* (F6) → *Import BOM…*, check the preview
and import. Parts become variables such as `R_1 = 10 kΩ`, `R_1_min`,
`R_1_max`, ready to use: `τ = R_1*C_1|μs`.

**Formula library**: press F7, search for "capacitor energy", choose
*Solve for: U*, optionally map `C` to your global `C_1`, then
*Insert into worksheet* or *Insert into algebra block*.

## Origins and acknowledgments

CalcpadEng is an independent, open-source engineering calculation application
built on the open-source Calcpad ecosystem:

- **[Calcpad](https://calcpad.eu/)** – the original Calcpad by Nedelcho
  Ganchovski, whose open-source calculation engine CalcpadCE continues.
- **[CalcpadCE](https://github.com/imartincei/CalcpadCE)** – the Calcpad
  Community Edition (MIT licence).

What CalcpadEng uses from these projects:

- The **calculation engine** is CalcpadCE, built from source and shipped with
  CalcpadEng ([fork](https://github.com/ExiMentor/CalcpadCE/tree/calcpad-gui)
  with small additions: `--version` and global input variables for the BOM
  integration). The Calcpad language and report format come from it.
- The **icon** is the CalcpadCE logo (from the CalcpadCE repository, MIT),
  rotated by 180°.

The desktop application itself (editor, report view, symbolic algebra
integration, formula library, global variables, BOM import, packaging) was
written for this project. CalcpadEng contains no code or assets of the
commercial Calcpad products.

We gratefully acknowledge the original Calcpad developer and the CalcpadCE
contributors for their work. CalcpadEng is **not affiliated with or endorsed
by** the Calcpad or CalcpadCE developers.

## License

- CalcpadEng: [MIT](LICENSE).
- CalcpadCE engine and the icon artwork: MIT, © Nedelcho Ganchovski and the
  CalcpadCE contributors (`licenses/LICENSE-CalcpadCE-engine.txt` in every
  package).
- Rust libraries, fonts and the .NET runtime: listed in
  `licenses/THIRD-PARTY-NOTICES-GUI.txt` and in the engine folder of every
  package.
- The formula library (`data/formulas/electrical.json`) was written for this
  project from standard textbook relationships and is MIT licensed with the
  rest of CalcpadEng. It contains no copied tables or standards text and is
  not a substitute for the applicable standards (e.g. IEC 60079-11).

## Contributing

- **Bugs:** [open an issue](https://github.com/ExiMentor/calcpad-gui-rust/issues)
  with the version (`calcpad-eng --version`), your system and, if possible, a
  small `.cpd` file that shows the problem.
- **Ideas:** open an issue describing what you want to calculate.
- **Code:** fork, create a branch, run `cargo test`, open a pull request.
  Build notes: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
- **Formulas:** export your own formulas from the library (*Export…*) and
  attach the JSON file to an issue, or add them to
  `data/formulas/electrical.json` in a pull request. Please state the source
  and keep each formula unit-consistent (the tests check this).

Version history: [docs/CHANGES.md](docs/CHANGES.md) ·
Feature list: [docs/FEATURES.md](docs/FEATURES.md)
