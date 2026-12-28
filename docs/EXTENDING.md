# Extending OSAB

This guide is for contributors who want to add something to OSAB: a mesher, an element, a lateral load
code, a text format for the converter. Many readers will be structural engineers rather than Rust experts,
so each section says in plain words what the feature touches and names the files to open.

## What "extending" means here

OSAB is modular source code, not a plugin platform. There is no way to load new code into a running copy.
An extension means editing the source and building again; the licence allows a fork.

Outside tools that do not want to build OSAB can use four stable boundaries:

- **The model JSON** (`.osab` files): every field in `docs/MODEL_FORMAT.md`, the JSON Schema in
  `docs/model.schema.json`.
- **The results folder** written by a run: `docs/RESULTS_FORMAT.md`.
- **The JSON commands**: `osab api <command>` on the command line (`cli/src/api.rs`). The desktop app and
  the web build use the same commands (`engine/src/commands.rs`).
- **The mesher interface**: a Rust trait, the one extension point meant for code outside the crates
  (section 1).

The crates, from the bottom up:

| Folder | Crate | What it holds |
|---|---|---|
| `solver/` | `osab-solver` | The model record, its checks, elements, loads, cases, results. Knows nothing of the others |
| `mesh/` | `osab-mesh` | The mesher: drawn objects to an analysis model, and the map back |
| `design/` | `osab-design` | Design rules (today the concrete rules of the cracked-floor analysis) |
| `engine/` | `osab-engine` | Runs mesher and solver, writes the results folder, the JSON commands |
| `convert/` | `osab-convert` | Import and export of text models |
| `cli/` | `osab-cli` | The command line (the program `osab`) |
| `web/` | | The browser build (WebAssembly) |
| `gui/` | | The app (TypeScript in `gui/src/`, the desktop side in `gui/src-tauri/`) |

## Rules every change follows

- **A row in `docs/SOURCES.md` for every new rule**: what the rule is, where it comes from (a code clause,
  a textbook, a manual, a measurement) and which test checks it. Code comments state the rule itself and
  leave its origin to that row.
- **Tests.** A formula gets a test with a hand calculation beside its code. A new kind of result gets a
  benchmark in `tests/benchmarks/` (a model, the hand values, a short README); `engine/tests/benchmarks.rs`
  runs them all, as does `osab bench`.
- **A move changes no result.** When code only moves or is reshaped, every result must stay identical bit
  for bit: compare the results files of `osab solve` and the output of `osab mesh`
  on the benchmarks before and after.
- **Layers.** Each module of the solver may only import the modules on its row in `solver/tests/layers.rs`.
  A new module gets a row; a new import between layers needs a reason written there.
- **Words.** App text, the solver's notes and error messages describe a feature in its own words and never
  name another analysis program (`gui/src/i18n/i18n.test.ts` checks the language files). Every key exists
  in both language files, `gui/src/i18n/en/` and `gui/src/i18n/id/`.
- **Speed.** No call through an interface inside a loop that runs once per matrix entry; lend data, do not
  copy it (an element's stiffness is borrowed, not cloned, where it can be).
- **Run the checks locally** before asking for a merge: `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test`, `osab bench`, the wasm32 build, and in `gui/`
  the type check, `npm test` and the end-to-end tests.

## 1. A new mesher

The mesher turns the drawn model (frames between grid points, floors and walls as areas) into an analysis
model: the joints and elements the solver works on. It also returns a map back, so results can be told per
drawn object. OSAB's own mesher is `osab_mesh::StandardMesher` (`mesh/src/lib.rs`). A second mesher can
run through the same engine, results per object and the results folder included.

The interface is one trait, defined in `solver/src/results/types.rs` and re-exported as
`osab_engine::Mesher`:

```rust
pub trait Mesher {
    fn mesh(&self, model: &Model) -> Result<Meshed, Error>;
}
```

`Meshed` (same file) is what a mesher hands back:

| Field | What it holds |
|---|---|
| `model` | The analysis model, itself a `Model`: the solver runs this |
| `info` | `MeshInfo`: the joints the mesher made, and each shell element and frame piece with its parent object |
| `pieces` | Frame objects split into pieces: the object id and its pieces from end i |
| `offsets` | End length offsets of split frame objects (the object's results cover the clear length) |
| `parent` | The parent area of every shell element |
| `notes` | Notes shown with the run |
| `left_out` | Joints left out of the analysis (nothing attached); their loads went to the floor around them |

The engine calls the mesher through these functions (`engine/src/lib.rs`, `engine/src/session.rs`):

- `run_each_with(mesher, model, max_joints, options, out)`: a whole run; each case's results go to `out` as
  soon as they are known.
- `replay_with(mesher, model, replay, out)`: results again from stored displacements.
- `Session::with_mesher(mesher, model, state, requests)`: results worked out later, kind by kind.

`run_each`, `replay` and `Session::with` are the same calls with `StandardMesher`. The command line, the
desktop app and the web build use those; a fork that wants its own mesher there changes these calls.

**Two rules a mesher must keep:**

1. **The same model gives the same mesh, every call.** Results worked out later mesh the model again and
   read the stored displacements of the analysis joints. A mesher that numbers joints differently the
   second time gives wrong results without any error.
2. **Later results use the mesher of the run.** Pass the same mesher to `replay_with` and
   `Session::with_mesher` as to `run_each_with`.

### Worked example: a mesher with nothing to do

The test `engine/tests/mesher.rs` has the smallest possible mesher: it hands back a model that already is an
analysis model (every frame one element, no areas to split), with an empty map. It counts its calls, to
show that the engine calls it once per run and once per later session.

The mesher:

<!-- example: engine/tests/mesher.rs -->
```rust
use std::cell::Cell;

use osab_engine::{run_each_with, Mesher, Session};
use osab_solver::later::Kind;
use osab_solver::results::{MeshInfo, Meshed};
use osab_solver::{Error, Model, RunOptions};

#[derive(Default)]
struct AnalysisModel(Cell<usize>);

impl Mesher for AnalysisModel {
    fn mesh(&self, model: &Model) -> Result<Meshed, Error> {
        self.0.set(self.0.get() + 1);
        Ok(Meshed {
            model: model.clone(),
            info: MeshInfo::default(),
            pieces: Vec::new(),
            offsets: Default::default(),
            parent: Default::default(),
            notes: Vec::new(),
            left_out: Vec::new(),
            hinge_links: Default::default(),
        })
    }
}
```
<!-- end example -->

A run through it, case by case:

<!-- example: engine/tests/mesher.rs -->
```rust
    let mesher = AnalysisModel::default();
    let mut cases = Vec::new();
    let mut run = run_each_with(
        &mesher,
        &model,
        None,
        &RunOptions::from_setters(),
        &mut |case| {
            cases.push(case);
            Ok(())
        },
    )
    .unwrap();
    run.cases = cases;
    assert_eq!(mesher.0.get(), 1);
```
<!-- end example -->

The test then checks that this run gives exactly the results of `osab_solver::analyze`, which takes an
analysis model directly. Results worked out later go through the same mesher:

<!-- example: engine/tests/mesher.rs -->
```rust
    Session::with_mesher(&mesher, &model, run.run_state.as_ref(), &mut |session| {
        for case in &run.cases {
            let u: Vec<_> = case
                .displacements
                .iter()
                .flat_map(|d| d.values.as_array())
                .collect();
            let recovered = session.derive(&case.id, Kind::Frames, &u)?;
            assert_eq!(
                serde_json::to_string(&recovered.frames).unwrap(),
                serde_json::to_string(&case.frames).unwrap()
            );
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(mesher.0.get(), 2);
```
<!-- end example -->

A real mesher fills the map: `info` with the joints it made and each element's parent, `pieces` and
`offsets` for every frame object it split, `parent` for every shell element. Read `mesh/src/build.rs` for
how the standard mesher does it, and `docs/MODEL_FORMAT.md` for what an analysis model may contain.

A mesher in its own crate depends on `osab-solver` (for `Model`, `Meshed`, `MeshInfo`, `Error`) and
`osab-engine` (for the run). The quoted blocks above are checked against the test file by
`solver/tests/sources_paths.rs`, so this example stays current.

## 2. A new element

Elements live inside the solver. The trait they implement, `Element` in
`solver/src/structure/element.rs`, is private to the crate on purpose: the solver can change it without
breaking anyone outside. So this section is a checklist, not a compiled example. A new element that users
draw and see results for touches every layer, from the model file to the app's tables.

**Copy the linear link.** It is the smallest element with everything an element needs: its own record in
the model, its own checks, its own results list, a table, a dialog and a benchmark
(`tests/benchmarks/b77_partly_fixed_links/`). One part a plain element does not need: a link's fixed
directions are exact constraints (`solver/src/constraints/links.rs`); a spring-like element only adds
stiffness.

**When it is a kind of frame,** a new stiffness for a member between two joints (as the truss in
`solver/src/elements/truss.rs` is), it stays a frame: no new record and no new results list. Change the frame
element (`solver/src/elements/frame.rs`) and add the option to the frame or its section instead.

### The places, layer by layer

**Model record and file format**

- The record: `solver/src/model/links.rs` (a struct with its serde names), and its list in `Model`
  (`solver/src/model/mod.rs`).
- The file format: a row in `docs/MODEL_FORMAT.md` and the schema `docs/model.schema.json` (checked
  against every benchmark and example by `gui/src/contract/modelFormat.test.ts`). An old file must still
  open: follow *File format version* in `docs/MODEL_FORMAT.md` (an addition with a default stays within
  the current format; a rename or a change of meaning raises it).

**Checks**

- `solver/src/check/members.rs` (`check_links`), called in order from `solver/src/check/mod.rs`. An area
  may not share its id with a frame or link (`solver/src/check/areas.rs`); groups name only objects that
  exist (`solver/src/check/labels.rs`).
- The app's own checks before a run: `gui/src/model/check.ts`.

**Preparation and the structure**

- Values worked out once before assembly (local axes, properties looked up) go in `solver/src/prepare/`
  or where the element is connected to its joints: for the link, `solver/src/structure/links.rs`.
- The element's formulation: `solver/src/elements/link.rs` (local stiffness, deformations, forces), with
  hand-calculation tests in the same file.
- The list of built elements: a field of `Structure` in `solver/src/structure/mod.rs`, filled in
  `solver/src/structure/build.rs`.

**The `Element` trait** (`solver/src/structure/element.rs`)

- `impl Element for …`: `joints`, `stiffness` (borrowed where it can be), `joint_forces`, and `name` for
  messages.
- Assembly and the sums visit the elements through `Structure::each`, kind by kind. A new kind needs a
  variant in `ElementRef` and in `Group`, a branch in `Group::each`, `ElementRef::matrix` and
  `block_name`, a field in `Elements`, and its group in `Elements::groups` for both orders (`Assembly`
  and `Sums`). The order decides the order of the sums: keep the order of the existing kinds unchanged,
  so today's results stay identical bit for bit.
- Every other `match` on `ElementRef` or `Group` needs an arm too, for example `Forces::each` in
  `solver/src/recovery/mod.rs`.
- The test at the bottom of that file, which visits every kind in order.
- The memory estimate: bytes per element in `solver/src/run/memory.rs`, if the element is large.

**Results**

- Forces after a solve: `Forces` in `solver/src/recovery/mod.rs`. The linear links' forces are told in
  `solver/src/recovery/primary.rs`; `solver/src/recovery/links.rs` holds the rigid links' forces.
- The results types: a list in `CaseResults` (`solver/src/results/types.rs`; the links use
  `ElementResults`, the same rows as frames) and the kind it belongs to in `solver/src/results/later.rs`
  (link forces are part of `Primary`).
- The results folder: `engine/src/store/format.rs` and `engine/src/store/writer.rs`, documented in
  `docs/RESULTS_FORMAT.md` (follow its version rule: a change to the disk layout or to the data a stored
  kind promises needs a new folder version).
- The desktop side's reading of the folder: `gui/src-tauri/src/kinds.rs` and
  `gui/src-tauri/src/case_codec.rs`; the app's side of that contract: `gui/src/contract/resultCases.ts` with
  its fixtures in `gui/src/contract/fixtures/`, and the types in `gui/src/model/types/results.ts`.

**The mesher**

- The analysis model starts as a copy of the drawn model (`mesh/src/build/joints.rs`), so a new list
  comes through with its ids. What the mesher must add: the element's joints are joints the floor mesh
  passes through (for links, `mesh/src/build.rs`), and rigid links take part in the mesher's rigid bodies
  (`mesh/src/build/elements.rs`). If the mesher splits a new object, results per object need the map back
  (`engine/src/objects.rs`).

**The app**

- Types and reading: `gui/src/model/types/model.ts`, `gui/src/model/io/normalize.ts`.
- Drawing, editing, selecting: `gui/src/model/ops/objects.ts`, the named commands in
  `gui/src/commands/registry.ts` (every model edit is a name and plain-data arguments, run with `runCommand`),
  `gui/src/state/slices/selection.ts`, the dialog `gui/src/ui/dialogs/LinkDialogs.tsx`.
- The drawing: `gui/src/scene/buildModelScene.ts` (the model), `gui/src/scene/buildResultsScene.ts`
  (results), colours in `gui/src/scene/palette.ts`.
- The tables: `gui/src/ui/tables/tableData.ts` (input rows and the results table), tested in
  `gui/src/ui/tables/links.test.ts`.
- The words: keys in `gui/src/i18n/en/` and `gui/src/i18n/id/` (`model.ts`, `define.ts`, `tables.ts`,
  `viewport.ts` hold the link's).

**The converter**

- Each text format either writes the new object or reports it as not written, with its reason
  (`convert/src/core/report.rs`); nothing is dropped silently. Tests: `convert/tests/export.rs`,
  `convert/tests/links.rs`.

**Sources and benchmarks**

- A row in `docs/SOURCES.md` for each rule of the formulation, a benchmark folder in `tests/benchmarks/`
  with `model.json`, `hand.json` (the hand values and where they come from) and `README.md`, and its line in
  `docs/VERIFICATION.md`. A user-facing description in `docs/USER_GUIDE.md`.

## 3. A new lateral load code

A code's automatic loads (seismic or wind) are worked out in the solver from the pattern's settings. Follow
the KDS 41 12 00 wind loads through the layers: they were the last code added.

**Model record**

- The pattern's `auto` value: `AutoLoad` in `solver/src/model/patterns.rs` (and `wind_standard`, which maps
  it to the wind edition).
- The code's settings: `solver/src/model/lateral/wind.rs` (`WindStandard`, exposure, the `wind` record) or
  `solver/src/model/lateral/seismic.rs` (`SeismicCode`, and `SpectrumCode` for a design spectrum).
- A row in `docs/MODEL_FORMAT.md` for the `auto` value and its settings, and the schema
  `docs/model.schema.json`.

**Checks**

- Which pattern type a code needs: `solver/src/check/patterns.rs`.
- The settings: `solver/src/check/wind.rs` or `solver/src/check/seismic.rs` (and
  `solver/src/check/spectrum.rs` for a spectrum). The app runs the same checks when a code window applies.

**Preparation and loads**

- The pattern's code settings are gathered in `solver/src/prepare/patterns.rs`.
- Wind: `solver/src/loads/wind/`. `mod.rs` chooses by edition; one file per code family (`asce.rs`,
  `kds.rs`), with `profile.rs` (pressure with height), `areas.rs` (exposure from areas) and
  `kds_dynamic.rs` (flexible buildings) shared or code-specific.
- Seismic: `solver/src/loads/seismic/`. `mod.rs` holds the procedure, `asce.rs` and `kds.rs` the tables
  of each code, `elf.rs` the story forces to joints, `spectrum_static.rs` the coefficient from a spectrum.
- A design spectrum: `solver/src/cases/spectrum/rule.rs`.
- A new code is usually a new file with its formulas and tables, and a match arm wherever the code is
  chosen. Each run writes one note line per pattern with the key values (for seismic: T, k, Cs, W, V).

**The app**

- The types: `AutoLateral` and `AUTO_LATERAL` in `gui/src/model/types/model.ts`.
- The window's values, read and saved: `gui/src/model/lateralForms.ts`; edits and their checks:
  `gui/src/model/ops/cases.ts` (`CodeLoads`).
- The window: `gui/src/ui/dialogs/AutoLateralForms.tsx` (the code list and the form); spectra in
  `gui/src/ui/dialogs/SpectrumDialogs.tsx` and `gui/src/model/spectrum.ts`.
- The words: `gui/src/i18n/en/lateral.ts` and `gui/src/i18n/id/lateral.ts`.

**The converter**

- Each text format's load patterns map the code if the format has it; otherwise the pattern is reported
  as not converted or not written (`convert/src/core/report.rs`).

**Sources and tests**

- A row in `docs/SOURCES.md` for each clause and table used, naming the code's section.
- Tests with hand values in the code's own file (each table, each limit).
- The app's window: `gui/src/tests/lateralForms.test.ts` (every code pattern read and saved unchanged) and
  `gui/e2e/auto-lateral.spec.ts` (patterns typed in the windows).
- A section in `docs/USER_GUIDE.md`.

## 4. A new text format

The converter (`convert/`) reads and writes text models of other programs. Each format implements
`TextFormat`, a trait private to the crate in `convert/src/format.rs`:

| Method | What it does |
|---|---|
| `kind` | Its variant of the public `Format` enum |
| `names` | The names the command line accepts after `--to` |
| `extension` | The extension an export gets |
| `recognizes_line` | True for a line that decides the file is in this format |
| `import` | Text to a `Model` and a `Report` |
| `export` | A `Model` to text and a `Report` |

The places:

- **The list:** `FORMATS` in `convert/src/format.rs`. Its order is the detection order: each line of a
  file is tried against the formats in this order, and the first format that recognizes a line wins. A
  format whose deciding line is more specific goes earlier.
- **The public enum:** `Format` in `convert/src/lib.rs` (a variant), with `Format::named`, `detect`,
  `import` and `export`, which all go through `FORMATS`.
- **The format's own code:** a folder under `convert/src/` with its import, its export and its rules
  list (rules are Rust data, one list per format). Shared parts are in `convert/src/core/`: the readers
  for keyword and table files (`convert/src/core/text/`), the import driver over the rules
  (`convert/src/core/import_ctx.rs`), export preparation (`convert/src/core/export_prep.rs`), units
  (`convert/src/core/units.rs`) and the report (`convert/src/core/report.rs`).
- **The report:** every token read is accounted for. An unknown section, keyword or field is left out and
  listed as unknown with its line; a known but unsupported item is listed as not converted, with counts,
  objects and the cases it affects; export lists every field it does not write with its reason.
- **The command line:** `cli/src/convert.rs` (`osab import` detects the format, `osab export --to` takes
  its names) and the usage text in `cli/src/main.rs`.
- **The JSON commands:** `convert/src/api.rs`, used by the desktop side (`gui/src-tauri/src/lib.rs`) and
  the web build (`web/src/lib.rs`).
- **The app's File > Import and File > Export:** `gui/src/ipc/backend.ts` (the `TextFormat` type,
  `textFilter`, `importFilters` and the web build's list of accepted extensions),
  `gui/src/ui/dialogs/ConvertDialogs.tsx` (the export choice), `gui/src/actions.ts`.
- **The words:** the file filter's label in `gui/src/i18n/en/commands.ts` and
  `gui/src/i18n/id/commands.ts`. This is the one place app text may name the program that writes a
  format, only to say which file is meant, never as a comparison. Such labels go on the allow-list in
  `gui/src/i18n/i18n.test.ts`, and the project owner checks their wording once.

The tests:

- `convert/tests/format_detection.rs`: every fixture under `convert/tests/fixtures/` is detected as its
  own format; add the new format and its extensions to its list.
- `convert/tests/rules.rs`: every rule with status map or drop has a fixture in
  `convert/tests/fixtures/rules/`; it also writes `docs/CONVERTER_RULES.md` (run it with
  `OSAB_UPDATE_RULES_DOC=1` to refresh the file).
- Round trips: `convert/tests/roundtrip.rs` (text to model to text to model gives the same model) and
  `convert/tests/export.rs` (benchmark models exported and read back give their own results).

## 5. A new design code

Not possible yet. Member design needs a framework first (the members, their demands, one module tree per
code), planned as its own piece of work. Today `osab-design` holds
only the concrete rules that the cracked-floor analysis uses (`design/src/concrete/`).
