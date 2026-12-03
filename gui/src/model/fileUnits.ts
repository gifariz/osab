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
 * `"lengths"` (every number inside is a length: section shapes). */
type Schema = Dim | "U" | "lengths" | { list: Schema } | { [key: string]: Schema };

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

const frameSchema: Schema = list({ angle: U, rigid_zone: U, end_offsets: { i: L, j: L }, insertion: { point: U, offset_i: list(L), offset_j: list(L) }, modifiers: U, nonprismatic_part: { from: U, to: U, length: L }, output_stations: { max_spacing: L, min_number: U } });

const MODEL: Schema = {
  version: U,
  materials: list({ E: F_L2, G: F_L2, nu: U, weight: F_L3, fy: F_L2, fu: F_L2, fc: F_L2, fr: F_L2, orthotropic: { E: list(F_L2), nu: U, G: list(F_L2) } }),
  sections: list({
    A: L2, As2: L2, As3: L2, I22: L4, I33: L4, I23: L4, J: L4, depth: L, width: L,
    centroid_offset: list(L), shear_centre_offset: list(L), self_weight: F_L, modifiers: U, shape: "lengths",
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
  links: list({ angle: U }),
  link_properties: list({ stiffness: { U1: F_L, U2: F_L, U3: F_L, R1: FL, R2: FL, R3: FL }, dj2: L, dj3: L }),
  area_sections: list({
    thickness: L, modifiers: U,
    deck: { slab_depth: L, rib_depth: L, rib_width_top: L, rib_width_bottom: L, rib_spacing: L, shear_thickness: L, unit_weight: F_L2 },
  }),
  areas: list({ angle: U, modifiers: U, mesh: { size: L }, user_mesh: { joints: list(list(L)), elements: U } }),
  masses: list({ ux: MASS, uy: MASS, uz: MASS, rx: MASS_L2, ry: MASS_L2, rz: MASS_L2 }),
  mass_source: { loads: scaled },
  modal: U,
  p_delta: { loads: scaled, tolerance: U },
  spectrum_functions: list({ damping: U, points: U, asce7_16: U, asce7_22: U, kds41_17_00: U }),
  spectrum_cases: list({ loads: list({ scale: ACC, angle: U }), damping: U, abs_factor: U, eccentricity: U }),
  stories: list({ z: L }),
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
  },
};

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
  if (unknown.length) {
    const fields = [...new Set(unknown.map((p) => p.replace(/\[\d+\]/g, "[]")))];
    throw new FileUnitsError("fields", `${force}, ${length}`, fields.join(", "));
  }
  return { model: { ...model, units: { force: "kN", length: "m" } }, from: `${force}, ${length}` };
}
