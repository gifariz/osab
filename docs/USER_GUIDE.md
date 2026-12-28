# OSAB user guide: model a portal frame, a slab and a wall

OSAB works in four steps: draw on a grid, assign properties, run, look at results.
Z is up. Values are shown and typed in the model's display units (see *Units* below); the examples here
use SI. Sections 1-5 model a portal frame (5b adds load combinations); section 6 adds slabs and walls;
section 7 adds nonlinear plastic analysis, fiber walls, direct time history, acceptance checks and the run log.
The app speaks English and Indonesian (**Options > Preferences > Language**) and has light and dark
themes (**Options > Preferences > Theme**: light by default, or dark, or *Same as Windows*).
**File > Open Example…** opens four finished models (a twisting tower on a podium, a portal frame, a slab on
columns, an L-shaped floor on beams) with verified results ([VERIFICATION.md](VERIFICATION.md)); press F5 to run one.
They open with their objects named and labelled as objects you draw are (see *Names and labels* in section 3), and
with what drawn objects get: automatic end offsets, the drawn insertion points and, in a 3D model without diaphragms
of its own, the semi-rigid diaphragm D1 on floors and story joints (the tower has its own rigid D1).

**Help in windows:** a window with explanations has a **?** beside its **×**. It shows or hides the explanations
of every window (the choice is kept); notes about the model or the selection always show. Short labels such as
f11 or I33 show their full name when the pointer rests on them.

**Web demo:** the same app runs in a browser at https://gifariz.com/osab/. Everything stays in
your browser. **Save** downloads the model as an `.osab` file and **Open** loads one from your computer.
The web demo opens with the twisting tower example (15 stories, 4,631 analysis joints). Models of any size open and can be edited and saved
(files up to 200 MB); analysis runs on models up to 8,000 analysis joints (joints plus mesh joints). A run
that takes longer than half a second shows **Running… · Stop** in the status bar. **Help > Web Demo…** shows
the welcome with the examples.

## 1. New model
**File > New Model** takes three steps.
1. **Model Initialization:** *Use saved user default settings* (the display units and material region saved
   earlier), *Use settings from a model file…* (its materials, sections, area sections, load patterns, cases,
   combinations, mass source, modal case, diaphragms and display units; not its objects or loads), or *Use
   built-in settings with* the display units and the region of the default materials (United States: Fy 345 MPa
   steel, 4000 psi concrete; metric: S355 steel, C30/37 concrete). *Save these as my default settings* keeps them
   for the first choice next time.
2. **New Model Quick Templates:** the grid, uniform (number of lines and spacing in X and Y) or custom (spacings
   as text: `6, 4` or `3*4`; Y empty for one frame line), the stories, simple (number, typical and bottom story
   height) or custom (heights as text), and a template: **Blank** (no grid lines), **Grid Only**, **Steel Deck**,
   **Staggered Truss**, **Flat Slab**, **Flat Slab with Perimeter Beams**, **Waffle Slab**, **Two-Way or Ribbed
   Slab** (double-click a template to go on).
3. A template with structure opens its own window: overhangs (the floors past the outer grid lines), the
   sections of columns, beams, secondary beams / ribs / truss diagonals and the floor (steel I sections
   `SteelCol`, `SteelBm` and concrete `ConcCol`, `ConcBm`, `ConcRib` are added for this), secondary beams or ribs
   (direction; most spacing or number per bay), the moment frame type (steel: none, every beam pinned; perimeter;
   every grid line), floor loads (additional dead and live, downward, in the patterns chosen), restraints at the
   base (none, pinned, fixed) and the floor diaphragm (rigid, semi-rigid, none). It makes columns at every grid
   crossing, beams on the grid lines (all, the perimeter only, or none for a flat slab), one floor per bay, the
   secondary beams or ribs (pinned at both ends in steel), and for the staggered truss a story-deep truss in each
   frame along Y on alternate stories (shifted by a story on the next line). Everything is ordinary objects:
   change them as if drawn. For the frame below: Grid Only, custom grid `6` and Y empty, custom story `4`.
**Toolbars**: every button has an icon; **View > Panels > Toolbars** shows or hides each group of buttons and switches the button texts off (icons only), and a group's small ‹ button shrinks it to its active button (› brings the rest back). The choices are kept with the preferences.

Models are always 3D. Click **Elev X-Z** on the toolbar to see the frame line with grid lines A and B and
levels Base and Story1.

**Stories and grid: Define > Story Data or Edit > Edit Grid** open one window: the stories and the
reference planes on the left, the grid on the right. **Stories:** a table of the stories, top down: each story's name and height, and
the base with its elevation (the elevations follow). **+** adds a story above a row (as high as that row;
3 m above the base), **✕** deletes one. When a file has no stored levels, edit the base or add a story
to define its first levels. Existing joints keep their elevations. On later edits, **OK** moves the
structure with its stories in one undo step.

- every object belongs to a story: a joint to the lowest level at or above it (below the base to the
  base, above the top level to the top story); a frame or area to the story of its highest joint (a
  column to the level at its top);
- every joint keeps its distance to its own story's level, so columns and walls stretch with their
  story's height, a joint between levels keeps its distance below the level above, and everything above
  a story that grows moves up; a new story moves what is above it up by its height;
- loads along frames keep their place as a fraction of the length (a load at mid-height stays there);
- deleting a story deletes its structure (its columns, walls, braces, the beams and floors at its level;
  the dialog says how many objects first); the story above grows to cover it, so the levels above stay,
  and its columns reach down to the story below. User wind loads on a deleted story go; renamed stories
  keep their wind loads. In the code patterns (ASCE 7-16, ASCE 7-22, KDS 41 17 00) a renamed story keeps its place
  in the story range and the wind widths; a range ending at a deleted story goes back to the default, and a
  widths row on it goes (the message says how many);
- an edit that would make a story lower than a joint between its levels is refused;
- a stored mesh moves with its area, or is removed (with a note) when the area changes shape.
**Reference planes:** extra heights (a name and Z) that join the Plan list and PgUp / PgDn, for plans between
stories (a mezzanine, a transfer level); they are not stories (no diaphragm or story results), and elevations
draw them like stories. **Grid:** the X lines and the Y lines as tables: name, ordinate, *Visible* (a hidden
line is not drawn and not snapped to; it stays in the file), and *Bubble*: the end its name is drawn at
(*Start*, the low end; *End*, the high end; X lines at the end by default, Y lines at the start). **Spacings**
shows each line after the first as its distance from the line before (the first keeps its ordinate); a
change there moves the lines after it. **Add X Line** / **Add Y Line** add a line one spacing past the last
(the next letter or number), **✕** deletes one (as spacings, the line after it keeps its place), **Sort**
puts the lines in order. *Move joints with their grid lines* (off by default): joints on an X or Y line of the
main grid that is given a new ordinate move with it (members and areas follow; frame loads keep their place as a
fraction of the length; an area whose joints move loses its stored mesh). The preview at the top shows the grid in plan. Names are unique in the grid, two
lines of one direction cannot be at the same place. OK applies the stories, the planes and the grid as one
undo step. **Grid systems:** the list at the top of the grid side picks the system its tables show. The main
system (G1) lies on the model's X and Y axes and on every story; its lines are the elevations' (after an import
whose grid systems all have their own origin or rotation it is empty and not listed). **Add System**
adds another (G2 ...) with an **origin** (X, Y), a **rotation** (degrees, counterclockwise) and a **story range**
(bottom and top story; *(all)* for every story): its lines are drawn and snapped to in plans and the 3D view on
those stories only (not in elevations). Renaming a story updates every grid system whose range starts or ends there.
Deleting a story clears that end of each affected grid range, even if a new story uses the same name.
**General grid lines** (each system) run from (X1, Y1) to (X2, Y2) in
that system's coordinates, and their ends are snap points. A new general line runs from (0, 0) to
(6 m, 6 m), shown in the current distance unit. **Bubble size** is the bubbles' diameter in model length
(1.25 m by default): bubbles and their names grow and shrink with the zoom like the model (never smaller than a
few pixels on screen).
A new model already has steel and concrete, a 300 x 300 frame section `FSEC1`, 200 mm area sections
`Slab1` (a slab) and `Wall1` (a wall), both Shell-Thin concrete, a filled deck `Deck1`, and the load patterns `Dead` and `Live` with a
load case each.

**Define > Section Properties > Area Sections** asks, in order: name, shell type, **property type** (Slab, Deck or Wall), the slab type
(Slab, Drop, Stiff; a wall has only "Wall") or deck type, material(s) and dimensions. The property type sorts the
lists (Assign > Area Assignments > Area Section / Local Axes and the draw panel show slab sections, then decks, then walls). Slab and wall sections
analyse alike. Any section may go on any area: an area is a floor or a wall by its slope. Check
Model notes a floor with a wall section or a wall with a slab or deck section, in case it was a slip.

A **Deck** section is always a Membrane floor spanning one way along its local axis 1 (the ribs' direction), so
its weight and loads go to the beams or walls at the ends of that span. Its type is Filled (concrete on a steel deck),
Unfilled (the steel deck alone) or Solid slab; give the slab material (the concrete) and the deck material (the
steel), the slab depth above the ribs, the rib depth, the rib widths at top and bottom, the rib spacing, the deck's
shear thickness and its unit weight. The dialog shows the weight per area: the concrete per area times the slab
material's unit weight, plus the deck's unit weight. In its plane a filled deck is as stiff as its slab above the
ribs, a solid slab as its slab, an unfilled deck as a steel sheet of the shear thickness. Like any Membrane floor,
a deck is cut at the beams and walls that cross it into panels, each spanning between its own beams.
**Tables > Deck Sections** lists every deck with its weight. Plan views show the span direction of every one-way
floor (decks and one-way Membranes): a line along local axis 1 with a slash at each end. Files saved before
property types existed open with each section typed by its areas: Wall if only walls use it, else Slab.

For plank or deck floors, give a **Membrane** area section **Use special one-way load distribution**
(**Define > Section Properties > Area Sections**; the box shows for Membrane only): the floor's loads then span
along its local axis 1 (**Assign > Area Assignments > Area Section / Local Axes** turns it) to the beams or walls at each end, instead
of to all sides.

For a frame that only works in its own plane, use **Analyze > Analysis Options > Plane frame in X-Z**
(only UX, UZ and RY are active). Then all joints must lie at the
same Y and loads must act in the X-Z plane. For a floor alone (a slab with its beams) choose
**Plane grid in X-Y** (only UZ, RX and RY): all joints at one Z, horizontal areas, vertical loads and
moments about X and Y; put point supports where the columns are. For a whole building's floors under vertical
loads (e.g. cracked floor deflections without sway) choose **Vertical loads only, every level** (UZ, RX, RY at every
joint, any number of levels): UX, UY and RZ are held everywhere, so columns and walls shorten and turn with the
floors but nothing sways; lateral loads are refused and diaphragms do nothing. The status bar shows which option is on.

## Units
Every model is stored in kN, m and °C (mass in t), whatever you choose to see. The box at the right of
the status bar (also **Options > Preferences** and **File > New Model**) picks one of three display
systems; each shows every quantity in its usual unit:

| Quantity | SI | MKS | US |
|---|---|---|---|
| Coordinates, lengths, story heights | m | m | ft |
| Section sizes, thickness | mm | mm | in |
| Section area A, As2, As3 | cm² | mm² | in² |
| Section I22, I33, J | cm⁴ | mm⁴ | in⁴ |
| Displacements | mm | mm | in |
| Forces / moments | kN / kN·m | tonf / tonf·m | kip / kip·ft |
| Line loads, shell F and V | kN/m | tonf/m | kip/ft |
| Area loads | kN/m² | kgf/m² | lb/ft² |
| Shell moments | kN·m/m | tonf·m/m | kip·ft/ft |
| E, G | MPa | kgf/mm² | lb/in² |
| Weight per volume | kN/m³ | kgf/m³ | lb/ft³ |
| Joint masses / mass moments of inertia | kg / t·m² | kg / tonf·m·s² | lb·s²/ft / kip·ft·s² |
| Springs | kN/m, kN·m/rad | tonf/mm, tonf·mm/rad | kip/in, kip·in/rad |

The choice is saved in the model file. Changing it never changes the model and keeps the results (it is
not an undo step). Tables, labels, diagrams and the contour legend show their units. The drawing snap
step (Options > Preferences) is always in mm.

## 2. Define
- **Define > Materials**: the material type (Steel, Concrete or Other), E and Poisson's ratio (steel: E = 200000 MPa,
  ν = 0.3), the unit weight, and the strengths of its type (steel Fy and Fu, concrete f'c, none for Other). The type
  and strengths stay with the model (for design and exchanging models) and change no result; new deck sections take
  the first steel material as their deck material and the first concrete one as their slab material.
  **Tables > Materials** lists them. A material may be **orthotropic** (timber, a corrugated plate): a model file
  gives its moduli e1 e2 e3, Poisson's ratios u12 u13 u23 and shear moduli g12 g13 g23 along the material axes, which
  are each area's local axes (turn them with the area's local axis angle). Floors and walls use e1, e2, u12 and g12
  in their plane and in bending, and g13 and g23 for a Shell-Thick section's transverse shear; frames use e1 and g12.
  u12 is the strain along 1 caused by a stress along 2; data sheets usually give the other ratio (the strain along 2
  from a stress along 1), which is u12 e1 / e2, so u12 = that ratio x e2 / e1 (and u12² must stay below e2 / e1).
  The app keeps these moduli and shows E, ν and G as e1, u12 and g12 (editing them edits those three); typing the
  other moduli in the app comes later. Cracked cases leave orthotropic floors and beams uncracked.
- **Define > Section Properties > Frame Sections**: *Add New*, give a name, then type the properties (General) or pick a
  shape and its dimensions: rectangle / plate, I (unequal flanges too), channel, tee, angle, double angle,
  double channel, box / tube, pipe, circle / rod, concrete tee and L (tapered), concrete pipe, cross,
  trapezoid, concrete-filled steel tube and pipe, and an I-section encased in a concrete rectangle or
  circle. The dialog draws the shape (the dot is its centroid) and shows A, I33, I22, I23, J and the shear
  areas as the analysis uses them. Angles and L sections have a product of inertia I23: pushed along one
  leg they also move along the other. A composite section counts its concrete with Ec/Es (Gc/Gs for J)
  and gives its frames the steel material; its self weight counts each material with its own weight.
  *From the steel list (AISC)* picks a section of the AISC Shapes Database v16.0 (W, M, S, HP, C, MC, WT,
  MT, ST, L, 2L, HSS, pipe): choose the type, or type part of a name in *Search*, then the section. Its
  A, I and J are the tabulated values (shapes are drawn without fillets).
  I33 is the major axis (bending in the plane for a beam).
  *Nonprismatic (from other sections)* makes a tapered or haunched section out of sections already defined:
  a table of segments from end i to end j, each with a *start* and an *end section* (ordinary sections,
  not the one edited, not another nonprismatic one and without I23), a *length type* and a *length*:
  *Absolute* (a length, taken as given) or *Variable* (a share: the variable segments share what the
  absolute ones leave of the frame's clear length, its length less its end offsets), and how EI33 and EI22
  vary: *Linear*, *Parabolic* or *Cubic* (the 1st, 2nd or 3rd root of EI varies linearly; A, J, the shear
  areas and the weight vary linearly). *Add segment* adds a row, the ✕ removes one. The section has no
  properties, stiff zone or modifiers of its own: the start and end sections' modifiers count, times the
  frame's. At least one length must be greater than 0. A truss cannot have one: assigning such a section to a
  truss, making a frame with one a truss, or drawing a truss with one is refused. A section a nonprismatic one refers to cannot be deleted (the message
  names the nonprismatic sections), become nonprismatic itself or take an I23; renaming it renames it in the
  segments too. The Frame Sections table shows such a section as Nonprismatic, without numbers. With *Extrude*
  a nonprismatic frame tapers from each segment's start section to its end section along its clear length (the
  sections' own outlines when they have the same points, such as two rectangles or two I-sections, else the boxes
  around them), with the section at each end inside its end offsets; a piece of a divided frame shows its part.
  Plan views draw a nonprismatic column at its end nearest the plan, and a beam's automatic end offset on such a
  column takes the column's section at its top.
- **Define > Load Patterns**: *Add New*, name `WIND`, type *Wind*, *Add* (a load case `WIND` comes with it).
- **Define > Pier Labels / Spandrel Labels** (also Assign > Pier Label / Spandrel Label): *Add New*, a
  name, *Add* (a spandrel label may be *multi-story*: one spandrel over every story). Select walls and
  frames and press *Give to selected frames and areas*; *Take label from selected* removes it. See
  *Pier and spandrel forces* in section 6.
- **Define > Groups** (also Select > Select by Group): named sets of objects. *Add New*, a name, *Add*; then
  select objects and press *Add Selected Objects* (only what is selected goes in: a frame's joints do not
  come with it). For a group's objects: *Select*, *Add to Selection*, *Deselect*, *Show Only*, *Hide*,
  *Show*. *All* is every object. Deleting objects takes them out of their groups.

## 3. Draw
- **Frame** tool (toolbar): pick the section on the left, then click grid points joint to joint.
  Each click adds a member from the previous point. Enter or Esc ends the chain (or right-click > *Finish
  Drawing*).
  End i follows the usual rule (lower Z, then lower X, then lower Y), whatever order you click in.
- **Joint** tool: click to add joints (joints made by drawing members and areas too).
- **Draw > Snap Options** (also in the view's right-click menu): what drawing snaps to: grid crossings, joints, and
  members' midpoints; *Draw using snaps only* allows no points between them (a click away from every snap point
  adds nothing). Kept with the preferences.
- **Names and labels.** Every object has a unique *name*: joints 1, 2, 3…, frames M1, M2…, areas A1, A2…,
  links K1, K2…. Moving or editing an object keeps its name; joints, frames and areas can be given other names
  in the first column of their table (section 5, *Editing tables*). It also has a *label* by its plan position, the same on every
  story: J for joints, C = column, B = beam, D = brace by direction (null frames too), F = floor, W =
  wall by slope (openings and null areas too), L for links. The column at one grid point is C1 on every
  story; a beam between the same two points is the same label whichever way it was drawn; the two
  diagonals of an X brace get two labels; a column spanning two stories, or a joint between levels, gets
  its own. A new object under one on another story takes its label; an object moved onto another's
  position takes that label; a new position gets the next number. Labels follow the type (a beam tilted
  into a brace becomes a D). Labels are saved in the model file. The views show labels (View > Show in View > Show Labels; names, sections and more in View > Set Display Options),
  Properties shows the name, the label and the story.
- **One story / All stories** (status bar, next to the units): with *All stories*, clicking an object (or
  a window selection) also selects the objects with the same label on every story, e.g. the column at one
  grid point on all floors.
- In **plan and elevation views** you can click anywhere: the point snaps to grid intersections and
  joints when the mouse is close, otherwise it is rounded to the snap step (0.1 mm by default; change it
  in **Options > Preferences**). The status bar shows the coordinates before you click.
- In the **3D view** points snap to grid intersections and joints only.
- **Draw > Joint by Coordinates** adds a joint at typed coordinates.
  With one joint selected, **Move Joint** moves it there. The member end-order update applies only while
  that edit is current.
- **Special joints.** Deleting frames, links or areas also deletes the joints they leave with nothing
  attached, with any restraints, springs, masses and loads on them. A *special* joint stays.
  Joints drawn on their own (Joint tool, Joint by Coordinates) are special; **Assign > Joint Assignments > Special Joint**
  turns it on or off for selected joints, and Properties shows it. Turning it off for a joint with
  nothing attached deletes that joint (Ctrl+Z brings it back).
- **Edit > Move** (Ctrl+M) moves the selection by dX, dY, dZ, typed or taken from two points clicked in
  the view (**Pick in View**: the dialog hides; click the first point, then the second, snapping to
  joints and grid points; Esc goes back). Selected joints move and stretch the members attached to them.
  A selected frame, link or area takes along the joints only moving objects use; a joint it shares with
  an object that stays is left there, and the moved object gets a joint at the new place. Joints that
  land on a joint join it. Point and distributed loads on stretched members keep their place as a
  fraction of the length.
- **Edit > Replicate** (Ctrl+R) copies the selection, on four tabs: **Linear** (dX, dY, dZ, typed or two
  picked points, and the number of copies), **Radial** (about a vertical axis through a typed or picked
  point, by an angle counterclockwise seen from above, with the number of copies; *Rotate local axes
  where applicable* turns the local axes of columns and floors with them), **Mirror** (about the vertical
  plane through two points) and **Story** (to the ticked stories: each joint keeps its distance to its
  story's level, so a column reaches the level of a taller story). Copies use joints already at their
  corners; a copy of an object already there is left out (the message says how many). Ticks choose what
  goes along: restraints, springs and masses of selected joints, loads (joint loads of selected joints,
  frame and area loads), diaphragms; **Delete original objects** (off by default) deletes the selection
  afterwards. The copies are selected, ready for another Move or Replicate.
- **Edit > Divide Frames** divides the selected frames in one of three ways: **into frames of equal length** (the
  number of frames, 2 to 100); **at the selected joints and where the selected frames meet or cross** (a selected
  joint within 1 mm of a frame, the end of another selected frame lying on it, or a crossing of two selected frames
  within 1 mm, both then sharing one joint); or **where they cross the visible grid lines** (each grid line seen as a
  vertical plane, so a column is never divided so). A joint already at a break point (within 1 mm) is used; a new joint has no diaphragm
  of its own (it takes the floor's it lies in). The pieces keep the frame's section, axes, modifiers and other assignments; end releases stay at the frame's own ends
  (end i on the first piece, end j on the last), given end offsets go to the pieces they lie on, the insertion
  point's joint offsets follow the line between the frame's ends, and each load goes to the pieces it lies on (a
  distributed load cut at the new joints, a point load at a new joint on the piece before it), and the pieces of a
  nonprismatic frame each carry their part of its variation over its clear length (a piece divided again works from
  the part it has; a piece later given a section that is not nonprismatic, or whose section is defined again as not
  nonprismatic, loses its part). So the analysis gives
  the same results as before, with two exceptions: automatic end offsets are worked out for each piece, so a piece
  ending at the top of a column gets that column's offset there; and the mass of each piece lumps at its own ends. A
  frame is left whole when a piece would repeat a frame already there, be 1 mm or shorter, or lie wholly in a given end
  offset. A truss carries axial force only, so a new joint along it would be held by nothing sideways: into frames of
  equal length or at grid lines a truss is divided only when every break point has a joint already there, else it
  stays whole (the notice says how many); at joints and crossings it is divided like any frame (the analysis joins a
  frame to the joints lying on it and where it crosses another frame anyway). The pieces are selected. **Close**
  leaves without dividing; **Apply** divides and keeps the window open.
- **Edit > Merge Frames** (two or more frames selected) makes one frame of every chain of selected frames that meet
  end to end in a straight line; one selection can make several. Two frames join at a joint when one runs on from
  the other (end j of one at end i of the other, as drawn frames always are) within 1 mm of a straight line, no other
  selected frame runs on in that line there, and they have the same section, material, type, axes, modifiers,
  insertion point, line spring, pier and spandrel labels, cracking and mesh options and kind of end offsets
  (automatic on both or on neither), with no end release and no given end offset at that joint. Nonprismatic frames
  join only as pieces of one variation (each carries a part of it, and one part ends where the next begins, running the
  same way). Two whole nonprismatic frames each carry the whole variation, so they stay apart. The merged frame
  carries the joined part, none when it is the whole variation. The merged frame keeps
  these assignments, the end releases and given end offsets of the chain's own ends, the insertion point's joint
  offsets of its ends, and every load at its place along it (stretches of a distributed load that meet with the same
  value and slope become one); it is in every group the frames were in. A joint left between them with nothing else
  attached and nothing assigned (no restraint, spring, mass or joint load, not special) is deleted; a joint with
  something else at it stays, and the analysis still joins the merged frame to it. There is no window and no
  message: a chain that does not meet the conditions is left as it is (and Undo takes back a merge). The merged
  frame's automatic end offsets come from its own ends only (a column top it passes over gives none), and its mass
  lumps at its own ends.
- **Edit > Divide Areas** divides the selected areas in one of four ways: **cut floors at the selected
  frames** (each frame lying in a floor's plane and running across it from edge to edge cuts it; *Extend the
  frames to the floors' edges* cuts along the frame's whole line); **cut floors at the selected joints**, along a
  line through each joint at an angle from global X seen from above, from edge to edge; **divide quadrilaterals
  and triangles into** n by m pieces; or **divide quadrilaterals and triangles at** points on their edges (crossings
  with the visible grid lines, selected joints on the edges, crossings with selected frames): a quadrilateral along
  lines to the matching point of the opposite edge, a triangle to the opposite corner. The pieces keep the area's
  section, axes, other assignments and loads. **Close** leaves without dividing; **Apply** divides and keeps the
  window open.
- **Edit > Merge Floor Areas** (two or more floors selected) joins floors that share edges into one area each group,
  their common edges removed. The window draws the selected floors, or the areas the merge makes, with joint and
  area names; *Assignments from* picks the floor whose section, axes, other assignments and area loads the merged
  area takes. Joints left inside with nothing attached and nothing assigned are deleted. Floors not in one plane, or
  that would leave a hole, are left as they are.

## 4. Assign
Select first, then assign. The **Assign** menu has a submenu for each kind of object (**Joint Assignments**, **Frame
Assignments**, **Area Assignments**) with its own assignments, then the loads (Joint, Frame and Area Loads), then what several kinds
share: Diaphragm (joints and floors), Include Joint/Frame in Floor Meshing, **Floor / Beam Cracking** (whether
cracked load cases crack the selected floors and beams: a new floor or beam says No, so set Yes on the ones that should
crack; a cracked case with none set is refused with that advice; a file saved before this default opens with its
floors and beams as they were) and the pier and spandrel labels.
- **Select** tool: click objects to add them to the selection (click again to remove), or drag a box: dragged
  **left to right** it selects what lies wholly inside it, dragged **right to left** (drawn dashed) everything it
  touches. With **Shift** held the box takes those objects off the selection instead. Esc clears the selection.
- **On a touchscreen**: a tap acts as a click and a one-finger drag as a box; two fingers turn the 3D view (in plan
  and elevation views they pan), a pinch zooms about the fingers, three fingers pan, and a long press opens the
  menu the right button opens.
- **Assign > Joint Assignments > Joint Restraints**: select the two base joints, click *Fixed*, OK.
- **Assign > Frame Loads**: select the beam, load pattern Dead, direction *Gravity*, w = 15 (positive is
  down), OK.
- **Assign > Joint Loads**: select the top left joint, load pattern WIND, FX = 10, OK.
No loads are drawn at first. **Display > Show Loads…** picks a load pattern whose loads are then drawn: joint and
frame loads as arrows, area loads as their value written on the area (e.g. *-6 kN/m² Z*; no arrows)
(*None* draws none), and **Display > Hide Loads** hides them again. In the Model explorer,
double-click a load pattern (or right-click > *Show Loads*) to show its loads; right-click it again for
*Hide Loads*. Assigning loads shows the pattern they were assigned to.

**Load patterns and load cases**: loads always belong to a **load pattern** (**Define > Load Patterns**:
a name, a type such as Dead, Super Dead, Live, Reducible Live, Roof Live, Snow, Seismic, Wind,
Temperature, Hydrostatic, Construction, Notional or Other, and a self-weight multiplier). The analysis
runs **load cases** (**Define > Load Cases**): each is a list of patterns times scale factors, e.g.
`1.2 Dead + 1.6 Live`; a pattern may appear twice, a case with no pattern gives zero. Adding a pattern
also adds a case of the same name; renaming the pattern renames that case too; deleting the pattern
deletes it (a pattern another case still uses cannot be deleted). The type does not change the
analysis (it is kept for later design features). Results, tables and combinations are per load case.
Files saved before load patterns open with one pattern per case and give the same results.
Example: tests/benchmarks/b57_load_patterns.

**Automatic lateral loads**: in **Define > Load Patterns** a pattern of type *Wind* or *Seismic* has the
choice *Automatic lateral loads*: *None*, *User wind loads* / *User seismic loads* (the table below), or a
code: *ASCE 7-16* or *ASCE 7-22*, and *KDS 41 17 00* on Seismic patterns or *KDS 41 12 00* on Wind patterns:
- *Seismic* (equivalent lateral force): one or more directions (X or Y, eccentricity none, + or -; several
  directions make one pattern with a step per direction, in the listed order), the eccentricity ratio
  (0.05), the period (*Approximate* from Ct and x, *From the modal case* (at most Cu Ta, so Ct and x too), or
  *User period* T), R, Ω0, Cd, Ie and the story range (*(default)*: from the base to the top story).
  Ie must be greater than zero. New patterns start at 1, and files must supply Ie explicitly. ASCE 7-16: Ss,
  S1 (g), TL (s), the site class or *Fa and Fv given*. ASCE 7-22: *Method 2* with SDS, SD1 (g) and TL (s), or
  *Method 1* with a spectrum's points (T in s, Sa in g; *Take its points* copies a spectrum function's points and sets
  SDS to 90 % of the largest Sa from 0.2 to 5 s; later changes to the function do not reach the pattern), SDS for the
  minimum Cs and SD1 for Cu (blank: Cu 1.4); S1 for the minimum Cs (blank: 0). KDS 41 17 00: the seismic zone (I,
  II, or *User* with S in g) with the site class S1 to S5 and optionally a deep stiff site (more than 20 m to rock
  with a shear wave velocity of 360 m/s or more: Fv × 0.8), or *SDS and SD1 given*; TL (s); Ct for hn in metres
  (ASCE 7: in feet). *Eccentricity overwrites* (every seismic code): rows of story, diaphragm and distance; at that
  story the diaphragm's eccentricity is the distance instead of the ratio times its width, with the step's sign.
  Rows left over from a story or a diaphragm that was deleted are left out, and the run's notes name them (the wind
  loads' widths too); when none of a pattern's rows fits, the run stops and says so. The run's notes give T, Cs, W and V.
- *Wind*: what the wind acts on (the diaphragms, or areas with pressure coefficients), the direction (degrees from
  +X: 0 blows towards +X), the load case 1 to 4 or *All twelve load cases* (one step each), e1 and e2, the basic
  wind speed V in mph, the exposure B, C or D, Kzt, Ke, the gust factor G and Kd, the story range, a parapet height,
  optional pressure coefficients (windward and leeward; ASCE 7-22 also the second wind's), and optional widths: rows
  of story, diaphragm, width, depth and the point of the force (empty: from each diaphragm's joints at the story;
  rows given: only these get wind). On areas: rows of area, Cp and face (windward or leeward; *Add the selected
  areas* takes the areas selected in the model), and no load cases, parapet, pattern coefficients or widths. The
  run's notes give qh and the totals.
- *KDS 41 12 00 wind*: what the wind acts on (the diaphragms, areas with pressure coefficients, frame objects as an
  open structure with the solid / gross area ratio, or areas and frame objects), the *General* or *Simplified
  procedure* (with Ce; diaphragms only), the direction, V0 in m/s, the terrain A to D, Kzt, KD and Iw; in the
  general procedure a *Flexible building* (its damping ratio), on the diaphragms a *High-rise building* with the
  *Across-wind load* and the *Torsional load* (their damping ratios and the three scale factors; a low or mid-rise
  building takes the across-wind load alone) and the *Wind response for serviceability* (the damping ratios for its
  accelerations); *User values* GD, β, the frequencies along X and Y (Hz), the height H, the width B and the depth
  D (blank: worked out); the story range, a parapet and widths as for ASCE 7. No ASCE load cases, Ke, G or pattern
  coefficients.
*Apply automatic loads* stores them; *None* with *Remove the automatic loads* takes them off. Changing the
pattern's type takes them off too. A window for another code than the pattern's starts from that code's values.
*KDS 41 12 00 wind* (rigid buildings, the general procedure; exposure from the diaphragms or from areas given pressure
coefficients, as for ASCE 7: windward walls and roofs qH GD (0.8 kz + 0.05 when D/B > 1), leeward qH GD Cp with the
area's own coefficient, nothing at the bottom story's level; or from the frame objects as an open structure, with the
solid / gross area ratio: each member takes kz qH GD CD, at least 650 N/m², times its width across the wind, along
the pattern's direction) differs from the code's text in a few rules worth knowing: the gust factor of a building lower than the
terrain's zb takes the turbulence intensity at the building's height, not at zb (a larger gust factor: terrain A
at 12.5 m 3.56 against the code's 3.14); a parapet takes qH GD (Cpe1 + 1.0) instead of qp (+1.5, −1.0) without GD;
in terrain D above zb the leeward pressures are about 2 % lower (as if Kzr were 0.97 z^0.10 there, the code's
0.98). A flexible building (`"flexible": true` in the file) takes its gust factor from the modal case. With two diaphragms at one story (a second tower beside the main one) each diaphragm counts on its own in the mode's generalized mass and shape, as the code reads it. A high-rise building (`"high_rise": true`) can add the across-wind and
torsional loads (`"across"`, `"torsion"`): the pattern then has four steps (two with one of them), each sign of the
two with the along-wind load, scaled by `"scale_along"`, `"scale_across"`, `"scale_torsion"`; the torsional load
includes its resonant part (from the modal case's torsional mode and `"damping_torsion"`). A low to mid-rise building can add the across-wind load (gamma times the along-wind
load, two steps). Per-story exposure widths (`"widths"`) scale each story's
along-wind load by its width, its across-wind load by its depth and its torsion by its width squared, against the
building's B and D, which still set the gust factor and the coefficients. `"response": true` adds the wind response for serviceability (needs the modal case): per story the
peak displacements and accelerations along and across the wind and the torsional rotation and angular acceleration,
in the case's results (**Display > Tables > Wind Response**, and `osab results get --case ID --kind primary`,
`wind_response`). It follows the code's text:
the across-wind displacement takes the spectrum's first peak with the exponent 0.8 and the torsional values are the
code's size with the mode correction lambda of the along-wind mode shape (Eqn. 5.6-1.i).
`"simplified": true` with `"ce"` uses the simplified procedure. The user's gust factor, mode shape
exponent, height and widths (`"gd"`, `"beta"`, `"height"`, `"width"`, `"depth"`) replace the worked-out ones.
Wind on frame members follows the code's text: the selected terrain, the pressure at each height along a member
and the pattern's own direction. Renaming an area carries its name
into the wind pressure coefficients by area, and deleting an area takes its coefficient with it.

**The loads a run applied**: after a run, **Display > Tables > Automatic Lateral Loads** lists for each chosen
load case (and each step of a multi-step one) the loads its *ASCE 7-16* seismic and wind patterns gave: one row
per pattern, story and diaphragm, FX and FY acting at the point X, Y at the story's level, and MZ besides (a
wind case's torsion, a seismic load's eccentricity), times the case's scale factor. Seismic rows sum the
story force's shares over the diaphragm's joints and act at their centroid; the joints in no diaphragm at a
story are summed in a row of their own (Diaphragm *(none)*). Wind rows give each diaphragm's force at the
point it acts at. Combinations and response spectrum cases have no rows, and wind on walls and roofs gives
none. **Display > Automatic Lateral Loads** (also in the side panel's choices and under each case in the
Model Explorer's results) draws the chosen case's rows at their points: an arrow for FX and for FY, a double
arrow for MZ, the values beside them (the pattern first when the case has several). A plan view shows its
level's rows. The rows come with the run's summary, so the table and the view need none of the case's values,
and results saved with the model keep them.

**User wind loads** (story forces, e.g. from a wind tunnel): a pattern of type *Wind* with *User wind
loads* (or *Seismic* with *User seismic loads*) has a table of rows story, diaphragm, Fx, Fy, Mz, the point
X, Y, the load *Set* (1, 2, …: several sets make one step each) and, for seismic loads, the eccentricity
ratio at the centre of mass (*Add Row*, or paste rows
copied from a spreadsheet into *Paste rows* and *Add pasted rows*), then *Apply wind loads*. *Load
point*: *Centre of mass* (the default; X and Y are greyed out and not used: the load acts at the
diaphragm's centre of mass at that story) or *Specified coordinates (X, Y)*. On a rigid diaphragm the load
acts through the diaphragm at that point (the point may lie outside the floor). A row at a story where that diaphragm has no
joints (no diaphragm there, its joints in another diaphragm, or nothing at that story) is not applied; the run's
notes list such rows. A floor of a null area (no section) with a diaphragm gives its
diaphragm to the joints at its corners and on or inside it, like a floor with a section. *On semi-rigid
diaphragms*: *Into the floor at the point* (the default; where the point is on no floor element of that
diaphragm, it is spread by mass instead, with a note), *Spread over the diaphragm's joints by mass* (as a
rigid floor's inertia forces: the totals and the torsion stay the same), *Through the joint nearest the
centre of mass* (on a semi-rigid floor that centre depends on the mesh, see *Centres of mass and rigidity*,
so two joints nearly as near can trade places: the totals and the building's response stay the same, the
results at the tie joint differ) or *Spread by mass, the moment about the centre of mass as joint moments* (each joint with mass
takes its share of the forces, and of the moment about the centre of mass as a joint moment: the way automatic
seismic loads reach a semi-rigid floor). No joints are added, so moving or
deleting a load leaves nothing behind. The loads are drawn as arrows at their points when the pattern
is shown. Examples: tests/benchmarks/b58_user_wind, b59_diaphragm_centres.

**Centres of mass and rigidity**: after a run of a model with diaphragms, **Display > Tables > Centers of
Mass and Rigidity** lists per story and diaphragm the masses, the centre of mass, the cumulative mass and
centre (this story and every story above) and the centre of rigidity (where a force on that diaphragm alone
moves it without turning it). A semi-rigid diaphragm shows its centre of mass only. That centre is taken from
the mass on the floor's own joints (not the mesh joints inside it), so it depends on the mesh: the same masses
on another mesh give a centre some tenths of a metre away.
Modes, code seismic loads and P-Delta do not use it. Plan views at a story
draw the centres as points labelled *CM D1* and *CR D1*.

**Self-weight**: **Define > Materials** has the *Weight per unit volume*, **Define > Load
Patterns** a *Self weight multiplier* per pattern: 1 adds the structure's own weight to that pattern, 0
leaves it out (a case gets its patterns' multipliers times their factors). A new model starts with Dead
at multiplier 1, concrete 23.5631 and steel 76.9729 kN/m³. To
compare with a model analysed elsewhere without self-weight, set the multiplier to 0. Weight modifiers (Property
modifiers, *Weight*) scale it per section or object. Example: tests/benchmarks/b47_self_weight.

**End releases** (pins): select members, **Assign > Frame Assignments > Frame Releases**, tick the end forces that
are zero at the start (end i) and end (end j); *Pinned* ticks M2 and M3 at both ends (a simply supported
beam, a pinned brace). With *End releases* ticked in View > Set Display Options, released ends are drawn with a small dot. A set that releases a component at both ends
(e.g. torsion, the common pinned beam with torsion free at both ends) leaves the member nothing in that
component; a joint that then nothing else holds is the structure's instability (a
warning and a tiny stiffness, its load lost). Example: tests/benchmarks/b46_end_releases.

**End length offsets** (rigid zones at beam-column joints): select members, **Assign > Frame Assignments > Frame
End Length Offsets**: *Automatic from connectivity* (a beam end reaches to the face of the column below
it, a column top to the soffit of the deepest beam, from the section depth and width), *Define lengths*
(at end i and end j) or *None*, and the *Rigid-zone factor* (0 to 1: that part of the offsets is rigid
in bending and shear). New members get automatic offsets with factor 0. With *End length offsets* ticked in
View > Set Display Options, offsets are drawn as thicker lines; they are listed in the Frames table; frame forces are reported over the clear length, and
releases act at the clear-length ends. To compare with a model analysed elsewhere without offsets, select all and
choose *None*. Examples: tests/benchmarks/b48_end_offsets, b49_auto_offsets.

**Output stations**: where a frame's results are reported (the frame force tables, combinations and envelopes,
the results folder). Select frames, **Assign > Frame Assignments > Frame Output Stations**: *By largest spacing* (each part of the clear
length between the places the mesh splits the frame and its point loads divided into equal parts no longer than
this length, 1 mm allowed over), *By least number of stations* (the clear length divided into this many once
along the whole frame, even where the mesh splits it; the two ends of the clear length always among them) or
*Default* (beams at most 0.5 m apart, 24 in in a model in inches or feet; columns and braces 3 stations). Each
point load on the frame, in any load case, and each place the mesh splits the frame add
two rows at the same place: just before and just after, so the jump shows. Every load case, combination and
envelope has the same rows. A cracked case also designs a concrete beam element lying partly inside an end offset
at the station nearest its middle when the frame has stations of its own; every other element is designed at the
middle of its clear length. Divide Frames gives every piece the frame's stations, Merge Frames joins only frames
with the same stations, and Replicate copies them. Object properties show them.
Force diagrams and the deflected shape join a frame's stations with straight lines, so finer stations (a smaller
spacing or more stations) give smoother diagrams; the values at the stations are exact.

**Insertion points** (where the section sits on the line of its joints): select members, **Assign > Frame Assignments >
Frame Insertion Point**: the *cardinal point* (1 bottom left to 9 top right on the box around the
section, bottom and top being its -2 and +2 faces, left and right its -3 and +3 sides; 10 centroid; 11
shear centre), *Mirror about local 2 / 3*, *joint offsets* from each joint to the cardinal point (local
1, 2, 3 or global X, Y, Z) and *Offsets change the stiffness*. Areas: **Assign > Area Assignments > Area Insertion Point**,
*Top*, *Middle* or *Bottom* (the face on the plane of the joints) and the same stiffness option. New
columns are drawn at 5 (middle centre), beams at 8 (top centre), braces at 10, floors at their top and
walls at their middle, all with the stiffness option off: then the insertion point only moves the object
in the extruded view. With it on, the member is analysed at its section's centroid (the shell at its
mid-plane), tied to its joints by rigid arms; its forces are reported there, and loads act there. A
floor at its top over beams at their top, both with the option on, act together as T-beams. Properties,
the Frames and Areas tables and View > Set Display Options (*Insertion point*: "IP 8 T", T = stiffness
transformed) show them. Automatic end offsets do not depend on them, and neither does the mass: it stays
at the joints (half of a member's to each end, a floor's to its corners) wherever the section sits.
**Insertion offsets move the drawing only**, one of the comparison rules (below), turns the stiffness option off for the
whole model at once without changing any assignment: every frame and area then runs between its joints (a floor
on offset beams acts as separate members, not as T-beams). Example: tests/benchmarks/b82_offsets_drawing_only.

**No drilling stiffness**, a comparison rule, takes the drilling stiffness off every
wall and floor: a joint's turn in the plane of a shell is then held only by frames, links and supports. A beam
framing into a wall in its plane becomes pinned there; joints that nothing else turns are restrained
automatically and listed in the run's notes (walls in the X-Z or Y-Z plane and floors; a wall at another angle is
reported as unstable at those joints). A wall held at a single joint can then turn freely in its plane: hold it at
two. The elements stay as accurate in their plane. Example: tests/benchmarks/b83_drilling_off.

**No edge constraints**, a comparison rule, stops the mesh step from tying a joint that lies on the edge
of another shell element to that edge (where two meshes do not meet, such as a floor meshed finer than a
one-element wall under it). Those joints then move with their own elements only, and the run's notes list them in
a warning. Use it only with meshes whose joints meet. Example: tests/benchmarks/b84_edge_ties_off.

**Walls without Poisson coupling**, a comparison rule, gives every wall element (an area at least as steep
as the wall angle limit of the tolerance preferences, any shell type) its material's moduli and shear modulus
without the Poisson coupling between its two in-plane directions, in its membrane and its plate; floors keep their
material. A wall whose width the floors hold (rigid floors) is then less stiff vertically, by 1 - nu^2 (4 % for
concrete's 0.2); its shear stiffness is unchanged. An orthotropic wall material keeps its moduli and loses its
Poisson's ratio u12; property modifiers act as usual. Example: tests/benchmarks/b86_wall_poisson_off.

**The comparison rules** are one box in **Analyze > Other Options**, *Simplified element and modelling rules*,
off by default, for comparing with models built with these simpler rules. Checking it turns all of them on: the
frames' geometric stiffness from the chord joint to joint (section 5d), insertion offsets moving the drawing only,
no drilling stiffness, no edge constraints, walls without Poisson coupling, and in every mass source the mass of a
frame the mesh divides at each piece's own ends. Unchecking turns all of them off. The model file keeps each rule
under its own key, written only when the box is changed. A file with only some of them (or with the chord over the
flexible length, `"chord-only"`, which the window does not offer) opens and saves unchanged, and the box shows
mixed with the list of the rules that are on. A single mass source's frame mass can still be set in the mass
source windows.
A frame section's `shear_centre_offset` supplied in a file is kept on save, with both components written in metres. Editing that section in **Define > Section Properties > Frame Sections** recomputes its properties from the shape and leaves the offset out (the shear centre then falls back to the centroid).

**Rigid diaphragms**: a new model has diaphragm D1 (semi-rigid). New floors and new joints at a story
level above the base get D1 (the first diaphragm) automatically. **Define > Diaphragms** adds or deletes
others, and makes one *Semi-rigid* (it then ties nothing: the floor's own in-plane stiffness acts, and the
diaphragm only groups the floor, e.g. for user wind loads). Select joints or floors (areas) and use **Assign > Diaphragm**: at each story the joints of a
diaphragm then move together in their plane (UX, UY and RZ), while each keeps its own vertical movement
and rotations. A floor's diaphragm reaches all its joints, mesh joints too; a joint between two story levels
belongs to the story above. For joints the choice is *From floors* (the default: the diaphragm of the floors
they lie in), *Disconnect* (kept out of that diaphragm, e.g. a joint where a ramp or a stair meets the floor)
or a named diaphragm; no diaphragm may be named *disconnect*. With *Diaphragm extent* ticked in View > Set Display Options, diaphragm joints
are drawn in purple, with dashed lines from the outer joints to the centre and the diaphragm's name there;
the Joints and Areas tables list them. Restraints in UX, UY or RZ go at one joint per diaphragm and story, or at more when one joint's restraints
already hold all the others' (all restrained in UX, UY and RZ, say); that joint takes the level's reactions. Examples: tests/benchmarks/b50_rigid_diaphragm, b51_floor_diaphragms.

**Modal analysis**: a new model has a modal case (12 modes). **Define > Mass Sources** (its first entry is
the default source) sets where the mass comes from (the elements' own mass from the material weight, added joint
masses, load patterns times a factor; lateral mass only and lumping at the story levels, the defaults;
and where the mass of a frame the mesh divides goes: off, the default, half of the frame to each of its own two
ends; on, half of each analysis piece to each of the piece's ends, so at every joint along it);
**Define > Load Cases** sets the modal case's number of modes and its kind, and the *Modal* tick in Load Cases to
Run turns it off. The modal case finds **Eigen vectors** (the
lowest modes) or **Ritz vectors**: these start from loads (ground accelerations UX, UY, UZ, ground rotations RX, RY, RZ about the
centre of mass, or load patterns, in the order listed; *Cycles* limits how many vectors one start gives, 0 = no limit), so
fewer modes reach the mass that a spectrum or the loads excite. A load on joints without mass gives a
*static* mode (no period). *Modal Load Participation Ratios* in Display > Tables says how much of each
acceleration and starting pattern the modes reach (static and dynamic %, aim for close to 100). **Assign > Joint Assignments > Joint Masses** adds mass to selected
joints (UX UY UZ in mass units, RX RY RZ as mass moments of inertia). After **Run**, **Display > Mode
Shape** shows a mode (pick it in the list with its period; *Animate* makes it swing, the slider scales
it), and **Display > Tables** has *Modal Periods* and *Modal Mass Ratios* (participating mass ratios in
the usual definition, with their running sums). Examples: tests/benchmarks/b52_modal_hand,
b53_modal_building.

**Property modifiers** (cracked sections): factors on section values, 1 = unchanged.
- On a section: **Define > Section Properties > Frame Sections** (or **Area Sections**), the *Property Modifiers…* button opens
  their window; *OK* there, then *Apply* in the section form. E.g. a beam section I33 = I22 = 0.35, a column section 0.7, a slab
  m11 = m22 = m12 = 0.25.
- On objects: select members and use **Assign > Frame Assignments > Frame Property Modifiers**, or areas and **Assign > Area Assignments > Area
  Property Modifiers**. An empty box keeps each object's own value; *Reset to 1* clears them.
- An object is analysed with its section's modifiers **times** its own. A Stiff area section
  always uses fixed values (bending x 100). **Display > Tables > Frame Modifiers / Area
  Modifiers** lists every section and object with a modifier other than 1. Examples:
  tests/benchmarks/b44_frame_modifiers and b45_area_modifiers.

**Beam torsion factor**: **Analyze > Other Options**, *Beam Torsion*, gives cracked concrete beams a small torsional stiffness,
so floors carry the moments the beams would resist by twisting. With *Concrete beams whose section's torsion
modifier is 1 take a torsion factor* ticked (factor 0.1 by default), every beam (by the angle limits) of a material
of type *Concrete* whose section's torsion modifier is 1 is analysed with the factor times the frame's own
torsion modifier (a frame modifier of 0.5 gives 0.05), in every load case. A section with another torsion
modifier keeps it (times the frame's), and beams of steel or other materials keep their torsion. The run's
notes say how many beams take the factor, and warn of materials without a type, whose beams keep their torsion.

## 4b. Springs and rigid links
- **Assign > Joint Assignments > Joint Springs**: select joints, type the stiffness in UX, UY, UZ (kN/m) and RX, RY, RZ
  (kN·m/rad), global axes. The dialog shows the first joint's springs; *Replace* sets them,
  *Add* adds to them, *Delete* removes them. In UX, UY and UZ a spring can act *Both ways*,
  *Compression only* (against the global axis) or *Tension only* (along it). A spring can sit on a joint with restraints; on a restrained
  direction it has no effect. Springs are drawn as a small coil beside the joint, and their forces are
  reported with the reactions.
- **Line and area springs** (soil under a grade beam or a mat, soil against a wall): **Define > Springs and Links > Line Spring
  Properties** / **Area Spring Properties** make named properties: stiffness per unit length along the
  frame's local 1, 2, 3 and about local 1 (kN/m/m, kN·m/rad/m), or per unit area along the area's local
  1, 2, 3 (kN/m³; U3 of a floor is the subgrade modulus). **Assign > Frame Assignments > Frame Line Springs** / **Assign > Area Assignments > Area
  Springs** put one on the selected frames or areas (not on null frames or openings). The analysis puts
  them at the joints of each analysis element: a frame end gets the stiffness times half the element's
  length, an area corner the stiffness times its share of the element (as a uniform area load is shared;
  a meshed floor shares its spring among its mesh joints). So a beam drawn as one long frame has its
  spring at its two ends only: draw it in pieces (or let a meshed floor cut it). The springs' forces are
  in the reactions of those joints. U2 and U3 of a line spring and U3 of an area spring can act *Both ways*,
  *Compression only* or *Tension only*: a compression-only U3 lets a mat lift off the soil on the -3 side of
  the area. One-sided springs (joint springs too) act in nonlinear static cases, construction stages and
  nonlinear direct-integration histories; linear cases use the stiffness both ways. Properties,
  the tables (*Spring Properties*, the Frames and Areas tables), the Model Explorer and View > Set Display Options (*Springs*) show them. Examples: tests/benchmarks/b60_beam_on_elastic_foundation,
  b61_mat_on_winkler_springs.
- **Draw > Draw Rigid Link** (toolbar **Link**): click joint to joint, like the Frame tool. The two joints
  then move as one rigid body, e.g. a rigid zone where a beam meets a column, or a bracket. Links are
  named K1, K2… (labels L) and drawn as thick light lines. They are exact (no "very stiff member"), like a
  link with all six directions *Fixed*.
  - Links may not close a loop (a loop adds nothing; the joints are already rigid together).
  - Restraints go at one joint of a rigidly linked group, or at more when one joint's restraints already hold
    all the others' (both fixed, say); that joint takes the group's reactions.
  - **Linear links**: in **Define > Springs and Links > Link Properties** a property gives each of the six directions (U1, U2,
    U3, R1, R2, R3 in the link's local axes, 1 from the first joint to the second) *Fixed*, *Spring* with a
    stiffness, or *Free*, and dj2, dj3 (where the shears are measured, from the second joint). Choose the
    property under *Link* while drawing, or for a link in Properties (*Link type*, and its *Angle*, which
    turns local 2 and 3 about 1). A linear link keeps its ends as drawn; *Rigid* turns it back into a rigid
    link. An expansion joint is a linear link fixed only in the directions the joint holds (e.g. U2, the
    vertical shear across a horizontal link) and free in the others.
  - **Nonlinear links**: a direction that is not fixed can also carry a law for nonlinear cases: *Gap
    (compression)*, *Hook (tension)* or a *multilinear* curve in U1, or a *plastic* law in any direction (section
    7b). A gap carries force only once U1 has shortened by more than its *Opening*, a hook only once it has
    lengthened by more. Nonlinear static cases, construction stages, nonlinear direct-integration histories and
    modal histories with nonlinear links follow the law; linear cases use the *Stiffness (linear cases)*.
  - **Link forces of a linear link**: its springs' forces, and in a *fixed* direction the force the link
    carries there (e.g. an expansion joint's vertical shear V2, with the moment M3 it makes along the link),
    in the link's local axes, in the force diagrams and the *Link Forces* table; a *free* direction carries
    none. Where two fixed directions give the same condition (two links fixed in the floors' plane between the
    same two rigid floors), the analysis cannot split the force between them: the first link takes all of it
    and the run's notes count the other as already held. In direct-integration histories, forces in rigid
    links, diaphragms and fixed link directions include the inertia, ground acceleration and damping of the
    masses they hold, and a held body's reaction includes its mass; modal histories and response spectrum
    cases use the modes' forces. Story forces still
    count only the springs' forces of links.
  - With *Properties* ticked for links in View > Set Display Options, a linear link shows its property's name
    (a rigid link: *Rigid*); *Local axes* draws a linear link's axes turned by its angle. **Display > Tables >
    Links** lists each link's property and angle, and **Link Properties** gives each direction *Fixed*, *Free*
    or its spring's stiffness, with dj2 and dj3.
- Results: links follow the deformed shape, show force diagrams (click one in *Member forces*), and have
  a *Link Forces* table. Example: tests/benchmarks/b15_portal_springs_rigid_zones is a portal frame on
  springs with rigid end zones.

## 5. Run and results
- **F5** (Analyze > Run Analysis). OSAB first checks the model (no supports, joints not connected,
  and so on) and tells you what to fix. The desktop app uses every processor core.
- **An unstable model still runs.** Where the structure has no stiffness (a part that is not held, a
  mechanism), the run goes on with a tiny stiffness there: a warning names the joints and directions, the
  joints are highlighted in the view, and **Display > Tables > Unstable Joints** lists them all (with the
  digits lost). The results of the whole structure can then be wrong, not only near those joints (a
  load there often shows as an absurdly large displacement): correct the model first. **Analyze > Analysis Options** can make the run stop instead (*Stop the analysis*). A case
  that fails on its own (a modal case that does not converge) is named in a warning; the other cases keep
  their results.
- **Results are saved with the model** (desktop app): **Save** after a run also writes a folder
  `<name>.results` next to the model file, and opening the model brings its results back without a new
  run, as long as the model in the file is the one they were made for (any change needs a new run). A
  case's values are read only when you show them, and the cases of a run go to the disk as they are solved, so models
  with many load cases need little memory. A model that was never saved is solved into a temporary folder, removed when
  the app closes, by the next run, and at once when a run fails or is refused: save to keep the results. When a file of
  the results saved before is in use for more than about two seconds (a virus scan, a sync, a second OSAB window), OSAB
  saves the model, leaves those results as they are and says so: the new results stay on screen, and **Save** tries
  again. When another model is opened during a run, the run
  goes on; its results are not shown with the other model. Those of a saved model are saved with its file.
- **A run of a saved model** (desktop app) writes straight into its `<name>.results` folder, so that large results lie
  on the disk only once. The results saved before stay until the first new ones are written: a run that is refused (an
  error in the model, not enough memory, an unstable structure set to stop the run) or stopped before that leaves them
  as they were. After that they are gone. When the run ends, the file opens with the new results without another **Save**
  if it holds the model that ran; if you edited the model since its last saving, save it to keep the results with it. A
  run that is stopped later, fails in a case or ends with the program leaves a folder marked as not finished: the file
  opens without results, never with a part of them, and the next run replaces it. A run from the command line into a
  `<name>.results` folder does the same. When another program has a file of the old results open, the run says so at its
  start and changes nothing.
- **Two runs or savings into the same results folder at once:** the folder never holds a mixture. Of two savings the last
  one stays. A run with `--add` adds only to the results it began with: when others came there meanwhile, these stay and
  it ends with an error. Run it again. While a full run writes its results, another full run into the same folder ends
  with an error and changes nothing there.
- **The same file in two windows** (desktop app): when a run or a saving in one window replaces the results that another
  window shows, the other window gives no more values and asks you to open the file again. What is on its screen already
  is of the earlier results.
- **A model too big for the computer's memory** (desktop app): before the heavy part of a run, OSAB estimates
  the memory it needs and plans the run around the free memory (less a reserve). When the fastest way does not
  fit, it keeps the load cases' values for combinations with a maximum and a minimum in a temporary file (the
  system's temporary folder; from the command line, next to the results file; deleted after the run), then
  solves fewer load cases at a time, then factorizes the stiffness on fewer threads. The results are the same;
  the run takes longer, and a message says what was changed. If even the smallest plan does not fit, the run
  stops and says how much is needed and how much of the free memory a run may use (all but a tenth, at least 1 GB); the free memory is measured while the run is being prepared, so running it anyway may still fit. A coarser mesh or closing other programs helps. You
  can also choose **Run anyway** (the smallest plan), but the computer may become very slow until the run ends.
  (Command line: `osab solve --force`; `--memory 12` sets the free memory to assume, in GB; `osab mesh model
  --estimate` gives the estimate and the plan without running.)
- **Equation order:** before factorizing, OSAB numbers the equations so the factorized stiffness stays small.
  It works out two orders (minimum degree, and nested dissection, which cuts the model by planes again and
  again) and keeps the one with less work; on large buildings nested dissection can cut the factorization time to about a third. The
  choice depends on the model alone, so a model gives the same results on every computer, whatever its memory
  and number of threads. (Command line: `--order md|nd|auto`, `auto` by default.)
- **Analyze > Load Cases to Run** chooses which cases a run includes: untick *Run* for a case to leave it
  out. A case left out has no results, and neither has a combination that uses it (the dialog lists
  them). The modal case still runs while a response spectrum case runs, because the spectrum case needs
  its modes. *Status* shows which cases have results (*Finished*). Click a row to select it (Ctrl+click
  adds a row, Shift+click a range); the buttons switch the selected cases on or off or delete their
  results (deleting the modal case's results also deletes the spectrum cases'; combinations that use a
  deleted case go too); **Analyze > Delete All Results** deletes every case's results at once. A run keeps
  the results of finished cases even when they are set not to run.
  **OK** keeps the settings without running, **Run Now** keeps them and runs. Changing these settings
  keeps the results.
- **F6** deformed shape, **F7** member forces, **F8** reactions, **F4** back to the model.
- **F4** (Display > Undeformed Shape, toolbar *Model*) also returns to the default display: no loads,
  labels, extrusion, local axes or analysis mesh. The view, zoom, selection, hidden objects, results and
  the other display options stay.
- In *Member forces* pick the component (M3, V2, P, ...) on the left. Moments are drawn on the
  tension side; in a plan view a beam's diagram is turned into the plan (its below side to the right of the
  member, seen from above). Click a member to see its shear, moment and deflection along the length. Hovering a
  diagram snaps to the nearest output station and shows its member, its distance from end I and the component's
  value with its unit. *Show values* writes the values on the diagrams; it is off until you tick it. Your choice
  is saved in the model file, and the last choice on this computer is where a file without one starts. **Right-click a frame** on the member force diagram for its **diagram window**
  (*Diagram for Beam B12 at Story 3*; columns and braces too): pick a *Load Case*, *Load Combination* or *Modal
  Case* (with its step, or Max or Min, or its mode); *End offsets* gives where the clear part starts and ends along
  the frame (*I-End* and *J-End* move the location there) and the frame's *Length*; *Component* shows the *Major*
  plane (V2 and M3), the *Minor* one (V3 and M2) or *Axial and Torsion* (P and T). Four diagrams: the
  *Equivalent loads* (the steps of the shear diagram: blocks with their value for loads along the span, arrows for
  point loads, and at each end the force and moment that hold the frame; none for Max and Min), the *Shear*, the
  *Moment* (thin lines at the output stations) and the *Deflection* in the plane (a beam's major plane down
  positive), *Absolute*, *Relative to Frame Minimum*, *Relative to Beam Ends* (the default) or *Relative to Story
  Minimum* (the least of the story's joints). *Show Max* gives each diagram's largest and least value with where
  they are; *Scroll for Values* draws a location line through every diagram (click or drag in a diagram, or type the
  distance from end I) and gives the values there. Values are straight between the output stations, as the
  diagrams are. A mode has no member forces: only its deflection is shown, from its joints. *Scale*: *Auto*
  (the default) sizes deformed shapes and diagrams to the view; untick it and type a number to multiply that
  size. Two options for a deformed, mode or buckling shape, both off by default and kept on this
  computer: *Wire shadow* draws the shape over the faint wire of the model where it was (off: the shape alone; the
  grid and supports stay); *Cubic curve* draws each frame as a smooth cubic curve from the displacements and
  rotations at its ends (off: straight lines through the results along the member for a deformed shape, and between
  the joints for a mode shape). The curve is the shape of the ends' movement only: it leaves out the loads along the
  member; at an end with a bending release it has no bending there. Trusses and links stay straight. *Animate*
  (off by default for a deformed shape) swings a load case's or combination's deformed shape as it does a mode shape; an envelope's maximum and minimum
  and a response spectrum case's sizes are not one shape and are not animated. On a history case *Animate* plays
  the case instead: its saved steps in time order, whichever of its results is picked (Max and Min are not steps
  and do not play). **▶** plays and pauses; the *Step played* slider draws any step, its number, place and time
  written under it; *Speed* runs the case at 0.1 to 4 times real time; *Loop* starts again from the first step
  (off: it stops at the last). Every step is drawn at one scale, the case's largest displacement (from its Max and
  Min) at the usual size times *Scale*, so the steps compare true to size. Frames are drawn from their joints
  (straight between the analysis mesh's joints, or as cubic curves with *Cubic curve*), with the links, areas and
  joints; *Wire shadow* stays; *Area contours* are recoloured at every step on one *Colour range* for the whole case
  (your own, else the case's Max and Min of that contour: the size from 0), so colours compare between steps and the
  legend does not move. While it plays, the results' *Value*, step box and *Time* slider step aside: the player's
  step and time are the one readout (untick *Animate* to pick Max, Min or a step there). The shape moves without the view
  being built again. The desktop app makes each step from the modes when the playback first reaches it and keeps
  as many as fit in about 256 MB (a few thousand steps of a small model, some tens on a tower of 100,000 joints);
  when the next step is not ready the playback waits for it, so a large model plays at the pace its steps arrive.
  In the browser only the steps that keep their values (the case's snapshots) play. A history case's *Value* list
  always offers *Step*: its step box counts every saved step (*of 880* for 880 saved rows), and its arrows and a
  typed number go to any of them as the *Time* slider does (the desktop app makes each one from the modes; its
  frames are drawn between their joints).
- **Display > Export Animation…** (also a button under the playback) saves what the active view animates as a
  video or a moving picture: a history case's steps, or the swing of a deformed shape, a mode or a buckling shape
  (tick *Animate* first). *Format*: WebM or MP4 video, or GIF. *Size*: the view's own, 720p, 1080p, 1440p, 4K or
  a width × height of your own; the view keeps its framing (a frame of another shape shows more of the model, never
  less) and lines, joints and texts grow with the frame. *Frames a second* (30 by default, 15 for GIF). Video:
  *Quality* low, medium or high, or a bit rate of your own. GIF: *Colours* (up to 256 per frame), *Dithering*,
  *Frames skipped* between two kept ones, and *Times played* (0: forever). A history case: the *First step* and
  *Last step* (in time order) and the timing, *At a speed* (times real time) or *In a total length* (seconds); a
  swing: how many *Cycles*. *Background*: the theme's, white or black; an optional *Title* at the top and the case
  with its step and time (or mode and period) at the bottom. The window shows the frames, length and an estimate
  of the file's size, and warns when the file will be large. **Export…** draws each frame in the view one after
  another (a slow computer drops none), with its progress and **Cancel**, then saves the file where you choose (the
  browser downloads it). MP4 needs the computer's H.264 encoder: without one the window says so; WebM and GIF work
  everywhere. The settings are kept on this computer; **Reset to defaults** brings back the first ones.
- On the deformed shape, *Area contours* colours the areas by |U| or by UX, UY or UZ (with the same *Colour
  range* as shell contours, and its legend). A mode shape and a buckled shape have them too: there the numbers are
  the shape's own values as the analysis normalised it (the legend says *Shape values*), not lengths, so only how
  they compare across the model counts. A swinging shape (a mode, a buckled shape, or a deformed shape with
  *Animate*) is coloured on the range of its whole swing, symmetric about 0 for a direction (0 up for |U|), and the
  colours follow the swing: a direction's colours mirror through the middle of the scale each half cycle, |U|'s
  only grow and shrink; the legend stays. Your own *Colour range* is used as it is. Exported animations carry the
  colours and draw the legend.
- In *Reactions* the *Components* ticks (FX, FY, FZ, MX, MY, MZ) choose which reactions are drawn.
- **Ctrl+T** tables (Display > Tables) opens *Choose Tables* first: a tree of *Model Definition*
  (properties, connectivity, loads) and *Analysis Results* (joint, element and structure output, modal
  results, analysis mesh). Tick tables or whole groups, pick the load patterns and the load cases /
  combinations to show (Ctrl+click or Shift+click for several; all by default), then **OK**. Only then
  are the tables built and the chosen cases' results read, so a large model opens the dialog at once.
  A bar shows the reading (*Reading results: 12 of 40…*) with **Stop**, which shows what was read so far.
  Result tables list every chosen case, with a *Case* column first.
- **Results on request.** A view or table reads only the kind of results it shows: the deformed shape and
  reactions the displacements and reactions, member forces the members' stations, shell forces the shell
  corners, story and pier tables their own results. The status bar says what is being read (*Loading the
  shell forces of DEAD…*). If a binary block carries a different kind, the desktop app rejects it and
  reports the requested and received kinds. **Options > Preferences > Store results worked out after the run** (on) keeps
  those worked out later with the results; **Analyze > Delete Derived Results** deletes them
  to free disk space (the displacements and reactions stay; the rest is worked out again when shown).
- In a table, click a column's heading to sort by it (again for descending, a third time for the table's
  order). The row under the headings filters each column: text finds the cells that contain it; for
  numbers `> 5`, `<= -2`, `= 0`, `!= 0` or a range `1..3` (in the units shown). *Copy as CSV* copies the
  rows as shown, *Save as CSV…* saves them as a file. **Export to Excel…** saves every chosen table into
  one Excel workbook, a sheet each (the table's name, the column names, the units, then the rows). Long tables draw only the rows on screen, so scrolling stays quick. *Choose Tables…*
  goes back to the tree; the choice is kept until the app closes.

### Editing tables

- **Which tables can be edited.** Model definition tables that have an **Edit** button in *Display > Tables* can be edited directly in the grid and imported from Excel: **Materials**, **Frame Sections** (general/parametric properties; shape parameters stay read-only), **Area Sections** (shells; decks stay read-only), **Load Patterns**, **Pier Label Definitions**, **Spandrel Label Definitions**, **Groups**, **Joints**, **Frames** (section, material, type, angle, joints), **Areas** (section, angle, diaphragm; corners and openings stay read-only), **Joint Restraints**, **Joint Springs**, **Frame Modifiers**, **Area Modifiers**, **Pier and Spandrel Label Assignments**, **Group Assignments**, **Joint Loads**, **Frame Loads**, **Area Loads**, **Load Cases** (linear static cases only; nonlinear, modal, and staged cases stay read-only), and **Load Combinations**. **Joint Restraints**, **Joint Springs**, **Joint Loads** and **Frame Loads** are listed also while they are empty, so that their first row can be added there. Every other table stays read-only and its tooltip states why (either generated by the analysis or edited in its own window).
- **Editing, copy/paste, and errors.** Click **Edit** to enter edit mode: type into cells (numbers are entered in the current display units; untouched cells keep their full base-unit precision), use **Add Row**, **Delete Selected**, and **Fill Down**, or copy and paste tab-separated blocks to and from a spreadsheet (rows pasted past the bottom become new rows). Click **Apply** to commit all changes to the model as one undo step (**Ctrl+Z** reverts the whole edit), or **Cancel** to discard. If any cell or cross-reference is invalid (such as a negative area, an unknown material/section/joint, a duplicate name, a frame moved to two joints that another frame already joins, or deleting a referenced item), nothing is written to the model: an error summary bar appears above the grid, every offending cell is highlighted, and clicking an error jumps straight to that cell.
- **Places in the Frame Loads table.** *From* and *To* are distances from end i in the units shown, not shares of the length. An empty *From* or *To* means the frame's own end, so a load with both empty acts on the whole frame. A point load has its distance in *From* and always needs one. A place off the frame is refused, with the frame's length in the message.
- **What an Excel spreadsheet must hold for Import from Excel…** Click **Import from Excel…** to load an `.xlsx` workbook (stored or deflated zip, up to 10 MB; shared strings, inline strings, numbers, and formula stored values are supported). Each sheet is matched by its table name in English or Indonesian (either from the sheet tab name or a `TABLE: <name>` first row). Columns are matched by name in either language and in any order; missing columns stay unchanged on existing rows. Upper and lower case do not count; a heading that could be either of two columns is reported as an error. Rows with a name (or a joint or object) change the model row of that name; load, load case and combination rows change the row with the same text cells, and a row that fits none is new, unless the file has as many rows as the table or the rows not in it are deleted: then it changes a row left over, as long as there is one. With **Leave them**, a row that could stand for more than one is reported as an error. A units row beneath the column headers (matching what **Export to Excel…** writes) converts values automatically when the sheet's units differ from the current display system; an unknown unit is reported as an error. Before applying, a preview lists per-table counts (*Changed*, *New*, *Deleted*, *Unchanged*, *Errors*) and lets you choose **Rows not in the file**: **Leave them** (default) or **Delete them**. Clicking **Apply** commits all imported tables in one undo entry.
- Any change to the model clears the results; press F5 again.
- **Cracked factors** (cracked cases) colours each floor element and beam element by its bending stiffness
  factor. When the run designed bars (Analyze > Cracking Settings with design combinations; a staged case may
  stand in a design combination when it saves its last stage only), *Show* offers the
  designed bottom or top bars instead: the floors' per unit width (mm²/m, in²/ft) in the chosen direction, or,
  with *Bars of* set to *Beams*, each beam element's bars at the middle of its clear length (mm², in²). Beams
  that cannot be designed are grey and left out of the colour range; hovering a beam shows its bars (the
  largest over its pieces) and the reason. **Display > Tables > Designed Beam Bars** lists each beam element's
  top and bottom bars, its frame, and why it cannot be designed.

## 5b. Load combinations
**Define > Load Combinations**: *Add New*, a name, the **type** and rows of load case
(or another combination) and **scale factor**; *Add Row* for more, ✕ removes a row; *Add* saves.
- *Linear Add*: the scaled results added, e.g. ULS1 = 1.2 DEAD + 1.6 LIVE.
- *Envelope*: the largest and the smallest of the parts, e.g. ENV of ULS1, ULS2, ULS3.
- *SRSS*: the square root of the sum of the squared scaled parts, as a plus and a minus result (the
  sign of a factor makes no difference). A part that has a Max and a Min counts with the larger size.
- *Mean (record sets)*: the mean over the parts, one for each record of a set, by the rule you choose under
  *Mean of*. *Peaks*: each part counts with its larger size, and the mean is shown as plus and minus that number
  (for drifts and anything checked by its size). *Extremes*: the mean of the maxima and the mean of the minima
  (where the sign matters). Put gravity inside each record's part before the mean. **Define > Functions > Record
  Sets** makes this combination for a set.
Results: the *Load case* list on the left (and in the tables) also lists the combinations. A Linear
Add of plain cases gives one result; an Envelope, SRSS or Mean (or a Linear Add containing one) gives two, shown as e.g. **ENV (Max)** and **ENV (Min)**
(Max and Min steps). Each value is enveloped on its own, so the Max diagram of M3 and the Max of
V2 may come from different cases. A multi-step case (for example an automatic wind pattern with all its
load cases) gives one result per step, listed as e.g. **WX (step 1)**, **WX (step 2)**. When the tables show a
result with steps, the *Case* column holds the name and a *Step* column the step (Max, Min or its number).
Renaming a load case renames it in the combinations; a load case or
combination that a combination uses cannot be deleted. **Make Nonlinear Case** makes one nonlinear static case
from a Linear Add of linear static cases, with its factored loads together: nonlinear results cannot be added.
Example: tests/benchmarks/b26_load_combinations.

## Construction stages
A construction stages case builds, changes, removes and loads the structure in sequence, one stage after
another.
1. **Define > Load Cases**: *Add New*, **Case type** *Construction stages*, and a name. Every operation in a
   stage acts on a group: **All (the whole model)** is always offered first—even before any group exists—and
   names every joint, frame, link and area (if you define a group named `All`, your group wins); create
   smaller groups in **Define > Groups**. Optionally set **Start from** to continue from an earlier
   nonlinear static or construction stages case (what is built, its forces and its loads stay). Each stage
   has a number, an optional name, optional **Days**, and buttons to copy, move up/down or delete the stage.
   Click **Check stages** (or *Apply*) to validate the sequence with the mesher; any refusal is shown under
   the stage it belongs to.
2. **Order inside a stage**: within each stage the solver always runs **Remove**, then **Change section**,
   then **Add**, and finally **Load** (with a pattern, scale factor, and where it acts: *Everything there*,
   *Added in this stage*, or a chosen group). An object may appear in only one structural operation
   per stage. When you need a different order—for example, loading a prop before removing it, or adding a
   member in one step and changing its section later—put them in two separate stages.
3. **Nonlinear parts**: gaps, hooks, one-sided springs, plastic and multilinear links, frame hinges and
   fiber walls all act in construction stages. Each nonlinear part counts from the stage that adds its
   frame, area or link, entering unstrained with zero deformation, force and memory; before that stage it is
   not part of the model and is omitted from results views (including Hinge States, link forces and fiber
   wall contours) and tables.
4. **P-Delta and Solution control**: set **P-Delta** to *None* or *From its own axial forces* (acts from
   the case's own axial forces through all stages; a part added in a later stage stands plumb when it is
   added, and a change of section keeps the lean). Under **Solution control**, **Events**, **Balance
   tolerance** and **Iterations** act in each stage by itself; leave fields empty to use the defaults. The most
   steps (`max_steps`) is set in the file only.
5. **Days** pass after the stage's operations and loads; a stage's day count in the results is the sum of
   the days up to then. The load steps show the opening day. With time effects, the time steps that follow
   show the days as they pass. Without time effects the duration does not change the structural response.
6. **Change section — Keep and Drop**: a changed part starts without stress, with its new section, from the
   shape it has at that moment. Changing the section of frames keeps their own material (the file gives each
   frame its own material, whatever its section); the form shows a hint under the row when the chosen group
   holds frames. An area takes the material of its new section. **Keep** (default): the loads already on it
   stay, the structure finds balance under them again, and the reactions still equal the loads applied.
   **Drop** takes the loads already on the changed parts away, their own weight too: a beam that carried
   80 kN then has reactions of 0 until a later stage loads it again. Loads on joints stay. Use *Drop* only to
   compare with a calculation that works that way.
7. **Results of every stage** and **Load steps per stage**: leave *Results of every stage* off to keep only
   the end of the final stage (the results picker shows *Shown: the end of stage …*). Turn it on to save
   every stage, along with **Max** and **Min** envelopes; the results picker then offers **Stage** with the
   stage names (and a second step list when *Load steps per stage* is greater than 1). **Load steps per
   stage** (`stage_steps`) is offered always, whether *Results of every stage* is on or off: each stage's
   loads go on in that many steps, and with *Results of every stage* on, each step is saved (a stage that
   removes or changes something saves only its final load step before any time steps). Parts that are not yet built or have been removed are
   hidden in results views by default (*Hide parts that are not there*, also for cases after a staged case
   and combinations; a combination hides a part only when no case in it has it).
8. **Joint displacements**: a joint's displacement is measured from the moment it is first added to the
   built structure, so newly added parts enter unstrained at zero displacement regardless of how earlier
   stages deformed.
9. **Stopped cases**: if a stage finds no balance (or is unstable, with *Stop the analysis* chosen in
   **Analyze > Analysis Options…**), the case stops cleanly and keeps the results of the stage before the
   one that stopped (or, if it stopped in the first stage, no load and nothing built). The results picker
   and messages name the stage, the load level and the reason.
10. **Load combinations**: a staged case can be included in a load combination. When *Results of every stage*
    is on, the combination uses the case's **Max** and **Min** envelope across its saved stages; parts that
    are not present in a stage count as zero in that stage.
11. **What is refused**: adding an object that is already built, removing or changing one that is not there,
    or putting the same object in two structural operations in one stage; an unknown or empty group, unknown
    section or pattern, or non-positive *Load steps per stage*; model-wide P-Delta from mass, automatic
    column/wall stiff zones, or large displacements; changing the section of links, of frames and areas in
    one group, of a frame without a section, with hinges, with a nonprismatic section (old or new) or with
    an insertion point off its centroid, of an area with an offset or fibers, or between Shell and Membrane;
    multi-step, user wind/seismic, notional or program-made wind/seismic patterns, loading a disconnected
    joint, or self-weight on a part whose section changed in that or an earlier stage; overlapping areas not
    present in the same stages, a Membrane floor without a supporting beam (or removing it or dropping its
    loads), or a rigid link (or link with fixed directions) absent while both its joints are present.

### After the last stage
Other cases can run on the building as it stands at the end of a construction stages case. Parts that are
not there at the end carry no stiffness, mass, damping or load, and report zero results.
- **Lateral loads on the building as built**: in a linear static case (**Define > Load Cases**), set
  **Stiffness** to *At the end of …*. Its results are of its own loads only; loads on parts that are not
  there are left out, with a note.
- **Its modes, spectrum and buckling**: a modal case or buckling case (**Define > Load Cases**) can also
  take **Stiffness** from the end of a staged case; absent parts carry no stiffness or mass. A response
  spectrum case or modal time history then uses that modal case through its **Modal case** setting.
- **A pushover, further stages or an earthquake going on**: a *Nonlinear static* (pushover) case, another
  *Construction stages* case, or a direct-integration time history can set **Start from** to the end of the
  staged case. It continues from the built structure's final state, forces and loads, and reports totals
  (with joint displacements still measured from when each joint entered).
- **If the staged case stopped**: every case after it is not run (marked *Not run* with the reason wherever
  a case is picked), and neither its zeros nor combinations using it are shown as results.
- **What is refused after stages**: program-made wind or seismic loads while part of the building is
  missing; loading an absent Membrane floor; changing a section or adding a part back in a staged case that
  keeps the prior case's P-Delta (give it **P-Delta** *From its own axial forces* of its own); modal
  damping or Rayleigh damping by period ratios from a modal case that does not stand on the same end; and
  using a modal case on a nonlinear end as the model's first modal case while an auto wind or seismic load
  takes its period from the modes.

### Creep, shrinkage and strength gain
A construction stages case can include concrete aging (strength and stiffness gain), creep and shrinkage so
you can assess shortening and force redistribution as construction proceeds.

1. **Concrete time properties**: in **Define > Materials**, select a concrete material (with compressive
   strength entered), tick **Include time-dependent properties** under **Time properties**, choose **Code** (*CEB-FIP 90* or *CEB-FIP 2010*), and
   tick **Strength gain**, **Creep** and/or **Shrinkage**. Set **Relative humidity** (%), **Shrinkage
   starts at** (days) and **Cement coefficient s** (and for *CEB-FIP 90*, **Shrinkage coefficient**). The
   plot shows the resulting creep coefficient, shrinkage strain or modulus against age on a log scale for a
   chosen notional size and age at loading. Time properties on a material act only in construction stages
   with time effects turned on.
2. **Section notional size and bars**: in **Define > Section Properties > Frame Sections**, set **Notional size** (leave blank
   for rectangles and circles to use $2A / \text{perimeter}$) and **Bars for creep: area** and **modulus**.
   For walls, set **Bars for creep: vertical**, **horizontal (ratio)** and optional **modulus** in
   **Define > Section Properties > Area Sections** (or override per wall in **Assign > Area Assignments > Area Section / Local Axes…**).
   Creep and shrinkage count the bars of columns and inclined members: the ones you enter, or 1 % of the
   section's area when you enter none; enter 0 for a member without bars. Beams are taken without bars, even
   when their section has some. Walls have 0.25 % each way unless you enter other values. Slabs do not creep,
   shrink or gain strength in this version; the run's messages say so.
3. **Construction stages with time effects**: in **Define > Load Cases** (*Construction stages*), turn on
   **Creep, shrinkage and strength gain (materials with time properties)** under **Time effects**, and set
   **Time steps per stage with days** (1, or 3 and more). Enter each stage's **Days** (which pass after
   that stage's operations and loads) and **Age when added (days)** on each **Add** row. Re-adding a removed
   part gives it a new age. Age zero can greatly overstate creep, so enter the concrete age at addition.
   Note that a rigid floor holds beam lengths, so shrinkage puts them in tension.
4. **Growing vs. equal time steps**: by default (**Lengths of the time steps**: *Growing: short ones
   first*), each hold is divided so the first steps are short—because concrete creeps fastest at first—and
   later steps grow as creep slows. When concrete stands beside steel or members with very different bars or
   ages, force moves between them over the hold; a redistribution of more than a fifth in one time step
   raises a warning suggesting more time steps or splitting the duration into several stages with short holds
   first (frames below 1 % of the largest starting stress measure are excluded). Equal steps over a long hold
   may still warn even at 50 steps; choose *Equal (to compare)* only to compare with a calculation that divides
   holds evenly.
5. **Results over time**: with **Results of every stage** on, the stage picker and result labels show each
   stage with its elapsed days (for example, `L3, day 90`). **Display > Histories** plots monitor histories
   against **Time (days)**.
6. **Comparing with another calculation**: see *Checking moments* below. OSAB creeps the full elastic deformation
   along a loaded member between its joints: even a beam fixed at both ends can deflect further at midspan
   under a load that stays in place.

Two settings help to compare with a calculation that works differently: **Creep of frames**: *From the end forces (to
compare)* (below) and **Lengths of the time steps**: *Equal (to compare)*. *Drop*, on a change of section, removes
the loads from the parts whose section a stage changes.

### Creep, shrinkage and strength gain: what the numbers mean

A column under a steady load keeps shortening as the concrete creeps. Drying shortens it even
without load. As the concrete gains strength, its modulus rises. A lateral load on the finished
building meets the modulus each member has reached at its own age. The clock stands still for
that load. Only another construction case with time effects advances it.

Give each group the age of its concrete in days when it comes in. For example, a column added
at seven days is 97 days old after a 90-day hold. Use the age at loading with care. Concrete
loaded at birth can creep many times more than concrete loaded at 28 days. A replacement
section keeps the age and starts free of stress.

These effects act on frames and walls. Slabs stay elastic. The solver refuses a fiber wall
with time effects in its material. A rigid floor holds its beams' lengths. Shrinkage can then
put them in tension, as much as uncracked concrete would carry.

In a heavily reinforced member, bending creep may be a little too large. The bars hold back
the lengthening only. Shear creeps like bending, so beams may deflect a few percent more than
when only bending creeps. The difference can be greater in short, deep members.

**With P-Delta** a member that creeps goes on leaning, and the lean makes it creep more. Loads that a
building holds upright on the first day can be too much for it over the years: it leans on and on, and
every step is still in balance. A warning names the joint and the stage when a joint goes sideways by more
than a twentieth of the building's height while the days of a stage pass. Do not use the results from
there on. Make the building stiffer, or its loads smaller.

**Choosing time steps.** Steps grow inside a hold because concrete creeps fastest at first.
Where concrete stands beside steel, take 50 steps, or put short stages first, 10, 90 and 900 days;
the note after the run says where one step moved too much force.

For example, a concrete column beside a steel one carries 500 kN of 1,000 kN at first.
The table gives its share after 10,000 days. A finer calculation puts it near 190 kN.

| Steps | Growing | Equal |
| ---: | ---: | ---: |
| 17 | 135 kN | −36 kN (tension) |
| 50 | 154 kN | 36 kN |

Equal steps are there for comparison. In a building all of concrete the two differ little.

**Checking moments.** Displacements and axial forces of a creep analysis can be compared directly with
another calculation. Moments of loaded beams may differ, and here is why. A beam that creeps alike everywhere keeps its
moments under a constant load. Check a fixed-ended beam with a uniform load q over a span L.
The end moments keep their magnitude q L² / 12. *From the end forces (to compare)* works out a beam's
creep from its end forces only. Its moments then depend on the number of time steps and on the
number of pieces a beam is cut into. Use it to compare, not to design.

## 5c. Response spectrum
A response spectrum case gives the largest response of the structure to a design earthquake, from its
modes (the modal case) and a spectrum: the acceleration a single-mode structure feels against its period.
1. **Define > Functions > Response Spectrum Functions**: *Add New*, a name, and the **function type**:
   - *User table*: one row per point, the period in seconds and the value (e.g. in g), with a space, tab
     or comma between (rows copied from a spreadsheet paste straight in). Between points the value is a
     straight line; before the first point and after the last it stays the same.
   - *ASCE 7-16*: Ss, S1 (g), TL (s) and the site class. Fa and Fv come from the code's tables (leave
     them empty) or are typed in (class F and some class E sites need a site study). The dialog shows Fa,
     Fv, SDS and SD1.
   - *ASCE 7-22*: the design spectrum from SDS and SD1, or the MCER spectrum from SMS and SM1 (g), and TL
     (s). The site class is kept with the function and does not change it. A multi-period spectrum goes in
     as a user table.
   - *KDS 41 17 00*: the seismic zone (I or II) or the ground acceleration S, with the site class (S1 to S5)
     and *deep stiff site* where rock lies more than 20 m down with a shear wave velocity of 360 m/s or more
     (Fv × 0.8); or SDS and SD1 typed in. TL in s (5 if left as it is). The dialog shows Fa, Fv, SDS and SD1.
   The code functions are kept as points (0, T0, TS, then every 0.2 s to 2 s and every 0.5 s to 10 s),
   with straight lines between them.
   The **damping ratio** is the one the function is given for (usually 0.05). The plot shows the function.
2. **Define > Load Cases**: *Add New*, **Case type** *Response spectrum*, a name, and rows of
   **direction** (X, Y or Z), **function**, **scale factor** and **angle**. The scale factor turns the
   function's values into an acceleration: 9.80665 m/s² for a function in g (in US units 386.09 in/s²).
   The angle turns an X or Y row about Z. Then the case's **damping**, the **modal combination** (CQC, the
   usual; SRSS; Absolute), the **directional combination** (SRSS; Absolute with its factor, e.g. 0.3 for
   the 100/30 rule; CQC3) and the **eccentricity ratio** (e.g. 0.05: the floors' mass moved by 5 % of
   their width, as a torsion on each diaphragm). The first spectrum case turns the modal case on (12
   modes) when it is off; it cannot be turned off while spectrum cases exist.
3. **Run.** A spectrum case's results are **sizes** (all positive): each value is combined over the
   modes on its own, so the values in a row need not happen together. Use spectrum cases in **Load
   Combinations** like other cases: they count as plus and minus (e.g. 1.2 DEAD + EQX gives a Max and a
   Min).

**Display > Tables** after a run: *Base Reactions* (every case: the sum of the support reactions and
spring forces about the origin), and for models with stories *Story Drifts* (the largest of each story
and direction), *Joint Drifts* (each joint at a level over the joint below it, divided by the height
between them; a joint that nothing reaches, or a frame's foot above the level below, gives none) and *Story Forces* (P, VX, VY, T, MX, MY at the top and the bottom of each story; a linear link
counts by its springs only, in the story of its upper joint and only at a cut at one of its ends, so a link with a
fixed direction crossing a cut, or one spanning more than one story, can leave a story's forces out of balance
with the loads above the cut). With
diaphragms, *Diaphragm Center of Mass Displacements* gives UX, UY and RZ of each diaphragm at its center of mass
per story and case (the center X, Y, Z, the diaphragm's masses and the joint the motion comes from); a rigid
floor's row is the floor's motion at its center, a semi-rigid floor's carries the motion of its nearest joint
rigidly to the center (and shows no mass), and *Diaphragm Center of Mass Displacements (modes)* under Modal
Results gives each mode's. For response spectrum cases *Diaphragm Accelerations* gives, per diaphragm and
story, the largest acceleration of its joints in each direction (the floor's generated mesh joints left out).
`osab results <name>.results get --case C --kind stories` has the same rows (`diaphragm_cm`,
`diaphragm_accelerations`). Examples: tests/benchmarks/b63_spectrum_columns, b64_spectrum_building.

## 5c2. Time functions and ground motions
History cases are loaded by functions of time. **Define > Functions > Time Functions**: *Add New*, a name, and how it is
**defined by**: values at equal steps (the step and the values), points (a time and a value per line), a **sine
wave**, or a record file beside the model. A sine wave takes its **period** (or its **frequency**: *Given by*
switches, the number turned to the other), **amplitude**, **cycles**, **steps per cycle** (8 at least: the wave is
sampled at the period divided by it and runs like values at that step), **phase** in degrees, **ramp-up cycles** (the
amplitude rising straight from 0 over them) and the **start time**; it is 0 before the start, and after its end the
last value stays (a whole number of cycles from phase 0 ends at 0). The plot shows the function as the form changes.

**Define > Functions > Ground Motions**: a motion is one or two of these functions (the second optional) with the unit of their
values and a scale. With no time functions yet, the dialog says so and offers *Open Time Functions*; *Add* waits for
a first component. The history case and record set forms give the same hint when what they pick from is empty.

## 5d. P-Delta
P-Delta adds the effect of the gravity loads acting on the deformed structure: columns under compression
get softer sideways. **Define > P-Delta Options** sets it for the whole model:
- *None* (the default).
- *Non-iterative, based on mass*: each joint with mass (the mass source's) pulls sideways by its weight
  over its height above the base. Quick, with no iterations; columns get no axial force from it.
- *Iterative, based on loads*: rows of **load pattern** and **scale factor** make the P-Delta load (e.g.
  DEAD x 1.2 and LIVE x 0.5). It is solved with P-Delta by iteration, and its axial forces in the frames
  and membrane forces in the shells give them their geometric stiffness.

Every case then uses that stiffness: load cases, combinations and the modal case (so spectrum cases too).

**Geometric stiffness of frames**: how a frame's axial force enters its stiffness, for P-Delta from loads, a
nonlinear case's own P-Delta and buckling cases. *Consistent* is the default (from the member's bent shape); the
comparison rules (**Analyze > Other Options**, section 2) use the chord joint to joint. A file may also hold
the chord over the flexible length (`"chord-only"`: the axial force over the flexible length on the end
translations; the rigid zones of the end offsets stay rigid bars carrying the force), kept as it is. *Chord joint
to joint* is the axial force over the whole length between the joints, rigid zones included, on the joints'
translations; its P-Delta moments run straight from joint to joint. With either chord each member stays straight between its joints, so a
column needs several elements to show its own bowing. Without rigid zones the two chords are the same. A
single-element cantilever gets 3EI/L³ − P/L sideways with a chord, 3EI/L³ − 1.2 P/L with the consistent one.
Shells keep their own. Example: tests/benchmarks/b81_chord_p_delta.
After **Run**, the run's messages (**Analyze > Analysis Messages**) say how many iterations it took. A structure that buckles
under the P-Delta load still gives results, with a note, and its modes have negative periods: check the
model. Examples: tests/benchmarks/b68_p_delta_columns, b69_p_delta_mass, b70_p_delta_building.

### Large displacements
For cables, slender columns loaded past buckling, guyed masts and other frames whose geometry changes noticeably
under load:
1. Open **Define > Load Cases…**, add or edit a **Nonlinear static** case, and set **P-Delta** to *With large
   displacements (frames)* (`"geometry": "large"`, file format 5). **Start from** stays at *Zero (unloaded)* and
   **Events** is off. Frame hinges (other than capacity-only), fiber walls, P-Delta from the mass, construction
   stages, and other cases naming this case are refused.
2. **Run** and view **Display > Deformed Shape**: automatic scaling uses scale `1` (real displacements) and *Cubic
   curve* is off so frames are drawn through their stations. Each frame tracks its rotated axes and chord elongation
   with P-Delta; areas keep P-Delta, and links, rigid diaphragms, rigid links and springs stay in small
   displacements (the run notes list what uses each).

- **Subdivide slender members and cables**: cut a slender column, arch or cable into **8 pieces or more** so the
  corotational chords follow the curve.
- **Load vs. displacement control**: load control stops cleanly at a load peak or snap-through (keeping reached
  steps); use displacement control (or conjugate displacement control) to follow the path past a peak.
- **Straight cables of truss members**: give pin-ended truss cables a small initial sag (zero sag has no transverse
  stiffness at the start), or model them as frames.
- **Load directions**: global loads (`X`, `Y`, `Z`) keep their fixed directions; frame local loads (`1`, `2`, `3`)
  turn with the member.
- **Do not scale or superpose results**: geometric response is nonlinear, so put combined loads in one
  large-displacement load case rather than scaling or superposing separate cases.

## 5e. Multiple modal cases and mass sources
A model can hold several named mass sources and several modal cases (file format 3 and later):
- **Define > Mass Sources…**: add, rename or delete named mass sources (the first is the default). Each
  mass source chooses its own combination of **Element self mass**, **Added joint masses**, and **Mass from
  load patterns**, together with lateral-only, lump-at-stories and split-frame mass options.
- **Define > Load Cases…** (**Case type** *Modal*): add one or more modal cases, each picking its own
  **Mass source**, solver type (**Eigen** or **Ritz** with starting loads), number of modes, and starting
  stiffness (the model's stiffness with P-Delta, unstressed without P-Delta, or the tangent stiffness at the
  end of a nonlinear static case).
- Response spectrum cases, modal history cases and direct history modal damping can each pick which modal
  case (or mass source) they use. **Display > Mode Shape** and **Display > Tables…** (*Modal Periods*,
  *Modal Mass Ratios*) let you pick the modal case to inspect.

## 5f. Buckling cases
A linear buckling case solves the generalized eigenvalue problem `(K + λ K_G) φ = 0` for the load factors
`λ` and buckled mode shapes `φ` under a chosen gravity or lateral load pattern.
1. **Define > Load Cases…**: *Add New*, **Case type** *Buckling*, a name, one or more load patterns with
   scale factors, and the number of buckling modes to find. *Stiffness* chooses `K`: the model's, the
   unstressed one, or the one at the end of a nonlinear static case, so it reflects an already-loaded structure.
2. **Run** and open **Display > Buckled Shape**, or **Display > Tables…** (*Buckling Factors*), to inspect each
   buckling mode shape and its critical load factor `λ`:
   - `λ > 1`: the applied loads are below the elastic buckling threshold (`λ` times the case's loads causes
     buckling).
   - `0 < λ ≤ 1`: the structure buckles at or below the applied load level.
   - `λ < 0`: buckling would occur only if the applied load pattern were reversed.

### Cases on cracked floors
To find the periods, lateral drifts, response spectrum results, or buckling factors of a building with cracked
floors and beams:
1. Open **Define > Load Cases…** and add or edit a **Linear static**, **Modal**, or **Buckling** case.
2. Set **Stiffness** to *Of the cracked case …* and pick a cracked load case (for a response spectrum case, pick
   a modal case built on that cracked case).

The cracking is frozen: the floors and beams keep the cracking they ended with in the cracked case, and the new
case's loads neither crack them further nor close them (results are of this case's loads only). Nonlinear static,
staged, and time-history cases cannot use a cracked case's stiffness or its modes. In **Load Combinations**, cases
on one single cracked case may be combined in any type (*Linear Add*, *Envelope*, or *SRSS*); together with
anything else (including the cracked case itself or a case on uncracked stiffness), only a *Linear Add* of parts
with one value each is allowed.

## 6. Slabs and walls (areas)
Areas are flat shells: **floors** (sloping less than 20°, labels F1, F2…) and
**walls** (labels W1, W2…; openings and null areas get F or W by their slope too), with any number of corners (an L-shaped floor is one area). OSAB
**meshes them automatically** when you run: floors are cut at beams and walls and divided into elements
of at most 1.25 m (the defaults; on irregular regions of a General mesh no element edge is longer than
1.1 times the size, and a mesh warning names any area where one is left), walls likewise; joints line up where floors, walls and beams meet. Frames that cross
(within 1 mm) are joined there, and a frame crossing an area's edge, such as a column passing a floor's edge, is split
and tied to that edge.
**Analyze > Mesh Settings** sets the floor mesh (*General*, the default, or *Rectangular*) and the
maximum sizes, *Finer near openings and re-entrant corners* (General only, on by default: half-size
elements there, in irregular regions only; four-sided regions keep an equal grid). **Assign > Area Assignments > Area Mesh Options** gives
selected areas their own size or no mesh (one element, then it needs 3 or 4 corners; make finer meshes with **Edit > Divide
Areas**; an area with more than 4 corners or a corner of 180° or more cannot be one, so it is meshed with the model's
settings and the run messages say so), and the "add restraints on edges" option. Frames are joined where they cross and split at area edges
whatever the areas' mesh options. Files from older versions with no auto mesh for the whole model open with every area
set to no mesh. **View > Show in View > Show
Analysis Mesh** draws the elements, also before a run. **Edit > Store Mesh** keeps the current mesh of
the selected areas in the file (a user mesh, drawn on the areas when *User mesh* is ticked in View > Set Display Options): it then stays as it is whatever
the mesh settings, and neighbouring areas line up with it. **Edit > Remove Stored Mesh** lets the mesher
mesh them again. If you move an area's corner afterwards, Check Model asks you to store it again.

Example (the benchmark tests/benchmarks/b24_slab_on_columns): a 6 x 6 m slab on four columns.
1. **File > New Model**: X and Y spacings `4*1.5`, story height `3.5`.
2. **Define > Section Properties > Frame Sections**: add `COL`, Rectangle 400 x 400 (mm). **Define > Section Properties > Area Sections** shows
   `Slab1` (Shell-Thin, 0.2 m); add your own there: type, material and thickness.
   - *Shell-Thin*: in-plane and bending (thin plate, no shear deformation), for slabs and walls.
   - *Membrane*: in-plane only (e.g. a wall that only takes in-plane forces).
   - *Shell-Thick*: like Shell-Thin plus shear deformation of the plate (thick slabs, mats). It
     is verified (deflections, moments and shears) on every tested shape:
     rectangles, parallelograms, tapered and general quads and triangles, also on distorted floor
     meshes (see Shell-Thick quad law).
3. Columns: **Elev X-Z**, **Frame** tool with section `COL` and material `Concrete`, click base to top;
   **PgUp** moves to the next grid line.
4. Slab: **Plan**, then the **Area** tool (Draw > Draw Area) and click the corners in order around the area,
   then press **Enter** or click the first corner again (three corners make a triangle); Esc drops the corners.
   In the draw panel's section list, **None** draws null areas ("None": no stiffness; loads on them go
   to the floor under them) and **Opening** draws openings, which cut a hole in the floor or wall they
   lie in.
   Floors always get local axis 3 up; walls keep the order you clicked.
5. Mesh: B24's benchmark values were computed without auto mesh, so for this example select everything
   (Ctrl+A) and choose **Assign > Area Assignments > Area Mesh Options > No mesh** (and **Edit > Divide Areas** for finer areas: e.g. 2 x 2, a triangle
   becomes n1 x n1 triangles; joints are shared, section, local axes and loads kept). With auto-meshing
   (the default) the 6 x 6 m slab would be divided by the mesher instead.
6. Loads: select the areas (Ctrl+A selects everything in the view), **Assign > Area Loads**, direction
   *Gravity*, q = 8 kN/m² (positive is down). Other directions: global X, Y, Z or the area's local 1, 2, 3.
   **Area load sets** name a floor use once instead: **Define > Area Load Sets**, a name (e.g. OFFICE) and
   one row per load pattern with its pressure (positive is down, e.g. SDL 1.5 and LL 2.4 kN/m²), *Add*;
   then select the floors and **Assign > Area Assignments > Area Load Set** (or the *Load set* row in Properties). Each
   pressure acts on the area, downward, in its pattern, on top of the pattern's own area loads; the loads
   view shows it with the set's name (*-1.5 kN/m² Z (OFFICE)*). Changing the set changes every area using it;
   a set in use, or a pattern a set uses, cannot be deleted.
7. **Assign > Area Assignments > Area Section / Local Axes** changes the section (or None), makes areas openings or back,
   turns local axes 1 and 2 about 3 (angle), or flips local 3 (*Reverse*). **Assign > Include Joint/Frame in
   Floor Meshing** is *Include in mesh* for joints (a joint with only a point load is left out of the
   mesh by default, its load going into the floor; a joint drawn on its own with the Joint tool or
   *Joint by Coordinates* is included) and frames (*Exclude* for a stiffener the floor should
   not be meshed along).
8. Supports at the column bases, **F5**.

**Local axes**: 3 is the normal; 1 is horizontal (+X for a floor with 3 up), 2 = 3 x 1.
**View > Show in View > Show Local Axes** draws them (1 red, 2 white, 3 cyan) on members and areas.

**Results:**
- **Display > Shell Forces** (toolbar *Shells*): contours of F11, F22, F12 (membrane forces, kN/m),
  M11, M22, M12 (moments, kN·m/m), V13, V23 (shears, kN/m) and the principal values FMax, FMin, MMax,
  MMin, VMax. Values are per unit length in each area's local axes; positive M11 and M22 give tension at
  the bottom (the -3 face), so sagging in a floor with 3 up is positive. **Stresses** (MPa) at the top face
  (+3 side) and the bottom face: S11, S22, S12 = F / t ∓ 6 M / t² (minus on top), their principal values Smax,
  Smin and the von Mises stress, and the average transverse shear stresses S13 = V13 / t, S23 = V23 / t; t is the
  thickness of the area's section (areas without one show no stresses). *Averaged at joints* smooths the
  contours; off, each element shows its own corner values (not averaged). Hover an area to
  see its corner values in the status bar (for a meshed area: the largest and smallest over its elements).
  V13 and V23 of a Shell-Thin area and of the simplified slab (7e) are too small where the twisting moment M12 changes,
  also with a fine mesh: 10 to 16 % low beside the simple supports of a 5 m x 4 m slab under uniform load. In a Shell-Thin
  area with skewed elements they are much further off, on any mesh: in rhombic plates by up to 36 % of the largest shear with
  corners of 75 degrees, 63 % with 60 and 117 % with 45. The moments come right with a finer mesh. Shell-Thick comes to
  the exact shears, so use it where the shear decides.
  *Colour range: Auto* spans the colours over the values shown; untick it and give *Range min* and *Range
  max* (display units) to fix them (values beyond take the end colours; a new component goes back to Auto).
  Changing display units converts the numbers in the open range fields and keeps the same physical limits.
- **F6** shows the deformed areas (their mesh elements); **Ctrl+T** has the *Areas*, *Area Sections*,
  *Area Loads* and *Area Forces* tables (per element `F1-1`… and its area), and for a meshed model the
  *Mesh Joints* (`~1`…) and *Mesh Elements* tables.

**View > Show in View > Extrude Frames and Areas** (toolbar *Extrude*) draws members with their section and areas with their
thickness. Sections made with the Rectangle or I-section calculator keep their shape; general sections
are drawn as the rectangle with the same A and I33.

**Check Model** (Analyze) reports areas that cannot be analysed: corners at one point, edges that cross,
or an opening or null area that is not flat, and beams running along divided area edges (connected only at
their ends, unless the model is auto-meshed). Floors and walls need not be flat: a 4-corner area whose
corners are off one plane is analysed as one element on its mean plane, not meshed; an area with more
corners is meshed, its joints placed on the surface through its straight edges (so an area sharing an edge
meets it there), and the run messages list it. A beam crossing such an area inside follows a straight line,
the surface does not: keep warped areas to small warps where beams cross them. Joints lying on an area edge are tied to it (edge constraints), so they need nothing; a joint lies on an edge when it is less than a tenth of the model's merge tolerance off it (0.1 mm by default; a model converted from a text file keeps the file's merge tolerance). A frame end within 1 mm, or within
7e-4 of the other frame's length (4 mm on a 6 m beam), of another frame's line is framed into that frame.
Floors, walls and beams that touch hold together when their coordinates are given to 0.1 mm or finer. Rounded to 1 mm, two of
them can lie up to 1.4 mm apart, and then they are not connected: the run messages warn at how many places floors, walls or
frames lie closer than 2 mm to each other without being connected, and name the first joint, its place and how far off it is.
Move that joint onto the other with **Edit > Move** (the two become one joint), or give both objects the same coordinates.
On a Membrane floor resting on a wall, a joint on the wall's line that nothing else holds up
passes its share of the floor's load on to the wall's nearest joint.
Overlapping areas follow the mesher's rules without a message.
A model the analysis refuses (an invalid model, with the solver's message) is an error in Check Model, which then offers no run; a run that is refused keeps its message in **Analyze > Analysis Messages** (the Results pane says there is one).

**Element shapes.** Shell elements give their best results when they are close to squares (or equal-sided
triangles): as a rule of thumb, corner angles between 45° and 135° and an aspect ratio (the longer over the
shorter distance between the midpoints of opposite sides) below 4, and not above 10. A 4-corner area off one plane is
best kept to a small twist (the largest angle between the normals at two corners): below 30°, not above 45°. These are common
guidelines for shell elements, not limits: how much a
stretched element matters depends on how fast the forces change there, and long thin elements along a
slab edge or a beam usually do little harm. OSAB does not warn about them: the mesh step makes the elements
of meshed areas (as square as the joints and beams it must pass through allow), and an area you keep as one
element is your choice. To improve a region, give its areas a smaller mesh size (**Assign > Area Assignments > Area Mesh
Options**) or divide them (**Edit > Divide Areas**). An area set to no mesh that cannot be one element (more
than 4 corners, or a corner of 180° or more) is meshed with the model's settings, and the run messages say
so.

**Pier and spandrel forces** (shear walls). A **pier** is a vertical wall strip, with the columns at
its ends if you like; a **spandrel** is a coupling beam or the wall over a door. Give them labels
(Define > Pier Labels, Spandrel Labels; section 2):
- A pier label counts on vertical walls and vertical frames; the objects with one label make one pier per
  story (the story of each object's highest joint).
- A spandrel label counts on vertical walls and horizontal frames; a wall belongs to the story level
  nearest its middle height. All of one spandrel's walls and frames must lie in one vertical plane.
- A label on any other object (a floor, a brace) is kept but does not count; the run's notes name it.
After **Run**, **Display > Tables > Piers and Spandrels**: *Pier Forces* (P, V2, V3, T, M2, M3 at each
pier's top and bottom), *Spandrel Forces* (at each spandrel's left and right end), and the section
properties (each pier's axis angle, the centroids of the cuts). The forces are what the labelled walls
and frames carry across each cut, about the cut's centroid: a pier's axis 1 is up and 2 runs along the
wall (along its longest walls at the bottom); a spandrel's 1 runs from its left end to its right, 2 is up.
P > 0 is tension. Combinations and spectrum cases have them too (a spectrum case gives sizes). To see the
labels on the objects, tick *Pier labels* / *Spandrel labels* in View > Set Display Options. Example:
tests/benchmarks/b67_pier_spandrel.

## 6b. Mesh a floor with an opening
Example (the benchmark tests/benchmarks/b42_l_floor_beams, also built by the click test
`gui/e2e/floor.spec.ts`): an L-shaped floor with a 1 x 2 m opening on beams and columns.
1. **File > New Model**: X and Y spacings `2*4`, story height `3`. **Define > Section Properties > Frame Sections**: `COL`
   (400 x 400 mm) and `BEAM` (500 deep, 300 wide).
2. Columns in the elevations (**Elev X-Z**, **Frame** tool, PgUp for the next grid line), beams in the
   **Plan** at the story round the L and on the inner grid lines.
3. The floor as **one** area: **Area** tool, click the six corners of the L in order and click the first
   corner again (or press Enter).
4. The opening: its corners off the grid are typed with **Draw > Joint by Coordinates** (1,5 / 2,5 /
   2,7 / 1,7 at z = 3), then the **Area** tool with the section list on **Opening** clicks them and Enter closes it.
5. **Analyze > Mesh Settings**: General or Rectangular and the maximum size (B42 uses Rectangular,
   1 m). **View > Show in View > Show Analysis Mesh** shows the elements before you run: the floor is cut at the beams,
   and the opening and the beams get mesh lines.
6. Loads (**Assign > Area Loads** on the floor, **Assign > Frame Loads** on a beam), fixed supports at
   the column bases, **F5**. Shell forces are shown on the mesh elements (Display > Shell Forces).

Meshes and results: on four-sided regions and with the Rectangular mesh the mesh follows from the settings
(B32, B33, B42). On irregular regions of a General mesh OSAB uses its own graded mesh, and the results tend to
fixed values as the mesh gets finer (B36). A mesh made elsewhere can be stored on the area (B43;
`areas[].user_mesh`).

## 7. Nonlinear plastic analysis, fiber walls and direct time history

File format 5 adds hysteretic materials, plastic links, frame hinges, fiber walls, simplified rectangular
wall and slab elements, direct-integration time history, acceptance checks and the run log. The solver, the
command line and the app run all of these, and the app has windows for each of them: nonlinear materials,
plastic links, frame hinges and hinge library rules, fiber-wall area sections and area hinges, simplified
wall and slab elements, direct-integration history cases, monitors, and acceptance checks. The field names
below are those of the model file; the app's windows set the same values.

### 7a. Nonlinear materials and hysteresis

A material can carry a `nonlinear` stress-strain backbone and hysteresis rule for fiber walls
(**Define > Materials…**, *Nonlinear curve*):

- `points`: `[strain, stress]` pairs in strictly increasing strain order, passing through `[0, 0]`, with
  tension positive and compression negative. Beyond the last point on either side its last slope continues;
  a falling last segment stops at a floor of 0.001 of that side's largest force, or at the last point's
  force when that is lower, while a concrete law's tension side falls to zero.
- `hysteresis`: `"concrete"` for concrete (with optional `energy_factor` from `0`, the default, to `1`),
  and `"kinematic"`, `"isotropic"`, `"takeda"` or `"pivot"` for steel.
  - `"pivot"` takes `pivot: { "alpha1": ..., "alpha2": ..., "beta1": ..., "beta2": ... }` with all four
    values above `0` and optional `"eta": 0` (non-zero `eta` is refused in this version).
- `limits`: optional map of limit-state names (declared in top-level `limit_states`) to
  `{ "tension": <positive>, "compression": <negative> }` strain limits (either or both sides).

Example concrete material with hysteresis and strain limits:

```json
{
  "id": "C30",
  "type": "concrete",
  "E": 30000000,
  "nu": 0.2,
  "weight": 23.56,
  "nonlinear": {
    "hysteresis": "concrete",
    "energy_factor": 0.0,
    "points": [
      [-0.005, -20000],
      [-0.002, -30000],
      [0.0, 0.0],
      [0.0001, 3000],
      [0.001, 0.0]
    ],
    "limits": {
      "IO": { "compression": -0.002 },
      "LS": { "compression": -0.0035 },
      "CP": { "compression": -0.005 }
    }
  }
}
```

### 7b. Plastic links and zero-length links

A link property's `nonlinear` map accepts `"law": "plastic"` on any of the six local directions (`U1`,
`U2`, `U3`, `R1`, `R2`, `R3`) that is not fixed (**Define > Springs and Links > Link Properties…**):

- `points`: `[deformation, force]` (or `[rotation, moment]`) pairs in strictly increasing deformation order
  through `[0, 0]`, with at least one point on each side.
- `hysteresis`: `"kinematic"`, `"isotropic"`, `"takeda"` or `"pivot"` (with `eta: 0` only).
- `limits`: optional map of limit-state names to positive deformation or rotation limits.
- **Zero-length links**: a linear link whose two end joints coincide is allowed when it specifies an
  explicit local axis `"direction": [dx, dy, dz]` (otherwise coincident ends are refused because local axis
  1 cannot be found from the ends).
- **Nonlinear static case controls**: `load_cases[].nonlinear` accepts `"events": "on"` or `"off"` (when
  omitted, events default to `"off"` in models with a fiber wall that takes part in the analysis, and `"on"`
  otherwise; `"off"` runs Newton steps from each step's start stiffness instead of event-to-event stepping)
  and `"max_steps"` (default `1000`).

Example plastic link property and zero-length link:

```json
{
  "link_properties": [
    {
      "id": "BRB",
      "stiffness": { "U1": 20000 },
      "nonlinear": {
        "U1": {
          "law": "plastic",
          "hysteresis": "kinematic",
          "points": [[-0.04, -220], [-0.01, -200], [0, 0], [0.01, 200], [0.04, 220]],
          "limits": { "IO": 0.01, "LS": 0.025, "CP": 0.04 }
        }
      }
    }
  ],
  "links": [
    { "id": "K1", "type": "linear", "nodes": ["1", "2"], "property": "BRB", "direction": [1, 0, 0] }
  ]
}
```

Note on kinematic softening: symmetric backbones past peak strength (point C) share the least backbone
strength reached on the fall; when an **asymmetric** backbone with `"kinematic"` hysteresis passes C onto a
falling branch, the run log emits a warning flagging the unchecked asymmetric post-peak response.

### 7c. Frame hinges

Lumped plastic hinges are defined in `hinge_properties` and assigned along beams and columns in
`frames[].hinges` (**Define > Hinges…**, **Assign > Frame Assignments > Frame Hinges…**):

- Each hinge property sets `type` (`"moment-rotation"`, the default, or `"force-deformation"`), `direction`
  (`M2`, `M3`, `V2`, `V3`, `P` or `T`), a positive-side backbone `points` (points B, C, D, E; only B and C
  are required; optional separate `negative` side given as magnitudes or as signed negative values),
  `hysteresis` (`"kinematic"`, the default, `"isotropic"`, `"takeda"` or `"pivot"` with `eta: 0`), optional
  `relative: { "moment": true, "rotation": false }`, default `yield: { "moment": ..., "rotation": ... }`,
  `beyond_last` (`"extrapolate"` or `"zero"`), optional `negative_limit` (`{"ratio": 0.1}` or
  `{"ratio": 0.1, "relative_length": 0.02}`, `M2` and `M3` only, capping every falling segment and the
  `beyond_last: "zero"` drop to `ratio * E I / L_seg` and moving the `beyond_last: "zero"` static stop
  to the zero-force rotation $R_0$), and `limits` (plastic rotation or deformation limits by limit-state
  name).
- Each assignment on a frame gives `property`, `at` (fraction `0` to `1` along the clear length between end
  offsets), and optional `yield` overriding the property's defaults.
- **Meshing and conditioning**: the mesher inserts a stiff zero-length link (`~hingeN`) at each hinge
  location (placing a hinge nearer a joint than the joining distance at that joint with a note; the hinge's
  joint is never merged away by the joining distance). Because that elastic hinge spring is stiff relative
  to the frame, about 4 of 16 floating-point digits are spent on hinge equations; the run log names them in
  its conditioning section.
- **Vertical drops and cyclic rules**: a vertical drop (D at C's deformation) is read as a steep fall over
  $10^{-3}$ of C's deformation. A nonlinear static case stops at any entered vertical drop (D at C's
  deformation) on an outward move, and at E when `beyond_last` is `"zero"`, keeping all reached steps and
  recording the reason; a steep but finite fall does not stop it, and a direct-integration history follows
  the drop through inertia. Kinematic and isotropic hysteresis are the verified cyclic rules for frame
  hinges (bending hinges also apply a small positive slope $10^{-4} E I / L$ on zero-slope backbone
  segments); Takeda below C and pivot past its beta point continue with the link rule and are unverified.
- **Refused combinations**: a hinge on a truss or null frame, a hinge placed at a released frame end in the
  released direction, two hinges in the same direction at the same place, `at` outside `0` to `1`, or a
  relative moment/rotation backbone with no yield value on either the property or the assignment.
- **Hinge library (`hinge_properties`, `hinge_rules`, `areas[].hinges`, `area_sections[].hinges`)**: typed
  definitions (`hinge_properties`) and rules (`hinge_rules`, where inputs such as wall `thickness` or
  `concrete` can use `{"from": "section"}`) share one unique id namespace. Every entry sets `"behaviour"` to
  `"backbone"` (default, deformation-controlled) or `"capacity"` (force-controlled, with numeric `capacity`
  and optional `"over": "wall"` or `"pier"` on walls; capacity-only entries have no effect on analysis).
  Rules produce shared read-only generated entries on the fly (e.g. `FW (t 0.2)` with object counts). On
  walls, `areas[].hinges` replaces `area_sections[].hinges` as a whole; conflicting action claims,
  wall-pier capacity mismatches across a `(pier, story)`, and carrying both legacy `wall_reinforcement` and
  `hinges` are refused by name. A `fiber-wall` entry in `hinge_properties` also supports `"layout": "listed"`
  with `"width"` (checked against the panel width) and explicit `"fibers"` (`{"x", "area", "material"}`,
  each `x` inside `[-width/2, +width/2]`, outermost fibers for monitors picked by `x` regardless of list
  order, and at most one concrete and one steel material per wall). A `fiber-wall` thickness (typed on even
  layouts, or concrete fiber area over `width` on listed layouts) differing from the shell thickness by more
  than 1% emits a run note naming the walls.
- **Fiber P-M2-M3 frame hinges (`"type": "fiber-frame"`)**: assign coupled axial–biaxial (`["P", "M2", "M3"]`)
  or planar (`["P", "M3"]` / `["P", "M2"]`) fiber sections of plastic hinge length `length` ($L_p > 0$) to
  frames in `hinge_properties` or `hinge_rules` (with rectangular sections using typed or `{"from": "section"}`
  `b`, `h`, and `concrete`, plus `steel`, `cover`, perimeter `bars`, optional `fibers` grid defaulting to
  `[6, 6]`, and `bars_out_of_concrete` defaulting to `true`; or explicit listed `{y, z, area, material}`
  fibers in `hinge_properties`). The mesh step removes $L_p$ of axial and flexural flexibility from the
  elastic frame around each hinge while preserving full-length shear and torsion flexibility and keeping
  `I22`/`I33` modifiers on the elastic frame only; shear and torsion stay tied across the zero-length hinge
  link, and each fiber follows its material's nonlinear law, strain limits, and the direct-history
  `damping.rayleigh.fibers` setting (tangent-stiffness damping recommended post-yield).

Example hinge property and frame assignment:

```json
{
  "hinge_properties": [
    {
      "id": "BM-M3",
      "type": "moment-rotation",
      "direction": "M3",
      "relative": { "moment": true, "rotation": false },
      "yield": { "moment": 170 },
      "points": [[0, 1.0], [0.03, 1.1], [0.03, 0.2], [0.05, 0.2]],
      "hysteresis": "kinematic",
      "limits": { "IO": 0.005, "LS": 0.015, "CP": 0.02 }
    }
  ],
  "frames": [
    {
      "id": "B1",
      "type": "frame",
      "nodes": ["1", "2"],
      "material": "C30",
      "section": "B300x500",
      "hinges": [{ "property": "BM-M3", "at": 0.05 }]
    }
  ]
}
```

### 7d. Fiber walls

A rectangular vertical wall becomes a **fiber wall** when its area section (or the area itself) carries
`wall_reinforcement` (**Define > Section Properties > Area Sections…** edits wall reinforcement on the section; per-area
assignments and reusable wall rules are under **Assign > Area Assignments > Area Hinges…** and
**Define > Hinges…**):

- `concrete` and `steel`: material ids whose `nonlinear` curves govern the concrete and reinforcing steel
  fibers.
- `vertical`: required distributed vertical reinforcement ratio, strictly between `0` and `1`.
- `fibers`: number of concrete and steel fiber strips across the wall width (`{ "concrete": 7, "steel": 6 }`
  by default; each count must be at least `1` and the larger at least `2`); `bars_out_of_concrete`: whether
  bar area is subtracted from the concrete strips (`true` by default).
- **Hinge length**: a fiber wall object stays one element (not subdivided even if a mesh is stored), and
  its vertical height is its plastic hinge length. Divide walls vertically into stacked wall objects where
  you want inelastic curvature concentrated over a chosen hinge height. Joints on its edges stay tied even
  when `edge_ties` elsewhere is `"off"`.
- **Geometry limits**: in this version, fiber walls must be vertical rectangles; inclined (out-of-plumb) or
  non-rectangular walls are refused by name.
- **Frame-to-wall corner joints**: when a beam or column meets a fiber wall in its plane at a single corner
  joint, rotational transfer there is carried by the corner spring only; the run log lists each such joint
  by wall, frame and joint id.
- **Extreme fiber monitors**: track a fiber wall's extreme strains with `wall` and `measure` set to
  `"fiber.concrete_compression"`, `"fiber.concrete_tension"`, `"fiber.steel_compression"` or
  `"fiber.steel_tension"`. A displacement-controlled pushover can also target one of these monitors.

Example fiber wall section and extreme fiber monitor:

```json
{
  "area_sections": [
    {
      "id": "W250",
      "type": "shell-thin",
      "material": "C30",
      "thickness": 0.25,
      "wall_reinforcement": {
        "concrete": "C30",
        "steel": "R400",
        "vertical": 0.01,
        "fibers": { "concrete": 7, "steel": 6 },
        "bars_out_of_concrete": true
      }
    }
  ],
  "monitors": [
    { "id": "cc", "wall": "W1", "measure": "fiber.concrete_compression" }
  ]
}
```

### 7e. Simplified wall and slab elements

Top-level `wall_element` and `slab_element` settings (**Analyze > Other Options…**, *Simplified wall
element* and *Simplified slab element*) select between the default shell formulation (`"shell"`) and a
simplified rectangular formulation (`"simplified"`, using uncoupled in-plane deformation modes with no
Poisson coupling for walls):

- `"simplified"` is defined for rectangular elements only; a model with triangular or skew walls (under
  `wall_element: "simplified"`) or triangular or skew slabs (under `slab_element: "simplified"`) is refused
  by name.
- What counts is the shape of the elements the mesh makes. For a plan with right angles only, along the global X and Y
  axes, set **Analyze > Mesh Settings…**, *Floor mesh*, to *Rectangular*; columns may stand anywhere. The default
  *General* mesh gives nearly every real floor some elements of another shape. Refused with either mesh: skew or round
  edges and openings, walls at an angle in plan under a slab, walls with a sloping top or base, ramps, and drawings a few
  millimetres out of square.
- A plan turned against the global axes: use the *Rectangular* floor mesh and turn the floors' local axes along their edges
  (without that it is refused); coordinates to 0.1 mm are then enough for plain floors side by side. With the *General* mesh
  rounded coordinates can leave other shapes, now and then even with 9 digits after the point in metres.
- A simplified slab standing directly on columns, without beams, bends and sways more than Shell-Thin. In 200 random
  right-angled plans, each floor 3.5 to 8 m wide, the deflection was usually 14 to 22 % larger and at most 55 %. On columns
  alone the first period was usually 20 % longer in one story and 45 % in two, at most 25 % and 62 %; with walls usually
  5 to 10 %, at most 32 %. A finer mesh hardly helps. With beams along the column lines the two agree (within 0.4 % on a floor of
  2 x 2 bays, 6 m x 5 m each): draw the beams, or keep the shell element for flat slabs.
- Free-edge rotations of simplified wall and slab elements are held by a tiny zero-energy stabilizer and
  are not directly comparable to shell edge rotations.
- Fiber walls work with either `wall_element` setting.

### 7f. Direct-integration time history

A `history_cases` entry with `"type": "direct"` integrates the equations of motion step by step in physical
coordinates (**Define > Load Cases…**):

- **Starting state, gravity preloading, and P-Delta**: set `"nonlinear": true` for hysteretic links, hinges
  and fiber walls, and `"continue_from": "<case>"` (requires `"nonlinear": true`) to start from the end of an
  earlier nonlinear static case or an earlier nonlinear direct-integration history case.
  - *Recommended gravity start*: use a nonlinear static gravity case (`load_cases[].nonlinear`, optionally
    with `"geometry": "p-delta"`) and continue each earthquake direct history from it. As an alternative, you
    can preload gravity with a ramped nonlinear direct history from rest (with `"geometry": "p-delta"`, which
    uses the model's `p_delta` load preset held constant) and continue each earthquake record from that
    history (each continuing record's first value is then taken as balanced at the start; see *Records that
    do not start at zero* below). Ramped dynamic gravity costs more (it integrates the gravity ramp and re-integrates the gravity
    history for each continuing record) and carries any residual velocity or damping-change mismatch at the
    join (logged in the run log). How closely the two starts agree has not been compared on a reference model yet.
  - *P-Delta*: `"geometry": "p-delta"` on a nonlinear direct history from rest uses the model's `p_delta`
    (`"method": "loads"`) geometric stiffness held constant (refused if the model has no P-Delta loads); on a
    continuing history it keeps the source's geometric stiffness (or builds it from a continued static case's
    end state). From rest, a direct history starts with zero displacement, velocity and relative acceleration.
  - *Records that do not start at zero*: a history that continues another history takes the first value of its
    record as balanced at its start, so only the change from that value acts. A record cut in two this way runs as in
    one piece. For a new earthquake after a gravity history it means that the whole record is shifted by its first
    value: a strong record that starts at 1 % of its peak can move story drifts by several percent. The notes name the
    functions and their first values. To apply the record exactly as written, set `"first_value": "applied"` on
    that history. From rest, and after a nonlinear static case, the record always acts as written. In the app
    (**Define > Load Cases…**), *Start from* lists the model's other nonlinear direct histories after its
    nonlinear static cases; with a history chosen there, *The record's first value* is *Balanced at the start*
    (the default) or *Applied as written*, and the case keeps that history's P-Delta.
- **Integrator, substeps, solver controls, and carrying on**: `integration` selects Newmark
  (`{ "method": "newmark", "gamma": 0.5, "beta": 0.25 }`, the default average-acceleration method) or
  HHT-alpha (`{ "method": "hht", "alpha": -0.05 }`, with `-1/3 <= alpha <= 0`).
  `substeps: { "max": ..., "min": ... }` bounds automatic substepping without striding over time-function
  points (`substeps.max` defaults to `steps.dt`, and missing `substeps.min` defaults to `substeps.max / 128`,
  seven halvings), and `tolerance` sets the relative equilibrium tolerance (default `1e-5`).
  - *Factor policy, iterations, and line search*: `"factor": "exact"` (default) refactorizes whenever
    branches or slopes change and stops each substep at the case's `tolerance`; `"factor": "kept"` decides
    by itself when to make a new matrix: it makes a new one when the substep size changes, a stiff component
    changes branch, or the committed point switches, and otherwise when the iterations still needed on the
    old matrix would cost more than a new factorization, both counted in operations, so the choice is the
    same on every computer and thread count. `"kept"` stops each substep at a tenth of the case's `tolerance`
    (`on_no_balance`'s carry limit does not change) and is recommended for long records on large models,
    while `"exact"` stays the default for every model.
    `iterations` on a direct history takes `newton` (default `40`) and `stall` only (`iterations.constant` is
    refused on every direct history and stays for nonlinear static cases). `iterations.stall` takes a whole
    number `>= 1` or `"off"` (missing or `"off"` disables the stall rule; a numeric value gives up an
    unconverged attempt once `stall` consecutive iterations bring no new lowest relative unbalance, checked
    only after `10` completed iterations and never on the last allowed iteration, halving the substep).
    A direct history uses one line search — zero work of the unbalance along the correction
    (`|du · r(s)| <= tolerance * |du · r(0)|`) — controlled by `line_search`: `tolerance` is a number
    strictly in `(0, 1)` (missing: `0.1`; `"off"` is refused) and `trials` (default `38`) caps all kink and
    halving trials per iteration (the full Newton evaluation is separate). When opening an older file that
    has `iterations.constant` or `line_search.tolerance` set to `"off"` on a direct history, the desktop app
    leaves them out and says so; the command line refuses the file with a message naming the field.
  - *Non-convergence at `substeps.min`*: `"on_no_balance": "stop"` (default) ends the case cleanly, keeps
    every output step reached, and records the reason in `stopped`. With
    `"on_no_balance": { "action": "carry", "limit": L, "in_a_row": n }`, a failed substep at `substeps.min`
    accepts its best iterate if its relative unbalance is at or below `L` (up to `n` consecutive carried
    substeps before stopping), logging each carried substep and reporting the carried count, largest carried
    unbalance, and energy error in the case notes and in `acceptance.json` (on `summary.records`, on `cases`,
    and beside any check row or governing item governed by that record; omitted when nothing was carried).
  - *Nonlinear static step controls*: nonlinear static cases accept `tolerance` (plain acceptance target
    replacing the default `1e-8` / `1e-4` rule) and, with `"events": "off"`, `iterations: { "constant",
    "newton", "stall" }` (default `constant = 0`, `newton = 40`, `stall = 4`) to run constant-stiffness
    iterations on the step-start factor before Newton. For saved steps (`save.max_steps`), the start (step 0)
    is not counted; when the list is full, the step with the largest load level and the end are kept (the end
    alone when there is room for one), a note gives the steps taken, the steps saved, and the largest level
    with its step on the path, and the maximum and minimum cover only the saved steps.
- **Threads**: `--threads N` caps a direct history's threads. A history that runs alone uses one thread
  below 1,000,000 factor entries and the run's threads from there on; histories running side by side use one
  thread each. Results do not depend on the thread cap.
- **Streamed results folders and restart points**: when running to a results folder (`osab solve model.osab
  -o run.results`), direct histories stream rows and snapshots straight to disk as steps complete, producing
  folders byte-for-byte identical to buffered runs. Pass `--restart-every MIN` to write periodic two-slot
  restart points (`cases/<n>/restart.bin`) every `MIN` minutes (and automatically on `Ctrl-C` / Stop);
  re-running with `osab solve model.osab -o run.results --resume` keeps no finished case — every selected
  case is solved again, and only an unfinished direct history with a usable restart point continues from it
  (deleted automatically when the case finishes). A restart point works only in the program file that wrote
  it; the desktop app and the command line are two program files, so a run stopped in one starts from zero
  in the other with the note `History case <id>: its restart point was written by another program file or
  version of OSAB. It starts again from zero.` A valid newest restart point from another program file does
  not fall back to the older slot (a damaged one still can).
- **Selecting envelope kinds and folder size estimates**: omit `output.envelopes` to keep full recovery on a
  direct history, or list only the kinds you need from `"primary"`, `"frames"`, `"shells"`, `"stories"`,
  `"piers"`, and `"components"` (an empty list `[]` keeps no envelope fields). Include every kind required by
  downstream tables or acceptance checks—for example `"stories"` for story-drift checks, `"primary"` and
  `"components"` for link, hinge, and fiber checks, and `"piers"` for pier force checks. Monitors, timed and
  peak snapshots, and combinations taking the direct history still receive full data. Before dispatch, the run
  log prints one estimated folder size line per direct case (in bytes, based on sample, monitor, selected
  envelope, and worst-case snapshot counts) so you can check disk space up front.
- **Damping**: `damping` supports Rayleigh (`rayleigh`) and modal (`modal`) damping, or both together.
  - *Rayleigh by period ratio*: `damping.rayleigh` also accepts `"period_ratios": [r1, r2]` (with optional 1-based `"mode"`, default `1`) and `"ratios"` to anchor the two Rayleigh periods to `r_k * T_mode` from the case's modal case; the run log records `T_mode`, both periods, and `(a0, a1)`.
  - *Modal damping and high modes*: modal damping acts only on the computed modes of the named modal case;
    modes above the last computed mode (or strictly above `damping.modal.max_frequency` in Hz, overrides included)
    receive none (the run log reports unmodeled mass and any modes above the cap).
    Adding a small Rayleigh stiffness-proportional term alongside modal damping helps damp high-frequency
    noise in unmodeled modes.
  - *Fiber stiffness damping*: when `damping.rayleigh.fibers` is omitted in a nonlinear direct history, wall
    fibers are damped at their initial stiffness (`"initial"`) and fiber-frame hinges at their tangent
    stiffness (`"tangent"`). A written choice covers both, and linear histories use the elastic stiffness.
    Initial-stiffness Rayleigh damping can over-damp a cracked wall after concrete cracks or steel yields;
    `"fibers": "tangent"` switches wall fiber damping to each fiber's current tangent stiffness as well.
  - *Stiff links and initial-stiffness damping*: stiffness-proportional Rayleigh damping on a very stiff
    link can over-damp the response. When a link's initial damping stiffness exceeds 100 times the rest of
    the structure on its equations, the run log warns and names the link.
  - *Frame hinge stiffness damping* uses `"initial"` by default. The stiffness term `a1 K` acts on
    the short frame segment around each bending hinge, with the elastic hinge flexibility in series.
    This term damps yielded hinges too, so keep the stiffness-proportional term small.
    Set `damping.rayleigh.hinges` to `"member"` to replace the short segment blocks with a whole-member
    condensed flexural damper across the frame's outer joints, or `"undamped"` to leave hinge rotation out of
    viscous damping while retaining damping in the frame. This can give larger, more conservative drifts.
- **Monitors and outputs**: `monitors` can record joint displacement, relative velocity
  (`{ "id": "v_roof", "joint": "2", "dof": "UX", "measure": "velocity" }`), relative acceleration
  (`{ "id": "a_roof", "joint": "2", "dof": "UX", "measure": "acceleration" }`), story drift, base reaction,
  link deformation/force/plastic deformation, frame hinge response, fiber wall extreme strains, strain
  gauges and generalized displacements. Velocity and acceleration monitors are for direct-integration
  history cases.
- **Refused combinations**: periodic start (`"start": "periodic"`) on a direct history; `continue_from` on
  a linear direct history (requires `"nonlinear": true`); `substeps.min` exceeding `substeps.max`;
  `"geometry": "p-delta"` on a linear direct history, or from rest in a model without `p_delta` loads;
  continuing a linear or modal history, or a direct history listed later in the model; `iterations.constant`
  or `line_search.tolerance: "off"` on any direct history; `first_value` on a history that does not continue
  another history; a static, modal, or buckling case continuing or taking its
  stiffness from a direct history; or a direct history whose modal damping names a modal case with a different
  mass source. (Still refused as not built yet: `"capacity": { "from": ... }` or `"wall"` targets on
  force-controlled acceptance checks.)

Example nonlinear direct-integration history case and velocity monitor:

```json
{
  "monitors": [
    { "id": "v_roof", "joint": "2", "dof": "UX", "measure": "velocity" }
  ],
  "history_cases": [
    {
      "id": "TH1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "GRAV",
      "geometry": "p-delta",
      "loads": [{ "dir": "X", "function": "EQX", "scale": 9.80665 }],
      "steps": { "count": 200, "dt": 0.01 },
      "integration": { "method": "hht", "alpha": -0.05 },
      "substeps": { "max": 0.01, "min": 1e-6 },
      "damping": {
        "rayleigh": { "periods": [0.2, 1.0], "ratios": [0.02, 0.02], "fibers": "tangent" }
      }
    }
  ]
}
```

### 7f2. Fast modal time history

For isolated buildings, damped frames and other models where the structure stays linear elastic and only **links**
act nonlinearly (gaps, hooks, plastic and multilinear links):
1. Open **Define > Load Cases…**, add or edit a **Modal history** case, and tick *Nonlinear links (gaps, hooks,
   plastic and multilinear links follow their laws)* (`"type": "modal"`, `"nonlinear": true`, file format 5). The
   box is available when the model has a link with a nonlinear law; periodic start is off. Models with frame
   hinges, fiber walls, fiber-hinge links or one-sided springs must use direct integration instead.
2. Optionally set **Largest substep**, **Smallest substep**, and **Tolerance** (empty: output step, `1/128` of the
   largest, and `1e-5`).
3. **Run** and check **Analyze > Analysis Messages…** for warnings. Maxima, histories, playback, hysteresis loops
   and stopped-case behavior work like a direct history.

- **Choose modes for the links**: link forces act through the modal basis, so include enough modes (or Ritz vectors
  loaded at the link joints, including massless link joints). A warning flags any link direction below **95 %**
  static flexibility, where link forces can be far off even near 100 % mass participation.
- **Damping and link linear stiffness**: each link's linear `stiffness` enters the modal matrix and its damping,
  which can strongly affect damped responses (such as rocking on gap links); give each link its actual stiffness
  under gravity.
- **Applying gravity first**: a fast modal history starts from rest (no `continue_from`). Ramp the gravity pattern
  inside the same history until it settles, then start the dynamic load with an `arrival` time after the ramp.
- **Check convergence**: the log warns if substeps hit `substeps.min` without closely following link forces; before
  relying on a peak value, halve `tolerance` or `substeps.max` and compare.

### 7g. Acceptance checks and limit states

Top-level `limit_states` (ordered list of `{ "id": "..." }` entries, for example `IO`, `LS`, `CP`) and
`acceptance.checks` evaluate usage ratios (`demand / limit`, flagging rows with `usage_ratio > 1`) across
single cases and ground-motion record sets (**Define > Nonlinear Checks > Acceptance…**; results under
**Display > Tables…** and **Display > Hinge States**):

- **Component limits**: declare each limit state in `limit_states`, then assign limits on plastic link laws
  (`link_properties[].nonlinear.<dir>.limits`), frame hinge properties (`hinge_properties[].limits`) and
  nonlinear fiber-wall materials (`materials[].nonlinear.limits`). Any limit referencing an undeclared
  limit-state name is refused.
- **Named checks** (`acceptance.checks`): each check evaluates `over` a record set's `mean` combination,
  using `statistic`: `"mean"` or `"max"`:
  - `"quantity": "story_drift"` checks peak story drift (or residual drift when `"at": "end"`, which
    instructs referenced direct histories to keep their final output step as a snapshot) against `limit`.
  - `"quantity": "components"` checks all plastic links, frame hinges and fiber walls that define a limit
    for `limit_state`, and also populates `bands` in `acceptance.json` with the highest limit-state band
    reached (in `limit_states` order, keeping the worst band reached through unloading) per record and per
    set statistic (`"mean"` / `"max"`). Concrete fiber tension limits (on materials with `concrete`
    hysteresis) are reported for information only (`"information": true`): they do not set a status band
    or count toward `above_one` in the summary.
  - `"quantity": "capacity"` evaluates every capacity-only hinge library entry (`behaviour: "capacity"`)
    assigned to frames (`frames[].hinges`, checking the whole member when `at` is omitted or the given
    station when `at` is set) or piers (`areas[].hinges` / `area_sections[].hinges` with `"over": "pier"`,
    grouped by `(pier, story)` at `"bottom"` and `"top"`), using the check's `gamma`, `phi`, and
    `factor_on` (`"earthquake"` or `"total"`). Per-wall capacity checks (`"over": "wall"`) are refused by
    name until built.
  - `"quantity": "force"` checks force-controlled demands against user-supplied nominal capacities (`piers`
    by `(pier, story, capacity)` with `"at": "bottom"` or `"top"`, and/or `targets` naming links or frames)
    with demand factor `gamma` (default `1`) and strength factor `phi` (default `1`). With `"factor_on":
    "earthquake"` (default), `gamma` multiplies only the earthquake increment `(F_u - F_g)` on each sign
    before adding back the shared gravity force `F_g`; with `"factor_on": "total"`, `gamma` multiplies the
    aggregated peak force directly. Existing `piers` and frame `targets` lists can be migrated to shared
    capacity-only `hinge_properties` entries and a `"quantity": "capacity"` check with identical ratios.
- **Wrong inputs**: a check that names an object the model no longer has (a frame deleted since, for example), a pier
  at a story where it has no wall or column, a capacity or factor that is not a number above 0, or a phi above 1
  stops the analysis with a message that names the check. Correct the check or take it out under
  **Define > Nonlinear Checks > Acceptance…**.
- **Unfinished records**: if any record in a record set stops before its final step, the named check is
  reported as `did_not_finish` (listing the unfinished records and where each stopped) rather than
  averaging incomplete runs. Individual per-case component tables still report the ratios reached up to the
  stop step and mark the case `stopped`.
- **Nothing to check**: a check that finds nothing it could compare is reported as `nothing_to_check` with the reason
  (no component has a limit for its limit state, the model has no stories) and never as `ok`. It has not passed: it says
  nothing about the structure. The tables name such checks in a line of their own above the ratios.
- **Command line**: run `osab results model.results acceptance` to compute and print acceptance results
  from a results folder (cached in `acceptance.json`, which also includes a `summary` block with per-check
  counts above 1 and governing items, per-story drift profiles across the set and each record, and
  per-record completion status whenever `acceptance.checks` is non-empty).

Example limit states and acceptance checks:

```json
{
  "limit_states": [{ "id": "IO" }, { "id": "LS" }, { "id": "CP" }],
  "acceptance": {
    "checks": [
      { "id": "drift-mean", "quantity": "story_drift", "limit": 0.02, "over": "MCE-mean", "statistic": "mean" },
      { "id": "drift-res", "quantity": "story_drift", "at": "end", "limit": 0.005, "over": "MCE-mean", "statistic": "mean" },
      { "id": "comp-CP", "quantity": "components", "limit_state": "CP", "over": "MCE-mean", "statistic": "mean" }
    ]
  }
}
```

### 7h. The run log and analysis messages

The run log records the model summary, element and equation counts, solver phases, matrix conditioning,
direct-history factorization counts by reason (`start`, `size`, `branch`, `slopes`, and for `"kept"`, `cost`),
direct-history energy balance (`input`, `kinetic`, `strain`, `damping`, `hysteretic`, `algorithmic` only for
HHT and for laws without memory, `error`, and `fiber hysteretic` only when fiber walls are present), notes
and warnings:

- **Command line**: `osab solve model.osab --log` writes `<model>.log` beside the model; pass
  `--log path/to/run.log` to choose another file (`--log` takes the next argument as the log file only when
  it ends in `.log`).
- **Desktop app**: open **Analyze > Run Log…** for the live and saved log, and **Analyze > Analysis
  Messages…** for the summary list of notes and warnings.
- **Warnings and notes to watch for**:
  - *Substeps per period*: a direct history warns when the shortest mode carrying at least 1% of the mass
    gets fewer than 10 substeps per period. This check needs a modal case's results (the case's own modal
    case, or the first modal case with the same mass source); without one the check is skipped.
  - *Output step vs. function step*: warns when the output step `steps.dt` is longer than an input time
    function's step (peaks between output samples may be missed in sampled plots).
  - *History ends before input*: warns when a direct history finishes before its input time functions end.
  - *Stiff damping link*: warns when a link's initial stiffness exceeds 100 times the surrounding stiffness
    on its equations under stiffness-proportional damping.
  - *Unmodeled modal damping mass*: notes the percentage of mass above the computed modes receiving no
    modal damping.
  - *Fiber wall corner springs*: notes each frame meeting a fiber wall in-plane at a single corner joint.
  - *Asymmetric kinematic softening*: warns when an asymmetric kinematic link, hinge or fiber material
    passes its peak strength onto a falling branch.
  - *Conditioning*: reports negative pivots, low-digit equations (such as stiff frame hinge springs) and
    mended singularities.

### 7i. Nonlinear static cases and pushover
A nonlinear static case ramps loads incrementally while updating plastic hinges, nonlinear links, fiber
walls, and optional P-Delta geometric stiffness:
- **Define > Load Cases…**: *Add New*, **Case type** *Nonlinear static*, a name, and one or more load
  patterns with scale factors.
- **Start from**: *Zero (unloaded)* (typical for gravity preloading) or the end of an earlier nonlinear static
  case, to continue from its final deformed state and internal forces.
- **P-Delta**: *None* or *From its own axial forces*.
- **Load applied**:
  - *The whole load (load control)*: ramps the case's loads from 0 to 1.0 of their full values.
  - *Displacement control*: scales the loads until a joint's direction or a defined monitor has moved by the
    **Target (change from the case's start)**, tracking post-peak softening through peak and drop.
  - *Conjugate displacement control*: each step moves the loads' work-weighted displacement, so the case goes
    on where the monitored displacement turns back.
- **Save several steps**: leave off to keep only the final state (typical for gravity); tick it on a
  pushover case to set **Least saved steps** (default 10), **Most saved steps** (default 100), and optional
  **Positive increments only**. Step 0 (the start state) does not count against the most, and the peak-load
  step and final step are always kept.
- **Solution control**: optional *Events* on or off, *Balance tolerance*, and the iterations
  (*Constant-stiffness*, *Newton*, *Stall*). If a case stops before reaching its full load or target, OSAB
  keeps all converged steps up to that point and reports the stop in **Analyze > Analysis Messages…**.
- **Results**: open **Display > Pushover Curve…** to plot base shear against a monitored displacement (or
  any pair of monitors) and step the cursor along the curve in sync with the viewport; turn on
  **Display > Hinge States** to inspect backbone and limit-state bands at any saved step.

### 7j. Monitors
**Define > Nonlinear Checks > Monitors…** defines named response quantities recorded at every saved step of
nonlinear static and time history cases:
- **Joint response** (joint + direction `UX`..`RZ`), **Story drift** (story + direction), **Base reaction**
  (`FX`..`MZ`), **Link deformation or force**, **Frame hinge** (rotation or moment), **Wall fiber
  strain** (`fiber.concrete_compression`, `fiber.concrete_tension`, `fiber.steel_compression`,
  `fiber.steel_tension`), **Strain gauge (two joints)**, and **Generalized displacement**
  (weighted sum of joint DOFs).
- A joint displacement, generalized displacement, or fiber wall strain monitor can be chosen directly as the
  displacement-control target in a nonlinear static pushover case.
- Recorded monitor traces are plotted in **Display > Pushover Curve…** (for nonlinear static cases) and
  **Display > Histories…** (for time history cases), and can be copied for a spreadsheet.

## Windows
Windows opened from the menus (Define, Assign, Analyze, Display > Tables ...) are not modal: several stay open at
once, and the view, the toolbars and the shortcuts work while they are open. Drag a window's title bar to move it
(it opens there again this session) and its lower right corner to resize it. One part is active at a time: the
window clicked (or opened) last comes to the front and is active; the others, and all of them once you click in the
view or elsewhere outside them, are inactive (shown, their title bar dimmed). **Esc** closes the active window only;
with no active window it acts in the view (ends drawing, clears the selection). A new window opens a little below and right of those already open. Windows
opened from inside another (Add New, Modify ...) stay modal on top of it.
Each side panel pane can go into a window of its own: its **⧉** button; the window moves by its title bar and
resizes by its corner (both kept with the preferences), and its **⇤** button puts the pane back in the panel.

## Model Explorer and hiding
The left panel can be hidden by its ‹ button (or **View > Panels > Side Panel**) and shown again by the › button at the
window's left edge. The left panel has three panes, stacked by default: the model explorer (**Model**), **Properties**
(the drawing tool's options and the selection's properties) and **Results** (after a run: the case, what is shown,
its components, scale and contour range, the equilibrium line, and how many messages the run gave; a run opens it).
The run's notes and warnings themselves are in **Analyze > Analysis Messages**, a window of their own (warnings
marked; **Show Messages** in the Results pane opens it too). **Analyze > Run Log** shows what the run did, written
as it goes and kept after it: the model's and the analysis model's counts, the equations, the cases by kind, the
threads and the memory plan; each phase and each case as it ended, with the time since the start; the notes and
warnings; and the conditioning section: for the stiffness (and the stiffness with P-Delta) the equations that lost
the most of their 16 digits, by joint and direction, and the directions without stiffness; for each nonlinear case
how many tangents were factorized, those that could not be, the negative pivots and the equations that lost the most
digits. **Save Log…** saves it as a text file (the browser build downloads it); the desktop app also writes it
beside a saved model, under the model's name with the extension .log. On the command line, `osab solve model.osab
--log` writes `model.log` beside the model (or `--log other.log`). The log changes no result. Each
stacked pane folds to its header by its ▾ button and opens again by ▸; drag the line between two panes up or
down, and the panel's right edge to make it wider or narrower (double-click either for the default; all are kept
on this computer). A pane's ⇥ button makes it a tab: tabs share one place below the stacked panes, one shown at a
time; its ⤒ button puts it back in the stack. The button at the top right (⧉) makes every pane a tab, and back
(☰). **Model** is the explorer tree, drawn with tree
lines: materials, frame and area sections, load patterns, the object types with how many objects each has
(joints, frames as columns / beams / braces / null frames, areas as floors / walls / openings / null
areas, links, supports, springs; objects are not listed one by one), the stories (top down) and, after a
run, the results. Every branch starts closed: click its + box to open it. Load cases and combinations are in the Define menu, the stories in Define > Story Data, the grid in Edit > Edit Grid, the
analysis options in Analyze. The type follows from the direction
(within 1° of vertical a column, within 20° of horizontal a beam or floor, else a brace or wall; both
angles in **Options > Tolerances**), so it changes when you move a joint; the object keeps its name.
**Select > Object Type** selects (or deselects) every object of the ticked types, and **View > Set Display
Options** (*Objects present in view*) hides types from the view. **Properties** shows the
drawing settings, the selection and the results options (as tabs, it opens by itself when you draw or run).
With one object selected it shows three groups, each closed or opened by a click on its name (a closed group
stays closed for the next object): **Geometry** (name, label, story, coordinates or ends, length or area),
**Assignments** (section, material, type, axis angle, modifiers, releases, end offsets, insertion point, springs,
masses, diaphragm, pier and spandrel, mesh options…) and **Loads** (one row per load pattern with loads).
In the tabbed layout the tabs run down the panel's left edge; a third tab, **Results**, shows the results as a tree: each case (or step) with *Deformed
Shape*, *Member Forces*, *Shell Forces*, *Reactions* and *Tables* below it, each shown by a double click.
With several objects of one kind selected (up to 200) it shows the same groups: a value they share, or
*Varies*; a change applies to all of them at once (one undo step).
Editing X, Y or Z sets that coordinate on every selected joint. Each joint keeps its other two coordinates.

- **Edit in place:** a value with one choice is a drop-down (section, material, type, restraints, diaphragm,
  springs, pier, spandrel, *In mesh*…) and a number is typed (a joint's X, Y, Z, the axis angle; Enter or leaving
  the field applies it, Esc puts it back). Each change is one undo step.
- **Several values** (modifiers, releases, end offsets, insertion point, springs, masses, mesh) show a summary
  (*Default*, *Specified*, *None*, *Automatic*); click the row to see each value, and its **…** to open the window
  that edits it, for this object. The **…** of *Loads* opens the loads window.
- Short labels show their full name when the pointer rests on them (*End offsets*: End length offsets). The
  modifiers listed are the object's own (its section's modifiers are in Define > Section Properties > Frame Sections / Area Sections).
- The **?** at the top of Properties shows the side panel's explanations (the same switch as in windows); how to
  draw with the current tool is always in the status bar.
- **Double-click** a material or section to edit it, a load pattern to show its loads, a type (Columns,
  Joints, ...) to select its objects, a story to edit the stories (Story Data), a results case to show it.
- **Right-click** for more. Every row of objects has **Select, Deselect, Show, Hide** and **Show Only**: an
  object type, a material or section (the objects using it; also Copy, **Assign** to the selected members or
  areas, and Delete), a
  spring property (the objects using it) and a story (its joints, members, links and areas, as Properties names
  their story; also Edit Stories).
- **Drag** a material, frame section or area section onto the view to assign it: to the selected members (or
  areas), or with none selected to the one you drop it on.
- A load pattern lists its **load types** (point, frame, area loads, only those it has); double-click one to show
  those loads only (Display > Show Loads has the same choice).
- The **dot** at the end of a row hides or shows its objects.
- **Hide**, **Show Only** and **Show All** are also on the toolbar and in the View menu. Hidden objects are
  not drawn, picked or snapped to, and their results are not shown. The status bar counts them. The hidden
  objects are saved in the model file.

## Several views
The **View** menu lists the views first (3D, parallel 3D, plan, elevations, next and previous story or grid line);
the rest is in submenus: **Zoom**, **Multiple Views** (Add View, Close View, Views as Tabs), **Show / Hide Objects**,
**Show in View** (grid, labels, local axes, extrude, analysis mesh) and **Panels** (toolbars, side panel, model
explorer); then **Set Display Options** and **Measure Distance** (also the toolbar's *Measure*).

**View > Multiple Views > Add View** shows another view of the model beside the others (a 3D view at first; up to four). Each view
keeps its own kind and place (3D, a plan at a story, an elevation at a grid line) and camera; the one clicked last
is the active one (outlined), and the toolbar's view buttons, PgUp / PgDn and Zoom act on it. Selection, display
and results are shared. **View > Multiple Views > Views as Tabs** shows one view at a time under tabs (and back); a view's **×** or
**View > Multiple Views > Close View** closes it. A view keeps where it looks from when you switch tabs or close a view beside it.

**Saved with the model:** Save also keeps how the model is shown: the views and whether they are side by side or
tabs, where each view looks from, the hidden and selected objects, and the display settings (the results view shown,
its case, component, scale and the other settings). Opening the file shows them again; a results view shows again
when the file's results open with it. Turning, panning or zooming a view does not mark the model as changed, so
closing does not ask to save it: save to keep the view. Theme, language, window and panel sizes, the side panel's
tabs and recent files stay on this computer.

## Plan and elevation views
- **Plan** on the toolbar opens a plan view (the story shown last, the top story at first); the **▾** beside it
  lists the stories top down with their levels: click one to see its plan. **Elevation** opens an elevation in
  the direction shown last (X-Z at first); the **▾** beside it has an **X-Z / Y-Z** switch (it turns the view that
  way) and lists that direction's grid lines with their coordinates: click one to see the elevation there.
  View > Elevation X-Z (Ctrl+Shift+F2) and View > Elevation Y-Z stay in the menu.
- **PgUp** / **PgDn** step a plan view through the stories and an elevation through the grid lines; the
  status bar names the story or grid line (*Plan View - L5*).
- A plan view also draws the **columns and walls of the story below** at its level: a column as its section's
  shape at its joint, filled in its colour, a wall as a band as thick as its section. Wall pieces on one line are
  joined, and walls meeting at a corner or crossing are drawn as one outline. Click an outline to select
  the column or wall. The base plan has no story below.
- A model file without a grid (made by a script or converter) uses its `stories` as the plan levels (else
  every height of its joints). Its grid lines come from its joints: a line at every joint X (Y) when there
  are at most 50; otherwise lines only where columns and walls stand, when those are at most 50; otherwise
  none in that direction (an elevation then opens through the model's middle). **Edit > Edit Grid** adds
  your own lines.

## Status bar
From the left: what the mouse is over (a joint, member or area with its values), the selection and hidden
counts, what the app is working on (running, opening, saving, meshing, loading results), the view, the cursor's
coordinates (plan and elevation views), and, while loads or results are shown, **their units** and a
**decimals** choice (Auto: 4 significant digits). The values on the model are written without units. Then the
stories choice and the display units.

## Properties: Delete Unused
Define > Materials, Frame Sections and Area Sections have **Delete Unused…**: the items nothing uses (no
object or property), all ticked; untick the ones to keep and delete the rest in one step (one undo). A frame
section that a nonprismatic section refers to counts as used.

## Graphics sizes
**Options > Preferences > Graphics** sets the sizes in the views, in screen pixels, saved on this computer:
- **Smallest / largest text** (default 8 and 12): at their smallest when the view fits the model, growing as you
  zoom in, up to their largest.
- **Joint dot size** (default 3): the dots drawn when *Invisible* is off in Set Display Options (a selected joint's
  is larger).
- **Line thickness** (default 1): a member's line. Other lines keep their proportions to it (rigid links and end
  offsets a little thicker), never thinner than 1 px.
- **Symbol size** (default 10): supports (small 3D figures under the joint: pinned a pyramid, fixed a box, roller
  on a second base, partial a cube; from above they show as squares); springs, the zigzag on each rigid link's middle, end release dots
  and other dots that are not joints follow it. Load, reaction and joint mass arrows are twice the symbol size long on screen at any
  zoom (a line load's arrows in proportion to its values), with their values; local axes three quarters of that.
- **Default Sizes** puts them back.

## Display options
**View > Set Display Options** (Ctrl+W; toolbar *Display*; in the web demo the menu or toolbar, as the
browser keeps Ctrl+W for closing the tab) chooses what the view shows. **OK** applies and closes, **Apply**
keeps the dialog open, **Default Options** sets everything back. The options are saved with the model file.
- **General**: *Colors by* object types (the default: frames (columns, beams, braces) blue in the light
  theme and yellow in the dark theme, floors light grey, walls red; areas drawn with a face have white edges in
  the light theme and black in the dark theme; where see-through areas overlap they look darker), sections or materials. *Objects present in view*:
  joints, columns, beams, braces, null frames, floors, walls, openings, null areas and links; *Invisible*
  under joints (ticked by default) leaves out the joint dots (a selected joint or one under the mouse still shows its dot), while
  joints can still be clicked and their supports, springs, masses, loads and texts are still drawn; an unticked
  type is not drawn or picked, and Show All or Show in the Model Explorer does not bring it back (hiding
  and object types are two filters: an object is drawn when its type is ticked and it is not hidden).
  *Special effects*: shrink objects, fill areas (off: edges only), extrude frames, extrude areas. *Other
  items*: restraints and springs, diaphragm extent, grid (off for a new view), analysis mesh (white in the light
  theme, black in the dark theme), user mesh (the meshes stored with Edit > Store Mesh, in a grey a little darker
  than the floors; off by default).
- **Object Assignments**: for joints, frames, areas and links, the texts and symbols drawn on each
  object. Texts (label, unique name, section or property, *Modified* when the object has its own property
  modifiers) are stacked in one label. Symbols: joint masses (an arrow along X, Y or Z with its value),
  end releases (a dot near the end), end length offsets (thicker lines), local axes (1 red, 2 white,
  3 cyan); frames and areas also their pier and spandrel labels. Everything is off for a new model.
- In a large model texts are written on the first 2000 objects in the view only; a note says how many
  were left out (a plan or elevation view shows fewer objects).
- **View > Show in View > Show Labels**, **Show Local Axes**, **Extrude**, **Show Analysis Mesh** and **Show Grid** are
  quick switches of the same options (labels and local axes for every object kind at once).

## Mouse and keys
| Action | How |
|---|---|
| Zoom | mouse wheel |
| Pan | middle-drag (right-drag in plan and elevation views) |
| Properties of one object | right-click it (without dragging; Select tool): its assignments and loads in a window, editable |
| View menu | right-click empty space (or anywhere while drawing): *Finish Drawing* / *Cancel Drawing* while drawing, Story Data, Edit Grid, Show Grid, Show Only Selection, Hide Selection, Invert Visibility, Restore Previous Visibility, Show All, Set Display Options, Preferences |
| End a drawing chain (frames, links, an area, a measure) | Enter (an area: its corners make it) or Esc (an area: its corners are dropped) |
| Rotate (3D view) | right-drag or Shift + middle-drag: the view turns about the point you start on (a joint, member or area; the model's middle on empty space, shown by a dot), Z stays up |
| Zoom to fit (View > Zoom > Zoom to Fit) | F3 or Home |
| Zoom in / out one step | Shift+F2 / Shift+F3 |
| Plan, elevation (X-Z), 3D view | Ctrl+Shift+F1, Ctrl+Shift+F2, Ctrl+Shift+F3 |
| Show only the selection / show all | Ctrl+Shift+J / Ctrl+Shift+A |
| Invert visibility, go back to the previous visibility | View > Show / Hide Objects > Invert Visibility, View > Show / Hide Objects > Restore Previous Visibility (a second time goes forward again) |
| Run the analysis | F5 |
| Deformed shape, member forces, reactions | F6, F7, F8 |
| Tables | Ctrl+T |
| Turn the 3D view to a side, edge or corner | click the navigation cube (bottom right of the 3D view); drag it to rotate; its ⌂ button goes back to the default 3D view |
| Parallel 3D view (no perspective) or perspective | **Iso** on the toolbar, or View > Parallel 3D View (No Perspective); kept with the model's view options |
| Default display (model, no loads, labels, extrusion…) | F4 |
| Set display options (View > Set Display Options) | Ctrl+W |
| Show / hide the grid (View > Show in View > Show Grid) | Ctrl+D |
| Next / previous story or grid line | PgUp / PgDn |
| Undo / redo | Ctrl+Z / Ctrl+Y |
| Delete selection | Del |
| Move / replicate the selection | Ctrl+M / Ctrl+R |
| Save / open / new model | Ctrl+S / Ctrl+O / Ctrl+N |

Models are saved as `.osab` files: JSON inside, the same the solver reads ([MODEL_FORMAT.md](MODEL_FORMAT.md)), so
`osab solve model.osab` works on them too. Older `.json` model files still open; **Save** on one keeps it, and
**Save As** offers `.osab`. In the desktop app, double-clicking an `.osab` file opens it in OSAB.

**File > Import…** reads an ETABS text model (.e2k) or a SAFE text model (.f2k). A report window opens first: what
was left out (*Unknown*, *Not converted*) on top, then the checks and notes; **Open model** opens the model as a
new `.osab` file (the text file is not changed). **File > Export…** writes the model in either format, the
slab format with a choice of stories, and shows what the file could not hold (*Not written*). **Save report…**
keeps a report as JSON. An area of an imported .e2k text model left at the default mesh option is one element unless
it is a level floor, which is meshed with the model's settings. Stored area meshes (`AREAUSERMESH`) come in as `user_mesh` and export back as `AREAUSERMESH` (incomplete or solver-refused meshes fall back to the model's mesh settings), and frame hinges given by their distance from an end offset (`IEndOffset`, `JEndOffset`) are converted to clear-length shares using resolved end offsets (export writes `RelDist` and `RDISTANCE`). Axial line gauges and vertical planar quad rotation or shear area gauges in a .e2k file are imported as `monitors` (`LG<id>` strain gauges and `AG<id>` generalized displacements); non-planar or non-vertical quads and gauge acceptance limits are left out and reported (acceptance limits appear in the report's top warnings on nonlinear models). Fiber P-M2-M3 column hinges (listed fibers or from rectangular concrete column sections) and parametric concrete P-M2-M3 column hinges are imported as `fiber-frame` hinges (parametric hinges are rebuilt from the section's concrete and bar fibers and carry a top-level warning stating that their entered surface, backbone and degradation are not used; columns without rectangular concrete bars or without nonlinear material curves stay elastic with a warning). A multi-tower text model is read as one model, its towers' stories merged by level (the report notes it): its story drifts may then pair a point of one tower with the point at the same plan position on the story below that belongs to another tower, a pair that each tower's own drifts would not hold (where the towers move apart, as on a sliding support, that drift is large). Links of a nonlinear type OSAB does not support (such as friction isolators or viscous dampers) are left out: the report lists them under *Not converted*, and what they brace or hold is then not held. Staged construction cases and the automatic construction sequence of a .e2k file come in as *Construction stages* cases, and go out again to that format; the .f2k format has no place for them, so an export to it leaves them and their combinations out and says so. A case the analysis does not take yet is left out whole, with its combinations and the reason. Two things to look at in the report: where a stage changes the section of parts that carry loads, those loads are taken away at the change, as in that program (*Drop*, see *Construction stages*). Creep, shrinkage and strength gain in `.e2k` staged cases (`CEBFIP90` and `CEBFIP2010`, column and wall rebar ratios, and frame notional sizes) come in and export back to `.e2k`, with warnings in the report where OSAB's creep of frames and growing time steps differ from the program that wrote the file; another concrete code, a factor other than 1, or a case the analysis refuses with time effects comes in without them, with the reason. Staged cases that go on from each other have time effects together or not at all. A stage that changes frames to a section of another material is not taken over: a stage changes the section, and a frame keeps its material, and a staged case with large displacements is left out with its dependents and combinations. Linear static, modal, and buckling cases starting from a short-term cracked case (`.e2k`, and linear static in `.f2k`) come in on its end-of-case cracked stiffness, while dependents of long-term cracked cases and combinations or follow-on cases the solver refuses are left out with the reason. Nonlinear modal histories (FNA) starting from rest come in as fast modal histories (or linear modal histories when no used link has a nonlinear law; cases continuing another case or refused by the solver are left out), and standalone nonlinear static cases with large displacements keep large-displacement geometry (chained cases and models with frame hinges, fiber walls, or mass P-Delta fall back to P-Delta with a warning). A frame section whose properties the text does not hold (a section designer section) or that OSAB does not work out (a cold-formed one) is left out with its frames: the report names the section and counts its frames, and the model may not run without them, so give those frames another section in the model the text came from and write its text again. On the command line, `osab import model.e2k --extra model.extra.json` also reads an
*extra file*, which `checks/convert_extra.py` writes from the .EDB model the text model comes from: the automatic
lateral loads of codes OSAB does not build (as user loads where they act), code spectrum functions OSAB does not
read (as their points), and section designer and cold-formed sections (as general sections with their
properties). The report notes each.

### Exporting to OpenSees (command line only)

`osab export model.osab --to opensees -o model.py` writes the meshed **analysis model** as a standalone
OpenSeesPy script (write-only; importing `.py` is refused). Running `python model.py` with `openseespy`
installed executes all linear static cases and eigen modal cases and writes `results.json` beside the
script keyed by OSAB's joint and frame names (displacements, support and spring reactions, local frame end
forces, and modal periods and unit-modal-mass shapes). Frames (Euler and Timoshenko beams, trusses, local
axes, modifiers, end releases, end offsets with their rigid zones, insertion points), thin and thick shells, lumped
springs, rigid links, rigid diaphragms, load patterns, self-weight, and OSAB-lumped joint masses are
written. Not written, and listed in the export report under *Not written*: nonlinear, staged, history, spectrum,
buckling and cracked cases, Ritz vectors, and parts of the stiffness (edge ties, linear links, the model's
P-Delta, area stiffness modifiers, area insertion points, orthotropic shells, warped quads, simplified wall and
slab elements, nonprismatic sections, I23, releases about skewed axes, shells without drilling stiffness, walls
without Poisson coupling, and membranes, except floors whose joints are all in one rigid diaphragm: their loads
on the beams are written, and their stiffness does nothing there). A case is written whole or not at
all: with any of those parts in the model, the cases that use it are left out. Load combinations stay in OSAB.

The script's thin shells bend as OSAB's do, but their in-plane part is another formulation. Results that go through
the plane of walls and floors differ on a coarse mesh and come closer as it is refined: a wall two elements high can
move about half as much again in its plane. Two results are not comparable at any mesh: the turns of the shells' joints
about the shells' normals, and the end moment of a beam that frames into a wall in the wall's plane, which depends on
the mesh in OSAB as well. The export report says at how many joints frames meet walls.

OSAB is a tool for engineers: the engineer using it is responsible for the model, for checking its results and for the design decisions made with them.
