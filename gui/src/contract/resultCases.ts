// Results on demand: a run hands the window a summary (every case's name and checks, the mesh, modal
// results, centres) and the values of a case are fetched when a view or table shows it. The desktop app
// keeps the results in its Rust process and sends a case's numbers as binary, read back here with the
// summary's geometry, and a mode's shape the same way when a view shows the mode; the browser keeps them
// in the solver worker. Only a few cases and shapes stay loaded.

import { message } from "../model/messages";
import { EditError } from "../model/ops/shared";
import { DOFS, FORCES, RESULT_KINDS, SHELL_COMPONENTS, type CaseResult, type CaseSteps, type ElementResult, type EnvelopeKind, type Histories, type Id, type ModeShape, type ResultKind, type Results, type ShellResult, type Station, type StepTable, type Vec3 } from "../model/types";

/** A case of the summary as it comes from the solver side: no values yet. */
export type CaseHead = Pick<CaseResult, "id" | "combination" | "step" | "spectrum" | "envelopes" | "equilibrium" | "base_reaction" | "lateral_loads" | "wind_response" | "has_shells" | "has_frames" | "has_links" | "level" | "from_parts" | "saved" | "stopped" | "steps">;

/**
 * The head of a case: everything but its values (story, pier and spandrel results are values of their kinds). The
 * automatic lateral loads are few (a row per pattern, story and diaphragm) and come with the head, as does the wind
 * response (a row per pattern and story).
 */
export function headOf(c: CaseResult): CaseHead {
  return {
    id: c.id,
    ...(c.combination ? { combination: c.combination } : {}),
    ...(c.step !== undefined ? { step: c.step } : {}),
    ...(c.spectrum ? { spectrum: c.spectrum } : {}),
    ...(c.envelopes !== undefined ? { envelopes: c.envelopes } : {}),
    ...(c.equilibrium ? { equilibrium: c.equilibrium } : {}),
    ...(c.base_reaction ? { base_reaction: c.base_reaction } : {}),
    ...(c.lateral_loads?.length ? { lateral_loads: c.lateral_loads } : {}),
    ...(c.wind_response?.length ? { wind_response: c.wind_response } : {}),
    ...(c.shells?.length || c.has_shells ? { has_shells: true } : {}),
    ...(c.frames.length || c.has_frames ? { has_frames: true } : {}),
    ...(c.links?.length || c.has_links ? { has_links: true } : {}),
    ...(c.level !== undefined ? { level: c.level } : {}),
    ...(c.from_parts ? { from_parts: true } : {}),
    ...(c.saved ? { saved: c.saved } : {}),
    ...(c.stopped !== undefined ? { stopped: c.stopped } : {}),
    ...(c.steps ? { steps: c.steps } : {}),
  };
}

/** The results without the cases' values (as the solver side sends them; the desktop app adds the geometry). */
export type ResultsSummary = Omit<Results, "cases"> & { cases: CaseHead[]; geometry?: Geometry };

/** The summary of full results (the browser worker sends this), with the run's flags of the tables. */
export function summarize(r: Results): ResultsSummary {
  // The steps' tables and histories stay with the full results (asked for by case: `stepTableOf`, `historiesOf`);
  // each result of a case with steps carries how many steps it has.
  const { case_steps, ...rest } = r;
  const heads = (case_steps ?? []).length ? r.cases.map((c) => withStepsHead(c, case_steps)) : r.cases;
  return {
    ...rest,
    ...(r.cases.some((c) => c.story_drifts?.length || c.story_forces?.length || c.diaphragm_cm?.length) ? { has_stories: true } : {}),
    ...(r.cases.some((c) => c.pier_forces?.length) ? { has_piers: true } : {}),
    ...(r.cases.some((c) => c.spandrel_forces?.length) ? { has_spandrels: true } : {}),
    ...(r.cases.some((c) => c.components?.some((x) => !x.direction.startsWith("fiber."))) ? { has_components: true } : {}),
    ...(r.cases.some((c) => c.fiber_walls?.length) ? { has_fiber_walls: true } : {}),
    cases: heads.map(headOf),
  };
}

/** A result with its case's `steps` (count and coordinate) when its case has steps. */
function withStepsHead(c: CaseResult, all: CaseSteps[] | undefined): CaseResult {
  const s = c.saved && all?.find((x) => x.case === c.id);
  return s ? { ...c, steps: { count: s.rows.length, coordinate: s.coordinate } } : c;
}

/** The step table of the result at `index` of full results (the browser's solver thread). */
export function stepTableOf(r: Results, index: number): StepTable | null {
  const c = r.cases[index];
  const s = c && r.case_steps?.find((x) => x.case === c.id);
  return s ? { coordinate: s.coordinate, rows: s.rows, ...(s.stages?.length ? { stages: s.stages } : {}) } : null;
}

/**
 * The histories of the result at `index` of full results: the columns named (all when `monitors` is absent), in
 * that order, and their values per saved step. Null when the case has no steps; an unknown monitor is an error.
 */
export function historiesOf(r: Results, index: number, monitors?: string[]): Histories | null {
  const c = r.cases[index];
  const s = c && r.case_steps?.find((x) => x.case === c.id);
  if (!s) return null;
  const at = (monitors ?? s.columns.map((x) => x.monitor)).map((m) => {
    const i = s.columns.findIndex((x) => x.monitor === m);
    if (i < 0) throw new Error(`case ${c.id} has no history of monitor ${m}`);
    return i;
  });
  return { columns: at.map((i) => s.columns[i]), rows: s.history.map((row) => at.map((i) => row[i])) };
}

/** A case whose values are not here yet: empty tables until it is loaded. */
export function pendingCase(h: CaseHead): CaseResult {
  return { ...headOf({ ...h, displacements: [], reactions: [], frames: [] }), displacements: [], reactions: [], frames: [], links: [], shells: [], pending: true, kinds: [] };
}

/** The fields of each kind. */
export const KIND_FIELDS: Record<ResultKind, readonly (keyof CaseResult)[]> = {
  primary: ["displacements", "reactions", "cracked", "cracked_beams", "link_deformations", "soil_pressures", "components", "fiber_walls"],
  frames: ["frames", "links"],
  shells: ["shells"],
  stories: ["story_forces", "story_drifts", "joint_drifts", "diaphragm_cm", "diaphragm_accelerations"],
  piers: ["pier_forces", "spandrel_forces"],
};

/** A kind of a whole case (the browser keeps whole cases). */
export function casePart(c: CaseResult, kind: ResultKind): Partial<CaseResult> {
  const out: Partial<CaseResult> = {};
  for (const f of KIND_FIELDS[kind]) if (c[f] !== undefined) (out as Record<string, unknown>)[f] = c[f];
  return out;
}

/** Whether a case's values of `kind` are here. */
export const hasKind = (c: CaseResult, kind: ResultKind) => !c.pending && (!c.kinds || c.kinds.includes(kind));

/** The case with a kind's values in place. */
export function withKind(c: CaseResult, kind: ResultKind, part: Partial<CaseResult>): CaseResult {
  const { pending: _, ...rest } = c;
  const kinds = [...new Set([...(c.kinds ?? []), kind])];
  return { ...rest, ...part, kinds };
}

/** The kinds a case of these results has anything of (a kind it has nothing of is not asked for). */
export function kindsOfCase(r: Results, c: CaseResult): ResultKind[] {
  const keeps = (name: EnvelopeKind) => c.envelopes === undefined || c.envelopes.includes(name);
  return RESULT_KINDS.filter((k) => {
    switch (k) {
      case "primary":
        return keeps("primary") || keeps("components");
      case "frames":
        return keeps("frames") && (c.has_frames !== false || c.has_links === true);
      case "shells":
        return keeps("shells") && !!c.has_shells;
      case "stories":
        return keeps("stories") && !!r.has_stories;
      case "piers":
        return keeps("piers") && !!(r.has_piers || r.has_spandrels);
    }
  });
}

/** Results from a summary: every case pending, and every mode shape the summary leaves out. */
export function fromSummary(s: ResultsSummary): Results {
  const { geometry: _, ...rest } = s;
  const shapes = (mr: NonNullable<ResultsSummary["modal"]>) => ({ ...mr, modes: mr.modes.map((m) => (m.shape ? m : { ...m, shape: [], pending: true })) });
  const modal = s.modal && shapes(s.modal);
  const other = s.other_modal?.map(shapes);
  const buckling = s.buckling?.map((b) => ({ ...b, modes: b.modes.map((m) => (m.shape?.length ? m : { ...m, shape: [], pending: true })) }));
  return { ...rest, ...(modal ? { modal } : {}), ...(other ? { other_modal: other } : {}), ...(buckling ? { buckling } : {}), cases: s.cases.map(pendingCase) };
}

/** How many cases keep their values in the window at once (the rest are fetched again when shown). */
export const LOADED_CASES = 4;
/** How many mode shapes stay loaded at once. */
export const LOADED_MODES = 2;

// ---- Values read where they arrived ----

/**
 * A row of numbers read in place: `keys[i]` is `v[o + i]`, through a getter on the prototype. A large case
 * has millions of rows (joints, stations, shell corners); as plain objects every number would be an object of
 * its own, here a row is one small object over the bytes that came. The values are the same numbers.
 * `toJSON` gives the plain object (`plain`).
 */
interface Row {
  readonly v: Float64Array;
  readonly o: number;
}

function defineValues<K extends string>(proto: object, keys: readonly K[]) {
  keys.forEach((k, i) =>
    Object.defineProperty(proto, k, {
      get(this: Row) {
        return this.v[this.o + i];
      },
      enumerable: true,
    }),
  );
}

/** Rows of `keys` (frame and link stations). */
function rowsOf<K extends string>(keys: readonly K[]): new (v: Float64Array, o: number) => Record<K, number> {
  class Values implements Row {
    constructor(
      readonly v: Float64Array,
      readonly o: number,
    ) {}
    toJSON() {
      const out = {} as Record<K, number>;
      keys.forEach((k, i) => (out[k] = this.v[this.o + i]));
      return out;
    }
  }
  defineValues(Values.prototype, keys);
  return Values as unknown as new (v: Float64Array, o: number) => Record<K, number>;
}

/** Rows of a joint's `keys` (displacements, reactions, shell corners, mode shapes). */
function jointRowsOf<K extends string>(keys: readonly K[]): new (node: Id, v: Float64Array, o: number) => { node: Id } & Record<K, number> {
  class JointValues implements Row {
    constructor(
      readonly node: Id,
      readonly v: Float64Array,
      readonly o: number,
    ) {}
    toJSON() {
      const out = { node: this.node } as { node: Id } & Record<K, number>;
      keys.forEach((k, i) => ((out as Record<K, number>)[k] = this.v[this.o + i]));
      return out;
    }
  }
  defineValues(JointValues.prototype, keys);
  return JointValues as unknown as new (node: Id, v: Float64Array, o: number) => { node: Id } & Record<K, number>;
}

const DispValues = jointRowsOf(DOFS);
const ForceValues = jointRowsOf(FORCES);
const CornerValues = jointRowsOf(SHELL_COMPONENTS);

/** Plain objects and arrays of a value whose rows are read in place (for tests and exports, which look at own fields). */
export function plain<T>(x: T): T {
  if (Array.isArray(x)) return x.map(plain) as T;
  if (x === null || typeof x !== "object") return x;
  if (typeof (x as { toJSON?: unknown }).toJSON === "function") return (x as unknown as { toJSON(): T }).toJSON();
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(x)) out[k] = plain(v);
  return out as T;
}

/** A mode's shape from the bytes the desktop app sends: `OWB1` and UX..RZ of each of `joints`, or `OWJ1` and JSON. */
export function decodeShape(buf: ArrayBuffer, joints: Id[] | undefined): ModeShape {
  const magic = new TextDecoder().decode(new Uint8Array(buf, 0, 4));
  if (magic === "OWJ1") return JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 8))) as ModeShape;
  if (magic !== "OWB1" || !joints) throw new Error(`unknown mode data (${magic})`);
  const v = new Float64Array(buf, 8);
  // Six values per joint of the list: another count is another list (never a shape with joints left out).
  if (v.length !== 6 * joints.length) throw new Error(`the shape has ${v.length / 6} joints, the results ${joints.length}`);
  return joints.map((node, i) => new DispValues(node, v, 6 * i));
}

// ---- Binary case values (desktop app) ----

/** A frame or link as every case of a run has it (sent once, in the summary). */
export interface ElementGeometry {
  element: Id;
  nodes: [Id, Id];
  length: number;
  offsets?: [number, number];
  axes: [Vec3, Vec3, Vec3];
}

/** A shell element as every case has it, with the joint of each corner. */
export interface ShellGeometry {
  element: Id;
  area: Id;
  nodes: Id[];
  axes: [Vec3, Vec3, Vec3];
  corners: Id[];
}

/** The objects of a run's cases, in their order (gui/src-tauri/src/case_codec.rs). */
export interface Geometry {
  displacements: Id[];
  reactions: Id[];
  frames: ElementGeometry[];
  links: ElementGeometry[];
  shells: ShellGeometry[];
  joint_drifts?: { story: string; node: Id; below: Id }[];
}

const STATION_KEYS = ["x", "P", "V2", "V3", "T", "M2", "M3", "ux", "uy", "uz"] as const;
const StationValues = rowsOf(STATION_KEYS);

/**
 * A kind of a case from the bytes the desktop app sends (`result_kind`): `OWK1`, the kind's number, a JSON part
 * (padded to 8 bytes) and the floats in the geometry's order, read in place; or `OWJ1` and the kind's fields as JSON.
 */
export function decodeKind(buf: ArrayBuffer, kind: ResultKind, g: Geometry | undefined): Partial<CaseResult> {
  const bytes = new Uint8Array(buf);
  const decoder = new TextDecoder();
  const magic = decoder.decode(bytes.subarray(0, 4));
  if (magic === "OWJ1") return JSON.parse(decoder.decode(bytes.subarray(8))) as Partial<CaseResult>;
  if (magic !== "OWK1") throw new EditError("err.resultBlockHeader", { header: magic });
  if (bytes.length < 5) throw new EditError("err.resultBlockMissingKind");
  const code = bytes[4];
  const blockKind = RESULT_KINDS[code - 1];
  if (blockKind !== kind) {
    throw new EditError("err.resultBlockKind", {
      expected: message(`status.kind.${kind}`),
      actual: blockKind ? message(`status.kind.${blockKind}`) : code,
    });
  }
  if (!g) throw new EditError("err.resultBlockGeometry");
  const n = Number(new DataView(buf).getBigUint64(8, true));
  const text = decoder.decode(new Uint8Array(buf, 16, n)).trim();
  const table = (text ? JSON.parse(text) : {}) as Partial<CaseResult>;
  const v = new Float64Array(buf, 16 + n);
  let k = 0;
  const take = (count: number) => {
    const o = k;
    k += count;
    return o;
  };
  switch (kind) {
    case "primary":
      return {
        // A cracked case's factors come in the table.
        ...table,
        displacements: g.displacements.map((node) => new DispValues(node, v, take(DOFS.length))),
        reactions: g.reactions.map((node) => new ForceValues(node, v, take(FORCES.length))),
      };
    case "frames": {
      const all = [...g.frames, ...g.links];
      const counts = all.map(() => v[k++]);
      const elements: ElementResult[] = all.map((e, i) => {
        const stations: Station[] = [];
        for (let s = 0; s < counts[i]; s++) stations.push(new StationValues(v, take(STATION_KEYS.length)) as unknown as Station);
        return { ...e, stations };
      });
      return { frames: elements.slice(0, g.frames.length), links: elements.slice(g.frames.length) };
    }
    case "shells":
      return {
        shells: g.shells.map((s): ShellResult => {
          const { corners, ...rest } = s;
          return { ...rest, corners: corners.map((node) => new CornerValues(node, v, take(SHELL_COMPONENTS.length))) };
        }),
      };
    case "stories": {
      const joint_drifts = (g.joint_drifts ?? []).map((d) => ({ ...d, drift: [v[k++], v[k++]] as [number, number] }));
      return { ...table, ...(joint_drifts.length ? { joint_drifts } : {}) };
    }
    case "piers":
      return table;
  }
}
