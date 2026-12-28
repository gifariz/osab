# Release notes

## 0.4.0

*Released in December 2026.*

This release brings nonlinear analysis, time-history analysis, buckling, the hinge library, acceptance and
strength checks, and construction stages to OSAB. Model files from 0.3.0 and earlier open unchanged;
models that use the new features save in file formats **2** to **5** according to what they use (see
*Upgrading from 0.3.0*).

### Downloads
The same kinds of files as 0.3.0: the Windows installer (`OSAB_0.4.0_x64-setup.exe`) and portable app
(`OSAB-portable.exe`), the command-line tool for Linux and Windows, and the web demo at
https://www.gifariz.com/osab/.

### Pushover, stepped static cases, modal sets and buckling
- **Nonlinear static cases, gaps, hooks and springs**: nonlinear static load cases with gap and hook links,
  one-sided joint, line and area springs, and multilinear links; cases can continue from a prior nonlinear
  static case (`continue_from`) or run linearly on its tangent stiffness (`stiffness_from`).
- **Pushover and cases with steps**: nonlinear static cases under load control or displacement control
  (`control`), with saved steps (`save`: `min_steps`, `max_steps`, `positive_only`) to look at one by one,
  the pushover curve (**Display > Pushover Curve…**), and monitors (**Define > Nonlinear Checks >
  Monitors…**), which can also be the target of displacement control.
- **Multiple modal cases and mass sources**: define several named `mass_sources` and `modal_cases`, assign
  a mass source and a stiffness to each modal case (the model's, the unstressed one, or the one at the end of
  a nonlinear static case), and choose the modal case of each response spectrum case.
- **Large displacements**: `"geometry": "large"` on a nonlinear static case, for cables, guyed masts, slender
  columns past buckling and other frames whose shape changes under load. Each frame turns with the structure;
  load control stops at a peak, displacement control follows the path past it. Not with frame hinges, fiber
  walls or construction stages yet.
- **Linear buckling**: `buckling_cases` give the load factors and shapes at which the structure buckles under
  a set of load patterns.
- **Cases on cracked floors**: a linear, modal or buckling case can take the stiffness a cracked floor case
  ended with, and a response spectrum case through its modal case: the periods, drifts and buckling factors of
  the cracked building.

### Time functions, ground motions, record sets and modal time history
- **Time functions and ground motions**: tabular and analytical `time_functions`, named `ground_motions`
  with scale factors and directional components, and `record_sets` with scaling and `mean` combinations
  (`of`) across a set of records.
- **Modal time history**: linear `history_cases` of type `"modal"` using a chosen modal case's modes, with
  damping constant, by period, by frequency or by mode, the maximum and minimum over time, and snapshots at
  chosen times or at a monitor's peak.
- **Fast modal time history**: with `"nonlinear": true`, the links of a modal history follow their laws (gaps,
  hooks, multilinear and plastic links) while the rest stays linear. It is meant for structures whose only
  nonlinear parts are links, such as gaps between buildings or yielding braces. The run warns when the modes hold too
  little of a link's deformation; Ritz vectors help. Frame hinges, fiber walls and one-sided springs need a
  direct-integration history.

### Hinge library, nonlinear materials, links and fiber elements
- **Hinge library** (`hinge_properties`, `hinge_rules`, `frames[].hinges`, `areas[].hinges`,
  `area_sections[].hinges`): one library covering single-component backbones (`"single"`), even and listed
  fiber walls (`"fiber-wall"`), fiber P-M2-M3 column hinges (`"fiber-frame"`), negative-stiffness limits
  (`negative_limit`), and capacity-only strength entries (`behaviour: "capacity"`). Legacy `frames[].hinges`
  and `wall_reinforcement` files migrate cleanly and continue to work.
- **Nonlinear materials and hysteresis** (**Define > Materials…**): stress-strain backbones (`points`) and
  hysteresis rules for fiber walls and fiber column hinges—`"concrete"` (with optional `energy_factor` from
  `0` to `1`) and `"kinematic"`, `"isotropic"`, `"takeda"` or `"pivot"` (`eta: 0` only) for steel—plus
  optional tension and compression strain limits keyed by limit state.
- **Plastic links and zero-length links** (**Define > Springs and Links > Link Properties…**): `"law": "plastic"` on any
  unfixed local direction (`U1`–`R3`) with `"kinematic"`, `"isotropic"`, `"takeda"` or `"pivot"` (`eta: 0`)
  hysteresis and optional deformation or rotation limits. Linear links with coincident ends are supported
  when an explicit local axis `"direction"` is given.
- **Frame hinges and fiber column hinges** (**Define > Hinges…**, **Assign > Frame
  Assignments > Frame Hinges…**, **Display > Hinge States**): moment-rotation and force-deformation hinges
  (`M2`, `M3`, `V2`, `V3`, `P`, `T`) and fiber P-M2-M3 column hinges along the clear length of beams and
  columns, with positive and optional negative backbones, relative or absolute yield values, `"beyond_last"`
  (`"extrapolate"` or `"zero"`), and plastic deformation limits. Nonlinear static cases stop cleanly at an
  entered vertical drop on an outward move and at point E when `"beyond_last"` is `"zero"`, keeping every
  reached step and recording the reason; direct-integration histories follow drops through inertia.
  Kinematic and isotropic hysteresis are verified for frame hinges; Takeda below C and pivot past its beta
  point continue with the link rule.
- **Fiber walls** (**Define > Section Properties > Area Sections…**): rectangular vertical walls with `wall_reinforcement` or
  library `"fiber-wall"` entries (even or listed strips, concrete and steel nonlinear materials,
  `bars_out_of_concrete`) run as one-element fiber walls whose height sets the plastic hinge length.
  Non-rectangular or inclined fiber walls are refused by name. Extreme concrete and steel fiber strains can
  be tracked as monitors and used as displacement-control targets.
- **Simplified wall and slab elements** (**Analyze > Other Options…**): top-level `wall_element` and
  `slab_element` settings switch rectangular walls and slabs between `"shell"` (default) and `"simplified"`.
  Triangular or skew elements under `"simplified"` are refused by name. A simplified slab standing directly on columns,
  without beams, bends and sways more than Shell-Thin (in 200 random right-angled plans usually 14 to 22 % more
  deflection, at most 55 %, and a first period up to 62 % longer); with beams along the column lines the two agree.

### Direct-integration time history, solver controls, streaming and restart
- **Direct-integration time history** (**Define > Load Cases…**): linear and nonlinear step-by-step
  integration (`"type": "direct"`) with Newmark (average acceleration by default) or HHT-alpha
  (`-1/3 <= alpha <= 0`), automatic substepping (`substeps.max` and `substeps.min`, defaulting to
  `substeps.max / 128`), relative equilibrium tolerance (`1e-5` by default), `"geometry": "p-delta"`, and
  envelopes.
- **Continuing histories and initial starts**: nonlinear direct histories can continue from a nonlinear
  static case or from another direct-integration history (`continue_from`). After another history, a record
  that does not start at zero acts from its first value on, so that a record cut in two runs as in one piece;
  `"first_value": "applied"` takes it as written.
- **Solver controls and defaults**:
  - Work-based `line_search` (`tolerance` default `0.1`, `trials` `38`), `iterations` (`newton` default
    `40`, `stall` off by default on direct histories and `4` on nonlinear static; `constant` on nonlinear
    static cases), and `on_no_balance` (`"stop"` default, or `"carry"` to log and continue past an
    unconverged substep at `substeps.min`).
  - Opt-in `"factor": "kept"` policy on nonlinear direct histories keeps the tangent factorization across
    iterations and substeps using a deterministic operation-count refresh rule and a tenth-of-tolerance
    substep stop; `"exact"` stays the default.
  - Nonlinear static `events` defaults to `"off"` when a fiber wall participates in the analysis, and
    `"on"` otherwise (an explicit value always wins); `max_steps` defaults to `1000`.
  - Direct-history thread budgeting uses one thread below `1,000,000` sparse factor entries and the run's
    `--threads` cap at or above that cut; concurrent direct histories run on one thread each.
- **Damping**: Rayleigh and modal damping (with optional `period_ratios` / `mode` and modal
  `max_frequency`), alone or together. On nonlinear direct histories, missing `damping.rayleigh.fibers`
  damps wall fibers with initial stiffness and fiber-frame hinges with tangent stiffness (an explicit choice
  applies to both). Frame hinge Rayleigh damping defaults to `"initial"` segment damping, with `"member"`
  (whole-member stiffness) and `"undamped"` also available.
- **Streaming results, stop and resume**: direct-integration histories stream their results directly to the
  results folder as steps finish and write restart points, so long runs can be stopped
  cleanly and resumed (`--resume` on the command line, or in the app) with byte-identical output to an
  uninterrupted run.
- **Monitors** (**Define > Nonlinear Checks > Monitors…**): adds joint relative velocity and relative acceleration monitors
  (for direct-integration histories), plastic link monitors, extreme wall fiber strain monitors, and frame
  hinge monitors.

### Construction stages
- **Construction stages** (**Define > Load Cases…**, case type *Construction stages*; in the file
  `load_cases[].nonlinear.stages`, `save_stages`, `stage_steps`): build a model group by group. Each stage
  removes parts, changes sections (keeping or dropping the loads already on them), adds parts without stress
  in the deformed structure, applies load patterns, and finds one balance. Save the end of the last stage, of
  every stage, or the load steps inside the stages.
- **Nonlinear parts and P-Delta in stages**: gaps, hooks, one-sided springs, multilinear and plastic links,
  frame hinges and fiber walls, each counting from the moment it is added, and the case's own P-Delta.
- **Cases after the stages**: lateral loads, modes and buckling on the building as built (`stiffness_from`),
  or a pushover, further stages or an earthquake that goes on from its forces (`continue_from`).
- **Creep, shrinkage and strength gain** of concrete frames and walls (**Define > Materials…**, *Include
  time-dependent properties*, by CEB-FIP 90 or 2010; tick the time effects in the staged case and give each
  stage its days): shortening and the forces that move over the years. Slabs stay elastic.
- **Not built yet (refused by name)**: self-weight on a part whose section changed inside the same staged
  case, the removal of a Membrane floor that carries loads, and program-made wind and seismic loads inside
  stages.

### Acceptance and strength checks, run log and text conversion
- **Acceptance and strength checks** (**Define > Nonlinear Checks > Acceptance…**, `osab results <folder> acceptance`):
  declare ordered `limit_states` (for example `IO`, `LS`, `CP`), attach deformation or strain limits on
  materials, plastic links and frame hinges, or define force-controlled checks against capacities (pier
  shear, for example), and evaluate named `acceptance.checks` (peak or
  residual `"story_drift"`, `"components"`, and force-controlled strength checks with status bands) as
  `"mean"` or `"max"` across a record set. Unfinished records report `did_not_finish` rather than averaging
  incomplete runs, and carried unconverged substeps are surfaced in the summary.
- **Run log and analysis messages** (**Analyze > Run Log…**, **Analyze > Analysis Messages…**,
  `osab solve model.osab --log`): records model and equation counts, solver phases, factorization reasons
  (`start`, `size`, `branch`, `slopes`, `cost`), matrix conditioning, direct-history energy balance, notes
  and warnings (including substeps per period, output step vs. function step, stiff damping links,
  unmodeled modal damping mass, fiber-wall corner springs, and asymmetric kinematic softening).
- **Text import and export**: ETABS text model (.e2k) and SAFE text model (.f2k) conversion now covers
  nonlinear materials, wall reinforcement and horizontal bar ratios, frame hinges and fiber column hinges,
  direct-integration and modal history cases, record sets, limit states, and staged construction and auto
  construction sequence with creep, shrinkage and strength gain, notional loads, several grid systems and
  areas with their own material, reporting unmapped options or defaults explicitly in the conversion report.
- **OpenSees export** (command line only): `osab export model.osab --to opensees -o model.py` writes the meshed
  model with its linear static and modal cases as an OpenSeesPy script.

### The app
- **Help documents** (**Help > User Guide**, **Technical Reference**, **Design Code Reference**, **Verification**): they
  open from the app and need no internet.
- **Export Animation** (**Display > Export Animation…**): the moving shape or the time history of a view as WebM, MP4
  or GIF.
- **Frame diagram window**: right-click a frame on a force diagram for its forces and deflection, with the values at
  any point.
- **Selection box**: dragged left to right it takes what lies inside, right to left everything it touches.
- **Touchscreen**: tap, box, turn, zoom and pan with fingers.
- **The view is saved in the model file**: tabs, camera, hidden objects, selection and the results on show.
- **Analyze > Other Options…**: model-wide choices for comparisons, such as end offsets that only move the drawing.

### Modelling
- **Editable tables** (**Display > Tables…**, *Edit*): 21 input tables can be changed in place, by pasting, or
  through an Excel file and back; every change is one undo step.
- **Several grid systems** (**Edit > Edit Grid…**): moved and turned systems with a story range, and general grid
  lines between two points.

### How this was checked
Every existing benchmark and the new nonlinear and staged work were run on the same build: 88 benchmark
models, 70 nonlinear static, fiber-wall, fiber-hinge and direct-integration packages, and 6 direct-integration
models worked out by independent scripts, every compared value within its tolerance. Construction stages,
the cases after them, cases on cracked floors, large displacements and fast modal histories are checked against hand
calculations or models of the same structure written another way. Folders streamed during the run, and runs stopped
and resumed, match uninterrupted runs byte for byte. The automatic tests passed on that build too: about 2,000 of the
solver, the mesher, the converter and the command line, more than 1,800 of the app's code, about 60 of the desktop
program, and more than 320 that click through the app, some of them in the web version.

### Upgrading from 0.3.0
- **File formats 2–5 and older files:** models that use the new features save with `"version"` set to the
  lowest format that covers them (2 for gaps/hooks/one-sided springs, 3 for pushover/buckling/modal sets/
  modal histories, 4 for cracking opt-in, 5 for nonlinear materials, hinges, fiber elements, direct
  histories, fast modal histories, large displacements, and construction stages). Older model files
  (format 1 or without a `version` field) open unchanged. A file whose `version` is higher than 5, or that
  uses a field belonging to a higher format than its declared `version`, is refused with a message naming
  the field.
- **Cracked floor opt-in (format 4):** in format 4 and above, a floor or beam without `"cracking": true` is
  not cracked. Older files keep their previous meaning (missing marks are read as cracked); opening one in
  the app marks those floors and beams `"cracking": true` so re-saving preserves results.
- **Frame results at other places:** a beam without output stations of its own now reports its results at most 0.5 m
  (24 in) apart, a column or brace at 3 stations. Before, every element had 11 stations, and the setting counted for
  cracked floors only. Tables and largest values can differ for this reason alone; for more places give the frame its
  own stations (**Assign > Frame Assignments > Frame Output Stations…**).
- **Saved results need a new run:** results folders saved by 0.3.0 or by a test version of 0.4.0 are not reused: the
  model opens without results. Run the analysis again (F5) to generate results for this version.

### Corrected
- A point force exactly at the lower end of a frame with a nonprismatic section was lost in 0.3.0. Corrected.
- Text files exported by 0.3.0 held the point and partial loads of frames given from their upper or right end at the wrong
  place, and their loads along local axes 1 and 3 with the wrong sign. Corrected.
- A model with cracked floors, a case set not to run and a combination of that case with a cracked one was refused as a
  whole. The combination is now left out and named. Corrected.
- A picture or an exported animation wrote a value of several lines on one line. Corrected.
- Floors, walls and beams that touch, drawn with coordinates rounded to 0.1 mm, could come apart in the mesh without a
  message, at some angles in plan. Corrected: points less than 0.14 mm apart are now one point of the mesh. Models
  drawn at an angle to the axes with coordinates rounded to about 0.1 or 1 mm can change: most by less than 0.3 % in
  the deflection, a few much, where the largest deflection was up to 61 % too large or a support's force up to 65 %
  off. With coordinates to full digits nothing changes, or at most 0.02 % with the *Rectangular* floor mesh.
- A column, support or load on the second of two joints drawn that near to each other was lost to the floor there. Corrected:
  the two are now tied rigidly, with a note. Two joints at exactly one place are not tied; a warning names them when a
  support or a spring stands on the second.
- Floors, walls and frames that lie up to 2 mm apart (coordinates rounded to 1 mm) stayed unconnected without a message. A
  warning now says at how many places, and names the first one.
  - They are not connected. With coordinates rounded to 1 mm, 49 of 100 test plans at an angle to the axes lie apart in
    places; with 0.1 mm or finer, objects that touch hold together.
- A wall drawn in one piece over several stories is not connected to the floors between its ends, unless a beam or an
  opening's edge runs along the wall there, in 0.3.0 too. There was no message; a warning now names the wall and the floor.
  - To connect them, divide the wall at the floors.
  - The same rule holds for a column in one piece through a floor and for a beam through a wall, without a message: divide
    them there.
  - An area set to no mesh takes no joints inside it: a wall that stands inside such a floor stays unconnected without a
    message, also when it is divided there. Mesh the floor.
- With the *Rectangular* floor mesh, a piece of a floor (up to 2.3 m² in the test plans) could be missing without a message
  where two lines nearly meet, or the floor was refused ("the face is too thin to mesh"). Corrected.
- A sound frame could be taken for an unstable structure, in 0.3.0 too, where a joint or a hinge that no floor or wall
  holds lies on a beam or column inside its rigid end zone, or at the zone's edge, with a rigid zone factor of 1 or just
  below. The run stopped, or it went on with the warning "the structure is unstable", or only "Ill-conditioned
  stiffness", and gave displacements up to 100 % too small. Nonlinear cases and histories could be wrong by tens of
  percent, also with the warnings "stopped at load level" or "the reactions do not balance the loads". Corrected. Linear
  cases without a warning were right to 0.1 % and can change by as much; the two floors tried were not affected.
  - A pushover of a frame with very short zones can take many steps or stop early, with a warning.
- The warning about an unstable structure now says that the results of the whole structure can be wrong, not only near the
  joints it names. The one about ill-conditioned stiffness now says that results can be off by several percent, also far
  from the joint it names.
- A pushover of an L-shaped column with a fiber hinge can use up its 1000 steps and stop early, with a
  warning, while *Events* in its load case is on (the default). With *Events* off it reaches its end.
- The form of the acceptance checks takes only what the analysis takes: a strength factor phi of at most 1, a pier only at
  a story where it has a wall or a column, and a whole number for a frame's station; what was no number became station 0.
  It now also offers the stories of a model drawn in the app. Corrected.
- A load combination renamed in the app kept its old name in the acceptance checks, and a combination or load case in the
  design of the cracked beams' and floors' bars; a deleted one stayed there too. A rename now reaches every place, and what
  such a place needs is not deleted. Corrected.
- *Apply* in a definitions window with nothing changed could change the model: a ground motion without a unit was then read
  in g, a material got a second elastic constant beside the one it gave, and a section given by its shape, the cracking
  settings and restraints were written anew. It now writes only what was changed there. Corrected.
- Contours were drawn in lighter colours than the legend showed, in the view and in pictures. They now have the legend's.
  Corrected.
- The load form refused a load off the frame with the frame's length in metres and without a unit, in feet too. The message
  now gives the limits as typed. Corrected.
- A disk that got full during an analysis was reported as an invalid model, in the app only after the whole computation.
  The message now says that the disk is full, and the run ends at once. Corrected.
- When another model was opened while an analysis ran (desktop app), the end of the run replaced that model's results: its
  tables and diagrams then read the values of the first model. A run's results are now kept only for its own model.
  Corrected.
- Saving results could fail, and lose those saved before, when one of their files was in use for a moment (desktop app). Now the
  old results stay until the new ones are whole; if a file stays in use, OSAB says so and keeps both. The model file is
  replaced as a whole too. Corrected.
- When another window replaced the saved results of a model, a window that showed them went on with values of the new ones. It
  now says that the results were replaced and asks to open the file again. Corrected.
- Automatic earthquake and wind loads with a wrong or missing setting (R, Ie, Fa, Fv, a period, a damping ratio or a factor of 0 or
  less, no settings at all) ran without a message and gave other loads. The run now stops before the analysis with a message
  that names the load pattern and the setting. A load pattern that nothing uses is not looked at.
- An empty design spectrum in an automatic earthquake load ended the program with an internal error, and a negative damping
  ratio across the wind gave no usable loads. Both are now refused with a message.
- Eccentricity overwrites and exposure widths of a story or a diaphragm that the model no longer has were left out without a
  word. The run's notes now name them; when none of a pattern's rows fits, the run stops and says so.
- The windows of the automatic loads now refuse an exposure width or a user load's eccentricity below 0 and a top story
  that is not above the bottom one.
- Several menu paths and hints in the help and the app named menus that are called differently. Corrected.

## 0.3.0

*Released 2026-12-03.*

The third release, mostly on the inside. OSAB is now made of parts with stated interfaces (the solver, the mesh step,
the runs, the design rules and the text model converter), so new elements, meshers, load codes and file formats can
be added without touching the rest; the code is easier to read; and a set of fixes found on the way. The analysis
gives the same results as 0.2.0, number for number, except where a fix below says otherwise. Model files from 0.2.0
open as they are; saved results need a new run (see *Upgrading from 0.2.0*).

### Downloads
The same kinds of files as 0.2.0: the Windows installer (`OSAB_0.3.0_x64-setup.exe`) and portable app
(`OSAB-portable.exe`), the command-line tool for Linux and Windows, and the web demo at
https://www.gifariz.com/osab/.

### For developers and scripts
- **The crates:** `osab-solver` (the analysis model, load cases, results), `osab-mesh` (the mesh step),
  `osab-engine` (a run: the mesh step, then the solver; results folders; the JSON commands), `osab-design` (the
  concrete rules cracked floor cases use) and `osab-convert` (text model import and export). The desktop app, the
  command line and the web build send the same commands to the same code.
- **[docs/EXTENDING.md](EXTENDING.md):** how to add a mesher, an element, a lateral load code or a text format, and
  why a design code cannot be added yet. Its examples are copied from working tests, and a test checks that they stay
  so.
- **The model file as a JSON Schema** ([docs/model.schema.json](model.schema.json)) beside
  [docs/MODEL_FORMAT.md](MODEL_FORMAT.md), which now also says how the file is read and written (ids, defaults,
  `null`, field names). The format is still **1**.
- **Readable code:** each main file says at its top what it does and how it connects to the others; the longest
  functions of the mesh step and the solver are cut into named steps.
- **How this was checked:** every step of the restructuring was run against the step before on 357 models
  and on real buildings,
  and gave identical files byte for byte; whole runs take the same time or less than before the restructuring.

### The equilibrium check
- Each joint's and each element's left-over force is judged beyond its own round-off, so large or stiff models are
  no longer flagged for round-off alone; a structure that is really out of balance is still flagged. The run's
  message and the side panel judge the numbers beyond round-off, and say how much the internal forces amplify the
  loads when that is above 2.8e8. Results saved by 0.2.0 are judged on their plain numbers.

### Examples
- **A twisting tower** (File > Open Example, the web demo's first model, and `examples/twisting_tower.osab`): a
  15-story oval tower turning 4 degrees a story on sloped round columns, with a walled core and a podium; checked on
  78,200 values.

### Fixes
- **Link forces in the desktop app:** on a model with links, the link force diagrams and the link forces table were
  empty. They are shown.
- **Results worked out later for seismic loads with the period from the modes** (`"period": "program"`): asking for
  frame, shell, story or pier results of such a case, or of a combination using it, was refused ("the period from
  the modes needs a modal case"). They are worked out.
- **A results folder saved by the app and read by the command line** (`osab results ... get`) could put numbers in
  the wrong fields. Each value is read back into its own field.
- **Shells warped by less than a millionth of their size** strained a little under a rigid rotation (their forces
  slightly off, the equilibrium a little unbalanced). They are built like every other warped shell.
- **A section's shear-centre offset** (`shear_centre_offset`) was dropped when the app opened a file, and a file in
  other units with one was refused. It is kept and converted like other lengths.
- **The app's editing:**
  - typing a coordinate with several joints selected moved only the first; it moves all of them, in one undo step;
  - after a joint move that reversed a member, a late reply could undo an edit made meanwhile; it is discarded;
  - in a file without stored story levels, story edits made in Story Data were not saved; they are;
  - renaming or deleting a story at the end of a grid system's story range left the range on the old name; the
    range follows the rename, and a deleted story's limit goes back to the default;
  - a new general grid line ended at 6 in the display unit (6 mm in mm); it ends at 6 m;
  - a contour range of your own kept its numbers when the display units changed; they are converted;
  - the importance factor Ie of code seismic settings could be left empty; it is required.
- **Text import and export:**
  - a SAFE text model (.f2k) whose Quick reinforcement face had a bar size without a spacing (or the reverse) lost
    those bars silently, and its cracked case ran on the minimum ratio; the report names each missing or wrong value,
    and the case stays the linear sum of its loads;
  - the weight per length of a section no frame uses was left out of an exported file without a line in the report;
    it is listed under *Not written*;
  - on the command line, `--stories` when writing an ETABS text model (.e2k) stopped the export for an
    unknown story and was otherwise ignored silently; the export writes every story and the report says so.
- Three error messages had a long run of spaces in the middle of the sentence (the wind response's procedure, the
  frames' solid / gross area ratio, a Linear Add of a multi-step case).

### Upgrading from 0.2.0
- **Model files open unchanged** (file format 1, the same as 0.2.0).
- **Saved results need a new run:** results made by another version are not used. The app opens the model without
  its results; run the analysis again (F5). On the command line, `osab results` refuses such a folder with a
  message.
- **Results that can change** from 0.2.0's:
  - shells warped by less than a millionth of their size (see *Fixes*): their forces move very slightly (the
    benchmarks are unchanged);
  - frames at cardinal point 11 on a section with a shear-centre offset, run in the app (the offset is now kept);
  - an imported cracked case with an incomplete Quick reinforcement face runs linear;
  - the equilibrium check's verdict, on models flagged before for round-off only.

## 0.2.0

*Released 2026-11-30.*

The second release. Models now come in and go out as text model files, the codes' seismic and wind loads are
worked out for you, floors can be analysed cracked, and large models run in less time and memory. Model files
from 0.1.0 open as they are; saved results need a new run (see *Upgrading from 0.1.0*).

### Downloads
The same kinds of files as 0.1.0: the Windows installer (`OSAB_0.2.0_x64-setup.exe`) and portable app (now
simply `OSAB-portable.exe`), the command-line tool for Linux and Windows, and the web demo at
https://www.gifariz.com/osab/.

### Importing and exporting models
- **File > Import…** reads an ETABS text model (.e2k) or a SAFE text model (.f2k). A report opens first: what was
  left out (*Unknown*, *Not converted*) on top, then the checks and notes; **Open model** opens it as a new `.osab`
  file (the text file is not changed). **Save report…** keeps the report.
- **File > Export…** writes the model in either format; a SAFE text model (.f2k) takes the stories you choose,
  each as a floor with the columns and walls below and above it. The report lists what the file could not hold (*Not
  written*).
- Read and written: stories and grids, materials (orthotropic too), frame sections (nonprismatic too), floors,
  walls, decks, openings, springs, links, diaphragms, groups, pier and spandrel labels, mesh options, loads and
  load patterns (the automatic seismic and wind codes OSAB has, below), load cases (static, modal,
  response spectrum, P-Delta, cracked floor cases) and combinations.
- A text model with several towers is read as one model, its towers' stories merged by level (the report says so).
- Command line: `osab import model.e2k -o model.osab [--report r.json] [--strict]` and
  `osab export model.osab --to e2k|f2k [--stories S1,S2]`. `--crack-setup` on import sets a model up for
  cracked floor deflections (each change listed in the report).

### Loads
- **Automatic seismic loads** (equivalent lateral force) on Seismic patterns: ASCE 7-16, ASCE 7-22 (Method 1 from a
  spectrum, or Method 2) and KDS 41 17 00. The period approximate, from the modal case or given; eccentricity by a
  ratio, or by a distance per story and diaphragm (*Eccentricity overwrites*); several directions (X, X+e, X-e ...)
  in one pattern, one step each. The run's notes give T, Cs, W and V.
- **Automatic wind loads** on Wind patterns: ASCE 7-16 and ASCE 7-22 (on the diaphragms or on areas with pressure
  coefficients; one of the four load cases or all twelve) and KDS 41 12 00 (rigid and flexible buildings, the
  general and the simplified procedure, high-rise across-wind and torsional loads, open structures from their frame
  members, and the wind response for serviceability: displacements and accelerations per story, in **Display >
  Tables > Wind Response**). Where OSAB's rules differ from the KDS code's text,
  the user guide lists the differences.
- **What a run applied:** **Display > Tables > Automatic Lateral Loads** and **Display > Automatic Lateral Loads**
  give each case's story forces from the code patterns, per pattern, story and diaphragm.
- **User seismic loads** (story forces you give) besides user wind loads; both can hold several load sets, one step
  each. On semi-rigid floors a further choice: spread by mass, the moment about the centre of mass as joint moments.
- **Code spectrum functions** ASCE 7-22 and KDS 41 17 00, besides ASCE 7-16 and your own tables.
- **Multi-step load cases:** a pattern with several directions or load sets gives one result per step (*WX (step
  1)*, *WX (step 2)*), and combinations take the steps: Linear Add step by step, Envelope over every step, SRSS of
  each item's largest value over its steps. A joint load can be given to one step only.
- **Shell load sets:** a floor use (OFFICE: SDL 1.5, LL 2.4 kN/m²) named once in **Define > Shell Load Sets** and
  given to floors with **Assign > Shell Load Set**.
- **Notional load patterns** (a ratio of another pattern's vertical loads, along X or Y), from text models and model
  files.

### Modelling
- **Partly fixed links:** linear links with each direction fixed, a spring or free, and shear distances (**Define >
  Link Properties**), e.g. an expansion joint. Their forces are reported, in the fixed directions too.
- **Nonprismatic frame sections** (tapered, haunched) from segments of other sections, in **Define > Frame
  Sections**; drawn tapered in the extruded view.
- **Orthotropic materials** (timber, corrugated plates) in the model file; floors and walls take the moduli in their
  local axes, frames e1 and g12.
- **Joint diaphragms:** a joint takes its floors' diaphragm (also a joint lying on or inside such a floor), is kept
  out of it (*Disconnect*, e.g. where a ramp meets the floor) or names one.
- **Automatic stiff zones** over column tops and wall tops in floors (a checkbox on the frame or wall section).
- **Frame output stations** (**Assign > Frame Output Stations**).
- A frame of a model file released at both ends into a mechanism (e.g. torsion free at both ends) is accepted and
  carries nothing in that component.
- Composite sections can give their own weight per length.
- **Vertical loads only, every level** (Analyze > Analysis Options): a building's floors under gravity with nothing
  swaying, for floor deflections.
- Warped floors and walls with more than 4 corners are meshed (they were refused).
- **General floor mesh:** on irregular regions no element edge is longer than 1.1 times the set size (a mesh
  warning names any area where one is left), so such floors get more elements.

### Cracked floor deflections (new)
- A load case can be **cracked**: floors and concrete beams take a reduced bending stiffness where the moment
  cracks them (effective moment of inertia from the bars, the cracking moment and the in-plane force), and the case
  is analysed again until the deflections settle (over the whole model, story by story, by element, or strictly).
- Bars: the minimum, the bars you give, or bars OSAB designs from chosen combinations (floors by Wood-Armer and
  ACI 318-14 flexure; beams with the pattern live load). Options: rigid vertical elements (columns and walls not
  shortening), a torsion factor for concrete beams (**Options > Beam Torsion**), floors left out of cracking
  (**Assign > Floor Cracking**).
- **Analyze > Cracking Settings**; results: the cracked factors and the designed bars as contours, and **Display >
  Tables > Designed Beam Bars**. Several cracked cases run side by side as far as the memory allows.
- Checked on test floors (the number of analyses, factors and deflections) and on test beams and their designed
  bars.

### Analysis and results
- **Results on request:** a run works out the main results (displacements, reactions, equilibrium) and keeps a
  results folder; frame, shell, story and pier results are worked out the first time a view or table shows them,
  then kept (**Options > Preferences**; **Analyze > Delete Results Worked Out After the Run** frees the space).
  Command line: `osab solve model.osab -o model.results`, then `osab results model.results list | get | make`.
- **Diaphragm Center of Mass Displacements** per story and case (and per mode), and **Diaphragm Accelerations** of
  response spectrum cases.
- **Shell stresses** at the top and bottom faces (S11, S22, S12, principal and von Mises) and transverse shear
  stresses.
- **Modal case:** a P-Delta load above a buckling load no longer stops it: parts that buckle without mass are named
  in a warning, buckling shapes with mass are modes with negative periods, and a spectrum case using them warns
  with their share of the mass. A block of vectors too narrow for many close modes starts again with more.
- **P-Delta** that does not converge no longer stops the run: the best iterate within 10 % is used with a warning,
  else the case runs without P-Delta. Infinite or NaN results always fail the equilibrium check.
- **Unstable joints** are named in a warning, highlighted in the view and listed in **Display > Tables > Unstable
  Joints**; **Analyze > Analysis Options** can stop the run instead.
- **The equilibrium check** judges forces and moments against the size of the loads and reactions, about the
  joints that carry them: torsion-only cases far from the origin are no longer marked.
- A results folder carries check sums: a damaged file is named in an error, never read as results.

### Large models
- **The run plans itself around the free memory:** when the fastest way does not fit, it keeps the values for
  combinations with a maximum and a minimum in a temporary file, then solves fewer load cases at a time, then
  factorizes on fewer threads; the results are the same and a message says what was changed. `osab mesh model.osab
  --estimate` gives the estimate and the plan without running, and Check Model shows the memory a run needs.
  Measured: a model of 580,000 equations with 106 combinations, which 0.1.0 stopped at 25.7 GB needed, runs in about
  12 GB.
- **A second equation order** (nested dissection), kept when it means less work: on two large buildings the
  factorization's work fell to 29 and 40 % (on one its time to a third) and the factorized stiffness was 24 and 43 %
  smaller. The choice depends on the model alone, so results are the same on every computer.
- **Results on request:** on two large models a run writing the main results only took a fifth to a quarter of the
  time of one writing every result to one file (command line), and wrote about a thirtieth as much.
- **Faster modal case:** modes that have settled are locked (on one large building a quarter less time, the same
  periods).
- **Faster floor meshing** at fine sizes (the speed-up changed no mesh): an irregular benchmark floor at a 16 mm
  size in 14 s instead of 105 s.

### The app
- **File > New Model** in three steps: saved defaults or another model's settings, then quick templates (grid
  only, steel deck, staggered truss, flat slab, waffle and ribbed slabs).
- **Stories and grid in one window** (Define > Story Data, Edit > Edit Grid), with reference planes, further grid
  systems (origin, rotation, story range) and general grid lines.
- **Several views** side by side or as tabs (View > Add View); menu windows stay open together while you work in
  the view; side panel panes stacked, as tabs or in windows of their own; toolbars with icons.
- **Editing:** Edit > Divide Frames, Merge Frames, Divide Areas (four ways) and Merge Floor Areas; box selection
  (Shift + box deselects); Draw > Snap Options; right-click menus on objects and in the view; drag a material or
  section onto the view to assign it; Delete Unused in the property lists.
- **Display:** plans show the columns and walls of the story below; supports as small 3D figures; graphics sizes in
  Options > Preferences; contours in colour bands with a range of your own; area contours on the deformed shape.
- **Model files in other units** (lb-in, kip-ft, N-mm ...) open into the app's units.
- **Check Model** shows a model the analysis refuses as an error, with the solver's message; a refused run keeps its
  message in the Results pane.

### Fixes
- **One-way Membrane floors** (*Use special one-way load distribution*) with their local axis at 90, 180 or 270
  degrees passed on only part of their load (as little as three quarters), with no message. Each floor now passes
  on its whole load.
- **Drawings of real buildings mesh more cleanly:**
  - mesh points closer than 1 mm are merged (no more sliver elements), joints that must both stay are tied
    exactly;
  - frames are split at joints within 1 mm of their line, and a frame end within 1 mm, or within 7e-4 of the other
    member's length, of a member's line is framed into it;
  - walls and beams inside a floor that touch nothing else are joined to the floor's mesh;
  - Membrane floors are never refused for panel cutting (a panel that stays not convex becomes triangles, with a
    note);
  - 4-corner areas warped by no more than 1 mm are meshed;
  - an area not meshed lying over a meshed one is analysed in full, with a note (it was refused);
  - frame loads reaching past the frame's end by rounding are cut at the end, with a note;
  - end offsets longer than a short frame are shortened to fit it, with a note, instead of stopping the run;
  - an area set to no mesh that cannot be one element (more than 4 corners, or a corner of 180° or more) is meshed,
    with a note.
- **Joints held only by a Membrane floor:** a loaded direction nothing else stiffens, or a rotation only a floor
  holds (every member released for moment there), gets the floor's very small plate stiffness instead of a refused
  run or an unstable-structure warning; a note or warning lists the joints.
- **Edge ties:** a joint a little off an area's edge is tied to it through a rigid arm (rigid motions cost nothing);
  the tie distance is a tenth of the model's merge tolerance (0.1 mm by default); hidden ties next to an edge's end
  no longer get an extreme stiffness.
- **Fewer lost digits** where joints sit about a millimetre apart; the warning names the stiffest element at the
  joint, and the lost-digits note appears from 12 digits.
- **Frame-to-wall springs on twisted walls** cost nothing for a rigid motion (an unbalance of a few 1e-4 of the
  applied moment is gone).
- **Leaning frames:** a frame off vertical by less than the vertical limit keeps balanced end forces (its answer no
  longer jumps at the limit).
- **Models far from the origin** (survey coordinates): diaphragms and story levels are judged within a tolerance of
  the structure's size, so such a model is no longer refused.
- **Story drifts:** a joint that nothing reaches, or a frame's foot above the level below, no longer pairs in a drift.
- The command line read about a quarter of 17-digit numbers one bit off (the app did not): both now read every
  number exactly, so the command line and the app give the same results.
- No more element-shape warnings after a run (the guidelines are in the user guide).

### Upgrading from 0.1.0
- **Model files open unchanged** (file format 1, the same as 0.1.0). Every benchmark model file of 0.1.0 is
  unchanged and runs; their reference results are unchanged but one irregular floor's, remade for its finer mesh.
- **Saved results need a new run:** the results folder has a new format, and results made by another version are
  not used. The app opens the model without its results; run the analysis again (F5). On the command line,
  `osab results` refuses such a folder with a message.
- **Results that can change** from 0.1.0's:
  - one-way Membrane floors with their local axis at 90, 180 or 270 degrees now carry their whole load (see
    *Fixes*): check models that have them;
  - irregular regions of a General floor mesh get a finer mesh (no element edge longer than 1.1 times the set size),
    so values there move a little;
  - untidy drawings (joints, frame ends or edges up to a few millimetres apart, joints on or inside floors with a
    diaphragm) follow the meshing rules above, so local results there can change;
  - where the second equation order is chosen (large models), results move in their last digits (rounding).

## 0.1.0

The first public release of OSAB (Open Structural Analysis for Buildings): a free structural analysis app for
buildings, with a desktop app for Windows, a web demo and a command-line tool.

### Downloads
- **Windows desktop app:** `OSAB_0.1.0_x64-setup.exe` (installer; `.osab` files then open with a double-click), or
  `OSAB_0.1.0_x64_portable.exe` (no installation: put it anywhere and run it; needs Microsoft Edge WebView2, which
  Windows 10 and 11 have). Windows may warn about an unknown publisher on
  the first run (the installer is not code-signed yet): choose *More info > Run anyway*.
- **Command-line tool** (for scripts and servers): `osab-cli-linux-x86_64` (Linux x86_64, one file, any distribution;
  rename it to `osab`) and `osab-cli-windows-x86_64.exe` (Windows; rename it to `osab.exe`). See *For scripts and servers* in the README.
- **Web demo:** https://www.gifariz.com/osab/ (nothing to install; models up to 8,000 analysis joints).

### What it does
- **Modelling:** frames and trusses (sections from shapes or a steel list, releases, end offsets, insertion points,
  property modifiers), floors and walls (thin and thick shells, membrane floors, openings), joint, line and area
  springs, rigid links, rigid and semi-rigid diaphragms, stories, groups, pier and spandrel labels.
- **Meshing:** automatic floor and wall meshes (general or rectangular, finer near openings and corners), stored
  meshes, areas kept as one element.
- **Loads:** load patterns (joint, frame and area loads, self-weight, user wind loads), load cases and load
  combinations (linear add, envelope, SRSS).
- **Analysis:** linear static, P-Delta (from the mass or iteratively from loads), modal analysis (Eigen or Ritz
  vectors), response spectrum cases (user functions or ASCE 7-16; CQC, SRSS, absolute; directional rules,
  eccentricity).
- **Results:** displacements, reactions, frame, link and shell forces, base reactions, story drifts and forces,
  pier and spandrel forces, centres of mass and rigidity, modal periods, mass ratios and load participation;
  deformed shapes, force diagrams and contours, tables, export to Excel and CSV.
- **Files:** models are `.osab` files (JSON inside, described in docs/MODEL_FORMAT.md); double-clicking one opens
  it in the desktop app. Results are saved next to the model and reopen without a new run.

### Large and untidy models
Tried on real building models of up to about 64,000 joints and 63,000 shells (analysed in about 7 minutes on a
12-core PC with 32 GB of memory):
- **Warnings instead of refusals:** an unstable model (a part not held, or a mechanism) runs with a tiny
  stiffness in each such direction, and the messages list them; a combination with no load cases, or a user
  wind load at a story where its diaphragm has no joints, is left out with a warning.
- **The modal case** holds the unstable directions, retries its completeness check, ends with a warning when its
  iterations stop improving, and if it still fails, the other cases keep their results.
- **Memory:** before the heavy part of a run, OSAB estimates the memory it needs and stops with a clear message
  (or runs anyway, if you choose) instead of making the computer stop answering.
- **Speed:** the solver uses every processor core (the command line too; `--threads N` for fewer).

### Verification
Every feature is checked on benchmark models against hand calculations and OpenSees. The table is in docs/VERIFICATION.md; where each modeling rule comes from is in docs/SOURCES.md.

### Licence
Apache License 2.0. OSAB is a tool for engineers: the engineer using it is responsible for the model, for checking
its results and for the design decisions made with them.
