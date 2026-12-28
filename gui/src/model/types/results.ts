import type { ComboType, Disp, ElementResult, EnvelopeKind, Force, Id, JointMass, ResultKind, ShellResult, Units, Vec3 } from "./model";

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
  /** Direct-history Max/Min envelope: result kinds kept (`output.envelopes`); absent means all kinds were kept. */
  envelopes?: EnvelopeKind[];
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
  /** Links with a law: six deformations in local axes, end j against end i (U1 U2 U3 R1 R2 R3; U1 positive in tension). */
  link_deformations?: { element: Id; u: number[] }[];
  /** Soil pressure at each corner of a shell element on a one-sided area spring (0 where it lifts off). */
  soil_pressures?: { element: Id; node: Id; pressure: number }[];
  /** Laws with memory (format 12): per component and direction state (plastic links, hinges, fibers). */
  components?: ComponentValues[];
  /** Fiber walls in the primary kind (format 12): axial, moment, and four extreme strains per wall. */
  fiber_walls?: FiberWallValues[];
  /** Shell forces per element corner (one element per area in Phase 3a). */
  shells?: ShellResult[];
  /** A cracked case: the bending factors of its last analysis, per floor shell element (local 1 and 2). */
  cracked?: { element: Id; m11: number; m22: number }[];
  /** A cracked case with cracking beams: the factor on I33 of its last analysis, per beam frame element. */
  cracked_beams?: { element: Id; i33: number }[];
  /**
   * A result of a case with steps: one of its saved steps (`step` its number, 0
   * the start) or its maximum or minimum over them.
   */
  saved?: { step: { snapshot: boolean } } | { bounds: { count: number } };
  /** A case with steps that stopped before its end (its target or its whole load): why. */
  stopped?: string;
  /** A case with steps (on each of its results, set by the window's summary): how many saved steps, what their numbers stand for. */
  steps?: StepsHead;
  /** None of its values is loaded yet (results on request, `ipc/resultCases.ts`): the tables are empty. */
  pending?: true;
  /** A saved step without kept values shown by the time slider: its displacements only, made from the modes; not a result of the run (never asked for again by its index). */
  transient?: true;
  /** The kinds of its values loaded so far (missing: all, as a case read from a results file). */
  kinds?: ResultKind[];
  /** The case has shell forces, frame and link results (set in a summary, where the lists are empty). */
  has_shells?: boolean;
  has_frames?: boolean;
  has_links?: boolean;
  /** A nonlinear static case: the level of its load its results are at (1: the whole load; less: it stopped). */
  level?: number;
  /** A one-valued combination added from its parts' results (it names a nonlinear static case). */
  from_parts?: boolean;
  /** Global checks; none for an envelope (max/min). */
  equilibrium?: {
    applied: number[];
    reactions: number[];
    relative_error: number;
    residual: number;
    /** Optional pass/fail limit written by the solver (e.g. a history case's tolerance); defaults to 1e-6 when omitted. */
    limit?: number | null;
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
  /** Mesh-made hinge links (`~hingeN`) mapped back to `[frameId, hingeIndex]` in the drawn model. */
  hinge_links?: Record<Id, [Id, number]>;
}

/** A buckling case's factors (the loads times one buckle the structure; negative: the loads reversed) and shapes. */
export interface BucklingResults {
  id: Id;
  /** A shape the desktop app has not sent yet is empty and `pending` (it comes when a view shows it). */
  modes: { mode: number; factor: number; shape: ModeShape; pending?: boolean }[];
  /** The desktop app's summary: the joints of every shape, in the order its numbers come. */
  joints?: Id[];
}

/** What a case's step numbers stand for, and how many it saved. */
export interface StepsHead {
  count: number;
  coordinate: "level" | "time" | "stage";
}

/** A row of a case's step table: its number, flags (bit 0: a snapshot), load level, time, stage (0: none, else
 * 1-based in the case's stage names) and substep. */
export interface StepRow {
  number: number;
  flags: number;
  level: number;
  time: number;
  stage: number;
  substep: number;
}

/** A column of a case's histories: the monitor it follows and its definition as the model gave it. */
export interface HistoryColumn {
  monitor: string;
  definition?: unknown;
}

/** A case's steps as the solver gives them with the results (the browser keeps them in its solver thread). */
export interface CaseSteps {
  case: Id;
  coordinate: StepsHead["coordinate"];
  stages?: string[];
  rows: StepRow[];
  columns: HistoryColumn[];
  history: number[][];
}

/** The step table of a case, as the window asks for it. */
export interface StepTable {
  coordinate: StepsHead["coordinate"];
  rows: StepRow[];
  /** A staged case's stage names (a row's `stage` counts from 1 in them). */
  stages?: string[];
}

/** Histories of a case: the columns asked for and, per saved step, their values in that order. */
export interface Histories {
  columns: HistoryColumn[];
  rows: number[][];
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
  /** The modal cases after the first, in the model's order (`modal` is the first one's). */
  other_modal?: ModalResults[];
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
  has_components?: boolean;
  has_fiber_walls?: boolean;
  /** Joint directions with (almost) no stiffness: the results of the whole structure can be wrong. */
  instabilities?: { node: Id; dof: string; digits_lost: number }[];
  /** The buckling cases' factors and shapes, nearest zero first by size (shapes scaled to a largest translation of 1). */
  buckling?: BucklingResults[];
  /** The cases with steps: their step tables and histories (the solver's full results; a summary leaves them out). */
  case_steps?: CaseSteps[];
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

/** One row of `CaseResult.components` (laws with memory, format 12). */
export interface ComponentValues {
  element: Id;
  direction: string;
  deformation: number;
  force: number;
  plastic: number;
  tangent: number;
  branch: number;
  /** On Max/Min envelopes: saved step for `[deformation, force, plastic, tangent]`. */
  steps?: [number, number, number, number];
}

/** Governing fiber index (1-based) and horizontal position along the wall axis about wall centre. */
export interface FiberExtreme {
  fiber: number;
  position: number;
}

/** One row of `CaseResult.fiber_walls` (format 12). */
export interface FiberWallValues {
  element: Id;
  axial: number;
  moment: number;
  concrete_compression: number;
  concrete_tension: number;
  steel_compression: number;
  steel_tension: number;
  /** On Max/Min envelopes: saved step for `[axial, moment, concrete_compression, concrete_tension, steel_compression, steel_tension]`. */
  steps?: [number, number, number, number, number, number];
  governing?: (FiberExtreme | null)[];
  between_steps?: [boolean, boolean, boolean, boolean];
}

/** A record case that did not finish its full run, listed in an acceptance check. */
export interface UnfinishedRecord {
  case: Id;
  step_reached?: number;
  time_reached?: number;
  message: string;
}

/** Summary of substeps carried without balance (`on_no_balance: "carry"`, C7). */
export interface CarriedSubsteps {
  carried_substeps?: number;
  largest_unbalance?: number;
  energy_error?: number;
}

/** One story-drift ratio row in an acceptance check. */
export interface DriftRatio extends CarriedSubsteps {
  story: Id;
  dir: string;
  node: Id;
  demand: number;
  limit: number;
  usage_ratio: number;
  exceeds: boolean;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
}

/** One component acceptance ratio row (link, hinge, or wall fiber). */
export interface ComponentRatio extends CarriedSubsteps {
  kind: "link" | "hinge" | "wall_fiber";
  element: Id;
  hinge?: number;
  at?: number;
  fiber?: number;
  position?: number;
  material?: Id;
  direction: string;
  sign: "+" | "-";
  limit_state: Id;
  demand: number;
  limit: number;
  usage_ratio: number;
  exceeds: boolean;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
}

/** Per-record force demand in one row of a force-controlled acceptance check. */
export interface ForceRecordDemand {
  case: Id;
  max: number;
  min: number;
  demand: number;
  usage_ratio: number;
  governing_step?: number;
  governing_time?: number;
}

/** One force-controlled acceptance row (pier at story, link direction, or frame station). */
export interface ForceRatio extends CarriedSubsteps {
  kind: "pier" | "link" | "frame";
  element: Id;
  story?: string;
  at?: "end" | "top" | "bottom";
  station?: number;
  /** Distance from frame end i in model length units (missing when unknown). */
  x?: number;
  /** Hinge property id on capacity-check rows (missing on force-check rows). */
  property?: Id;
  force: string;
  gravity: number;
  demand: number;
  capacity: number;
  usage_ratio: number;
  exceeds: boolean;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
  records?: ForceRecordDemand[];
}

/** How a check ended. `nothing_to_check`: the records finished, but nothing in the model has a limit it could compare. */
export type CheckStatus = "ok" | "nothing_to_check" | "stopped" | "did_not_finish";

/** Why a check found nothing to check: a `code` for the app's own words, and the engine's. */
export interface NothingToCheck {
  code: string;
  text: string;
}

/** Result of one named acceptance check from `model.acceptance.checks`. */
export interface CheckResult {
  id: Id;
  quantity: string;
  at?: string;
  limit_state?: Id;
  limit?: number;
  force?: string;
  gamma?: number;
  phi?: number;
  factor_on?: "earthquake" | "total";
  over: Id;
  statistic: string;
  status: CheckStatus;
  /** Only with `nothing_to_check`. */
  why?: NothingToCheck;
  largest_ratio?: number;
  above_one: number;
  unfinished?: UnfinishedRecord[];
  drifts?: DriftRatio[];
  components?: ComponentRatio[];
  forces?: ForceRatio[];
}

/** Governing component or target of an acceptance check (A4 summary). */
export interface GoverningItem extends CarriedSubsteps {
  target: string;
  element?: Id;
  story?: string;
  direction?: string;
  sign?: string;
  hinge?: number;
  material?: Id;
  demand: number;
  usage_ratio: number;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
}

/** Summary of one named acceptance check (A4). */
export interface CheckSummary {
  id: Id;
  quantity: "story_drift" | "components" | "force";
  over: Id;
  statistic: "mean" | "max";
  at?: "end" | "top" | "bottom";
  limit_state?: Id;
  force?: string;
  status: CheckStatus;
  why?: NothingToCheck;
  total: number;
  above_one: number;
  largest_ratio?: number;
  governing?: GoverningItem;
}

/** One record's scaled drift at a `(story, dir)` level (A4). */
export interface RecordDriftValue {
  case: Id;
  demand: number;
  step?: number;
  time?: number;
}

/** Set statistic and per-record drifts at one `(story, dir)` level (A4). */
export interface StoryDriftProfile {
  story: string;
  dir: string;
  demand: number;
  usage_ratio: number;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
  records: RecordDriftValue[];
}

/** Story drift profile for one `story_drift` acceptance check (A4). */
export interface DriftProfile {
  check: Id;
  over: Id;
  statistic: "mean" | "max";
  at?: "end" | "top" | "bottom";
  limit: number;
  status: CheckStatus;
  stories: StoryDriftProfile[];
}

/** Completion summary for one record referenced by `acceptance.checks` (A4). */
export interface RecordSummary extends CarriedSubsteps {
  case: Id;
  finished: boolean;
  status: "ok" | "stopped" | "did_not_finish";
  step_reached?: number;
  time_reached?: number;
  message?: string;
}

/** Top-level acceptance summary across checks, story drift profiles, and referenced records (A4). */
export interface AcceptanceSummary {
  checks: CheckSummary[];
  drift_profiles: DriftProfile[];
  records: RecordSummary[];
}

/** Unnamed per-case component acceptance summary. */
export interface CaseAcceptance extends CarriedSubsteps {
  case: Id;
  status: CheckStatus;
  step_reached?: number;
  time_reached?: number;
  message?: string;
  largest_ratio?: number;
  above_one: number;
  components?: ComponentRatio[];
}

/** One aggregate status band over a record set ("mean" or "max"). */
export interface SetBand {
  statistic: "mean" | "max";
  band: Id | null;
  demand: number;
  governing_case: Id;
  governing_step?: number;
  governing_time?: number;
  fiber?: number;
  position?: number;
}

/** One record's status band for a component. */
export interface RecordBand {
  case: Id;
  band: Id | null;
  demand: number;
  governing_step?: number;
  governing_time?: number;
  fiber?: number;
  position?: number;
}

/** Status bands for one component (link direction, frame hinge, or fiber-wall material & sign). */
export interface ComponentBand {
  kind: "link" | "hinge" | "wall_fiber";
  element: Id;
  hinge?: number;
  at?: number;
  material?: Id;
  direction: string;
  sign?: "+" | "-";
  set: SetBand[];
  records: RecordBand[];
}

/** Status bands over one record set's mean combination. */
export interface RecordSetBands {
  over: Id;
  status: CheckStatus;
  why?: NothingToCheck;
  unfinished?: UnfinishedRecord[];
  components?: ComponentBand[];
}

/** Complete acceptance results (`acceptance.json`), computed by the engine. */
export interface AcceptanceResults {
  checks: CheckResult[];
  cases: CaseAcceptance[];
  bands?: RecordSetBands[];
  summary?: AcceptanceSummary;
}
