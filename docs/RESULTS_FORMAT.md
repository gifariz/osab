# OSAB results formats

`osab solve building.osab -o results.json` writes a single JSON document. With
`-o building.results` it writes a folder from which individual cases and kinds can be read or
worked out later. The desktop app saves that same folder beside the drawing and adds its window
summary. A client reading a folder starts with `index.json`. A client receiving values from the app
starts with the window summary and the requested kind. [Input file format](MODEL_FORMAT.md)

## Results folder, format 8

| File | Contents |
|---|---|
| `index.json` | Folder version, engine string, input fingerprint, joint count, ordered case entries and mode count. Written while the run goes on (marked `partial`) and last when it finishes. |
| `model.json` | The run's input serialized by the Rust model writer. Used to reconstruct the analysis for later requests. |
| `summary.json` | Run-level JSON results with the case value arrays cleared. Case heads retain identity, step, spectrum flag, equilibrium, base reaction, lateral loads and wind response when present. Modal rows retain their metadata with empty shape arrays. |
| `joints.json`, `u.bin` | Ordered array of analysis joint IDs and one displacement record per case entry. Each case supplies the same ordered joints. The writer creates an empty `u.bin` if it receives zero cases. |
| `modes.bin` | One record per mode in the order of `summary.modal.modes`, when shapes were saved. |
| `modes/<k>.bin` | The modal cases after the first (format 9): the k-th entry of the index's `other_modes` (from 1), one record per mode in the order of that case's modes in `summary.other_modal`. |
| `torques.json`, `torques.bin` | During a spectrum run with eccentricity, the saved spectrum case IDs and matching displacement records under their torques. |
| `pdelta.bin` | Frame axial forces and joint displacements under the P-Delta load, when that state is saved. |
| `plated.json` | Array of zero-based analysis joint indices whose floors received plate stiffness during the run. Written when nonempty. |
| `<kind>.bin`, `<kind>.idx` | The stored blocks for a result kind and their byte ranges. Created as blocks are written. |
| `endpoints/<fingerprint>.bin` | Private end-state snapshot written at the end of a non-staged nonlinear static case or nonlinear direct-integration history (`OWR5`, single slot 0 with CRC-32, program-file identity, model hash, case fingerprint, id, displacements/velocities/accelerations, committed law memory and branches, and element/component names; no factor matrices). Used by later `continue_from` cases when the build, id, and fingerprint match; otherwise OSAB falls back to the regular continuation path. A write failure logs a warning (`Warning: could not save end point for <id>: ...`) and leaves the completed solution available. |
| `acceptance.json` | Derived acceptance usage ratios (`osab results <folder> acceptance`). Created on demand only when the model defines `acceptance.checks` or component `limits`; deleted by `delete-derived`. |
| `window.json` | The desktop app's additional summary and shared geometry. Reopening saved results in the app uses this file. |
| `log.txt` | Messages about derived blocks that had to be recovered. Created when needed. |

### Index and compatibility

`version` is the integer `8`. `engine` is the literal prefix `osab ` followed by the package version.
A reader in OSAB checks both for exact equality and checks `model_hash` against `model.json`. On
reopening a drawing, the app also checks the drawing's fingerprint. An incompatible folder requires
another analysis. Format 5 added the block identity and checksum, format 6 protected displacement
records and the P-Delta state, format 7 added diaphragm centre motion to stories, and format 8 added
the per-story wind response to primary blocks and case heads. An incompatible change to the disk
layout or the data promised by a stored kind requires a new folder version. A package version
change also affects reuse through the separate `engine` check.

`model_hash` is 16 lowercase hexadecimal digits. To reproduce it, deserialize the input as the Rust
model, clear `gui`, `not_run`, `limit_states`, `acceptance`, and link/hinge `limits`, and serialize it using the Rust writer's pretty UTF-8 JSON, with
its field order, default omissions and number spellings and no trailing newline. Starting at
`0xcbf29ce484222325`, XOR each byte into the hash and multiply by `0x100000001b3` modulo 2⁶⁴
(FNV-1a). Whitespace in the original input is immaterial.

**Per-case fingerprints.** The folder's `model.json` also tells which of its cases still hold for an
edited model: a case's fingerprint covers the structure (the analysis input without the case lists, the load
patterns, the mass sources, the shell load sets, the spectrum functions and the title, with the default mass
source and the patterns and cases it and P-Delta name), its own definition, the patterns it applies and the
fingerprints of the cases it needs (`continue_from`, `stiffness_from`, a combination's items, a spectrum case's
modal case, functions and load cases, the first modal case for automatic loads that take the modes); a modal
case's also covers its mass source. A case whose fingerprint is the same in
the edited model keeps its results. The fingerprints are not stored in the folder.

**While the run goes on.** The writer begins the folder when the run hands on its first result (what was there until
then stays as long as the run may still be refused) and writes an index without cases at once. After a case it writes
the index again when at least one second has
passed since it last did, and once more if the run stops before its end. It writes `index.json.tmp` and
renames it over `index.json`, so a reader sees one whole index. Such an index carries `"partial": true`, the
cases handed on so far and `modes: 0`; `joints.json` is written with the first case. The cases it lists can be
read (their displacement records and stored blocks); bytes after the last listed case's record can be part of a
record cut short and are not read. OSAB refuses to open a partial folder for anything else (its summary, modes,
P-Delta state and kinds worked out later need the finished run). The finished index has no `partial`.

`joints` and `modes` are counts. `cases` is an array. Its zero-based position is the case number in
all binary files. Each entry has a string `id` and may carry `combination` (`linear-add`, `envelope`
or `srss`), `step` (a one-based integer, `"max"` or `"min"`), `spectrum: true` and `cracked: true`.
The writer omits absent optionals and false flags. For an ID with several entries, select the step as
well, for example `osab results building.results get --case ENV --step max --kind frames`.

### Adding to a folder

`osab solve model.osab -o name.results --add` adds to the folder of an earlier run of the same structure
(only edits of the cases, their patterns, functions and mass sources, or what changes no result): the cases
whose fingerprint changed, or that the folder has no results of, run again with what they need (a
combination's parts, the case a case continues or takes its stiffness from, a spectrum case's modal case; all
modal cases when one runs); the others keep their results bit for bit. A case now set not to run leaves the
folder with the combinations that use it. The folder then lists the kept cases first, in their earlier order,
then the cases run now; readers find a case by `id` and `step`, not by its place. The summary keeps the kept
cases' heads, the modes when no modal case ran, and the earlier notes that name none of the cases run now.
Any other edit, a cracked case in the model or no earlier folder: a full run.

The new folder is written beside the old one (`name.results-new-<process number>`) and takes its place only when it is
whole and the old one is still the folder the run began with. Otherwise what is there stays, and the run ends with an
error. A full run writes straight into the folder: the old results stay until its first result is written.
While a run writes, the empty file `name.results-in-use` lies beside the folder, and no other run writes into it. The system gives
it free when the program ends, however that ends: one left behind keeps no run back.

### Several modal cases (format 9)

A run with modal cases after the first keeps the first as before (`modes`, `modes.bin`, `summary.modal`) and
lists the others in the index's `other_modes`, in the order of `summary.other_modal`: `id` and `modes` (the
count of modes). Their shapes are in `modes/<k>.bin` (tag `OWM6`, records as `modes.bin`), k the place in
`other_modes` from 1; `summary.other_modal` keeps their heads with empty `shape` arrays. A folder with them has
`version` 9; spectrum cases on them are made later by the replay from these shapes.

### Cases with steps (format 9)

A case that saves several steps (a load step, a stage or an output time each) is shown to the rest of OSAB as
its maximum and minimum over its saved steps, value by value: two entries with its `id` and `step` `"max"`
and `"min"`, marked `"stored": true` (made by the run and kept: every kind is written, and none is ever worked
out again, as for a cracked case). So are the maximum and minimum of every combination that takes such a case. Both entries carry `steps`: `folder` (`cases/<n>`, n counting the
folder's cases with steps from 0), `count` (the saved steps) and `coordinate` (`level`, `time` or
`stage`: what the step numbers stand for). A folder with such a case has `version` 9; one without is written
as format 8, as before. OSAB reads both.

| File in `cases/<n>/` | Contents |
|---|---|
| `steps.bin` | The step table: records as below with tag `OWS9` and six floats per step: number, flags (bit 0: the step has a snapshot), level, time, stage (0 none, else 1-based in `steps.json`), substep. |
| `steps.json` | `{"stages": [names]}`, for a case with stages. |
| `hist.json`, `hist.bin` | The histories' columns (`monitor` and its `definition`), then one record per saved step (tag `OWH9`), one float per column. |
| `u.bin` | The snapshots' displacements (tag `OWU6`): record k is the k-th saved step whose flags have bit 0. |
| `<kind>.bin`, `<kind>.idx` | The snapshots' stored kinds, blocks as in the folder's own, numbered by snapshot. |

The records are written step by step, each flushed, so a run that stops keeps the steps it wrote.

The histories have one column per monitor of the model (`monitors`, in the model's order): `monitor` its id,
`definition` the monitor as the model gives it without the id. A column's value at a step is read from that
step's results: a joint's displacement in its global direction; a story's largest joint drift in X or Y by
size (as `story_drifts`); a base reaction component about the origin; a link's deformation (`link_deformations`,
links with a law) or force at its end i (its first station); a strain gauge's (u_j - u_i) · e / L, e and L the
unit vector and distance from its first joint to its second; a generalized displacement's sum of its terms'
displacements times their factors.

**Nonlinear static cases with steps** (displacement control or `save`, MODEL_FORMAT): every saved step is a
snapshot (pushover cases save tens of steps; tables and the 3D view pick any of them). Step numbers count from 0
(the start); `level` is the reference load's level at the step (under displacement control any value, the
unknown of the case). The run stores the kinds it makes for each snapshot; the others are worked out later from
the snapshot's displacements at its level. The Max and Min entries of a case that stopped before its end (its
target or its whole load) carry `"stopped"`: why; its saved steps are those it reached. For such a case `level`
below 1 does not by itself mean stopped.

**Construction stages** (MODEL_FORMAT, `load_cases[].nonlinear.stages`): with `save_stages: "each"` the case has
steps, with `coordinate` `"stage"` in its step table (`steps.bin`, tag `OWS9`) and the stages' names in
`steps.json` (`{"stages": [names]}`; a stage without a name is `"Stage n"`, and a missing or damaged file gives
numbered names). Every saved step is a snapshot: `number` counts from 0 over the case, `stage` is the stage's place
from 1, `substep` runs from 0 (the stage's start, saved when `stage_steps` is above 1) to `stage_steps` (full load).
`level` is the share of the stage's new loads. With `time_effects`, the saved time steps follow with
`substep` above `stage_steps` and `level` 1. The step table's `time` is elapsed days, including days
from earlier timed cases. Load steps share the stage's opening day. Without time effects `time` is 0.
With `save_stages: "last"` the case has
one entry, without `cases/<n>/`.
- Every kind of result is made at the run and kept (`"stored": true`), for the case, for the cases that start from it
  and for the combinations that take them: a part's forces depend on when it came in, so they cannot be made again
  from the displacements.
- A part that is not there in a step has its rows with zeros (frames, links, components, fiber walls, springs): every
  step has the same rows, and the maximum and minimum count the zeros.
- A stage that finds no balance saves nothing: the case ends at the stage before (nothing built when it is the first).
  `stopped` gives the stage, the load level and the reason, on every entry of the case; a combination that takes the
  case uses the values reached, without `stopped`.
- A case that starts from a stopped staged case is not run: zero values, and a `stopped` that begins with `not run: `.
  So it is for every combination that takes it (no partial sum). A modal or buckling case is in `failed` with the same
  reason, a history has no samples, a case with steps no saved step.
- `osab results <folder> list` gives the stages' names on a line under the case's `(max)` entry. Cases added to such a
  folder (`--add`) run the whole model again.

**Cases on a cracked case's stiffness** (MODEL_FORMAT, *Cases that start from another case*): load cases, spectrum
cases and the combinations that take them have every kind made at the run, whatever kinds were asked for, and are marked
`"on_cracked": true` in `index.json`. A kind that is missing is not made again (the folder's model has the uncracked
stiffness): run the analysis again.

**Large displacements** (MODEL_FORMAT, `"geometry": "large"`): every kind is made at the run for the end and for every
saved step, and kept (`"stored": true`, for the combinations that take the case too): the joints' turned axes are not
in the folder. Forces and moments of a frame are in its turned axes; `axes` holds the drawn ones, along which the
diagrams are drawn. A joint's rotations are the sums of the steps' turns (a note says so where joints turn about more
than one axis: the sum then depends a little on the number of steps). A station's displacement is its present place
less its drawn one. Story forces are cut where the story meets the drawn frame, with the forces turned to the global
axes.


### Laws with memory (format 12)

A case with a plastic link law (MODEL_FORMAT, format 5) has `components` in its primary kind: per link direction
with such a law `element` (the link), `direction` (`U1` .. `R3`), `deformation`, `force`, `plastic` (the
deformation less the force over the initial slope of its side), `tangent` and `branch` (the slope and the number of
the law's piece ahead, in the way it last moved), as the law's memory says at that state; in a case's maximum and
minimum over its saved steps each value is its largest (smallest), and `steps` gives the saved step each of
deformation, force, plastic and tangent comes from. Such a case's run makes **every** kind for its end and for each
snapshot and keeps them (`"stored": true` on the case and on combinations that take it): none is worked out again
from the displacements (the law's state cannot be), and a folder replay for other cases leaves them unchanged. A
folder with `components` has `version` 12; one without is written as before. OSAB reads 8, 9, 10 and 12. A run that
adds to a folder of such a model is a full run.

### Fiber walls in the primary kind (format 12)

A reinforced wall contributes one `components` row per strip or bar, also in linear snapshots.
`element` is the wall id. `direction` runs from `fiber.1` in increasing section position, concrete
first, then steel. Deformation is extension over the panel height. Force is stress times area.
Linear rows have zero plastic deformation and use branch zero unless the case uses a frozen tangent.
The envelope's four component steps follow the order used for links.

Each entry of `fiber_walls` has `element`, `axial` (sum of forces, tension positive), `moment`
(sum of forces times signed position along the horizontal wall axis about the panel centre),
`concrete_compression`, `concrete_tension`, `steel_compression` and `steel_tension`, plus optional
`governing` (1-based `fiber` index and horizontal `position` along the wall axis about wall centre for
each of those four strains) and `between_steps` (four booleans marking any extreme taken from a
committed substep between output samples).
Strains are signed and dimensionless. A missing sign contributes zero. Static and direct-history
Max and Min carry `steps` in that six-value order, starting at zero (with direct-history fiber strain
extremes tightened from each fiber law's kept strain extremes across all committed substeps). A tie keeps the earliest output step.
A numbered `osab results <folder> get --case P --step 3 --kind primary` reads the stored snapshot.
`osab results <folder> history --case P` includes one column per monitor at every saved step.

In a nonlinear direct history with fiber walls the energy note also reports `fiber hysteretic`.
It is the fiber share already included in `hysteretic`. For each fiber, integrate mean force
times extension change over accepted substeps and subtract the change in recoverable
energy (force squared divided by twice the initial slope on that side, zero at zero force).
This signed contribution can be negative during a partial unloading interval. A continued
case starts with its recoverable energy and zero additional hysteretic work.

### History cases (format 10)

(Format 11 is reserved for folders with cases merged from another folder, when built)

A history case (`history_cases`, MODEL_FORMAT) keeps every output sample's row in its step table (`coordinate`
`time`, the row's `time` its time, its `level` 0), its monitors' histories, and `modal.bin` with `modal.json`: per
sample, q, its rate and its acceleration of each mode it used (tag `OWQA`, 3 x modes floats per record; the modes'
numbers in the modal case in `modal.json`). Snapshots (at the peaks of the monitors named, at the times given) keep
their displacements and the run's kinds in `u.bin` and the case folder's blocks, as a2's. Its maximum and minimum are
two entries with `steps` but **not** `stored`: they are made from the modes' results at unit amplitude times the
modal coordinates, value by value over the samples, for the run's kinds, and any other kind is made again by the
replay. A folder with a history case has `version` 10; one without is written as 8 or 9, as before. OSAB reads 8, 9
and 10. A step without a snapshot: its displacements are the shapes of the modes it used times its modal
coordinates (`step_displacements`), when the modes' shapes are in the folder. In the run's results a history case
hands on its head (`"saved": "history"`, with its step table, histories and modal coordinates, kept out of the
results' `cases`, into `case_steps`), then its snapshots, then its maximum and minimum.
A pattern load inside a member (or on an area) adds its own field at no displacement times its function to the
maximum and minimum, the histories and the snapshots (and to any step's kinds made later, from its loads at that
time); the folder's layout does not change for it (the field is made again from the model). A Ritz case's static
mode is among the modes of `modal.bin`, its coordinate following its load, its rate and acceleration 0.

For a **fast nonlinear modal history** (`"type": "modal"`, `"nonlinear": true`, file format 5), the folder layout
is the same (`steps.bin`, `hist.json`/`hist.bin`, `modal.json`/`modal.bin`, snapshots, and non-`stored` Max/Min
entries). When the model has plastic link laws (laws with memory), the `primary` block of each snapshot and of the
case's maximum and minimum carries `components` — with per-field governing output step indices `steps` (in the
order deformation, force, plastic, tangent) on Max and Min — and the folder has `version` 12. Every kind of each
snapshot is made and stored at the run (reconstructing a missing snapshot kind from displacements is refused),
while deferred kinds of Max and Min are still made later by replaying the case (omitting only the run's modes-share
note, since no stiffness factor is present in a replay). If a fast modal history stops before its last output
sample (no balance at `substeps.min`), its Max and Min entries carry `"stopped"` with the reason and its step table
keeps every output step reached.

### Direct-integration history cases (format 9, 10 or 12)

A direct-integration history case (`history_cases[].type: "direct"`, linear or `"nonlinear": true`, MODEL_FORMAT,
format 5) writes the same per-case folder `cases/<n>/` as a case with steps: `steps.bin` (tag `OWS9`, `coordinate`
`time`, `level` 0, `time` the output sample time, `substep` the accepted substep count in the output interval, bit 0
of `flags` set on snapshots), `hist.json` and `hist.bin` (tag `OWH9`) for the monitors' histories (read by
`osab results <dir> history --case <id>`), and `u.bin` with `<kind>.bin`/`<kind>.idx` for the snapshots (at the
peaks of named monitors and at requested times). It writes **no** `modal.bin` or `modal.json`.

Its maximum and minimum are two entries with `steps` and `"stored": true` (read by
`osab results <dir> get --case <id> --step max|min --kind <kind>`): every selected kind is made while the case runs
and kept, and none is worked out again from displacements. When `output.envelopes` is omitted, all six kinds are
kept and `index.json` and records are unchanged; when `output.envelopes` is given, both Max and Min entries in
`index.json` carry `"envelopes": [...]`, omitted kind blocks are not written and cannot be reconstructed from bounds
(requesting an omitted kind reports `case <id>: <kind> was not selected in output.envelopes`), `"components"` shares
the `primary` block (holding only those rows when `"components"` is selected without `"primary"`), and omitting
`"primary"` skips the displacement records for those bounds while preserving the offsets of subsequent cases.
Snapshots still keep their own full displacement records and every kind block. Before dispatch, the run log prints
one estimated folder size line per direct case in case order (`history case <id>: estimated folder size <bytes> bytes
(...)`), counting 56 bytes per output sample for the step record and header, `8 + 8 * monitors` bytes per sample when
monitors exist, two sets of the selected envelope values, and one full snapshot set per possible timed or peak
snapshot (capped at the sample count); actual size depends on coincident peaks, early stops, compressed metadata,
file headers, record gaps, and restart files, and the estimate goes only to the run log. For a nonlinear direct
history on a model with laws with memory (plastic links or frame hinges), the `primary` block of its snapshots and of
its maximum and minimum (when `"primary"` or `"components"` is selected) carries `components` (with per-field
governing output step indices `steps` on Max/Min). If a nonlinear direct history stops
before its last output sample (non-convergence at `substeps.min`), its Max and Min entries carry `"stopped"` with
the reason and its step table, histories, snapshots and bounds keep every output step reached. Every combination
that takes a direct history (directly or through another combination, in any item order) is also marked
`"stored": true` with every kind made by the run and kept (carrying no `components`), and a folder replay for other
cases (such as linear static cases, spectrum cases, or modal histories in the same run) leaves them unchanged.

A folder with direct histories and no modal histories, buckling cases, or component states has `version` 9 (the
same version as cases with steps); if the run also has a modal history or buckling case (and no component states)
it has `version` 10; if the run also writes `components` (laws with memory, from a nonlinear direct history or a
nonlinear static case) it has `version` 12. In the run's results in memory or JSON, a direct history hands on its
head (`"saved": "history"`, with `rows`, `columns` and `history`, and empty modal coordinate arrays), then its
snapshots, then its maximum and minimum. A note in `notes` and the run log records the step, substep, halving, stall (when any), carried substep count and
largest carried relative unbalance (when `on_no_balance` `"carry"` carried substeps), iteration, factorization and
solve counts together with the discrete energy balance (`input`, `kinetic`, `strain`, `damping`, `hysteretic` summed
independently per component, `algorithmic` for HHT or for Newmark runs with gap, hook, one-sided spring or
multilinear elastic laws, and `error`). When `on_no_balance` `"carry"` carries one or more substeps, an additional
warning note records the carried count, largest carried relative unbalance, and energy error against input energy
(`Warning: history case <id>: <N> substep(s) carried at the smallest substep without balance (on_no_balance "carry"), the largest relative unbalance <X>; energy error <E> of an input of <I>`).

**Streamed direct history output and restart points:** When solving to a results folder
(`-o <name>.results`), direct-integration history cases stream their output step rows, monitor histories, and timed
snapshots straight into `cases/<n>/` as output steps complete (with peak-monitor snapshots merged and row flags
patched at case end), producing folder files byte-for-byte identical to buffered output. With `--restart-every MIN`
(or when interrupted via Ctrl-C / Stop), each unfinished direct history writes periodic restart points to
`cases/<n>/restart.bin` (version tag `OWR5`, alternating even and odd 64 KiB page slots with CRC-32 checksums,
storing program-file identity alongside live state, law memory, envelope, snapshots, and factor inputs—never factor
matrices—so a truncated or damaged newest slot falls back to the previous slot, whereas a valid newest slot written
by another program file or version does not fall back). Re-running with `osab solve <model> -o <name>.results
--resume` keeps no finished case: every selected case is solved again, and only an unfinished direct history with a
usable restart point matching case id, model hash, case fingerprint, and program file continues from it (rewinding
any rows written after the restart point, continuing byte-for-byte identically to an uninterrupted run, and deleting
`restart.bin` once the case finishes). Because the desktop app and the command line are two program files, a run
stopped in one starts from zero in the other with the note `History case <id>: its restart point was written by
another program file or version of OSAB. It starts again from zero.`

**Buckling cases**: in the run's results `buckling`, per case in the model's order `{ "id", "modes": [{
"mode", "factor", "shape": [{ "node", "ux", "uy", "uz", "rx", "ry", "rz" }] }] }`, the factors by size (a pair of
equal size and opposite signs: the positive one first; a negative one: the loads reversed), each shape scaled to a largest translation of 1. Never among the modal cases. A buckling
case that cannot be analysed is in `failed` with why. In a results folder: the summary's `buckling` keeps the ids
and factors (no shapes); the index lists `buckling: [{ "id", "modes" }]` and each case's shapes are in
`buckling/<k>.bin` (k its place from 1), in the mode records' layout (tag `OWM6`, 6 floats per joint); such a folder
has `version` 10.

**In the run's results** (the JSON results, the in-memory results): a case with steps hands on each saved step
as a case result with its `id`, `step` (its number), optional `stage` (`{ "number", "name", "substep", "days" }`
for staged cases) and `"saved": {"step": {"snapshot": true}}`, then its maximum
and minimum (`step` `"max"` / `"min"`, `"saved": {"bounds": {"count": n}}`, `stopped` when it stopped). A staged
case with `save_stages: "last"` hands on one `CaseResults` entry with its `stage` mark and `stopped` when it
stopped. The results' `case_steps` lists per case with steps `{ "case", "coordinate": "level"|"time"|"stage",
"stages": [...], "rows": [{ "number", "flags", "level", "time", "stage", "substep" }], "columns": [{ "monitor",
"definition" }], "history": [[...]] }` (`stages` omitted when empty; one row per saved step, one value per
column), left out when there is none.

### Acceptance (`acceptance.json`)

When a model defines `acceptance.checks`, link `limits`, hinge `limits`, or reinforced wall material `limits` (MODEL_FORMAT), `osab results <folder> acceptance [-o file]` computes usage ratios from the folder's stored results and caches them in `acceptance.json` (omitted when the model has no acceptance inputs, and removed by `delete-derived`). Acceptance does not change analysis results, fingerprints, or folder version, except that a residual drift check (`"at": "end"`) makes referenced direct histories keep their last output step as a snapshot.

- `checks`: one entry per check in `acceptance.checks` (`id`, `quantity`, `over`, `statistic`, optional `at`, `limit`, `limit_state`, `force`, `gamma`, `phi`, `factor_on`, `status`, `largest_ratio`, `above_one`, `unfinished`, `drifts`, `components`, `forces`).
  - For a `story_drift` check, each `(story, direction)` row in `drifts` gives `demand`, `limit`, `usage_ratio = demand / limit`, and the governing record `governing_case` (and `governing_step` / `governing_time` for `"at": "end"`). A residual drift check (`"at": "end"`) uses a snapshot only if its step number is the case's final output step; if no end-step snapshot is present (for example, a folder run before the residual check was added, or a case with only mid-record snapshots), that record gives no residual ratio and is reported in `unfinished` with `"no snapshot at the record's end; run the case again"`.
  - For a `components` check, each link direction (`kind: "link"`), frame hinge (`kind: "hinge"`), or fiber wall material (`kind: "wall_fiber"`, `direction: "concrete"` or `"steel"`, `material`, plus governing 1-based `fiber` index and `position` along the wall axis about wall centre when demand > 0) (`kind`, `element`, optional `hinge`, `at`, `fiber`, `position`, `material`, `direction`, `sign` `"+"` or `"-"`, `limit_state`) gives `demand`, `limit`, `usage_ratio = demand / limit`, and `governing_case` (and `governing_step` / `governing_time` when available; omitted when a direct-history fiber peak fell between output samples). Link limits compare against peak total deformation; frame hinge limits compare against peak plastic deformation (`relative.rotation` scales the hinge limit by `yield.rotation`); fiber wall material limits compare peak extreme tension (`"+"`) and compression (`"-"`, positive magnitude) strain against the corresponding signed strain limit (omitted signs produce no row). Concrete fiber tension rows (`kind: "wall_fiber"`, material nonlinear `hysteresis: "concrete"`, `sign: "+"`) stay in `components` marked `"information": true` (omitted on all other rows) and are excluded from `above_one`, `largest_ratio`, `governing` in `summary`, and `bands`.
  - For a `force` check, each row in `forces` (`kind`: `"pier"`, `"link"`, or `"frame"`, `target`, optional `property`, optional `story` and `at` (`"top"` or `"bottom"`), `force`, `gravity_force`, `demand`, `capacity`, `phi_capacity = phi * capacity`, `usage_ratio = demand / (phi * capacity)`, `governing_case`, optional `governing_step`, `governing_time`) evaluates capacity-only force demands: with `factor_on: "earthquake"`, per-sign earthquake increment `e_r^+ = max(0, Max_r - F_g)` and `e_r^- = max(0, F_g - Min_r)` are aggregated by `statistic` (`mean` or `max`) and combined as `max(|F_g + gamma * stat(e^+)|, |F_g - gamma * stat(e^-)|)` (with `F_g` from the shared `continue_from` gravity case); with `factor_on: "total"`, `gamma * stat(max(|Max_r|, |Min_r|))` is used without subtracting `F_g`.
  - For a `capacity` check, the same `forces` rows (with `property` naming the capacity-only `hinge_properties` entry, plus `station` and `x` on frame rows) evaluate every capacity-only entry assigned in the model (`behaviour: "capacity"` on `frames[].hinges` — whole-member peak across all stations when `at` is omitted, or the station nearest to `at * length` by station coordinate `x`, taking the larger ratio at a doubled station, when `at` is given — and on `areas[].hinges` / `area_sections[].hinges` with `over: "pier"`, grouped per `(pier, story)` with `"at": "bottom"` and `"top"`). Per-wall area capacity checks (`over: "wall"`), capacity checks with no capacity-only assignments, and frame capacity entries with missing frame forces are refused by name.
  - Over a record set, peak demands are taken per record and then aggregated with `mean` or `max` per `statistic` before dividing by `limit` (or `phi * capacity`). If any record in the set stopped before finishing (`stopped` on its case entry, or fewer steps than `steps.count`), the check has `status: "did_not_finish"`, records the record in `unfinished` (e.g., `"Record SYNTH_HALF did not finish (at 4 s)."`), and reports no ratios (`largest_ratio: null`, `above_one: 0`).
  - `status` is `"ok"` only when the check compared something with a limit: it then has a `largest_ratio`. When every record finished but nothing in the model could be compared, it is `"nothing_to_check"`, without `largest_ratio`, and `why` gives the reason as `{"code", "text"}`: `no-limit` ("no component has a limit for CP"), `information-only` (only concrete in tension has a limit for that limit state), `no-stories` ("the model has no stories"), `no-drifts` (the results have no story drifts), `no-forces` (the results have no force to compare) and `no-records` (the record set is empty). Such a check says nothing about the structure: it has not passed.
- `cases`: per-case acceptance for every analysed case (excluding combinations) on all links, frame hinges, and reinforced fiber walls that define `limits`, giving `case`, `status` (`"ok"`, `"nothing_to_check"` when all its rows are for information only, or `"stopped"`), optional `step_reached`, `time_reached`, `message`, `largest_ratio`, `above_one`, and per-component `components` rows across all limit states in `limit_states` order. When a pushover or direct history stops before finishing, the per-case check still reports usage ratios over the steps reached (with governing steps) and marks `status: "stopped"` with the stop reason and step/time reached.
- `bands`: component status bands per record set named by a `components` check's `over` (omitted when the model has no `components` check). Each entry carries `over`, `status` (`"ok"`, `"nothing_to_check"` or `"did_not_finish"`), `why` (with `"nothing_to_check"`: `no-limits`, `information-only-limits` or `no-records`), `unfinished`, and `components`. Each component row (per plastic link direction, frame hinge, or fiber-wall panel material and sign `"+"`/`"-"`) reports:
  - `records`: per-record status band (`case`, `band`, `demand`, optional `governing_step`, `governing_time`, and `fiber`/`position` for fiber walls), where `band` is the last limit state in `model.limit_states` order whose peak usage ratio `demand / limit >= 1.0` (or `null` if below every limit defined on that component), skipping limit states without a limit on that component; because peaks come from the full-history envelope, unloading keeps the worst band reached.
  - `set`: set-level band for each `statistic` (`"mean"` or `"max"`) used by `components` checks over that record set (`statistic`, `band`, aggregated `demand`, `governing_case`, optional `governing_step`, `governing_time`, and `fiber`/`position` for fiber walls).
- `summary`: top-level acceptance summary (omitted when the model defines no check in `acceptance.checks`):
  - `checks`: one row per check in `acceptance.checks` (`id`, `quantity`, `over`, `statistic`, optional `at`, `limit_state`, `force`, `status`, `why` (with `"nothing_to_check"`), `total`, `above_one`, optional `largest_ratio`, optional `governing` giving the governing component or target, `demand`, `usage_ratio`, `governing_case`, optional `governing_step`, `governing_time`, and optional carried-substep fields below when the governing record carried substeps).
  - `drift_profiles`: one entry per `story_drift` check (`check`, `over`, `statistic`, optional `at`, `limit`, `status`, `stories`), where each `(story, dir)` entry gives the set statistic (`demand`, `usage_ratio`, `governing_case`, optional `governing_step`, `governing_time`) alongside every individual record's drift (`records`: `case`, `demand`, optional `step`, `time`).
  - `records`: per-record completion status for every unique record referenced across `acceptance.checks` (`case`, `finished`, `status`, optional `step_reached`, `time_reached`, `message`, and optional carried-substep fields below when the record carried substeps).
- Carried-substep fields (`carried_substeps`, `largest_unbalance`, `energy_error`): when a direct history with `on_no_balance: { "action": "carry", ... }` carries one or more substeps without balance, those three fields are attached to its entry in `summary.records` and `cases`, and beside every ratio row (`drifts`, `components`, `forces`) and `summary.checks[].governing` whose `governing_case` is that record. When nothing was carried, all three fields are omitted so `acceptance.json` is byte-identical.

### Fixed-width records

All binary integers are unsigned little-endian. Floating-point values are IEEE 754 binary64,
little-endian. Checksums use IEEE CRC-32 as used in ZIP. Byte ranges below include the starting
offset and exclude the ending offset.

| Offset in file | `u.bin`, `modes.bin`, `torques.bin` |
|---|---|
| 0..4 | Four ASCII bytes, respectively `OWU6`, `OWM6` or `OWT6`. |
| 4..8 | Four zero bytes written by the producer. |
| 8..16 | `u64` number of floats per record, called `per` below. |
| 16 onwards | Records of exactly `8 + 8 × per` bytes each. |

Record `k` begins at `16 + k × (8 + 8 × per)`. It holds a `u32` record number `k`, a `u32`
checksum, then `per` floats. The checksum covers the four file-tag bytes, the four number bytes
and the value bytes, in that order. For displacements and shapes, `per = 6 × index.joints`.
Each joint contributes UX, UY, UZ, RX, RY, RZ. For torques, read `per` from the file and take the
case ID at position `k` in `torques.json`. The reader checks the tag, width where known, file length,
requested record, stored number and checksum.

`pdelta.bin` starts with `OWP6`, then a `u32` checksum of all bytes from offset 8 to the end.
At offset 8 a `u64` counts the axial forces. Starting at offset 16 are that many floats in frame
order, followed by the P-Delta displacement vector. This file contains one state.

### Indexed result blocks

The kind name determines the filename. A writer appends and flushes a complete block, then writes
the decimal line `case offset length\n` to the kind's index. The offset is the byte position of the
first header byte. The length is the total block size in bytes. Read complete, newline-terminated
lines that point within the binary file and name an existing case. For a repeated case the last
qualifying line wins. Unindexed bytes can remain after an interrupted append.

| Offset in block | Contents |
|---|---|
| 0..4 | ASCII `OWB5`. |
| 4..8 | Case number as `u32`. |
| 8..12 | One kind byte (table below), then three zero bytes. |
| 12..16 | `u32` CRC-32 of bytes 4..12 followed by every byte from offset 16 to the end of the block. |
| 16..24 | `u64` compressed JSON length in bytes. |
| 24 onwards | That many bytes of raw DEFLATE data, followed immediately by the float values. |

Inflate the UTF-8 JSON to recover its structure. An integer token stays inline. Each floating-point
token in the original data was replaced with the literal `0.0` and its value appended to the float
stream. To restore the values, walk arrays and object members recursively in the order they appear
in the inflated text. Consume one float per floating-point token. For example, a station fragment
`{"x":0.0,"P":0.0}` followed by floats 3 and 5 means `x = 3` and `P = 5`.
A decoder must distinguish the JSON tokens `0` and `0.0`. Check for a whole number of eight-byte
values and an exact match between placeholders and values. The desktop app and the standalone CLI
both restore each float as its placeholder is parsed, before inserting the field into a map.

| Number | Kind | JSON fields in the disk block |
|---|---|---|
| 1 | `primary` | `reactions`, `links`, `equilibrium`, `base_reaction`. Optional `cracked`, `cracked_beams`, `wind_response`, `link_deformations`, `soil_pressures` and `components` (format 12). Both `equilibrium` and `base_reaction` can be null. `get` joins the displacements from `u.bin` with their joint IDs. |
| 2 | `frames` | `frames` |
| 3 | `shells` | `shells` |
| 4 | `stories` | `joint_drifts`, `story_drifts`, `story_forces`, `diaphragm_cm`, `diaphragm_accelerations` |
| 5 | `piers` | `pier_forces`, `spandrel_forces` |

A folder run keeps primary results and the additional kinds selected for the run. A missing derived
kind can be computed from stored displacements for a static case or one-valued combination. Spectrum
cases and max/min combinations use replay. A damaged derived block in an ordinary case is logged,
discarded from the in-memory index and can be rebuilt. A damaged primary block is an error. The run
writes all five kinds for an entry marked `cracked`, including empty kinds, using that case's final
stiffness. Loss or corruption of one of those blocks requires another run. `delete-derived` keeps
primary results and the cracked cases' stored kinds.

## Values delivered to the app

The desktop run supplies a JSON summary first. Each case head carries its `id` and any
`combination`, `step`, `spectrum`, `equilibrium`, `base_reaction`, `lateral_loads` and
`wind_response`. The flags `has_frames`, `has_links` and `has_shells` are per case. The summary
can also carry `has_stories`, `has_piers` and `has_spandrels`. A requested case uses its position
in the window's case list. A saved window can contain a subset of the run's cases in run order.

The `geometry` object supplies ordered `displacements` and `reactions` joint ID arrays, `frames`
and `links` rows (element ID, two nodes, length, optional offsets and three local axes), `shells`
rows (element ID, parent area, nodes, axes and ordered corner IDs), and optional `joint_drifts`
rows (`story`, `node`, `below`). Mode heads give the modal properties. The shared order for shapes
is `modal.joints`. The browser worker sends JSON parts from its in-memory cases.

For a desktop case-kind response with matching geometry, the first four bytes are `OWK1`. Byte 4
is the kind number from the table above, followed by three zero bytes. A `u64` at offset 8 gives
the **padded** length of a UTF-8 JSON table starting at offset 16. Its padding is ASCII spaces to
a multiple of eight. A length of zero means no table. The remaining bytes are little-endian
binary64 values. Decode them with the requested kind and the same summary geometry.

| Window kind | JSON table | Float order |
|---|---|---|
| `primary` | Optional `cracked` and `cracked_beams` | Six displacements per joint in displacement order, then FX, FY, FZ, MX, MY, MZ per joint in reaction order. |
| `frames` | Empty | First **all station counts** as floats, frames first and links second. Then every station of each in that same order, ten floats each: `x P V2 V3 T M2 M3 ux uy uz`. |
| `shells` | Empty | Each shell in order, each corner in order, eight floats: `F11 F22 F12 M11 M22 M12 V13 V23`. |
| `stories` | Story forces, story drifts, diaphragm centre motion and accelerations | X and Y drift for each joint-drift row. |
| `piers` | `pier_forces` and `spandrel_forces` | None. |

For a desktop `frames` request, the app reads `frames` from the disk `frames` kind and `links` from
the disk `primary` kind for the same case. Both arrays go into the window response, including when
it uses the JSON fallback. The browser gets both arrays from its in-memory case.

A kind whose rows do not match the shared geometry can arrive as four ASCII bytes `OWJ1`, four
zero bytes and the complete kind's UTF-8 JSON fields from offset 8. A binary **mode shape** starts
with `OWB1` and four zero bytes, then the six displacement floats per joint in `modal.joints`
order. The shape decoder also accepts `OWJ1` with a JSON shape array. The desktop fixtures contain
a summary and a block with its decoded JSON for each of the five kinds.
[App contract fixtures](../gui/src/contract/fixtures)

## Full results JSON

`osab solve building.osab -o results.json` writes one compact JSON object. Its `title`, `units`,
`notes` and ordered `cases` accompany any mesh, modal, diaphragm, design and failure tables
produced by the run. Each case carries its own identity and step. `--only` selects the case tables
from `displacements`, `reactions`, `frames`, `links`, `shells`, `stories` and `piers`. With a
selection, arrays that are always serialized remain present as empty arrays when cleared.
The case values use the input file's force and length units.

- node displacements (`ux .. rz`);
- reactions at supported nodes (`fx .. mz`, only for the DOFs the user restrained) and at nodes with springs
  (the spring forces, -k u);
- frame forces (`frames`, one entry per frame object, identified by `element`), at the frame's output
  stations (`frames[].output_stations` of the model; MODEL_FORMAT): a number of stations divides its clear
  length once along the whole object, a largest spacing each analysis piece's clear part, restarted at
  each point load (missing: a beam at most 0.5 m apart, 24 in in a model in in or ft; a column or a brace
  3 stations). Each point load on the frame, of any load case, gives two rows at the same `x`: the value
  just before it, then just after it. A frame the mesh split carries one row at each piece's end and one
  at the next piece's start at every cut inside its clear length, in that order. Every case
  (load case, combination, spectrum, history) has the same rows for a frame. Rows follow the output stations
  from the build of 7 Dec 2026 on; an older folder of the same version shows 11 rows per element (the
  bytes are the same, so it still opens with correct numbers). With end offsets `[i,j]`,
  the first and last station coordinates are `i` and `length - j`. Each station gives
  `x, P, V2, V3, T, M2, M3` and the three displacements described below.
- the displacement of the member axis at each station (`ux, uy, uz`, global), including the deflection
  caused by frame loads and shear deformation, for drawing the deformed shape. It equals the node
  displacements of the same member split at its stations;
- `links`: the force in every rigid link, with the same fields as frames (`element` holds the link id;
  local axes by the member rule with angle 0, end order by the end-order rule; P, V2, V3, T are constant
  along a link, M2 and M3 linear). Links form trees, so each link's force follows from equilibrium of the
  part of the rigid body beyond it. A linear link gives its springs' forces f = k δ and the force carried by
  each fixed direction (none in a free direction): P, V2, V3, T the U1, U2, U3, R1 forces, and at a distance
  d from end j M2 = f(R2) + V3 (d - dj3), M3 = f(R3) + V2 (d - dj2). In direct-integration histories, forces
  in rigid links, diaphragms and fixed link directions include the inertia, ground acceleration and damping
  of the masses they hold, and a held body's reaction includes its mass (with HHT and `alpha` not `0`, a
  link's two ends differ by a few percent); modal histories and spectrum cases use the modes' forces;
- `link_deformations` (only for links with a law: a gap or hook in their property): per link `element` and
  `u`, its six deformations in its local axes, end j against end i (U1 U2 U3 R1 R2 R3; U1 the one its law
  reads, positive in tension). Kept with `--only links`;
- `components` (only in cases with a plastic link law): see *Laws with memory (format 12)*;
- `soil_pressures` (only for areas with a one-sided area spring): per shell element and corner joint
  `element`, `node` and `pressure`: k times the joint's displacement along the element's local 3 where the
  spring is engaged (a compression-only spring where that displacement is negative), 0 where it lifts off.
  Kept with `--only reactions`. Combinations and spectrum cases combine both like other values. A folder of
  format 8 made before these fields existed (the same development version) has none;
- `modal` gives the case `id`, assembled joint `masses`, `free_mass`, `centre_of_mass` and ordered
  `modes`. Each mode gives its number, `period` in seconds, `frequency` in cycles/s, `circular_frequency`
  in rad/s, `eigenvalue` (ω²), and six `participation`, `mass_ratio` and cumulative `sum_mass_ratio`
  values in UX, UY, UZ, RX, RY, RZ order. `shape` gives those six displacements at each joint at unit
  modal mass in the model's units, with the largest translation positive. A Ritz `static_mode` has
  unit stiffness normalization and zero period. `load_participation` rows identify a load by `kind`
  and `name` and give `static_percent` and `dynamic_percent`.
- `diaphragm_centers` (when the model has diaphragms): per story and diaphragm, the highest story first,
  `mass_x`, `mass_y` (the lateral masses of the diaphragm's joints there, after the mass source and
  lumping; a floor's mesh joints count), `xcm`, `ycm` (centre of mass: x weighted by the Y masses, y by the
  X masses), `cum_mass_x`, `cum_mass_y`, `xccm`, `yccm` (the same diaphragm at this story and every story
  above) and `xcr`, `ycr` (centre of rigidity: the point where a force on this diaphragm alone, the others
  free, moves it without turning it; 3D models). A semi-rigid diaphragm keeps its mass at its joints:
  masses and cumulative values 0, no cumulative centre and no centre of rigidity, and the centre of mass of
  its joints. B59;
- `mesh` (when the mesh step made anything): `joints` (mesh joints with coordinates), `shells` and
  `frames` (elements and frame pieces with their `parent` object and `nodes`), `edge_constraints`, and
  `hinge_links` (omitted when empty: map from each mesh-made hinge link id to `[frame_id, hinge_index]`
  naming its parent frame and 0-based index in `frames[].hinges`; carries metadata only and changes no
  result);
- `shells` (when there are areas): per shell element `element` and its `area` (the parent object),
  `nodes` as analysed, `axes` (local 1, 2, 3), and `corners`: `F11 F22 F12 M11 M22 M12 V13 V23` at each
  corner joint. Computed at the 2 x 2 Gauss points and extrapolated to
  the corners, not averaged with neighbouring elements. Checked on single elements and the shell benchmarks;
- each member's local axes as analysed (`axes`: unit vectors of local 1, 2 and 3 in global coordinates);
- `equilibrium`: `applied` and `reactions` resultants about the origin, `relative_error`
  (|applied + reactions| using support reactions and spring forces only, with the moments taken about the middle of the
  model; forces relative to the sizes of the forces summed, moments to the sizes of the moments summed, so a case loaded
  only by a torque or a couple is measured the same way wherever the model lies) and `residual` (largest out-of-balance
  force or moment at a free DOF, relative to the same scales). For a direct-integration history sample, the
  balance check also counts inertia, damping and ground motion, while `applied` and `reactions` keep their
  meaning; `equilibrium` is omitted where it cannot be judged (HHT with `alpha` not `0`, modal histories, or a
  start at time zero with a load or a change of damping). The check uses `error_beyond_roundoff` and
  `residual_beyond_roundoff`, which allow for local round-off, and carries an optional `limit` (the limit
  this sample or saved step is judged by, ten times the case's tolerance, written only when above `1e-6`).
  Out-of-balance warnings for histories and static steps judge the larger of `error_beyond_roundoff` and
  `residual_beyond_roundoff` relative to the case's largest loads and reactions (with inertia for histories);
  a history's warning gives the number of checked samples and the output step of the worst one.
  `amplification` measures the largest sum of internal and applied force magnitudes at a free
  joint relative to the case scale.

A cracked case can carry `cracked` rows (`element`, `m11`, `m22`) for floor bending factors
and `cracked_beams` rows (`element`, `i33`) for beams. The run-level `slab_design` gives
`bottom` and `top` steel areas per unit width in the two local directions for each floor
element. `beam_design` gives the two face areas at midspan per beam element and can include a
`failed` message.

**Load combinations** (checked in B26):
- A Linear Add of load cases and one-valued combinations has one value. It is solved as a linear static
  case with the scaled loads, so it has the same fields as a load case, including `equilibrium`.
- A load case using a pattern with several steps (a seismic pattern with several directions, a user load
  pattern with several load sets) has one entry per step, with the same `id` and `"step": 1`, `2`, ... (each a
  load case of its own, with `equilibrium`). A Linear Add of such cases has one entry per step too (a shorter
  multi-step part adds nothing after its last step); an Envelope takes every step of its parts; an SRSS takes
  each multi-step part's largest value over its steps.
- An Envelope or SRSS, or a Linear Add containing one, has a
  maximum and a minimum: two entries with the same `id` and `"step": "max"` / `"min"` (step
  type), no `equilibrium`. Values are combined one by one (each displacement, reaction, station force,
  shell corner force), so a maximum M3 and a maximum V2 may come from different cases. Envelope: largest
  and smallest of the scaled parts; Linear Add: max parts add up to the max (a negative factor turns a part's min
  into its max). SRSS: R = square root of the sum of the squared scaled parts, max = +R and min = -R (so the
  sign of a factor makes no difference); a part with a maximum and a minimum counts with the larger size of
  the two. Inside a Linear Add or an Envelope an SRSS counts as +R and -R. Frame stations are the frame's
  output stations, the parts' own rows, duplicates included: each of a maximum and a minimum keeps both rows
  at a point load.
- A history case and a load case with steps are parts with a maximum and a minimum of their own (as a nested
  Envelope is): a case with steps' maximum and minimum are taken over its saved steps at the frames' output
  stations. A combination that takes a case with steps is, like the case, made by its run with every
  kind and kept (`"stored": true`); one of history cases is made again by the replay like a spectrum case's.
- A `mean` has a maximum and a minimum too: of peaks, +R and -R with R the mean over its items of each part's
  larger size (times the size of its factor); of extremes, the mean of the parts' maxima and, apart, of their
  minima. Its story drifts (both entries) are the mean of its parts' story drifts, each part's the larger of its
  two entries'.

**Spectrum cases** (checked in B63 and B64) come after the load cases, with `"spectrum": true`: every value
is a size (positive), worked out for each mode and combined over the modes and the loads on its own, so
values need not belong together (a maximum M3 and a maximum V2 may come from different modes). Frame
stations: the frames' output stations, as for every case. No `equilibrium`.

**Base reactions** (`base_reaction`, every case): FX FY FZ MX MY MZ, the sum of the support reactions and
spring forces about the origin; for a spectrum case each mode's sum, combined; for a combination's max or
min, value by value.

**Story results** (models with `stories`, every case): `joint_drifts`: per joint at a story level (mesh joints
left out) with a joint below it, at the same plan position on the level below or else the lower end of a
frame going down from it to the level below or lower (a joint that no frame, area, link, spring, support or edge
tie reaches and that is in no rigid diaphragm counts on neither side), `story`, `node`, `below` and `drift` X, Y = (u - u below) / the height between them,
signed (a spectrum case's are sizes); `story_drifts`: per story
and direction the largest joint drift by size (`drift`) and its `node`; `story_forces`: per story `top` (a
cut just below its level) and `bottom` (just above the level below), each P (up), VX, VY, T, MX, MY: the
forces the structure below the cut puts on the part above it, about (0, 0) at the level's height; an
element's own loads stay inside it (a wall's weight is all below the top cut, all above the bottom one). An
element counts only in the story holding its highest joint, and only at a cut whose level has one of its
joints: a column from the base to the second level gives the top of the second story and nothing else. A
frame the mesh step splits goes by its object in both tables: that column split at the first level still gives
only the top of the second story, and a joint partway along it has no frame going down from it. A linear link
counts the same way, by its springs' forces only: a fixed direction adds nothing (its constraint's force goes
through the elements around it), so a link with a fixed direction crossing a cut, or a link spanning more than one
story (counted only at the top of its upper story), can leave the story forces out of balance with the loads above
the cut.
`diaphragm_cm` (models with diaphragms, every case, also without `stories`): per story and diaphragm, the
highest story first, `story`, `diaphragm`, `u` (UX, UY, RZ, global) at its centre of mass, `point` (X, Y, Z of the
centre: the mass centroid of its joints, mesh joints included; Z by the X masses), `mass` (mass X, mass Y and the
mass moment of inertia about Z at the centre; zeros for a semi-rigid diaphragm) and `joint`: the joint whose
motion is carried rigidly to the centre (UX - (Y - y) RZ, UY + (X - x) RZ, RZ): a rigid diaphragm's master, a
semi-rigid one's model joint nearest the centre in plan (mesh joints left out; the first in the model's order of
equally near ones). Combinations add or envelope the three values like other results, a spectrum case combines
each mode's signed values over the modes, and each mode of the modal case has its own rows
(`modal.modes[].diaphragm_cm`). A spectrum case also has `diaphragm_accelerations`: per story and diaphragm (the
same rows), `max` UX, UY, UZ, RX, RY, RZ, the largest of the diaphragm's model joints' accelerations (mesh joints
left out), each joint's the modes' ω² φ combined by the case's rules.
In combinations they are combined like other values (the story drift of a step is the largest size of its
joint drifts). B64.

**Automatic lateral loads** (`lateral_loads`, load cases with code seismic or wind patterns): the loads the
case applied, one row per pattern, story and diaphragm: `pattern`, `story`, `diaphragm` (missing: the joints in
no diaphragm at that story), `fx`, `fy` acting at (`x`, `y`), and `mz` besides; times the case's scale factor
(a multi-step pattern's step in that step's case). Wind: each diaphragm's force at the point it acts at (the
middle of its extents across and along the wind, or the user width's point) and the case's torsion (cases 2 and
4); exposure from areas gives no rows. Seismic: the shares of the story force summed over the diaphragm's joints
(its mass-only joints too), at their centroid, and the eccentricity moment; the joints in no diaphragm summed in
a row of their own. Combinations have none.

For a wind pattern with serviceability response, `wind_response` gives one row per `pattern` and
`story`. It reports peak `along_disp` and `along_accel` in model length and length/s².
`across_disp`, `across_accel`, `rotation` (rad) and `rotation_accel` (rad/s²) appear for the
corresponding high-rise loads. These values describe the pattern before case scaling.

**Pier and spandrel forces** (models with labels, every case): `pier_forces`: per pier and story (the
highest story first) `story`, `pier`, `top`, `bottom`; `spandrel_forces`: `story`, `spandrel`, `left`,
`right`; each P, V2, V3, T, M2, M3: the sum of what the cut's joints put on the labelled elements on the
material side (frame end forces, shell joint forces less the element's own loads, the hidden beams of an
edge constraint and the frame-joint springs of a wall with its wall), about the cut's centroid, in the
section's axes, times +1 at the top and right, -1 at the bottom and left (P > 0 tension; M2 = minus the
moment about axis 2). A pier's cuts are horizontal at its lowest and highest joint, its axis 1 is +Z and 2
horizontal at its angle; a spandrel's cuts are vertical across its plan direction (the longest plan
distance between two of its corners or frame ends) at its ends, its axis 1 runs from the left centroid to
the right one, 2 is +Z; 3 = 1 x 2. A cut's centroid weighs its wall strips (length x thickness) and frames
(section area) by area; a spandrel cut touching only corners at one plan point is that point at height 0.
Joints above the highest story level give a spandrel nothing. A spectrum case's are sizes, combined over
the modes like other values (each mode's signed forces first); combinations combine them like other
values. `pier_sections` (top level): per pier `story`, `pier`, `angle` (local 2 from X, degrees),
`bottom`, `top` (centroids); `spandrel_sections`: `story`, `spandrel`, `left`, `right`. B67 has both.

`notes` lists automatic restraints, reversed members, springs that have no effect, areas set to no mesh
that were meshed because they cannot be one element, and a note when the stiffness matrix loses 10 or more of
its 16 digits somewhere (e.g. a very stiff member next to a very soft one; fewer lost digits are normal in
buildings and not reported). A pivot that loses about 12 of 16 digits
is treated as a direction without stiffness: by default it gets a tiny stiffness and the run goes on with a
warning in `notes`, and `instabilities` (top level, only then) lists each such `node` and `dof` with
`digits_lost`; with `"on_instability": "stop"` the analysis stops with the node and DOF. In the modal case
those directions are held (they do not move), so they make no modes of their own; a note says how many.
`failed` (top level, only then) lists a modal case that could not be analysed, `{"case": "Modal", "reason":
"..."}`: the other cases have their results, the response spectrum cases and the combinations that need it
are left out and named in `notes`. When the count that no mode was missed cannot be taken (every shift tried
lies on an eigenvalue), the modes are given with a warning in `notes`. When the eigenvalues stop getting
more exact before the tolerance (1e-12) is reached, because the stiffness has lost too many digits, the
iterations end there: the modes are given with a warning that says how exact they are when that is 1e-4 or
better, and the modal case fails otherwise.
