// A model file in other units (lb and in, kip and ft, N and mm …) read into the app's units, kN and m. The app
// keeps every model in kN and m (the display units only change what is shown); a file written elsewhere in other
// units is converted when it is read. Every number in the file is accounted for: each field has its dimension
// (force^a length^b) or has none (counts, ratios, angles, periods); a number in a field this table does not know
// stops the conversion, naming the field, rather than being read in the wrong units.

/** kN per unit of force; m per unit of length (the solver's names: model.rs `Units`). */
const FORCE: Record<string, number> = {
  kN: 1,
  N: 1e-3,
  MN: 1e3,
  kgf: 9.80665e-3,
  tonf: 9.80665,
  tf: 9.80665,
  lb: 4.4482216152605e-3,
  lbf: 4.4482216152605e-3,
  kip: 4.4482216152605,
};
const LENGTH: Record<string, number> = { m: 1, cm: 0.01, mm: 0.001, in: 0.0254, ft: 0.3048 };

/** A field's dimension, force^a length^b. */
type Dim = readonly [number, number];
/** How a value is read: a number's dimension, no units (`U`), a list of one kind, an object's fields, or
 * `"lengths"` (every number inside is a length: section shapes), or `pairs` (a list of two numbers each, of two dimensions). */
type Schema = Dim | "U" | "lengths" | { list: Schema } | { pairs: [Dim | "U", Dim | "U"] } | { [key: string]: Schema };

const U = "U" as const;
const L: Dim = [0, 1];
const L2: Dim = [0, 2];
const L4: Dim = [0, 4];
const F: Dim = [1, 0];
const FL: Dim = [1, 1];
const F_L: Dim = [1, -1];
const F_L2: Dim = [1, -2];
const F_L3: Dim = [1, -3];
/** Mass (force s² / length) and a mass moment of inertia (mass length²). */
const MASS: Dim = [1, -1];
const MASS_L2: Dim = [1, 1];
/** An acceleration (length / s²). */
const ACC: Dim = [0, 1];
const list = (s: Schema): Schema => ({ list: s });

const nodeLoad: Schema = { fx: F, fy: F, fz: F, mx: FL, my: FL, mz: FL, step: U };
const frameLoad: Schema = { w: F_L, w1: F_L, w2: F_L, from: L, to: L, p: F, at: L };
const areaLoad: Schema = { q: F_L2 };
const scaled: Schema = list({ scale: U });
const bars: Schema = { bar_area: L2, spacing: L };

/** The numbers every code seismic setting has (`seismic`, `seismic_spectrum`). */
const SEISMIC_COMMON = {
  eccentricity: U, directions: list({ eccentricity: U }), ecc_ratio: U, ecc_overrides: list({ distance: L }),
  t: U, ct: U, x: U, r: U, omega: U, cd: U, ie: U,
} as const;

const pivotSchema: Schema = { alpha1: U, alpha2: U, beta1: U, beta2: U, eta: U };
const hingeYieldSchema: Schema = { moment: U, force: U, rotation: U, deformation: U };
const wallReinfSchema: Schema = { vertical: U, concrete: U, steel: U, fibers: { concrete: U, steel: U }, bars_out_of_concrete: U };
/** A wall's bars for creep and shrinkage: ratios each way and their modulus. */
const creepBars: Schema = { vertical: U, horizontal: U, E: F_L2 };
const materialNonlinearSchema: Schema = {
  points: { pairs: [U, F_L2] },
  from: {
    curve: U,
    fc: F_L2,
    fy: F_L2,
    fu: F_L2,
    ft: F_L2,
    fcu: F_L2,
    E: F_L2,
    "*": U,
  },
  hysteresis: U,
  energy_factor: U,
  pivot: pivotSchema,
  limits: { "*": { compression: U, tension: U } },
};
const frameSchema: Schema = list({ angle: U, rigid_zone: U, end_offsets: { i: L, j: L }, insertion: { point: U, offset_i: list(L), offset_j: list(L) }, modifiers: U, nonprismatic_part: { from: U, to: U, length: L }, output_stations: { max_spacing: L, min_number: U }, hinges: list({ property: U, at: U, yield: hingeYieldSchema }) });

const MODEL: Schema = {
  version: U,
  materials: list({ E: F_L2, G: F_L2, nu: U, weight: F_L3, fy: F_L2, fu: F_L2, fc: F_L2, fr: F_L2, orthotropic: { E: list(F_L2), nu: U, G: list(F_L2) }, nonlinear: materialNonlinearSchema, time: U }),
  sections: list({
    A: L2, As2: L2, As3: L2, I22: L4, I33: L4, I23: L4, J: L4, depth: L, width: L,
    centroid_offset: list(L), shear_centre_offset: list(L), self_weight: F_L, modifiers: U, shape: "lengths",
    notional_size: L, reinforcement: { area: L2, E: F_L2 },
    beam_bars: { cover_top: L, cover_bottom: L, top: L2, bottom: L2 },
    nonprismatic: { segments: list({ length: L, var_length: U }) },
  }),
  nodes: list({ x: L, y: L, z: L }),
  frames: frameSchema,
  // Older files.
  elements: frameSchema,
  springs: list({ ux: F_L, uy: F_L, uz: F_L, rx: FL, ry: FL, rz: FL }),
  line_spring_props: list({ u1: F_L2, u2: F_L2, u3: F_L2, r1: F }),
  area_spring_props: list({ u1: F_L3, u2: F_L3, u3: F_L3 }),
  links: list({ angle: U, direction: list(U) }),
  link_properties: list({
    stiffness: { U1: F_L, U2: F_L, U3: F_L, R1: FL, R2: FL, R3: FL }, dj2: L, dj3: L,
    // Gap, hook, multilinear and plastic laws; points are (deformation, force) pairs, pivot factors have no unit.
    nonlinear: {
      U1: { stiffness: F_L, opening: L, points: { pairs: [L, F] }, pivot: pivotSchema, limits: { "*": L }, static_stops: list({ at: L }) },
      U2: { stiffness: F_L, opening: L, points: { pairs: [L, F] }, pivot: pivotSchema, limits: { "*": L }, static_stops: list({ at: L }) },
      U3: { stiffness: F_L, opening: L, points: { pairs: [L, F] }, pivot: pivotSchema, limits: { "*": L }, static_stops: list({ at: L }) },
      R1: { stiffness: FL, opening: U, points: { pairs: [U, FL] }, pivot: pivotSchema, limits: { "*": U }, static_stops: list({ at: U }) },
      R2: { stiffness: FL, opening: U, points: { pairs: [U, FL] }, pivot: pivotSchema, limits: { "*": U }, static_stops: list({ at: U }) },
      R3: { stiffness: FL, opening: U, points: { pairs: [U, FL] }, pivot: pivotSchema, limits: { "*": U }, static_stops: list({ at: U }) },
    },
  }),
  // Hinge library definitions: single-DOF units depend on `direction` and `relative`, applied after the walk (`hingeUnits`).
  hinge_properties: list({
    id: U,
    yield: hingeYieldSchema,
    points: { pairs: [U, U] },
    negative: { pairs: [U, U] },
    pivot: pivotSchema,
    negative_limit: { ratio: U, relative_length: U },
    limits: { "*": U },
    capacity: U,
    horizontal: U,
    thickness: L,
    vertical: U,
    strips: U,
    bars_out_of_concrete: U,
    width: L,
    fibers: list({ x: L, area: L2 }),
    actions: U,
    length: L,
    section: {
      rectangle: {
        b: L,
        h: L,
        cover: L,
        bars: { area: L2, count: U },
        fibers: U,
        bars_out_of_concrete: U,
      },
      fibers: list({ y: L, z: L, area: L2 }),
    },
  }),
  // Hinge library rules: numeric `thickness`, `capacity`, and `section.rectangle.{b,h}` are converted in `hingeUnits`.
  hinge_rules: list({
    id: U,
    capacity: U,
    horizontal: U,
    thickness: U,
    vertical: U,
    strips: U,
    bars_out_of_concrete: U,
    actions: U,
    length: L,
    section: {
      rectangle: {
        b: U,
        h: U,
        cover: L,
        bars: { area: L2, count: U },
        fibers: U,
        bars_out_of_concrete: U,
      },
      fibers: list({ y: L, z: L, area: L2 }),
    },
  }),
  limit_states: list({ id: U }),
  area_sections: list({
    thickness: L, modifiers: U,
    deck: { slab_depth: L, rib_depth: L, rib_width_top: L, rib_width_bottom: L, rib_spacing: L, shear_thickness: L, unit_weight: F_L2 },
    wall_reinforcement: wallReinfSchema, creep_reinforcement: creepBars,
    hinges: U,
  }),
  areas: list({ angle: U, modifiers: U, mesh: { size: L }, user_mesh: { joints: list(list(L)), elements: U }, wall_reinforcement: wallReinfSchema, creep_reinforcement: creepBars, hinges: U }),
  masses: list({ ux: MASS, uy: MASS, uz: MASS, rx: MASS_L2, ry: MASS_L2, rz: MASS_L2 }),
  mass_source: { loads: scaled },
  mass_sources: list({ loads: scaled }),
  modal: U,
  modal_cases: U,
  p_delta: { loads: scaled, tolerance: U },
  spectrum_functions: list({ damping: U, points: U, asce7_16: U, asce7_22: U, kds41_17_00: U }),
  spectrum_cases: list({ loads: list({ scale: ACC, angle: U }), damping: U, abs_factor: U, eccentricity: U }),
  stories: list({ z: L }),
  monitors: U,
  // Time: functions have no unit; a motion's `unit` and a target's `scale` are accelerations; a
  // history load's `scale` is one for a ground acceleration (`dir`, put right after the walk:
  // `accelerationScales`) and a plain factor for a motion or a pattern. A direct history's `substeps` (times),
  // `tolerance` (a ratio) and `integration` (a method and its alpha) have no unit either.
  time_functions: U,
  ground_motions: list({ unit: ACC, scale: U }),
  record_sets: list({ target: { scale: ACC }, damping: U, periods: U, ratio: U }),
  history_cases: list({ id: U, modal: U, continue_from: U, first_value: U, mass_source: U, loads: list({ scale: U, angle: U, arrival: U, time_factor: U }), steps: U, substeps: U, tolerance: U, factor: U, iterations: U, line_search: U, on_no_balance: U, integration: U, damping: U, output: U }),
  buckling_cases: list({ loads: scaled, modes: U }),
  angle_limits: U,
  beam_torsion_factor: U,
  merge_tolerance: L,
  load_patterns: list({
    self_weight: U,
    node_loads: list(nodeLoad),
    frame_loads: list(frameLoad),
    member_loads: list(frameLoad),
    area_loads: list(areaLoad),
    wind_loads: list({ fx: F, fy: F, mz: FL, x: L, y: L, set: U, ecc_ratio: U }),
    // ASCE 7-16: periods in s, coefficients, accelerations in g (always, by the code); the eccentricity
    // overwrites are lengths.
    seismic: { ...SEISMIC_COMMON, ss: U, s1: U, tl: U, fa: U, fv: U },
    // ASCE 7-22 and KDS 41 17 00: the same kinds of value (periods in s, coefficients, accelerations in g).
    seismic_spectrum: { ...SEISMIC_COMMON, method: U, sds: U, sd1: U, s1: U, tl: U, spectrum: U, s: U },
    wind: { angle: U, case: U, e1: U, e2: U, speed: U, kzt: U, ke: U, gust: U, kd: U, importance: U, damping: U, damping_across: U, damping_torsion: U, damping_accel: U, damping_accel_across: U, damping_accel_torsion: U, solidity: U, scale_along: U, scale_across: U, scale_torsion: U, ce: U, gd: U, beta: U, height: L, width: L, depth: L, frequency_x: U, frequency_y: U, parapet: L, cp_windward: U, cp_leeward: U, cp_windward_second: U, cp_leeward_second: U, area_cp: list({ cp: U }), widths: list({ width: L, depth: L, x: L, y: L }) },
  }),
  load_cases: list({
    loads: scaled, cracked: U, self_weight: U,
    // Displacement control's target is a length (a rotation's is put back after the walk: `rotationTargets`).
    // Nothing in a construction stage has a unit.
    nonlinear: {
      control: { target: L },
      save: U,
      max_steps: U,
      tolerance: U,
      iterations: U,
      stages: U,
      save_stages: U,
      stage_steps: U,
      time_effects: U,
      time_steps: U,
      time_grid: U,
      frame_creep: U,
    },
    // Files written before load patterns: loads on the case itself.
    node_loads: list(nodeLoad), frame_loads: list(frameLoad), member_loads: list(frameLoad), area_loads: list(areaLoad),
  }),
  load_combinations: list({ items: scaled }),
  shell_load_sets: list({ loads: list({ q: F_L2 }) }),
  cracking: { min_tension_ratio: U, cover_top: L, cover_bottom: L, bar_diameter: L, rebar_E: F_L2, top: bars, bottom: bars, beam_cover_top: L, beam_cover_bottom: L, rigid_vertical: U, designed: { combos: U, fy: F_L2, phi: U, ignore_beneficial_axial: U, pattern_live_factor: U } },
  mesh: { floor_size: L, wall_size: L },
  diaphragms: U,
  groups: U,
  pier_labels: U,
  spandrel_labels: U,
  acceptance: { checks: list({ limit: U }) },
  gui: {
    grid: {
      x: list({ coord: L }),
      y: list({ coord: L }),
      stories: list({ z: L }),
      planes: list({ z: L }),
      general: list({ x1: L, y1: L, x2: L, y2: L }),
      systems: list({ x0: L, y0: L, rotation: U, x: list({ coord: L }), y: list({ coord: L }), general: list({ x1: L, y1: L, x2: L, y2: L }) }),
      bubble: L,
    },
    sectionShapes: { "*": "lengths" },
    viewOptions: U,
    // The app's view state (state/viewState.ts): where views are and look from; the display's settings have no units
    // the file's units change (results saved in other units are not shown).
    views: list({ at: L, camera: { target: L, half: L, forward: U, up: U } }),
    activeView: U,
    hidden: U,
    selection: U,
    display: U,
  },
};

/**
 * A displacement-controlled case whose monitored displacement is a rotation (a joint's RX, RY or RZ, or a monitor
 * of one) keeps its target as given: radians have no units. The walk read every target as a length.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function rotationTargets(raw: any, model: any) {
  const rotation = (d: unknown) => typeof d === "string" && d.startsWith("R");
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const monitors: any[] = Array.isArray(raw?.monitors) ? raw.monitors : [];
  (Array.isArray(raw?.load_cases) ? raw.load_cases : []).forEach((c: { nonlinear?: { control?: { dof?: unknown; monitor?: unknown; target?: unknown } } }, i: number) => {
    const control = c?.nonlinear?.control;
    if (!control || typeof control.target !== "number") return;
    const mon = control.monitor !== undefined ? monitors.find((x) => x?.id === control.monitor) : undefined;
    const rotational =
      rotation(control.dof) ||
      (mon &&
        (rotation(mon.dof) ||
          mon.wall !== undefined ||
          mon.strain !== undefined ||
          (Array.isArray(mon.terms) && mon.terms.length > 0 && mon.terms.every((t: { dof?: unknown }) => rotation(t?.dof)))));
    if (rotational) model.load_cases[i].nonlinear.control.target = control.target;
  });
}

/**
 * The acceleration factors of the time lists take the length factor, also where the file leaves them out (1 then
 * means 1 in the file's acceleration unit): a history case's ground acceleration load (`dir`) scale, a motion's
 * `unit`, a record set's target `scale`.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function accelerationScales(raw: any, model: any, kl: number) {
  const each = (v: unknown, f: (x: Record<string, unknown>, i: number) => void) => (Array.isArray(v) ? v : []).forEach((x, i) => x && typeof x === "object" && f(x, i));
  each(raw?.history_cases, (c, i) =>
    each(c.loads, (l, j) => {
      if (l.dir !== undefined) model.history_cases[i].loads[j].scale = (typeof l.scale === "number" ? l.scale : 1) * kl;
    }),
  );
  each(raw?.ground_motions, (m, i) => {
    if (typeof m.unit !== "number") model.ground_motions[i].unit = kl;
  });
  each(raw?.record_sets, (r, i) => {
    const t = r.target as { scale?: unknown } | undefined;
    if (t && typeof t === "object" && typeof t.scale !== "number") model.record_sets[i].target.scale = kl;
  });
}

/**
 * Frame hinge properties and frame hinge yield overrides take their units from the property's `direction`
 * (M2, M3, T: moment = force * length, deformation = rotation with no unit; P, V2, V3: force, length) and
 * `relative` (a relative quantity has no unit in `points`, `negative` and `limits`; `yield` keeps its units).
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function hingeUnits(raw: any, model: any, kf: number, kl: number) {
  const scales = (dir: unknown): [number, number] =>
    dir === "M2" || dir === "M3" || dir === "T" ? [1, kf * kl] : [kl, kf];
  const byId = new Map<string, [number, number]>();
  const scaleYield = (
    y: { moment?: unknown; force?: unknown; rotation?: unknown; deformation?: unknown } | undefined,
    kd: number,
    km: number,
  ) => {
    if (!y || typeof y !== "object") return;
    if (typeof y.moment === "number") y.moment *= km;
    if (typeof y.force === "number") y.force *= km;
    if (typeof y.rotation === "number") y.rotation *= kd;
    if (typeof y.deformation === "number") y.deformation *= kd;
  };
  const scalePairs = (pts: unknown, kd: number, km: number) => {
    if (!Array.isArray(pts)) return;
    for (const p of pts) {
      if (Array.isArray(p)) {
        if (typeof p[0] === "number") p[0] *= kd;
        if (typeof p[1] === "number") p[1] *= km;
      }
    }
  };
  (Array.isArray(raw?.hinge_properties) ? raw.hinge_properties : []).forEach(
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (hp: any, i: number) => {
      if (!hp || typeof hp !== "object") return;
      const [kd, km] = scales(hp.direction);
      if (hp.id !== undefined && hp.id !== null) byId.set(String(hp.id), [kd, km]);
      const dst = model.hinge_properties[i];
      scaleYield(dst.yield, kd, km);
      const relD = Boolean(hp.relative?.rotation || hp.relative?.deformation);
      const relM = Boolean(hp.relative?.moment || hp.relative?.force);
      const pkd = relD ? 1 : kd;
      const pkm = relM ? 1 : km;
      scalePairs(dst.points, pkd, pkm);
      scalePairs(dst.negative, pkd, pkm);
      if (dst.limits && typeof dst.limits === "object") {
        for (const k of Object.keys(dst.limits)) {
          if (typeof dst.limits[k] === "number") dst.limits[k] *= pkd;
        }
      }
      if (typeof dst.capacity === "number") dst.capacity *= km;
    },
  );
  (Array.isArray(raw?.hinge_rules) ? raw.hinge_rules : []).forEach(
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (hr: any, i: number) => {
      if (!hr || typeof hr !== "object") return;
      const dst = model.hinge_rules[i];
      const [, km] = scales(hr.direction);
      if (typeof dst.capacity === "number") dst.capacity *= km;
      if (typeof dst.thickness === "number") dst.thickness *= kl;
      const rr = dst.section?.rectangle;
      if (rr && typeof rr === "object") {
        if (typeof rr.b === "number") rr.b *= kl;
        if (typeof rr.h === "number") rr.h *= kl;
      }
    },
  );
  for (const key of ["frames", "elements"] as const) {
    (Array.isArray(model?.[key]) ? model[key] : []).forEach(
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (f: any) => {
        if (!f || !Array.isArray(f.hinges)) return;
        for (const h of f.hinges) {
          if (!h || typeof h !== "object") continue;
          const sc = h.property !== undefined && h.property !== null ? byId.get(String(h.property)) : undefined;
          if (sc) scaleYield(h.yield, sc[0], sc[1]);
        }
      },
    );
  }
}

/** Why a file's units cannot be converted: unit names not known, or numbers in fields with no known units. */
export class FileUnitsError extends Error {
  constructor(
    readonly kind: "units" | "fields",
    readonly units: string,
    readonly detail: string,
  ) {
    super(`${kind}: ${units}: ${detail}`);
  }
}

/** The units of the last file read in other units (`consumeConversion` takes it once, for a notice). */
let converted: string | null = null;
export function noteConversion(from: string | null) {
  converted = from;
}
export function consumeConversion(): string | null {
  const c = converted;
  converted = null;
  return c;
}

/** The unit names of a file (missing: kN and m). */
export function fileUnits(raw: unknown): { force: string; length: string } {
  const u = (raw as { units?: { force?: unknown; length?: unknown } })?.units;
  return { force: String(u?.force ?? "kN"), length: String(u?.length ?? "m") };
}

function convertUnits(raw: unknown, kf: number, kl: number, fromLabel: string, toUnits: { force: string; length: string }): Record<string, unknown> {
  const unknown: string[] = [];
  const walk = (v: unknown, s: Schema | undefined, path: string): unknown => {
    if (v === null || typeof v === "string" || typeof v === "boolean") return v;
    if (s === U) return v;
    if (typeof v === "number") {
      if (s === "lengths") return v * kl;
      if (Array.isArray(s)) return v * kf ** s[0] * kl ** s[1];
      unknown.push(path);
      return v;
    }
    if (Array.isArray(v) && s && typeof s === "object" && !Array.isArray(s) && "pairs" in s) {
      const [a, b] = (s as { pairs: [Schema, Schema] }).pairs;
      return v.map((p, i) => (Array.isArray(p) ? p.map((x, k) => walk(x, k === 0 ? a : k === 1 ? b : undefined, `${path}[${i}][${k}]`)) : walk(p, undefined, `${path}[${i}]`)));
    }
    if (Array.isArray(v)) {
      const item = s && typeof s === "object" && !Array.isArray(s) && "list" in s ? (s as { list: Schema }).list : s;
      return v.map((x, i) => walk(x, item, `${path}[${i}]`));
    }
    if (typeof v === "object") {
      const out: Record<string, unknown> = {};
      for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
        let inner: Schema | undefined;
        if (s === "lengths") inner = "lengths";
        else if (s && typeof s === "object" && !Array.isArray(s) && !("list" in s)) inner = (s as Record<string, Schema>)[k] ?? (s as Record<string, Schema>)["*"];
        out[k] = walk(x, inner, path ? `${path}.${k}` : k);
      }
      return out;
    }
    return v;
  };
  const { units: _, ...rest } = raw as Record<string, unknown>;
  const model = walk(rest, MODEL, "") as Record<string, unknown>;
  rotationTargets(rest, model);
  accelerationScales(rest, model, kl);
  hingeUnits(rest, model, kf, kl);
  if (unknown.length) {
    const fields = [...new Set(unknown.map((p) => p.replace(/\[\d+\]/g, "[]")))];
    throw new FileUnitsError("fields", fromLabel, fields.join(", "));
  }
  return { ...model, units: toUnits };
}

/**
 * A model file read into kN and m: `raw` unchanged when it is in kN and m already, else a converted copy with
 * `units` kN and m. Throws (naming them) on unit names it does not know and on numbers in fields it has no
 * dimension for.
 */
export function toKnM(raw: unknown): { model: unknown; from: string | null } {
  const { force, length } = fileUnits(raw);
  if (force === "kN" && length === "m") return { model: raw, from: null };
  const kf = FORCE[force];
  const kl = LENGTH[length];
  if (kf === undefined || kl === undefined) {
    throw new FileUnitsError("units", `${force}, ${length}`, `${Object.keys(FORCE).join(", ")} / ${Object.keys(LENGTH).join(", ")}`);
  }
  return { model: convertUnits(raw, kf, kl, `${force}, ${length}`, { force: "kN", length: "m" }), from: `${force}, ${length}` };
}

/** Inverse of `toKnM`: converts a kN-m model object into `force` and `length` using the same schema table. */
export function fromKnM(raw: unknown, force: string, length: string): unknown {
  const kf = FORCE[force];
  const kl = LENGTH[length];
  if (kf === undefined || kl === undefined) {
    throw new FileUnitsError("units", `${force}, ${length}`, `${Object.keys(FORCE).join(", ")} / ${Object.keys(LENGTH).join(", ")}`);
  }
  const knm = toKnM(raw).model;
  if (force === "kN" && length === "m") return knm;
  return convertUnits(knm, 1 / kf, 1 / kl, `${force}, ${length}`, { force, length });
}
