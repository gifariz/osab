import type { ComboType, Disp, ElementResult, Force, Id, JointMass, ResultKind, ShellResult, Units, Vec3 } from "./model";

/** An automatic stiff zone: the column or wall it sits on and its corners (from the mesh step). */
export interface StiffZone {
  of: Id;
  corners: Vec3[];
}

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
    /** `relative_error` and `residual` beyond each joint's and element's own round-off (the numbers judged);
     * missing in results written before that rule. */
    error_beyond_roundoff?: number | null;
    residual_beyond_roundoff?: number | null;
    /** Largest internal force at a joint over the case's load scale; missing in older results. */
    amplification?: number | null;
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
