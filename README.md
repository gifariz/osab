# OSAB

**OSAB** (Open Structural Analysis for Buildings) is a free, easy-to-use structural FEM app.

**Try it in your browser:** https://gifariz.com/osab/ (web demo; models up to 8,000 analysis
joints; nothing is uploaded).

**Download:** [the latest release](https://github.com/gifariz/osab/releases/latest): the Windows desktop app
(installer or portable) and the command-line tool for Windows and Linux.

## Features
- Interfaces: desktop app and web demo, each in English or Indonesian, and a command-line tool.
- Elements & entities: frames, slabs and walls, links (rigid, partly fixed, gaps, hooks, multilinear and plastic),
  springs (also compression only or tension only), stories and several grid systems, sections, supports, releases,
  end offsets, diaphragms, property modifiers, frame hinges, fiber walls, and loads.
- Tables: every input and result in tables, input tables editable in place, by pasting or through Excel.
- Loads: automatic seismic and wind loads (ASCE 7, KDS), and load combinations.
- Meshes: automatic, manual or stored mesh for floors and walls. Tolerant of untidy drawings: nearby joints are
  merged and small gaps tied.
- Analyses: linear static, modal (Eigen and Ritz), response spectrum, P-Delta, buckling, cracked floor deflections,
  nonlinear static and pushover, large displacements of frames, construction stages with creep, shrinkage and
  strength gain, and time history (by modes or by direct integration, linear and nonlinear).
- Checks: acceptance and strength checks of nonlinear results, also over a set of ground motion records.
- Import and export: ETABS text model (.e2k) and SAFE text model (.f2k); export of an OpenSeesPy script of the
  meshed model (command line, linear static and modal cases).

## Verification
OSAB's results are checked against hand calculations and OpenSees on its benchmark
models. The tables and what is not included yet:
[docs/VERIFICATION.md](docs/VERIFICATION.md). Where each modeling rule comes from:
[docs/SOURCES.md](docs/SOURCES.md).

## Use the app
- **Installer:** `OSAB_0.4.0_x64-setup.exe`, or the portable `OSAB-portable.exe` (needs WebView2,
  which Windows 10/11 normally have). Both are on the
  [release page](https://github.com/gifariz/osab/releases/latest); `npm run app:build` builds them locally
  (see below). The EXE is not code-signed yet, so Windows may warn the first time.
- How to model a portal frame, a slab and a wall: [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Limits
- The desktop app runs on Windows only; on macOS and Linux, use the web demo or the command-line tool.
- No steady-state analysis.
- No links that act by speed or friction (viscous dampers, isolators): left out on import.
- No design of members and walls by a code, beyond the bars of cracked floors and the acceptance and strength checks.
- The full list of what is not included: [docs/VERIFICATION.md](docs/VERIFICATION.md).

## For scripts and servers
OSAB runs without a window, so scripts and servers can use it: write a model as JSON, run the
command-line tool, read the results as JSON.

1. **Get the tool:** the single-file `osab` (Linux) or `osab.exe` (Windows) from the release page, or build it
   with `cargo build --release -p osab-cli` (the file is then in `target/release/`).
2. **Write a model:** an `.osab` file is JSON; every field is described in [docs/MODEL_FORMAT.md](docs/MODEL_FORMAT.md),
   and [examples/portal_frame.osab](examples/portal_frame.osab) is a small complete one. A model saved in the app
   works too.
3. **Run it:**
   ```
   osab solve model.osab -o results.json
   ```
   It meshes the model, runs every load case, combination, modal and spectrum case, prints one line per case
   (largest displacement and the equilibrium check) and writes the results. `--only displacements,reactions,frames`
   keeps only the parts you need (also `links`, `shells`, `stories`, `piers`; the others are not worked out); it uses
   every core (`--threads N` sets fewer). For large models, `-o model.results` writes a results folder instead: the
   displacements, reactions and other primary results at the run, the rest worked out when asked and kept there
   (`osab results model.results list`, `get --case DEAD --kind frames`, `make --kind shells`, `delete-derived`).
   A model that cannot run gives an error message naming the object and the reason, and a non-zero exit code.
4. **Read the results:** one JSON object, `{"title", "units", "notes", "cases": [...]}`. Each case has its `id`, the
   joint `displacements` and `reactions` (`ux uy uz rx ry rz`, `fx fy fz mx my mz`), each frame's `stations`
   along its length (`x`, `P V2 V3 T M2 M3` in its local axes, and the displacements there), shell corner forces,
   the `equilibrium` check and the `base_reaction`; the fields are in
   [docs/MODEL_FORMAT.md](docs/MODEL_FORMAT.md#results-file).

For a quick call without files, `osab api analyze` reads a model on standard input and answers
`{"ok": results}` or `{"error": ...}` on standard output, the same replies the app gets.

## Quick start (developers)
Needs Rust (stable) and, for the app, Node.js and the VS C++ build tools.
```
cargo test                                           # solver unit tests + all benchmarks
cargo run -p osab-cli -- solve examples/portal_frame.osab -o results.json
cargo run -p osab-cli -- bench                      # comparison table for every benchmark
```
Desktop app (in `gui/`):
```
npm install          # once
rustup target add wasm32-unknown-unknown   # once: the solver's browser build (dev:web, tests)
npm run app          # the desktop app in development mode (Tauri)
npm run dev:web      # the same UI in a browser at http://localhost:5173 (solver as WebAssembly)
npm test             # UI unit tests (Vitest)
npm run e2e          # Playwright: builds benchmark models by clicking and compares their results with the references
npm run app:build    # release: target/release/osab-gui.exe and the NSIS installer
```

## Layout
| Folder | What |
|---|---|
| `solver/` | Rust solver library (`osab-solver`): the analysis model, load cases, results |
| `mesh/` | Mesh step (`osab-mesh`): turns drawn floors and walls into analysis elements |
| `engine/` | Runs (`osab-engine`): mesh step, then solver; results folders and the JSON commands the app and the command line share |
| `design/` | Design rules (`osab-design`): the concrete rules cracked floor cases use |
| `convert/` | Text model import and export (`osab-convert`) |
| `web/` | The solver and mesh step as WebAssembly for the web demo |
| `cli/` | `osab` developer command line |
| `gui/` | Desktop app: React + three.js UI (`src/`), Tauri shell (`src-tauri/`), click test (`e2e/`) |
| `tests/benchmarks/` | Benchmark models with reference results (`hand.json`, `opensees.json`, `opensees_stations.json`) |
| `examples/` | Example models |
| `docs/` | Model format, results format, user guide, verification, sources, release notes |

## Docs
- [docs/USER_GUIDE.md](docs/USER_GUIDE.md): using the app
- [docs/VERIFICATION.md](docs/VERIFICATION.md): benchmarks and what is not included
- [docs/SOURCES.md](docs/SOURCES.md): where each modeling rule comes from
- [docs/MODEL_FORMAT.md](docs/MODEL_FORMAT.md): model JSON, axes and sign conventions
- [docs/EXTENDING.md](docs/EXTENDING.md): adding a mesher, an element, a lateral load code or a text format
- [ROADMAP.md](ROADMAP.md): phases and what comes when

## Licence
Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE). The libraries OSAB is built with and their
licences are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) (`python tools/third_party_licenses.py`).
The HTML documents (docs/user-guide, docs/reference, docs/design-codes, docs/verification, shown in the app's
Help menu) are licensed under CC BY-NC-ND 4.0 (https://creativecommons.org/licenses/by-nc-nd/4.0/), as each page
says.

## Disclaimer
OSAB is a tool for engineers: the engineer using it is responsible for the model, for checking its results
and for the design decisions made with them.
