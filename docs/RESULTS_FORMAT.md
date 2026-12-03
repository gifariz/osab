# OSAB results formats

`osab solve building.osab -o results.json` writes a single JSON document. With
`-o building.results` it writes a folder from which individual cases and kinds can be read or
worked out later. The desktop app saves that same folder beside the drawing and adds its window
summary. A client reading a folder starts with `index.json`. A client receiving values from the app
starts with the window summary and the requested kind. [Input file format](MODEL_FORMAT.md)

## Results folder, format 8

| File | Contents |
|---|---|
| `index.json` | Folder version, engine string, input fingerprint, joint count, ordered case entries and mode count. Written last when a run finishes. |
| `model.json` | The run's input serialized by the Rust model writer. Used to reconstruct the analysis for later requests. |
| `summary.json` | Run-level JSON results with the case value arrays cleared. Case heads retain identity, step, spectrum flag, equilibrium, base reaction, lateral loads and wind response when present. Modal rows retain their metadata with empty shape arrays. |
| `joints.json`, `u.bin` | Ordered array of analysis joint IDs and one displacement record per case entry. Each case supplies the same ordered joints. The writer creates an empty `u.bin` if it receives zero cases. |
| `modes.bin` | One record per mode in the order of `summary.modal.modes`, when shapes were saved. |
| `torques.json`, `torques.bin` | During a spectrum run with eccentricity, the saved spectrum case IDs and matching displacement records under their torques. |
| `pdelta.bin` | Frame axial forces and joint displacements under the P-Delta load, when that state is saved. |
| `plated.json` | Array of zero-based analysis joint indices whose floors received plate stiffness during the run. Written when nonempty. |
| `<kind>.bin`, `<kind>.idx` | The stored blocks for a result kind and their byte ranges. Created as blocks are written. |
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
model, clear `gui` and `not_run`, and serialize it using the Rust writer's pretty UTF-8 JSON, with
its field order, default omissions and number spellings and no trailing newline. Starting at
`0xcbf29ce484222325`, XOR each byte into the hash and multiply by `0x100000001b3` modulo 2⁶⁴
(FNV-1a). Whitespace in the original input is immaterial.

`joints` and `modes` are counts. `cases` is an array. Its zero-based position is the case number in
all binary files. Each entry has a string `id` and may carry `combination` (`linear-add`, `envelope`
or `srss`), `step` (a one-based integer, `"max"` or `"min"`), `spectrum: true` and `cracked: true`.
The writer omits absent optionals and false flags. For an ID with several entries, select the step as
well, for example `osab results building.results get --case ENV --step max --kind frames`.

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
| 1 | `primary` | `reactions`, `links`, `equilibrium`, `base_reaction`. Optional `cracked`, `cracked_beams` and `wind_response`. Both `equilibrium` and `base_reaction` can be null. `get` joins the displacements from `u.bin` with their joint IDs. |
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
- frame forces (`frames`, one entry per frame object, identified by `element`). The default layout
  has 11 evenly spaced stations on the clear length of each element. An interior point load has
  left and right station values at the same `x`. A split frame carries the stations of its pieces
  in order. With end offsets
  `[i,j]`, the first and last station coordinates are `i` and `length - j`. Each station gives
  `x, P, V2, V3, T, M2, M3` and the three displacements described below.
- the displacement of the member axis at each station (`ux, uy, uz`, global), including the deflection
  caused by frame loads and shear deformation, for drawing the deformed shape. It equals the node
  displacements of the same member split at its stations;
- `links`: the force in every rigid link, with the same fields as frames (`element` holds the link id;
  local axes by the member rule with angle 0, end order by the end-order rule; P, V2, V3, T are constant
  along a link, M2 and M3 linear). Links form trees, so each link's force follows from equilibrium of the
  part of the rigid body beyond it. A linear link gives its springs' forces f = k δ (none in a fixed or
  free direction): P, V2, V3, T the U1, U2, U3, R1 forces, and at a distance d from end j
  M2 = f(R2) + V3 (d - dj3), M3 = f(R3) + V2 (d - dj2);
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
  `frames` (elements and frame pieces with their `parent` object and `nodes`), `edge_constraints`;
- `shells` (when there are areas): per shell element `element` and its `area` (the parent object),
  `nodes` as analysed, `axes` (local 1, 2, 3), and `corners`: `F11 F22 F12 M11 M22 M12 V13 V23` at each
  corner joint. Computed at the 2 x 2 Gauss points and extrapolated to
  the corners, not averaged with neighbouring elements. Checked on single elements and the shell benchmarks;
- each member's local axes as analysed (`axes`: unit vectors of local 1, 2 and 3 in global coordinates);
- `equilibrium`: `applied` and `reactions` resultants about the origin, `relative_error`
  (|applied + reactions| using support reactions and spring forces only, with the moments taken about the middle of the
  model; forces relative to the sizes of the forces summed, moments to the sizes of the moments summed, so a case loaded
  only by a torque or a couple is measured the same way wherever the model lies) and `residual` (largest out-of-balance
  force or moment at a free DOF, relative to the same scales). The check uses
  `error_beyond_roundoff` and `residual_beyond_roundoff`, which allow for local round-off.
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
  the two. Inside a Linear Add or an Envelope an SRSS counts as +R and -R. Frame stations are the union of
  the parts' stations.

**Spectrum cases** (checked in B63 and B64) come after the load cases, with `"spectrum": true`: every value
is a size (positive), worked out for each mode and combined over the modes and the loads on its own, so
values need not belong together (a maximum M3 and a maximum V2 may come from different modes). Frame
stations: equally spaced plus both sides of every load case's point loads (so each combination finds its
own stations among them). No `equilibrium`.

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
`bottom`, `top` (centroids); `spandrel_sections`: `story`, `spandrel`, `left`, `right`. The rules and the
reference checks: docs/phases/PIER_SPANDREL_PLAN.md. B67.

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
