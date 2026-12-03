# Release notes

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
- **How this was checked:** every step of the restructuring was run against the step before on 357 models (the
  benchmarks and probe models made for it, results, results folders, the mesh, the converter) and on real buildings,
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
- Checked by analysing the exported files in the programs that read them: on the benchmarks that export with
  nothing left out their results equal OSAB's, except three written as a SAFE text model (.f2k), whose walls and
  membrane floor loads are meshed and passed on that program's own way (their base reactions equal).

### Loads
- **Automatic seismic loads** (equivalent lateral force) on Seismic patterns: ASCE 7-16, ASCE 7-22 (Method 1 from a
  spectrum, or Method 2) and KDS 41 17 00. The period approximate, from the modal case or given; eccentricity by a
  ratio, or by a distance per story and diaphragm (*Eccentricity overwrites*); several directions (X, X+e, X-e ...)
  in one pattern, one step each. The run's notes give T, Cs, W and V.
- **Automatic wind loads** on Wind patterns: ASCE 7-16 and ASCE 7-22 (on the diaphragms or on areas with pressure
  coefficients; one of the four load cases or all twelve) and KDS 41 12 00 (rigid and flexible buildings, the
  general and the simplified procedure, high-rise across-wind and torsional loads, open structures from their frame
  members, and the wind response for serviceability: displacements and accelerations per story, in **Display >
  Tables > Wind Response**). Where the reference results OSAB is checked against differ from the KDS code's text,
  the user guide lists the differences and which one OSAB follows.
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
- Checked against reference results on probe floors (the same number of analyses, factors and deflections within
  1e-6) and on probe beams and their designed bars (within about 1e-3).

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
- **Command-line tool** (for scripts, servers and agents): `osab-cli-linux-x86_64` (Linux x86_64, one file, any distribution;
  rename it to `osab`) and `osab-cli-windows-x86_64.exe` (Windows; rename it to `osab.exe`). See *For scripts and agents* in the README.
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
Every feature is checked on benchmark models against hand calculations and OpenSees, and against a commercial
program. The table is in docs/VERIFICATION.md; where each modeling rule comes from is in docs/SOURCES.md.

### Licence
Apache License 2.0. OSAB is a tool for engineers: the engineer using it is responsible for the model, for checking
its results and for the design decisions made with them.
