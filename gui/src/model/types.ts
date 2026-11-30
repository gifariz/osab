// The model and results, in the same JSON shape as the Rust solver (docs/MODEL_FORMAT.md).

import type { ShapeSpec } from "./sectionShapes";

export type Id = string;
export type Vec3 = [number, number, number];

export const DOFS = ["ux", "uy", "uz", "rx", "ry", "rz"] as const;
export type Dof = (typeof DOFS)[number];
export const FORCES = ["fx", "fy", "fz", "mx", "my", "mz"] as const;
export type ForceName = (typeof FORCES)[number];

/** Active degrees of freedom: space frame, plane frame (X-Z) or plane grid (X-Y). */
export type Dimension = "3D" | "2D" | "grid" | "gravity";

export interface Units {
  force: string;
  length: string;
}

/** Material type: a label with its own strengths; the analysis does not use it. */
export type MaterialType = "steel" | "concrete" | "other";

export interface Material {
  id: Id;
  /** Absent only in files written before material types (the file reader always sets it). */
  type?: MaterialType;
  E: number;
  G?: number;
  nu?: number;
  /** Weight per unit volume, for self-weight (absent = 0). */
  weight?: number;
  /** Steel: yield and tensile strength (stress); not used by the analysis. */
  fy?: number;
  fu?: number;
  /** Concrete: compressive strength f'c (stress); cracked load cases use it (cracking moment, modular ratio). */
  fc?: number;
  /** Concrete: modulus of rupture (stress) for cracked load cases; absent = 4 sqrt(f'c) psi (0.332 sqrt(f'c) MPa). */
  fr?: number;
  /** Orthotropic moduli in the material axes (an area's local axes); `E`, `G` and `nu` are then e1, g12 and u12. */
  orthotropic?: Orthotropic;
}

/** e1 e2 e3, u12 u13 u23 (u12: the strain along 1 from a stress s22 along 2 is -u12 s22 / e2), g12 g13 g23. */
export interface Orthotropic {
  E: [number, number, number];
  nu: [number, number, number];
  G: [number, number, number];
}

/** Frame property modifiers, in the usual order: factors on section values, mass and weight. */
export const FRAME_MODIFIERS = ["A", "As2", "As3", "J", "I22", "I33", "mass", "weight"] as const;
export type FrameModifier = (typeof FRAME_MODIFIERS)[number];
/** Absent values are 1. A frame uses its section's modifiers times its own. */
export type FrameModifiers = Partial<Record<FrameModifier, number>>;

/** End forces an end release sets to zero (local axes), in the usual order. */
export const RELEASES = ["P", "V2", "V3", "T", "M2", "M3"] as const;
export type Release = (typeof RELEASES)[number];
/** End releases of a frame at end i and end j (end order). */
export interface Releases {
  i?: Release[];
  j?: Release[];
}

/** Shell property modifiers, in the usual order: membrane, bending, transverse shear, mass, weight. */
export const AREA_MODIFIERS = ["f11", "f22", "f12", "m11", "m22", "m12", "v13", "v23", "mass", "weight"] as const;
export type AreaModifier = (typeof AREA_MODIFIERS)[number];
/** Absent values are 1. An area uses its section's modifiers times its own. */
export type AreaModifiers = Partial<Record<AreaModifier, number>>;

/** I33 = bending about local 3 (major for a beam), As2/As3 = shear areas. */
/** A nonprismatic section's segments (docs/MODEL_FORMAT.md): each from a start to an end section, an absolute
 * `length` or a share `var_length` of the clear length, and how EI33 and EI22 vary along it. */
export interface Nonprismatic {
  segments: { start: Id; end: Id; length?: number; var_length?: number; ei33?: "linear" | "parabolic" | "cubic"; ei22?: "linear" | "parabolic" | "cubic" }[];
}

export interface Section {
  id: Id;
  A: number;
  I22: number;
  I33: number;
  J: number;
  As2?: number;
  As3?: number;
  /** Section property modifiers. */
  modifiers?: FrameModifiers;
  /** Depth (along local 2) and width (along local 3), for automatic end offsets; written from the shape. */
  depth?: number;
  width?: number;
  /** Product of inertia (angles, L sections): the member bends about its principal axes. */
  I23?: number;
  /** The centroid from the middle of the box, along local 2 and 3 (asymmetric shapes; cardinal points). */
  centroid_offset?: [number, number];
  /** Self weight per length of a composite section (each material's area times its weight). */
  self_weight?: number;
  /** The shape it was made from; the analysis works the numbers out from it again. */
  shape?: ShapeSpec;
  /** Automatic stiff zone: the analysis adds a Stiff floor area the size of the section at the top of each column using it. */
  stiff_zone?: boolean;
  /** Bars of a concrete beam in cracked load cases (with the cracking settings' `crack_beams`). */
  beam_bars?: BeamBars;
  /** A nonprismatic section: segments from a start to an end section (it has no properties of its own; A, I and J are 0). */
  nonprismatic?: Nonprismatic;
}

/** A concrete beam's bars in cracked load cases: the depths of the top and bottom bars' centres from those faces, and their areas (absent: 0.33% of width x depth). */
export interface BeamBars {
  cover_top: number;
  cover_bottom: number;
  top?: number;
  bottom?: number;
}

/** A pier label: walls and columns with the same label at a story make one pier (forces at its top and bottom). */
export interface PierLabel {
  id: Id;
  color?: string;
}

/** A spandrel label: walls and beams with the same label make a spandrel (forces at its left and right end). */
export interface SpandrelLabel {
  id: Id;
  /** One spandrel over every story (otherwise one per story). */
  multi_story?: boolean;
  color?: string;
}

/** A group: its name, its colour, and the objects in it. */
export interface Group {
  id: Id;
  color?: string;
  nodes?: Id[];
  frames?: Id[];
  links?: Id[];
  areas?: Id[];
}

export interface ModelNode {
  id: Id;
  /** Label by plan position, the same on every story (J, C/B/D, L, F/W and a number; see labels.ts). */
  label?: string;
  x: number;
  y: number;
  z: number;
  /**
   * *Include in mesh*: only matters for a joint with nothing attached (e.g. one that only carries
   * a joint load). Absent = no: it is left out of the mesh and its loads go to the floor element it lies in.
   */
  in_mesh?: boolean;
  /**
   * *Special joint*: stays when the objects attached to it are deleted or moved away. A joint that is not
   * special is deleted when an edit leaves it with nothing attached. Joints drawn alone are special.
   */
  special?: boolean;
  /**
   * Diaphragm of this joint: a diaphragm's name, or "disconnect" (kept out of the diaphragm of the floors it
   * lies in); absent = from its floors.
   */
  diaphragm?: Id | "disconnect";
}

/**
 * A diaphragm: per story, the joints of a rigid one move together in their plane (UX, UY, RZ); a
 * semi-rigid one ties nothing (the floor's own stiffness acts) and only groups the floor (user wind loads).
 */
export interface Diaphragm {
  id: Id;
  semi_rigid?: boolean;
}

/** A story level as the solver reads it (written from the grid's stories). */
export interface StoryLevel {
  id: Id;
  z: number;
}

export type FrameKind = "frame" | "truss";

export interface Frame {
  id: Id;
  /** Label by plan position, the same on every story (J, C/B/D, L, F/W and a number; see labels.ts). */
  label?: string;
  type: FrameKind;
  /** End i, end j (end order: lower Z, then lower X, then lower Y is end i). */
  nodes: [Id, Id];
  /** "" for a null frame. */
  material: Id;
  /** "" = a null frame (section "None"): no stiffness; floors are meshed along it. */
  section: Id;
  /** Rotation of local axes 2 and 3 about local 1, degrees. */
  angle?: number;
  /** *Include in mesh*. Absent = yes; false = floors are not meshed along it (a stiffener). */
  in_mesh?: boolean;
  /** Property modifiers of this frame, times its section's. */
  modifiers?: FrameModifiers;
  /** End releases (pins, torsion releases…). */
  releases?: Releases;
  /**
   * End length offsets: "auto" (Automatic from Connectivity, the default for a new frame) or
   * given lengths at end i and end j. Absent = none.
   */
  end_offsets?: EndOffsets;
  /** Rigid-zone factor (0 to 1): the part of the offsets that is rigid in bending and shear. */
  rigid_zone?: number;
  /** Insertion point: where the section sits relative to the line of its joints. Absent = the centroid. */
  insertion?: FrameInsertion;
  /** Line spring property along this frame (one of `line_spring_props`). */
  line_spring?: Id;
  /** Pier label (vertical frames). */
  pier?: Id;
  /** Spandrel label (horizontal frames). */
  spandrel?: Id;
  /** Consider in cracked load cases (a concrete beam, when the cracking settings let beams crack): false keeps it at its full stiffness there. Absent = yes. */
  cracking?: boolean;
  /** A piece of a nonprismatic object: the part of its variation (shares of the object's clear length). Kept as read. */
  nonprismatic_part?: { from: number; to: number; length: number };
  /** Output stations along each of its elements (Assign > Frame > Output Stations). Absent = the middle of the clear length. */
  output_stations?: OutputStations;
  /**
   * A piece of a frame the analysis's mesh step split (a file the analysis wrote): the frame object it belongs to,
   * whose mass goes to the object's own two ends and whose beam design takes the object's pattern live load. Kept as
   * read; a copy made by Replicate gets none.
   */
  object?: Id;
}

/**
 * Output stations along each element of a frame: the ends of its clear part and that part divided into equal pieces
 * no longer than `max_spacing` (a length), or into at least `min_number` stations (a whole number, 1 or more).
 */
export type OutputStations = { max_spacing: number } | { min_number: number };

/** Line spring property: stiffness per unit length along local 1, 2, 3 and about local 1. Absent = 0. */
export interface LineSpringProp {
  id: Id;
  u1?: number;
  u2?: number;
  u3?: number;
  r1?: number;
}

/** Area spring property: stiffness per unit area along local 1, 2, 3 (u3: the subgrade modulus). Absent = 0. */
export interface AreaSpringProp {
  id: Id;
  u1?: number;
  u2?: number;
  u3?: number;
}

export type EndOffsets = "auto" | { i: number; j: number };

/**
 * Insertion point of a frame: cardinal point 1-9 on the box around the section (1 bottom left ... 9 top
 * right, in local 2-3), 10 centroid, 11 shear centre; mirrors; joint offsets from each joint to the
 * cardinal point (local 1, 2, 3 or global X, Y, Z); `transform`: the stiffness follows the offsets
 * (off, the default: they move the drawing only).
 */
export interface FrameInsertion {
  point: number;
  mirror2?: boolean;
  mirror3?: boolean;
  offset_i?: Vec3;
  offset_j?: Vec3;
  global?: boolean;
  transform?: boolean;
}

/** Insertion point of an area: which face lies on the plane of its joints. */
export interface AreaInsertion {
  point: "top" | "middle" | "bottom";
  transform?: boolean;
}

export type Fix = "fixed" | "pinned" | Dof[];

export interface Support {
  node: Id;
  fix: Fix;
}

/**
 * A joint load; `step`: on a pattern of several steps (a seismic pattern's directions, a wind pattern's cases, user
 * story loads' sets), the one step (1, 2, ...) it belongs to (absent = every step).
 */
export type NodeLoad = { node: Id; step?: number } & Partial<Record<ForceName, number>>;

/** Joint spring stiffness in global axes: ux uy uz force/length, rx ry rz force·length/rad. */
export type Spring = { node: Id } & Partial<Record<Dof, number>>;

/** Added joint mass: translations in mass units, rotations as inertia. */
export type JointMass = { node: Id } & Partial<Record<Dof, number>>;

/** Mass source. Absent fields are the defaults (all true, no load patterns). */
export interface MassSource {
  elements?: boolean;
  joint_masses?: boolean;
  loads?: { pattern: Id; scale: number }[];
  lateral_only?: boolean;
  lump_at_stories?: boolean;
}

/**
 * P-Delta options for the whole model: none, non-iterative from the mass, or iterative from a load (load
 * patterns times factors). Every case then uses the stiffness with P-Delta. Absent = none.
 */
export interface PDelta {
  method: "none" | "mass" | "loads";
  /** The P-Delta load of the `loads` method. */
  loads?: { pattern: Id; scale: number }[];
}

/** Ground accelerations a Ritz case may start from. */
export const RITZ_ACCELS = ["UX", "UY", "UZ", "RX", "RY", "RZ"] as const;

/** A modal case: "Modal" with 12 Eigen vectors in a new model; or Ritz vectors from starting loads. */
export interface ModalCase {
  id: Id;
  modes: number;
  /** Absent = Eigen. */
  type?: "eigen" | "ritz";
  /** Ritz starting loads, in order. */
  starts?: RitzStart[];
}

/**
 * One Ritz starting load: a ground acceleration (a rotation RX, RY, RZ turns about the centre of mass) or a load
 * pattern; `cycles` limits its vectors (absent = no limit).
 */
export interface RitzStart {
  accel?: (typeof RITZ_ACCELS)[number];
  pattern?: Id;
  cycles?: number;
}

/** A rigid link: its two joints move as one rigid body (all DOFs tied). */
export interface Link {
  id: Id;
  /** Label by plan position, the same on every story (J, C/B/D, L, F/W and a number; see labels.ts). */
  label?: string;
  /** "rigid": the two joints move as one body; "linear": six springs or fixed directions from `property`. */
  type: "rigid" | "linear";
  /** End i, end j (rigid links: the members' end-order rule; linear links: as drawn). */
  nodes: [Id, Id];
  /** A linear link's property (one of `link_properties`). */
  property?: Id;
  /** A linear link's local axes 2 and 3 turned about 1, degrees (absent = 0). */
  angle?: number;
}

/** The six directions of a linear link, in its local axes. */
export const LINK_DIRS = ["U1", "U2", "U3", "R1", "R2", "R3"] as const;
export type LinkDir = (typeof LINK_DIRS)[number];

/** A linear link property: each direction fixed, a spring (`stiffness`) or free. */
export interface LinkProperty {
  id: Id;
  fixed?: LinkDir[];
  stiffness?: Partial<Record<LinkDir, number>>;
  /** Where the shears U2 and U3 are measured, as a distance from end j (absent = 0). */
  dj2?: number;
  dj3?: number;
}

/** Global X/Y/Z or local 1/2/3. */
export type LoadDir = "X" | "Y" | "Z" | "1" | "2" | "3";

/** Shell types. */
export type ShellType = "shell-thin" | "membrane" | "shell-thick";

/**
 * Slab types: where floors overlap only one gets elements (an opening, then an object inside
 * another, then Stiff over Drop over Slab, then the smaller one). Stiff (rigid zones over columns and
 * walls) has 100 times the bending stiffness of its thickness.
 */
export type SlabType = "slab" | "drop" | "stiff";

/**
 * Property type of an area section: a label for users and design (a slab, deck or wall property). Any type may
 * be used on any area, which is a floor or a wall by its slope. A deck also brings its own rules (see `Deck`).
 */
export type AreaPropertyType = "slab" | "deck" | "wall";

/** Deck type: concrete on a steel deck, the steel deck alone, or a solid slab analysed as a deck. */
export type DeckType = "filled" | "unfilled" | "solid";

/**
 * A deck section's data (lengths in m, `unit_weight` the steel deck's weight per area). The ribs run along
 * the area's local axis 1, the span direction.
 */
export interface Deck {
  type: DeckType;
  /** The steel deck's material. */
  steel: Id;
  /** Concrete above the ribs (filled), or the slab's depth (solid). */
  slab_depth: number;
  rib_depth: number;
  rib_width_top: number;
  rib_width_bottom: number;
  /** Centre to centre. */
  rib_spacing: number;
  /** The steel deck's thickness for in-plane shear (an unfilled deck's membrane thickness). */
  shear_thickness: number;
  unit_weight: number;
}

/** Area section (shell property): membrane thickness = bending thickness. */
export interface AreaSection {
  id: Id;
  type: ShellType;
  material: Id;
  thickness: number;
  /** Absent = "slab" (the file reader always sets it). */
  property_type?: AreaPropertyType;
  /** Absent = "slab". Slab sections only. */
  slab_type?: SlabType;
  /** Section property modifiers (a Stiff section uses fixed values instead). */
  modifiers?: AreaModifiers;
  /** One-way load distribution (Membrane only): loads span along local axis 1. Absent = two-way. */
  one_way?: boolean;
  /** Automatic stiff zone: the analysis adds a Stiff floor strip along the top edge of each wall using it. */
  stiff_zone?: boolean;
  /**
   * Deck sections only: always Membrane and one-way; `material` is the fill's concrete and `thickness` the
   * total depth (for drawing); weight and stiffness come from the deck (model/deck.ts).
   */
  deck?: Deck;
}

/** Mesh option of one area: "none" (one element: 3 or 4 corners, convex) or its own maximum size. */
export type AreaMesh = "none" | { size: number };

/**
 * A mesh stored on an area (user mesh, Edit > Store Mesh): joint coordinates and elements (3 or 4
 * indices into `joints`). The mesh step uses it as it is.
 */
export interface UserMesh {
  joints: Vec3[];
  elements: number[][];
}

/**
 * A flat area object with three or more corners; corners start at the first lowest
 * one. Meshed areas may have any number of corners (edges not crossing); unmeshed ones 3 or 4,
 * convex.
 */
/** A shell load set: downward pressures (force / area) by load pattern; areas name one with `load_set`. */
export interface ShellLoadSet {
  id: Id;
  loads: { pattern: Id; q: number }[];
}

export interface Area {
  id: Id;
  /** Label by plan position, the same on every story (J, C/B/D, L, F/W and a number; see labels.ts). */
  label?: string;
  nodes: Id[];
  /** "" for an opening or a null area (property "None": no stiffness, does not cut the mesh). */
  section: Id;
  /** Rotation of local axes 1 and 2 about local 3, degrees. */
  angle?: number;
  /** An opening: cuts a hole in the floors and walls it lies in; no section, no loads. */
  opening?: true;
  /** Absent = the model's mesh settings. */
  mesh?: AreaMesh;
  /** "Add restraints on edge if corners have restraints". Absent = on for walls, off for floors. */
  edge_restraints?: boolean;
  /** A stored mesh, used instead of meshing the area. */
  user_mesh?: UserMesh;
  /** Property modifiers of this area, times its section's. */
  modifiers?: AreaModifiers;
  /** Rigid diaphragm of this area: all its joints (mesh joints too) join it. */
  diaphragm?: Id;
  /** Insertion point: which face lies on the plane of the joints. Absent = the middle. */
  insertion?: AreaInsertion;
  /** Area spring property over this area (one of `area_spring_props`). */
  area_spring?: Id;
  /** Pier label (vertical walls). */
  pier?: Id;
  /** Spandrel label (vertical walls). */
  spandrel?: Id;
  /** Consider in cracked load cases: false keeps this floor at its full stiffness there. Absent = yes. */
  cracking?: boolean;
  /** Shell load set (one of the model's `shell_load_sets`): its pressures act here, downward, in their patterns. */
  load_set?: Id;
}

/** Floor mesh types. */
export type FloorMesh = "general" | "rectangular";

/** Auto-mesh settings (missing fields = the defaults: General, 1.25 m). */
export interface MeshSettings {
  floor?: FloorMesh;
  floor_size?: number;
  wall_size?: number;
  /** Grading near openings and re-entrant corners, irregular regions of General floors only. Missing = on. */
  refine?: boolean;
}

/**
 * Two angle limits for object types (degrees): a frame within `column` of vertical is a column,
 * within `beam_floor` of horizontal a beam, else a brace; an area sloping less than `beam_floor` is a
 * floor, else a wall.
 */
export interface AngleLimits {
  column: number;
  beam_floor: number;
}

/** Uniform load on an area, force per area, in global X/Y/Z or the area's local 1/2/3. */
export interface AreaLoad {
  area: Id;
  dir: LoadDir;
  q: number;
}

export interface UniformLoad {
  type: "uniform";
  frame: Id;
  dir: LoadDir;
  w: number;
  from?: number;
  to?: number;
}

/** Load varying linearly from w1 at `from` to w2 at `to` (one stretch of trapezoidal loads). */
export interface TrapezoidalLoad {
  type: "trapezoidal";
  frame: Id;
  dir: LoadDir;
  w1: number;
  w2: number;
  from?: number;
  to?: number;
}

export interface PointLoad {
  type: "point";
  frame: Id;
  dir: LoadDir;
  p: number;
  at: number;
}

export type FrameLoad = UniformLoad | TrapezoidalLoad | PointLoad;

/** Load pattern types (they do not change the analysis; kept for later design features). */
export const PATTERN_TYPES = [
  "dead",
  "super-dead",
  "live",
  "reducible-live",
  "roof-live",
  "snow",
  "seismic",
  "wind",
  "temperature",
  "hydrostatic",
  "construction",
  "notional",
  "other",
] as const;
export type PatternType = (typeof PATTERN_TYPES)[number];

/** A user wind (or seismic) load: Fx, Fy, Mz at (x, y) on the floor of `diaphragm` at `story`. */
export interface WindLoad {
  story: Id;
  diaphragm: Id;
  fx?: number;
  fy?: number;
  mz?: number;
  x: number;
  y: number;
  /** Load set (1, 2, …; absent = 1): a pattern with several sets has one step per set. */
  set?: number;
  /** User seismic loads at the centre of mass: accidental eccentricity as a ratio of the diaphragm's width. */
  ecc_ratio?: number;
}

/**
 * What an automatic lateral load pattern is: user story forces (wind or seismic), ASCE 7-16 loads, ASCE 7-22
 * loads (wind or seismic), KDS 41 17 00 seismic loads or KDS 41 12 00 wind loads.
 */
export type AutoLateral = "user-wind" | "user-seismic" | "asce7-16" | "asce7-22" | "kds41-17-00" | "kds41-12-00";

/** Every kind of automatic lateral loads, as the model format has them. */
export const AUTO_LATERAL: readonly AutoLateral[] = ["user-wind", "user-seismic", "asce7-16", "asce7-22", "kds41-17-00", "kds41-12-00"];


/** An area's wind pressure coefficient (wind exposure from areas). */
export interface AreaCp {
  area: Id;
  cp: number;
  face?: "windward" | "leeward";
}

/** One direction of an ASCE 7-16 seismic pattern: X or Y, with + or - eccentricity or none. */
export interface SeismicDirection {
  dir: "X" | "Y";
  eccentricity?: 1 | -1;
}

/** A seismic pattern's eccentricity at a story and diaphragm given as a distance. */
export interface EccOverride {
  story: Id;
  diaphragm: Id;
  distance: number;
}

/** ASCE 7-16 seismic loads (equivalent lateral force) of a Seismic pattern (docs/MODEL_FORMAT.md). */
export interface Asce716Seismic {
  dir?: "X" | "Y";
  eccentricity?: 1 | -1;
  /** Several directions: one step each (instead of `dir` and `eccentricity`). */
  directions?: SeismicDirection[];
  ecc_ratio?: number;
  /** Eccentricity overwrites: a distance instead of the ratio times the width, per story and diaphragm. */
  ecc_overrides?: EccOverride[];
  period: "user" | "approximate" | "program";
  t?: number;
  ct?: number;
  x?: number;
  ss: number;
  s1: number;
  tl: number;
  site?: "A" | "B" | "C" | "D" | "E";
  fa?: number;
  fv?: number;
  r: number;
  omega?: number;
  cd?: number;
  ie?: number;
  top_story?: Id;
  bottom_story?: Id;
}

/**
 * ASCE 7-22 or KDS 41 17 00 seismic loads (equivalent lateral force) of a Seismic pattern (docs/MODEL_FORMAT.md,
 * `seismic_spectrum`): directions, eccentricity, period and story range as for ASCE 7-16; the design values SDS and
 * SD1 (ASCE 7-22 Method 2, or KDS given), the spectrum's points (ASCE 7-22 Method 1) or the zone and site class
 * (KDS).
 */
export interface SeismicSpectrum {
  dir?: "X" | "Y";
  eccentricity?: 1 | -1;
  directions?: SeismicDirection[];
  ecc_ratio?: number;
  ecc_overrides?: EccOverride[];
  period?: "user" | "approximate" | "program";
  t?: number;
  ct?: number;
  x?: number;
  /** ASCE 7-22: 2 (absent: SDS and SD1) or 1 (`spectrum`). */
  method?: 1 | 2;
  sds?: number;
  sd1?: number;
  /** ASCE 7-22: the mapped S1 for the minimum Cs (absent = 0). */
  s1?: number;
  tl?: number;
  /** ASCE 7-22 Method 1: the spectrum's points (T in s, Sa in g). */
  spectrum?: [number, number][];
  /** KDS: the seismic zone ("User" with `s`), the site class and a deep stiff site. */
  zone?: "I" | "II" | "User";
  s?: number;
  site?: (typeof KDS_SITES)[number];
  deep_stiff_site?: boolean;
  r: number;
  ie: number;
  omega?: number;
  cd?: number;
  top_story?: Id;
  bottom_story?: Id;
}

/** A diaphragm's wind width and depth at a story, and where its wind force acts. */
export interface WindWidth {
  story: Id;
  diaphragm: Id;
  width: number;
  depth: number;
  x: number;
  y: number;
}

/**
 * ASCE 7-16 wind loads of a Wind pattern (docs/MODEL_FORMAT.md); `speed` in mph. The same settings serve ASCE 7-22
 * and KDS 41 12 00 (`speed` V0 in m/s, `exposure` the terrain A to D, `importance` Iw).
 */
export interface Asce716Wind {
  angle: number;
  case?: 1 | 2 | 3 | 4;
  e1?: number;
  e2?: number;
  speed: number;
  exposure?: "A" | "B" | "C" | "D";
  kzt?: number;
  ke?: number;
  gust?: number;
  kd?: number;
  /** KDS 41 12 00: the importance factor Iw. */
  importance?: number;
  /** KDS 41 12 00: a flexible building (its gust factor from the modal case), and its damping ratio. */
  flexible?: boolean;
  damping?: number;
  /** KDS 41 12 00: a high-rise building, its across-wind and torsional loads (steps), their damping ratios and the
   *  high-rise scale factors. */
  high_rise?: boolean;
  across?: boolean;
  torsion?: boolean;
  damping_across?: number;
  damping_torsion?: number;
  scale_along?: number;
  scale_across?: number;
  scale_torsion?: number;
  /** KDS 41 12 00: the simplified procedure and its environment factor Ce. */
  simplified?: boolean;
  ce?: number;
  /** KDS 41 12 00: the user's gust factor, mode shape exponent, height, width and depth. */
  gd?: number;
  beta?: number;
  height?: number;
  width?: number;
  depth?: number;
  /** KDS 41 12 00: the user's natural frequencies (Hz) of the modes along X and Y. */
  frequency_x?: number;
  frequency_y?: number;
  top_story?: Id;
  bottom_story?: Id;
  parapet?: number;
  cp_windward?: number;
  cp_leeward?: number;
  /** ASCE 7-22: the pressure coefficients of the second wind (with the first pair). */
  cp_windward_second?: number;
  cp_leeward_second?: number;
  widths?: WindWidth[];
  /** The twelve load cases of the code as one multi-step pattern. */
  all_cases?: boolean;
  /**
   * Wind exposure from the areas listed in `area_cp`, (KDS 41 12 00) from the frame objects with `solidity`, or
   * both (absent = from the diaphragms).
   */
  exposure_from?: "areas" | "frames" | "areas-and-frames";
  area_cp?: AreaCp[];
  solidity?: number;
  /** KDS 41 12 00: the wind response for serviceability, and the damping ratios of its peak accelerations. */
  response?: boolean;
  damping_accel?: number;
  damping_accel_across?: number;
  damping_accel_torsion?: number;
}

/** A load pattern: the loads, a type and a self-weight multiplier. */
export interface LoadPattern {
  id: Id;
  type: PatternType;
  /** Self-weight multiplier (1 for Dead in a new model; absent = 0). */
  self_weight?: number;
  node_loads: NodeLoad[];
  frame_loads: FrameLoad[];
  area_loads: AreaLoad[];
  /**
   * Automatic lateral loads: "user-wind" (a Wind pattern) or "user-seismic" (a Seismic pattern) with
   * `wind_loads` (story forces); "asce7-16" with `wind` (a Wind pattern) or `seismic` (a Seismic pattern);
   * "asce7-22" with `wind` (Wind) or `seismic_spectrum` (Seismic); "kds41-17-00" with `seismic_spectrum`;
   * "kds41-12-00" with `wind` (Wind).
   */
  auto?: AutoLateral;
  wind_loads?: WindLoad[];
  seismic?: Asce716Seismic;
  seismic_spectrum?: SeismicSpectrum;
  wind?: Asce716Wind;
  /** Where the user wind loads act (absent = each diaphragm's centre of mass). */
  wind_point?: "coordinates";
  /** How they reach a semi-rigid diaphragm (absent = into the floor under the point). */
  wind_semi_rigid?: "mass" | "nearest-joint" | "mass-moments";
  /** Kept for automatic combinations; no effect now. */
  reversible?: boolean;
}

/** A linear static load case: load patterns times scale factors. */
export interface LoadCase {
  id: Id;
  loads: { pattern: Id; scale: number }[];
  /** A short-term cracked floor case (needs the model's `cracking`); absent = linear. */
  cracked?: CrackedCase;
}

/**
 * A cracked load case's convergence: it stops when the largest vertical displacement changes by less than
 * `tolerance` (relative) from one analysis to the next, or after `max_iterations` analyses.
 */
export interface CrackedCase {
  tolerance?: number;
  max_iterations?: number;
  /** Convergence by story: each story's floors stop changing once that story's own sag has settled. */
  by_story?: boolean;
  /** Strict convergence: no floor element's factor changing by the tolerance or more and no joint's vertical displacement by more than the tolerance of the largest (wins over `by_story`). */
  strict?: boolean;
  /** Once cracked, stays cracked: no stepping back toward the uncracked section (no two-state cycle). */
  stay_cracked?: boolean;
}
export const CRACKED_DEFAULTS = { tolerance: 0.005, max_iterations: 30 } as const;
/** The bars' modulus when `cracking.rebar_E` is absent: 29,000 ksi, in kN/m² (the solver's default). */
export const REBAR_E_DEFAULT = 29e6 * 6.894757293168361;

/** Bars everywhere at the top or bottom of floors, in both directions: one bar's area and the spacing. */
export interface CrackingBars {
  bar_area: number;
  spacing: number;
}

/** The bars of cracked floors (lengths in the model's units, `rebar_E` a stress). */
export interface Cracking {
  /** Least bar area in tension as a ratio of the thickness per unit width; absent = 0.0018. */
  min_tension_ratio?: number;
  cover_top: number;
  cover_bottom: number;
  /** For the bars' depths: the inner layer lies one bar diameter deeper. */
  bar_diameter: number;
  /** The local direction with the inner bars; absent = "2". */
  inner?: "1" | "2";
  /** The bars' modulus; absent = 29,000 ksi. */
  rebar_E?: number;
  top?: CrackingBars;
  bottom?: CrackingBars;
  /** Convergence by story for every cracked load case: each story's floors stop changing once that story's own sag has settled. */
  by_story?: boolean;
  /** Strict convergence: no floor element's factor changing by the tolerance or more and no joint's vertical displacement by more than the tolerance of the largest (wins over `by_story`). */
  strict?: boolean;
  /** Once cracked, stays cracked: no stepping back toward the uncracked section (no two-state cycle). */
  stay_cracked?: boolean;
  /** A floor triangle's moments averaged as a 4-node element's with its third corner repeated (that corner counts twice). */
  triangles_as_quads?: boolean;
  /** Concrete beams crack too (horizontal rectangular concrete frames, on I33). */
  crack_beams?: boolean;
  /** Columns, braces and walls do not shorten in cracked cases (axial stiffness times 1000); absent = as modelled. */
  rigid_vertical?: boolean;
  /** Depths of a beam's top and bottom bar centres from those faces where its section gives no `beam_bars`; absent = 60 mm. */
  beam_cover_top?: number;
  beam_cover_bottom?: number;
  /** Floor bars from a slab design of these combinations: each floor element's bars at least what the design requires. */
  designed?: SlabDesign;
}

/** The slab design behind designed floor bars. */
export interface SlabDesign {
  /** Design combinations (Linear Add of linear cases) or load cases. */
  combos: Id[];
  /** Bars' yield strength. */
  fy: number;
  /** Strength reduction factor for flexure; absent = 0.9. */
  phi?: number;
  /** Axial compression that would lower the bars left out; absent = counted. */
  ignore_beneficial_axial?: boolean;
  /** Pattern live load factor of the beam design; absent = 0.75. */
  pattern_live_factor?: number;
}

export const SITE_CLASSES = ["A", "B", "C", "D", "E", "F"] as const;

/**
 * The ASCE 7-16 design spectrum: Ss and S1 in g, TL in s, the site class; `fa` and `fv` replace the site
 * coefficients of the code's tables (needed for class F and where the tables ask for a site study).
 */
export interface Asce716 {
  ss: number;
  s1: number;
  tl: number;
  site_class: (typeof SITE_CLASSES)[number];
  fa?: number;
  fv?: number;
}

/** Site classes of ASCE 7-22 (kept with a function; they change nothing in its values). */
export const ASCE722_SITE_CLASSES = ["A", "B", "BC", "C", "CD", "D", "DE", "E"] as const;

/**
 * The ASCE 7-22 two-period spectrum: the design spectrum from `sds` and `sd1`, or the MCER spectrum from `sms` and
 * `sm1` (in g), with TL in s.
 */
export interface Asce722Spectrum {
  sds?: number;
  sd1?: number;
  sms?: number;
  sm1?: number;
  tl: number;
  site_class?: (typeof ASCE722_SITE_CLASSES)[number];
}

/** KDS 41 17 00 seismic zones and site classes. */
export const KDS_ZONES = ["I", "II"] as const;
export const KDS_SITES = ["S1", "S2", "S3", "S4", "S5"] as const;

/**
 * The KDS 41 17 00:2022 design spectrum: S from the `zone` or given (`s`) with the site class `site` (and a deep
 * stiff site: Fv × 0.8), or `sds` and `sd1` given; TL in s (absent = 5).
 */
export interface Kds41Spectrum {
  zone?: (typeof KDS_ZONES)[number];
  s?: number;
  site?: (typeof KDS_SITES)[number];
  deep_stiff_site?: boolean;
  sds?: number;
  sd1?: number;
  tl?: number;
}

/** A response spectrum function: value (no units) against period, a table or a code's; damping absent = 0.05. */
export interface SpectrumFunction {
  id: Id;
  damping?: number;
  points?: [number, number][];
  asce7_16?: Asce716;
  asce7_22?: Asce722Spectrum;
  kds41_17_00?: Kds41Spectrum;
}

export const SPECTRUM_DIRS = ["X", "Y", "Z"] as const;
export const MODAL_COMBINATIONS = ["cqc", "srss", "absolute"] as const;
export const DIRECTIONAL_COMBINATIONS = ["srss", "absolute", "cqc3"] as const;

/** A ground acceleration of a spectrum case: the function times `scale` (m/s²) along X / Y (turned by `angle`, degrees about Z) or Z. */
export interface SpectrumLoad {
  dir: (typeof SPECTRUM_DIRS)[number];
  function: Id;
  scale: number;
  angle?: number;
}

/** A response spectrum case on the modal case; absent fields are the defaults (0.05, CQC, SRSS, factor 1, no eccentricity). */
export interface SpectrumCase {
  id: Id;
  loads: SpectrumLoad[];
  damping?: number;
  modal_combination?: (typeof MODAL_COMBINATIONS)[number];
  directional_combination?: (typeof DIRECTIONAL_COMBINATIONS)[number];
  abs_factor?: number;
  eccentricity?: number;
}

/** Load combination types in common use. */
export const COMBO_TYPES = ["linear-add", "envelope", "srss"] as const;
export type ComboType = (typeof COMBO_TYPES)[number];

/** A part of a combination: a load case or another combination, times `scale`. */
export type ComboItem = { case: Id; combo?: undefined; scale: number } | { combo: Id; case?: undefined; scale: number };

export interface LoadCombination {
  id: Id;
  type: ComboType;
  items: ComboItem[];
}

export interface GridLine {
  label: string;
  coord: number;
  /** Drawn in the views (missing = yes). */
  visible?: boolean;
  /** Where its bubble (name) is: at its low end ("start") or its high end ("end"); missing: X lines at the end,
   * Y lines at the start. */
  bubble?: "start" | "end";
}

export interface Story {
  label: string;
  z: number;
}

/** A general grid line: from (x1, y1) to (x2, y2) in its system's coordinates. */
export interface GeneralLine {
  label: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  visible?: boolean;
  /** Its bubble past its start or (missing) its end. */
  bubble?: "start" | "end";
}

/** A further grid system: its lines in its own coordinates, placed at (x0, y0) and turned by `rotation` degrees
 * (counterclockwise) about it, on the stories from `bottom` to `top` (both missing: every story). */
export interface GridSystem {
  name: string;
  x0?: number;
  y0?: number;
  rotation?: number;
  top?: Id;
  bottom?: Id;
  x: GridLine[];
  y: GridLine[];
  general?: GeneralLine[];
}

/** Grid: X lines A, B, C…; Y lines 1, 2, 3…; stories Base, Story1… */
export interface Grid {
  x: GridLine[];
  y: GridLine[];
  stories: Story[];
  /** Reference planes: extra heights for plan views (not stories). */
  planes?: Story[];
  /** The main grid system's name (missing: G1) and its general lines. */
  name?: string;
  general?: GeneralLine[];
  /** Further grid systems. */
  systems?: GridSystem[];
  /** Grid bubbles' diameter, model length (missing: 1.25 m); their names are sized with them. */
  bubble?: number;
}

/** Section shape a frame section was made from (for drawing it in the extruded view). */
export type SectionShape =
  | { shape: "rectangle"; depth: number; width: number }
  | { shape: "i"; depth: number; flangeWidth: number; flangeThickness: number; webThickness: number };

/** Desktop-app data kept in the model file. The solver ignores it. */
export interface GuiData {
  grid?: Grid;
  /** Shapes of frame sections defined from dimensions, by section id. */
  sectionShapes?: Record<Id, SectionShape>;
  /** Display unit system (values are always stored in kN, m, °C); missing = SI. */
  units?: "SI" | "MKS" | "US";
  /** View > Set Display Options (see scene/viewOptions.ts); missing = the defaults. */
  viewOptions?: unknown;
  [key: string]: unknown;
}

export interface Model {
  /** File format version (`MODEL_FORMAT`); the app writes the current one. */
  version?: number;
  title: string;
  /** "2D": plane frame in X-Z (UX, UZ, RY); "grid": plane grid in X-Y (UZ, RX, RY, a floor with its beams). */
  dimension: Dimension;
  units: Units;
  materials: Material[];
  sections: Section[];
  nodes: ModelNode[];
  /** Frame objects (older files: `elements`). */
  frames: Frame[];
  supports: Support[];
  load_patterns: LoadPattern[];
  load_cases: LoadCase[];
  load_combinations: LoadCombination[];
  /** Groups: named sets of objects (absent = none; "All" is every object and not stored). */
  groups?: Group[];
  /** Pier and spandrel labels (objects name them by `pier` and `spandrel`). */
  pier_labels?: PierLabel[];
  spandrel_labels?: SpandrelLabel[];
  /** Response spectrum functions and cases (absent = none). */
  spectrum_functions?: SpectrumFunction[];
  spectrum_cases?: SpectrumCase[];
  /** Cases set not to run: load cases, the modal case, spectrum cases (absent = every case runs). */
  not_run?: Id[];
  springs: Spring[];
  /** Line spring properties (frames refer to them by `line_spring`). */
  line_spring_props?: LineSpringProp[];
  /** Area spring properties (areas refer to them by `area_spring`). */
  area_spring_props?: AreaSpringProp[];
  /** Added joint masses. */
  masses?: JointMass[];
  /** Where the modal case's mass comes from; absent = the default. */
  mass_source?: MassSource;
  /** The modal case; absent = none. */
  modal?: ModalCase;
  /** P-Delta options; absent = none. */
  p_delta?: PDelta;
  /** Shell load sets (areas name one with `load_set`); absent = none. */
  shell_load_sets?: ShellLoadSet[];
  /** The bars of cracked floors, for cracked load cases; absent = none. */
  cracking?: Cracking;
  /** When the structure has no stiffness in some direction: go on with a warning (absent) or stop. */
  on_instability?: "continue" | "stop";
  links: Link[];
  /** Linear link properties. */
  link_properties?: LinkProperty[];
  area_sections: AreaSection[];
  areas: Area[];
  /** Absent = the defaults. Areas analysed as one element are set per area (`Area.mesh` "none"). */
  mesh?: MeshSettings;
  /** Absent = 1 and 20 degrees. */
  angle_limits?: AngleLimits;
  /**
   * Concrete beams whose section's torsion modifier is 1 are analysed with this factor times the frame's own
   * torsion modifier; other sections and beams of other materials as given; absent = none.
   */
  beam_torsion_factor?: number;
  /** Merge tolerance (a length): a joint less than a tenth of it off an area edge is tied to it; absent = 1 mm. */
  merge_tolerance?: number;
  /** Rigid diaphragms (a new model has D1, unassigned). */
  diaphragms?: Diaphragm[];
  /** Story levels for the solver (diaphragms are per story); written from the grid. */
  stories?: StoryLevel[];
  gui?: GuiData;
}

// ---- Results (written by the solver) ----

export interface Disp {
  ux: number;
  uy: number;
  uz: number;
  rx: number;
  ry: number;
  rz: number;
}

export interface Force {
  fx: number;
  fy: number;
  fz: number;
  mx: number;
  my: number;
  mz: number;
}

export const COMPONENTS = ["P", "V2", "V3", "T", "M2", "M3"] as const;
export type Component = (typeof COMPONENTS)[number];

export interface Station extends Record<Component, number> {
  x: number;
  ux: number;
  uy: number;
  uz: number;
}

export interface ElementResult {
  element: Id;
  nodes: [Id, Id];
  length: number;
  /** Unit vectors of local 1, 2, 3 (global coordinates). */
  axes: [Vec3, Vec3, Vec3];
  stations: Station[];
}

export const SHELL_COMPONENTS = ["F11", "F22", "F12", "M11", "M22", "M12", "V13", "V23"] as const;
export type ShellComponent = (typeof SHELL_COMPONENTS)[number];

export type ShellCorner = { node: Id } & Record<ShellComponent, number>;

/** What a shell contour shows: a component, or a principal / resultant value made from them. */
export const SHELL_VIEWS = [
  "F11", "F22", "F12", "FMAX", "FMIN", "M11", "M22", "M12", "MMAX", "MMIN", "V13", "V23", "VMAX",
  // Stresses at the top face (+3 side) and the bottom face, and the average transverse shear stresses.
  "S11T", "S22T", "S12T", "SMAXT", "SMINT", "SVMT", "S11B", "S22B", "S12B", "SMAXB", "SMINB", "SVMB", "S13", "S23",
] as const;
/** Stress components (they need the element's thickness). */
export const isStress = (v: ShellView) => v.startsWith("S");
export type ShellView = (typeof SHELL_VIEWS)[number];

/** Forces of one shell element (not averaged between elements): per unit length in the area's local axes. */
export interface ShellResult {
  element: Id;
  area: Id;
  nodes: Id[];
  axes: [Vec3, Vec3, Vec3];
  corners: ShellCorner[];
}

/**
 * The kinds of a case's results the window loads one by one (results on request, docs/phases/RESULTS_DESIGN.md):
 * primary (displacements, reactions), frames (frame and link stations), shells (shell corners), stories (story
 * forces and drifts, joint drifts), piers (pier and spandrel forces).
 */
export type ResultKind = "primary" | "frames" | "shells" | "stories" | "piers";
export const RESULT_KINDS: readonly ResultKind[] = ["primary", "frames", "shells", "stories", "piers"];

export interface CaseResult {
  id: Id;
  /** Set for a load combination: its type. */
  combination?: ComboType;
  /** For a combination with a maximum and a minimum: which one this is. */
  /** "max" / "min" of a combination with two values, or the step (1, 2, …) of a multi-step case. */
  step?: number | "max" | "min";
  /** A response spectrum case: every value is a size (positive). */
  spectrum?: true;
  /** Sum of the support reactions and spring forces about the origin: FX FY FZ MX MY MZ. */
  base_reaction?: number[];
  /** Models with stories: drift X, Y of joints at a level over the joint below it, per story height. */
  joint_drifts?: JointDrift[];
  /** The largest joint drift of each story and direction, by size. */
  story_drifts?: StoryDrift[];
  /** P VX VY T MX MY that the structure below puts on the part above, at each story's top and bottom cut. */
  story_forces?: StoryForce[];
  /** Each diaphragm's motion at its centre of mass, per story. */
  diaphragm_cm?: DiaphragmMotion[];
  /** Spectrum cases: each diaphragm's largest joint accelerations, per story. */
  diaphragm_accelerations?: DiaphragmAcceleration[];
  /** P V2 V3 T M2 M3 of each pier at its top and bottom, of each spandrel at its left and right end. */
  pier_forces?: PierForce[];
  spandrel_forces?: SpandrelForce[];
  /** The automatic lateral loads the case applied (code seismic and wind patterns); part of the case's summary. */
  lateral_loads?: LateralLoad[];
  /** A KDS 41 12 00 wind pattern's response per story (patterns with `response`); part of the case's summary. */
  wind_response?: WindResponse[];
  displacements: ({ node: Id } & Disp)[];
  reactions: ({ node: Id } & Force)[];
  frames: ElementResult[];
  /** Forces in the rigid links (same fields as members; `element` is the link id). */
  links?: ElementResult[];
  /** Shell forces per element corner (one element per area in Phase 3a). */
  shells?: ShellResult[];
  /** A cracked case: the bending factors of its last analysis, per floor shell element (local 1 and 2). */
  cracked?: { element: Id; m11: number; m22: number }[];
  /** A cracked case with cracking beams: the factor on I33 of its last analysis, per beam frame element. */
  cracked_beams?: { element: Id; i33: number }[];
  /** None of its values is loaded yet (results on request, `ipc/resultCases.ts`): the tables are empty. */
  pending?: true;
  /** The kinds of its values loaded so far (missing: all, as a case read from a results file). */
  kinds?: ResultKind[];
  /** The case has shell forces, frame and link results (set in a summary, where the lists are empty). */
  has_shells?: boolean;
  has_frames?: boolean;
  has_links?: boolean;
  /** Global checks; none for an envelope (max/min). */
  equilibrium?: {
    applied: number[];
    reactions: number[];
    relative_error: number;
    residual: number;
  };
}

/**
 * One automatic lateral load as the case applied it: the forces of `pattern` at `story` on `diaphragm` (missing:
 * the joints in no diaphragm at that story) summed, FX and FY acting at (`x`, `y`) at the story's level, and the
 * moment MZ besides (wind torsion, seismic eccentricity). Scaled as in the case.
 */
export interface LateralLoad {
  pattern: Id;
  story: Id;
  diaphragm?: Id;
  fx: number;
  fy: number;
  mz: number;
  x: number;
  y: number;
}

/**
 * A KDS 41 12 00 wind pattern's response at a story (serviceability): the peak displacements (length) and
 * accelerations (length/s²) along and across the wind, the torsional rotation (rad) and angular acceleration
 * (rad/s²); the across-wind and torsional ones only for a high-rise building with those loads. Not scaled by the case.
 */
export interface WindResponse {
  pattern: Id;
  story: Id;
  along_disp: number;
  along_accel: number;
  across_disp?: number;
  across_accel?: number;
  rotation?: number;
  rotation_accel?: number;
}

export interface JointDrift {
  story: string;
  node: Id;
  below: Id;
  drift: [number, number];
}

export interface StoryDrift {
  story: string;
  dir: "X" | "Y";
  drift: number;
  node: Id;
}

export interface StoryForce {
  story: string;
  top: number[];
  bottom: number[];
}

/**
 * A diaphragm's motion at its centre of mass at one story: UX, UY, RZ (global), the centre's X, Y, Z, its mass
 * X, Y and mass moment of inertia about Z (zero on a semi-rigid floor), and the joint whose motion was carried there.
 */
export interface DiaphragmMotion {
  story: string;
  diaphragm: Id;
  u: number[];
  point: number[];
  mass: number[];
  joint: Id;
}

/** A spectrum case's largest acceleration of a diaphragm's joints at one story: UX UY UZ RX RY RZ. */
export interface DiaphragmAcceleration {
  story: string;
  diaphragm: Id;
  max: number[];
}

export interface PierForce {
  story: string;
  pier: Id;
  top: number[];
  bottom: number[];
}

export interface SpandrelForce {
  story: string;
  spandrel: Id;
  left: number[];
  right: number[];
}

/** A pier's axis angle (degrees from X) and the centroids of its bottom and top cut. */
export interface PierSection {
  story: string;
  pier: Id;
  angle: number;
  bottom: Vec3;
  top: Vec3;
}

/** The centroids of a spandrel's left and right cut. */
export interface SpandrelSection {
  story: string;
  spandrel: Id;
  left: Vec3;
  right: Vec3;
}

/** A joint the mesh step added (`~1`, `~2`…). */
export interface MeshJoint {
  id: Id;
  x: number;
  y: number;
  z: number;
}

/** A shell element (`F1-1`…) or frame piece (`B1-1`…) of the analysis mesh, with its parent object. */
export interface MeshElement {
  id: Id;
  parent: Id;
  nodes: Id[];
}

/** The analysis model the mesh step made (when it made anything). */
export interface MeshInfo {
  joints: MeshJoint[];
  shells: MeshElement[];
  frames: MeshElement[];
  edge_constraints: { area: Id; edge: [Id, Id]; node: Id }[];
}

export interface Results {
  title: string;
  units: Units;
  notes: string[];
  cases: CaseResult[];
  /** The analysis mesh, when the model was meshed. */
  mesh?: MeshInfo;
  /** The modal case's results, when the model has one. */
  modal?: ModalResults;
  /** Per story and diaphragm: masses, centres of mass and of rigidity. */
  diaphragm_centers?: DiaphragmCentre[];
  /** Piers' axis angles and cut centroids, spandrels' cut centroids. */
  pier_sections?: PierSection[];
  spandrel_sections?: SpandrelSection[];
  /** Designed floor bars per unit width (cracked cases with designed bars): bottom and top, local directions 1 and 2. */
  slab_design?: { element: Id; bottom: [number, number]; top: [number, number] }[];
  /** Beams with designed bars in cracked cases: each beam element's required top and bottom bars (area), and why the section cannot carry some design combination. */
  beam_design?: { element: Id; top: number; bottom: number; failed?: string }[];
  /** Some case has story results, pier forces, spandrel forces (set in a summary: the tables offer themselves). */
  has_stories?: boolean;
  has_piers?: boolean;
  has_spandrels?: boolean;
  /** Joint directions with (almost) no stiffness: the results are not reliable at and near them. */
  instabilities?: { node: Id; dof: string; digits_lost: number }[];
  /** Cases that failed (a modal case that did not converge), with why; the other cases have results. */
  failed?: { case: Id; reason: string }[];
}

/** One row of the centres of mass and rigidity (semi-rigid: masses 0 and the centre of mass only). */
export interface DiaphragmCentre {
  story: string;
  diaphragm: Id;
  mass_x: number;
  mass_y: number;
  xcm: number | null;
  ycm: number | null;
  cum_mass_x: number;
  cum_mass_y: number;
  xccm: number | null;
  yccm: number | null;
  xcr: number | null;
  ycr: number | null;
}

/** One mode of the modal case (vectors are UX UY UZ RX RY RZ). */
export interface ModeResult {
  mode: number;
  period: number;
  frequency: number;
  circular_frequency: number;
  eigenvalue: number;
  participation: number[];
  mass_ratio: number[];
  sum_mass_ratio: number[];
  /** A static mode of a Ritz case (a load on joints without mass): no period (0), shape at unit stiffness. */
  static_mode?: boolean;
  /** Joint displacements at unit modal mass. */
  shape: ModeShape;
  /** Each diaphragm's motion at its centre of mass in the mode's shape, per story. */
  diaphragm_cm?: DiaphragmMotion[];
  /** The shape is not here yet (the desktop app sends it when a view shows the mode): empty until loaded. */
  pending?: boolean;
}

export interface LoadParticipation {
  kind: "acceleration" | "pattern";
  name: string;
  static_percent: number;
  dynamic_percent: number;
}

/** A mode's joint displacements. */
export type ModeShape = ({ node: Id } & Disp)[];

export interface ModalResults {
  id: Id;
  modes: ModeResult[];
  masses: JointMass[];
  free_mass: number[];
  centre_of_mass: Vec3;
  /** Modal load participation ratios (%): accelerations UX, UY, UZ, then a Ritz case's starting patterns. */
  load_participation?: LoadParticipation[];
  /** The desktop app's summary: the joints of every shape, in the order its numbers come. */
  joints?: Id[];
}

/** An error from the solver or the file commands. */
export interface SolverError {
  kind: string;
  message: string;
  node?: Id;
  dof?: string;
  case?: Id;
  /** Kind "too_big" (the browser demo's size limit): the analysis model's joints and the limit. */
  joints?: number;
  limit?: number;
  /** Kind "too_big_for_memory": the memory the analysis needs and the memory free, in GB. */
  needed_gb?: number;
  free_gb?: number;
}
