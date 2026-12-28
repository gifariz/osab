import type { ShapeSpec } from "../sectionShapes";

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
  /** Uniaxial nonlinear stress-strain curve and hysteresis (file format 5). */
  nonlinear?: NonlinearMaterial;
  /** Time-dependent concrete properties (creep, shrinkage and strength gain; file format 5). */
  time?: MaterialTime;
}

/** Time-dependent concrete model code (file format 5). */
export type TimeCode = "ceb-fip-90" | "ceb-fip-2010";

/** Time-dependent concrete properties (creep, shrinkage and strength gain; file format 5). */
export interface MaterialTime {
  code: TimeCode;
  aging?: boolean;
  creep?: boolean;
  shrinkage?: boolean;
  humidity?: number;
  shrinkage_start?: number;
  cement_s?: number;
  shrinkage_coefficient?: number;
}

/** Uniaxial stress-strain backbone and hysteresis rule for fiber sections (file format 5). */
export interface NonlinearMaterial {
  points: [number, number][];
  from?: Record<string, unknown>;
  hysteresis: "concrete" | "kinematic" | "isotropic" | "takeda" | "pivot" | "degrading" | "brb";
  energy_factor?: number;
  pivot?: PivotParams;
  limits?: Record<Id, { compression?: number; tension?: number }>;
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
  /** The shear centre from the middle of the box, along local 2 and 3 (cardinal point 11). */
  shear_centre_offset?: [number, number];
  /** Self weight per length of a composite section (each material's area times its weight). */
  self_weight?: number;
  /** The shape it was made from; the analysis works the numbers out from it again. */
  shape?: ShapeSpec;
  /** Automatic stiff zone: the analysis adds a Stiff floor area the size of the section at the top of each column using it. */
  stiff_zone?: boolean;
  /** Bars of a concrete beam in cracked load cases (with the cracking settings' `crack_beams`). */
  beam_bars?: BeamBars;
  /** Notional size h_0 = 2 A_c / u for creep and shrinkage (file format 5). */
  notional_size?: number;
  /** Longitudinal bars of a frame section for creep and shrinkage (file format 5). */
  reinforcement?: SectionReinforcement;
  /** A nonprismatic section: segments from a start to an end section (it has no properties of its own; A, I and J are 0). */
  nonprismatic?: Nonprismatic;
}

/** Longitudinal bars of a frame section for creep and shrinkage (file format 5). */
export interface SectionReinforcement {
  area?: number;
  E?: number;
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
  /** Consider in cracked load cases (a concrete beam, when the cracking settings let beams crack): true cracks it there. Absent = no: it keeps its full stiffness (file format 4; an older file's absent is read as true). */
  cracking?: boolean;
  /** A piece of a nonprismatic object: the part of its variation (shares of the object's clear length). Kept as read. */
  nonprismatic_part?: { from: number; to: number; length: number };
  /** Output stations along each of its elements (Assign > Frame Assignments > Output Stations). Absent = the middle of the clear length. */
  output_stations?: OutputStations;
  /**
   * A piece of a frame the analysis's mesh step split (a file the analysis wrote): the frame object it belongs to,
   * whose mass goes to the object's own two ends and whose beam design takes the object's pattern live load. Kept as
   * read; a copy made by Replicate gets none.
   */
  object?: Id;
  /** Frame hinges along the clear length (file format 5). */
  hinges?: FrameHinge[];
}

/** A hinge assigned to a frame along its clear length (`at` in 0..1, or omitted for capacity-only whole member; file format 5). */
export interface FrameHinge {
  property: Id;
  at?: number;
  yield?: HingeYield;
}

/** Internal force or moment direction a frame hinge acts in. */
export type HingeDirection = "P" | "V2" | "V3" | "T" | "M2" | "M3";

/** Hinge formulation type in the hinge library (file format 5). */
export type HingeKind = "single" | "moment-rotation" | "force-deformation" | "fiber-frame" | "fiber-wall" | "p-m-m";

/** Deformation-controlled (`backbone`, default) or force-controlled (`capacity`). */
export type HingeBehaviour = "backbone" | "capacity";

/** A named source for a rule input (`{"from": "section"}`, `"rebar"`, `"design"`). */
export interface RuleSource {
  from: string;
}

/** A rule input: either a typed value or taken from a named source. */
export type RuleValue<T> = T | RuleSource;

/** What a wall capacity-only entry is checked over. */
export type CapacityOver = "wall" | "pier";

/** Fiber-wall layout: uniform strips (`even`) or explicit fibers (`listed`). */
export type FiberWallLayout = "even" | "listed";

/** One explicit fiber of a `"layout": "listed"` `fiber-wall` definition. */
export interface ListedWallFiber {
  x: number;
  area: number;
  material: Id;
}

/** Longitudinal rebar layout on a rectangular `fiber-frame` hinge section (H1). */
export interface FiberFrameBars {
  area: number;
  count: [number, number];
}

/** Rectangular concrete + rebar section for a typed `fiber-frame` definition (H1). */
export interface FiberFrameRect {
  b: number;
  h: number;
  concrete: Id;
  steel: Id;
  cover: number;
  bars: FiberFrameBars;
  fibers?: [number, number];
  bars_out_of_concrete?: boolean;
}

/** Rectangular section for a `fiber-frame` rule (`hinge_rules`), allowing `{"from": "section"}`. */
export interface FiberFrameRectRule {
  b?: RuleValue<number>;
  h?: RuleValue<number>;
  concrete?: RuleValue<Id>;
  steel?: RuleValue<Id>;
  cover?: number;
  bars?: FiberFrameBars;
  fibers?: [number, number];
  bars_out_of_concrete?: boolean;
}

/** One explicit fiber `{y, z, area, material}` of a listed `fiber-frame` hinge (H1). */
export interface ListedFrameFiber {
  y: number;
  z: number;
  area: number;
  material: Id;
}

/** Section of a typed `fiber-frame` definition: either a rectangle with bars or listed fibers. */
export interface FiberFrameSection {
  rectangle?: FiberFrameRect;
  fibers?: ListedFrameFiber[];
}

/** Section of a `fiber-frame` rule (`hinge_rules`). */
export interface FiberFrameSectionRule {
  rectangle?: FiberFrameRectRule;
  fibers?: ListedFrameFiber[];
}

/** Where on a wall a capacity-only hinge is checked (`top`, `bottom`, or missing = larger end). */
export type WallHingeAt = "top" | "bottom";

/** A hinge assignment on a wall area (`areas[].hinges`) or area section (`area_sections[].hinges`). */
export interface AreaHinge {
  property: Id;
  at?: WallHingeAt;
}

/** Hysteresis rule for plastic links and frame hinges (file format 5). */
export type Hysteresis = "kinematic" | "isotropic" | "takeda" | "pivot";

/** Pivot hysteresis factors (file format 5). */
export interface PivotParams {
  alpha1: number;
  alpha2: number;
  beta1: number;
  beta2: number;
  eta?: number;
}

/** Yield values scaling a relative hinge backbone (file format 5). */
export interface HingeYield {
  moment?: number;
  force?: number;
  rotation?: number;
  deformation?: number;
}

/** A user-defined hinge library entry (`hinge_properties`, file format 5). */
export interface HingeProperty {
  id: Id;
  type?: HingeKind;
  behaviour?: HingeBehaviour;
  direction?: HingeDirection;
  relative?: { moment?: boolean; force?: boolean; rotation?: boolean; deformation?: boolean };
  yield?: HingeYield;
  points?: [number, number][];
  negative?: [number, number][];
  beyond_last?: "extrapolate" | "zero";
  hysteresis?: Hysteresis;
  pivot?: PivotParams;
  negative_limit?: { ratio: number; relative_length?: number };
  limits?: Record<Id, number>;
  /** Capacity value for `"behaviour": "capacity"` entries. */
  capacity?: RuleValue<number>;
  /** For wall capacity-only entries: `"wall"` (default) or `"pier"`. */
  over?: CapacityOver;
  /** Optional horizontal reinforcement ratio stored as data on capacity-only wall shear entries (F2). */
  horizontal?: number;
  /** For `fiber-wall`: `"even"` (default) or `"listed"`. */
  layout?: FiberWallLayout;
  /** For `fiber-wall` even layout: typed wall thickness. */
  thickness?: number;
  /** For `fiber-wall` even layout: vertical steel reinforcement ratio. */
  vertical?: number;
  /** For `fiber-wall` even layout: concrete and steel strip counts. */
  strips?: { concrete?: number; steel?: number };
  /** For `fiber-wall` even layout: concrete material id. */
  concrete?: Id;
  /** For `fiber-wall` even layout: steel material id. */
  steel?: Id;
  /** For `fiber-wall` even layout: subtract steel area from concrete (default true). */
  bars_out_of_concrete?: boolean;
  /** For `fiber-wall` listed layout: section width checked against the wall panel width. */
  width?: number;
  /** For `fiber-wall` listed layout: explicit fibers `{x, area, material}`. */
  fibers?: ListedWallFiber[];
  /** For `fiber-frame` (H1): active coupled actions (`["P", "M2", "M3"]`, `["P", "M3"]`, or `["P", "M2"]`). */
  actions?: HingeDirection[];
  /** For `fiber-frame` (H1): plastic hinge length `L_p`. */
  length?: number;
  /** For `fiber-frame` (H1): rectangular section with bars or listed `{y, z, area, material}` fibers. */
  section?: FiberFrameSection;
}

/** A hinge rule (`hinge_rules`, file format 5): inputs either typed or taken from a named source. */
export interface HingeRule {
  id: Id;
  type: HingeKind;
  behaviour?: HingeBehaviour;
  direction?: HingeDirection;
  actions?: HingeDirection[];
  length?: number;
  section?: FiberFrameSectionRule;
  capacity?: RuleValue<number>;
  over?: CapacityOver;
  horizontal?: RuleValue<number>;
  layout?: FiberWallLayout;
  thickness?: RuleValue<number>;
  vertical?: RuleValue<number>;
  strips?: { concrete?: number; steel?: number };
  concrete?: RuleValue<Id>;
  steel?: RuleValue<Id>;
  bars_out_of_concrete?: boolean;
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
  /** Directions (u2, u3) that act one way only in nonlinear static cases (file format 2); absent = none. */
  one_sided?: Partial<Record<"u2" | "u3", OneSided>>;
}

/** The sense a one-sided spring direction resists in a nonlinear static case (both ways in linear cases). */
export type OneSided = "compression" | "tension";

/** Area spring property: stiffness per unit area along local 1, 2, 3 (u3: the subgrade modulus). Absent = 0. */
export interface AreaSpringProp {
  id: Id;
  u1?: number;
  u2?: number;
  u3?: number;
  /** Directions (u3) that act one way only in nonlinear static cases (file format 2); absent = none. */
  one_sided?: Partial<Record<"u3", OneSided>>;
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
export type Spring = {
  node: Id;
  /** Directions (ux, uy, uz) that act one way only in nonlinear static cases (file format 2); absent = none. */
  one_sided?: Partial<Record<"ux" | "uy" | "uz", OneSided>>;
} & Partial<Record<Dof, number>>;

/** Added joint mass: translations in mass units, rotations as inertia. */
export type JointMass = { node: Id } & Partial<Record<Dof, number>>;

/** Mass source. Absent fields are the defaults (all true, no load patterns). */
/** A joint direction in global axes (a monitor's). */
export type MonitorDof = "UX" | "UY" | "UZ" | "RX" | "RY" | "RZ";
/** A base reaction component, forces then moments about the origin. */
export type BaseComponent = "FX" | "FY" | "FZ" | "MX" | "MY" | "MZ";
/** A link's deformation or force in its local axes (the UI picker's measures). */
export type LinkMeasure =
  | "deformation.U1" | "deformation.U2" | "deformation.U3" | "deformation.R1" | "deformation.R2" | "deformation.R3"
  | "force.P" | "force.V2" | "force.V3" | "force.T" | "force.M2" | "force.M3";

/** Plastic deformation measures on a link or frame hinge (file format 5). */
export type PlasticMeasure =
  | "plastic.U1" | "plastic.U2" | "plastic.U3" | "plastic.R1" | "plastic.R2" | "plastic.R3";

/** Fiber strain measures on a reinforced wall (file format 5). */
export type FiberMeasure =
  | "fiber.concrete_compression" | "fiber.concrete_tension" | "fiber.steel_compression" | "fiber.steel_tension";

/** Joint kinematic measures (relative velocity or acceleration, file format 5; displacement omits `measure`). */
export type JointMeasure = "velocity" | "acceleration";

/** Any measure a link, frame hinge, wall fiber, or joint kinematic monitor can carry. */
export type MonitorMeasure = LinkMeasure | PlasticMeasure | FiberMeasure | JointMeasure;

/**
 * A monitor (file format 3; fiber and hinge monitors in file format 5): a name and exactly one measure: a joint's
 * displacement (`joint` and `dof`), a story's largest drift in a direction, a base reaction component, a link's
 * deformation, plastic deformation or force, a wall's fiber strain, a frame hinge's measure, a strain gauge between
 * two joints, or a sum of joint displacements times factors. Monitors change no result; a case's histories follow them.
 */
export interface Monitor {
  id: Id;
  joint?: Id;
  dof?: MonitorDof;
  story_drift?: { story: Id; direction: "X" | "Y" };
  base?: BaseComponent;
  link?: Id;
  wall?: Id;
  frame?: Id;
  hinge?: number;
  measure?: MonitorMeasure;
  strain?: { joints: [Id, Id] };
  /** `factor` absent = 1. */
  terms?: { joint: Id; dof: MonitorDof; factor?: number }[];
}

export interface MassSource {
  /** Its name, in the list `mass_sources` (file format 3); the single `mass_source` has none. */
  id?: Id;
  elements?: boolean;
  joint_masses?: boolean;
  loads?: { pattern: Id; scale: number }[];
  lateral_only?: boolean;
  lump_at_stories?: boolean;
  /** Where a split frame's mass goes: its object's two ends (missing, the default) or each analysis piece's own ends. */
  frame_mass?: "pieces";
}

/**
 * P-Delta options for the whole model: none, non-iterative from the mass, or iterative from a load (load
 * patterns times factors). Every case then uses the stiffness with P-Delta. Absent = none.
 */
export interface PDelta {
  method: "none" | "mass" | "loads";
  /** The P-Delta load of the `loads` method. */
  loads?: { pattern: Id; scale: number }[];
  /** The frames' geometric stiffness: consistent (absent), the chord's only, or the chord from joint to joint. */
  geometric_stiffness?: GeometricStiffness;
}

/**
 * The frames' geometric stiffness: consistent (the default, from the member's bent shape), the chord over the
 * flexible length only, or the chord over the whole member from joint to joint, its end offsets included.
 */
export type GeometricStiffness = "consistent" | "chord-only" | "chord-joint-to-joint";

/** The geometric stiffnesses other than the default, the ones a file keeps. */
export const CHORD_STIFFNESSES = ["chord-only", "chord-joint-to-joint"] as const;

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
  /** The mass source it uses (an id of `mass_sources`); absent = the default (first) one. File format 3. */
  mass_source?: Id;
  /** Starts on the stiffness at the end of this nonlinear static case. File format 3. */
  stiffness_from?: Id;
  /** "unstressed": first order, without the model's P-Delta; absent = the model's stiffness. File format 3. */
  stiffness?: CaseStiffness;
}

/** A case's own stiffness when it names no case: the unstressed one (absent = the model's, with its P-Delta). */
export type CaseStiffness = "unstressed";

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
  /** Direction of local axis 1 for a zero-length link (ends at the same point). */
  direction?: Vec3;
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
  /** Gap and hook laws (U1 only) for nonlinear static cases (file format 2); the linear cases use `stiffness`. */
  nonlinear?: Partial<Record<LinkDir, LinkLaw>>;
}

/** A gap or hook law on a link direction: its stiffness once engaged and the free movement before (absent = 0). */
export interface GapHookLaw {
  law: "gap" | "hook";
  stiffness: number;
  opening?: number;
}

/**
 * A multilinear elastic law (file format 3): points (deformation, force), deformations strictly increasing, two or
 * more, one at (0, 0); the same curve loading and unloading, the end segments going on beyond the last points.
 */
export interface MultilinearLaw {
  law: "multilinear";
  points: [number, number][];
}

/** A plastic law on any link direction (file format 5): backbone points, hysteresis rule, optional pivot, limits, and static stops. */
export interface PlasticLaw {
  law: "plastic";
  points: [number, number][];
  hysteresis: Hysteresis;
  pivot?: PivotParams;
  limits?: Record<Id, number>;
  static_stops?: { at: number; kind?: string }[];
}

/** A law on a link direction for nonlinear static cases. */
export type LinkLaw = GapHookLaw | MultilinearLaw | PlasticLaw;

/** Displacement control of a nonlinear static case (file format 3): a joint's direction or a monitor, to a target. */
export interface CaseControl {
  /** "displacement": each step moves the monitored displacement; "conjugate": the work-weighted displacement. */
  type: "displacement" | "conjugate";
  joint?: Id;
  dof?: MonitorDof;
  /** A monitor of a joint's displacement or of a generalized displacement, in place of `joint` and `dof`. */
  monitor?: Id;
  /** The change of the monitored displacement from the case's start to its end (from zero for a case that does
   * not continue another); not 0. */
  target: number;
}

/** The steps a case with steps saves (file format 3); the solver's defaults 10, 100 and false. */
export interface SaveSteps {
  min_steps?: number;
  max_steps?: number;
  positive_only?: boolean;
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
  /** Uniform vertical wall reinforcement for fiber sections (file format 5). */
  wall_reinforcement?: WallReinforcement;
  /** Wall reinforcement ratios and modulus for creep and shrinkage (file format 5). */
  creep_reinforcement?: CreepReinforcement;
  /** Hinge library assignments applied to every area of this section (file format 5). */
  hinges?: AreaHinge[];
}

/** Wall reinforcement ratios and modulus for creep and shrinkage (file format 5). */
export interface CreepReinforcement {
  vertical?: number;
  horizontal?: number;
  E?: number;
}

/** Uniform vertical wall reinforcement for fiber sections (file format 5). */
export interface WallReinforcement {
  vertical?: number;
  concrete?: Id;
  steel?: Id;
  fibers?: { concrete?: number; steel?: number };
  bars_out_of_concrete?: boolean;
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
  /** Consider in cracked load cases: true cracks this floor there. Absent = no: it keeps its full stiffness (file format 4; an older file's absent is read as true). */
  cracking?: boolean;
  /** Hinge library assignments on this area; replaces the section's list as a whole (file format 5). */
  hinges?: AreaHinge[];
  /** Shell load set (one of the model's `shell_load_sets`): its pressures act here, downward, in their patterns. */
  load_set?: Id;
  /** Uniform vertical wall reinforcement overriding the section's (file format 5). */
  wall_reinforcement?: WallReinforcement;
  /** Wall reinforcement ratios and modulus for creep and shrinkage overriding the section's (file format 5). */
  creep_reinforcement?: CreepReinforcement;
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
  ie: number;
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

/** Nonlinear static step iteration caps (file format 5). */
export interface NonlinearIterations {
  constant?: number;
  newton?: number;
  stall?: number;
}

/** Nonlinear direct-history substep iteration caps (file format 5). */
export interface HistoryIterations {
  newton?: number;
  stall?: number | "off";
}

/** How long a nonlinear direct history keeps a factor. */
export type FactorPolicy = "exact" | "kept";

/** Line search controls for a nonlinear direct history. */
export interface LineSearchControl {
  trials?: number;
  tolerance?: number;
}

/** Action when a nonlinear direct history finds no balance at the smallest substep. */
export type OnNoBalance = "stop" | { action: "carry"; limit: number; in_a_row: number };

/** A group added in a construction stage (with optional future fields such as `age`). */
export interface StageAdd {
  group: Id;
  age?: number;
}

/** A group removed in a construction stage. */
export interface StageRemove {
  group: Id;
}

/** A group whose section changes in a construction stage (`loads`: "keep" default or "drop"). */
export interface StageChange {
  group: Id;
  section: Id;
  loads?: "keep" | "drop";
}

/** Where a load pattern acts in a construction stage: everything built so far, only what was added in this stage, or a named group. */
export type StageLoadOn = "all" | "added" | { group: Id };

/** A load applied in a construction stage. */
export interface StageLoad {
  pattern: Id;
  scale?: number;
  on: StageLoadOn;
}

/** One stage of a construction-stage nonlinear static load case. */
export interface Stage {
  name?: string;
  days?: number;
  add?: StageAdd[];
  remove?: StageRemove[];
  change?: StageChange[];
  loads?: StageLoad[];
}

/** A linear static load case: load patterns times scale factors. */
export interface LoadCase {
  id: Id;
  loads: { pattern: Id; scale: number }[];
  /** A short-term cracked floor case (needs the model's `cracking`); absent = linear. */
  cracked?: CrackedCase;
  /** A nonlinear static case (file format 2; `geometry: "large"`, `events`, `max_steps`, `tolerance`, `iterations`, `stages` in file format 5), from zero or continuing an earlier one; absent = linear. */
  nonlinear?: {
    continue_from?: Id;
    geometry?: "none" | "p-delta" | "large";
    control?: CaseControl;
    save?: SaveSteps;
    events?: "on" | "off";
    max_steps?: number;
    tolerance?: number;
    iterations?: NonlinearIterations;
    stages?: Stage[];
    save_stages?: "last" | "each";
    stage_steps?: number;
    time_effects?: boolean;
    time_steps?: number;
    time_grid?: "growing" | "equal";
    frame_creep?: "consistent" | "end_forces";
  };
  /** A linear case on the stiffness at the end of this nonlinear static case (file format 2). */
  stiffness_from?: Id;
  /** A linear case on the unstressed stiffness (without the model's P-Delta; file format 3). */
  stiffness?: CaseStiffness;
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
  /** The modal case it uses; absent = the first (file format 3). */
  modal?: Id;
}

/** Load combination types in common use. */
export const COMBO_TYPES = ["linear-add", "envelope", "srss", "mean"] as const;
export type ComboType = (typeof COMBO_TYPES)[number];

/** A part of a combination: a load case or another combination, times `scale`. */
export type ComboItem = { case: Id; combo?: undefined; scale: number } | { combo: Id; case?: undefined; scale: number };

export interface LoadCombination {
  id: Id;
  type: ComboType;
  items: ComboItem[];
  /**
   * A `mean` combination's rule (file format 3; required for it): "peaks", per value each part's larger size, then
   * the mean (shown as +R and -R); "extremes", the mean of the parts' maxima and the mean of their minima.
   */
  of?: "peaks" | "extremes";
}

/**
 * A function of time (file format 3), no unit: values at equal steps `dt` from 0, points (time, value), or a record
 * file beside the model (`file`, a path relative to the model's folder, read with `skip` header lines, `columns`,
 * `dt` and `count`; `values` or `points` then hold the copy last read).
 */
export interface TimeFunction {
  id: Id;
  dt?: number;
  values?: number[];
  points?: [number, number][];
  file?: string;
  skip?: number;
  columns?: "values" | "time-value";
  count?: number;
  /** A sine wave, sampled (`sinePoints`). */
  sine?: SineWave;
}

/**
 * A sine wave: amplitude x sin(2 pi (t - start) / period + phase) from `start` for `cycles` periods, its amplitude
 * rising straight from 0 over the first `ramp_cycles`; sampled every period / `steps_per_cycle` (8 at least). Phase
 * in degrees. Missing fields: period 0.5, amplitude 1, cycles 10, steps_per_cycle 16, phase, ramp_cycles, start 0.
 */
export interface SineWave {
  period?: number;
  amplitude?: number;
  cycles?: number;
  steps_per_cycle?: number;
  phase?: number;
  ramp_cycles?: number;
  start?: number;
}

/** A ground motion: a horizontal pair of functions (`h2` missing: one component), times `unit` and `scale` (1 when missing). */
export interface GroundMotion {
  id: Id;
  h1: Id;
  h2?: Id;
  unit?: number;
  scale?: number;
}

/** A record set: the scaling tool's settings for a set of ground motions; the run never reads it. */
export interface RecordSet {
  id: Id;
  motions: Id[];
  target: { function: Id; scale: number };
  spectrum: "maximum-direction" | "srss";
  damping: number;
  periods: [number, number];
  ratio: number;
  /** The `mean` combination that is this set's result. */
  mean?: Id;
}

/** One load of a history case: a ground motion, a ground acceleration (`dir`) or a load pattern, times a function. */
export interface HistoryLoad {
  motion?: Id;
  dir?: "X" | "Y" | "Z";
  pattern?: Id;
  function?: Id;
  /** 1 when missing. */
  scale?: number;
  /** Degrees about Z; 0 when missing. */
  angle?: number;
  /** The load is scale x f((t - arrival) / time_factor); 0 and 1 when missing. */
  arrival?: number;
  time_factor?: number;
}

/** Proportional (Rayleigh) damping parameters: direct coefficients or two ratios at two periods/frequencies. */
export interface ProportionalDamping {
  mass?: number;
  stiffness?: number;
  periods?: [number, number];
  frequencies?: [number, number];
  ratios?: [number, number];
}

/** Damping ratios by mode: exactly one of `ratio`, `by_period`, `by_frequency`, `proportional`; then `overrides`. */
export interface ModalDamping {
  ratio?: number;
  by_period?: [number, number][];
  by_frequency?: [number, number][];
  proportional?: ProportionalDamping;
  overrides?: { mode: number; ratio: number }[];
  /** Direct integration only: cyclic frequency cap (Hz); modes strictly above it receive no modal damping. */
  max_frequency?: number;
}

/** Rayleigh damping for direct-integration history cases. */
export interface RayleighDamping extends ProportionalDamping {
  period_ratios?: [number, number];
  mode?: number;
  fibers?: "initial" | "tangent";
  hinges?: "undamped" | "initial" | "member";
}

/** Time-integration scheme for direct-integration history cases. */
export type HistoryIntegration =
  | { method: "newmark"; gamma?: number; beta?: number }
  | { method: "hht"; alpha: number };

/** Envelope result kinds for direct-integration history cases. */
export type EnvelopeKind = "primary" | "frames" | "shells" | "stories" | "piers" | "components";

/** A history case (file format 3 for linear modal; file format 5 for direct or fast nonlinear modal). Other fields are kept as given (the solver checks them). */
export interface HistoryCase {
  id: Id;
  type: "modal" | "direct";
  /** The modal case whose modes it uses; missing = the first. */
  modal?: Id;
  loads: HistoryLoad[];
  /** `count` steps of `dt`: count + 1 samples from t = 0. */
  steps: { count: number; dt: number };
  /** Missing: at rest. */
  start?: "periodic";
  /** Nonlinear history flag (direct or fast nonlinear modal, file format 5). */
  nonlinear?: boolean;
  /** Nonlinear modal history method (`"fast"` when given; missing = `"fast"`). */
  method?: string;
  continue_from?: Id;
  geometry?: "none" | "p-delta";
  first_value?: "balanced" | "applied";
  mass_source?: Id;
  integration?: HistoryIntegration;
  substeps?: { max?: number; min?: number };
  tolerance?: number;
  factor?: FactorPolicy;
  iterations?: HistoryIterations;
  line_search?: LineSearchControl;
  on_no_balance?: OnNoBalance;
  /** Missing: a constant ratio of 0.05 in every mode (modal) or zero (direct). */
  damping?: { modal?: ModalDamping; rayleigh?: RayleighDamping };
  output?: { snapshots?: { at_peak_of?: Id[]; times?: number[] }; envelopes?: EnvelopeKind[]; histories?: unknown };
}

/** A buckling case: the load factors at which the structure buckles, on its start stiffness. */
export interface BucklingCase {
  id: Id;
  loads: { pattern: Id; scale: number }[];
  /** 6 when missing. */
  modes?: number;
  stiffness_from?: Id;
  stiffness?: "unstressed";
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
  /** File format version: 2 when the model uses a nonlinear field, else 1 (`fileFormat`). */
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
  /** Named mass sources, the first the default (file format 3); a model has this or `mass_source`, not both. */
  mass_sources?: MassSource[];
  /** The modal case; absent = none. */
  modal?: ModalCase;
  /** Several modal cases, the first the default (file format 3); a model has this or `modal`, not both. */
  modal_cases?: ModalCase[];
  /** Named measures of the response followed along a case's steps (file format 3); absent = none. */
  monitors?: Monitor[];
  /** Functions of time, ground motions, record sets, history and buckling cases (file format 3); absent = none. */
  time_functions?: TimeFunction[];
  ground_motions?: GroundMotion[];
  record_sets?: RecordSet[];
  history_cases?: HistoryCase[];
  buckling_cases?: BucklingCase[];
  /** P-Delta options; absent = none. */
  p_delta?: PDelta;
  /** Shell load sets (areas name one with `load_set`); absent = none. */
  shell_load_sets?: ShellLoadSet[];
  /** The bars of cracked floors, for cracked load cases; absent = none. */
  cracking?: Cracking;
  /** When the structure has no stiffness in some direction: go on with a warning (absent) or stop. */
  on_instability?: "continue" | "stop";
  /** What the frames' and areas' insertion offsets do: as each says (absent) or move the drawing only. */
  insertion_offsets?: "as-assigned" | "drawing-only";
  /** Whether shells resist a joint's turn about their normal: on (absent) or off. */
  drilling_stiffness?: "on" | "off";
  /** Whether the mesh step ties joints lying on a shell element's edge to it: on (absent) or off. */
  edge_ties?: "on" | "off";
  /** Whether wall elements keep their material's Poisson coupling: on (absent) or off. */
  wall_poisson?: "on" | "off";
  /** Wall element formulation: shell (absent) or simplified (file format 5). */
  wall_element?: "shell" | "simplified";
  /** Slab element formulation: shell (absent) or simplified (file format 5). */
  slab_element?: "shell" | "simplified";
  links: Link[];
  /** Linear link properties. */
  link_properties?: LinkProperty[];
  /** Hinge library definitions (file format 5). */
  hinge_properties?: HingeProperty[];
  /** Hinge library rules (file format 5). */
  hinge_rules?: HingeRule[];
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
  /** Ordered limit states for acceptance checks (changes no analysis or file format version). */
  limit_states?: LimitState[];
  /** Acceptance checks over record sets (changes no analysis or file format version). */
  acceptance?: Acceptance;
  gui?: GuiData;
}

/** A named limit state for acceptance checks. */
export interface LimitState {
  id: Id;
}

/** Whether `gamma` in a force acceptance check multiplies only the earthquake increment or the total force. */
export type FactorOn = "earthquake" | "total";

/** Nominal force capacity `F_n` (positive number, or a future code-formula reference `{ from }`). */
export type CapacitySpec = number | { from: string };

/** One pier section cut capacity in a force acceptance check. */
export interface PierCapacity {
  pier: Id;
  story: string;
  capacity: CapacitySpec;
}

/** One non-pier force target (link direction, frame station, or wall area) in a force acceptance check. */
export type ForceTarget =
  | { link: Id; direction: string; capacity: CapacitySpec }
  | { frame: Id; station: number; force: string; capacity: CapacitySpec }
  | { wall: Id; force: string; capacity: CapacitySpec };

/** One acceptance check over a record set's mean combination. */
export interface AcceptanceCheck {
  id: Id;
  quantity: "story_drift" | "components" | "force" | "capacity";
  at?: "end" | "top" | "bottom";
  limit?: number;
  limit_state?: Id;
  force?: string;
  gamma?: number;
  phi?: number;
  factor_on?: FactorOn;
  piers?: PierCapacity[];
  targets?: ForceTarget[];
  over: Id;
  statistic: "mean" | "max";
}

/** Acceptance checks evaluated on demand from results. */
export interface Acceptance {
  checks?: AcceptanceCheck[];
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
 * The kinds of a case's results the window loads one by one (results on request):
 * primary (displacements, reactions), frames (frame and link stations), shells (shell corners), stories (story
 * forces and drifts, joint drifts), piers (pier and spandrel forces).
 */
export type ResultKind = "primary" | "frames" | "shells" | "stories" | "piers";
/** In binary result blocks the kind byte is the one-based position in this list. */
export const RESULT_KINDS: readonly ResultKind[] = ["primary", "frames", "shells", "stories", "piers"];
