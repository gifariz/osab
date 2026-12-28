import { message, type Key, type MessageParams } from "../messages";
import { DOFS } from "../types";
import type { CrackedCase, Cracking, CrackingBars, Fix, Id, Model } from "../types";

/** Two joints closer than this (model length units) are the same joint. */
export const SAME_POINT = 1e-6;

export class EditError extends Error {
  constructor(readonly key: Key, readonly params?: MessageParams) {
    // The caller renders the English diagnostic when it handles the error.
    super(key);
  }
}

const clone = <T>(v: T): T => structuredClone(v);


/** A cracked case's settings as read from a file (only the numbers it has). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readCrackedCase(raw: any): CrackedCase {
  const out: CrackedCase = {};
  if (Number(raw.tolerance) > 0) out.tolerance = Number(raw.tolerance);
  if (Number(raw.max_iterations) >= 1) out.max_iterations = Math.round(Number(raw.max_iterations));
  if (raw.by_story === true) out.by_story = true;
  // Files saved before the two checks became one (`by_element`, `by_joint`) read as strict.
  if (raw.strict === true || raw.by_element === true || raw.by_joint === true) out.strict = true;
  if (raw.stay_cracked === true) out.stay_cracked = true;
  return out;
}

/** Cracking settings as read from a file. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readCracking(raw: any): Cracking {
  const n = (v: unknown) => Number(v ?? 0);
  const bars = (b: any): CrackingBars | undefined => (b && typeof b === "object" && n(b.bar_area) > 0 && n(b.spacing) > 0 ? { bar_area: n(b.bar_area), spacing: n(b.spacing) } : undefined);
  const out: Cracking = { cover_top: n(raw.cover_top), cover_bottom: n(raw.cover_bottom), bar_diameter: n(raw.bar_diameter) };
  if (raw.min_tension_ratio !== undefined && raw.min_tension_ratio !== null) out.min_tension_ratio = n(raw.min_tension_ratio);
  if (raw.inner === "1") out.inner = "1";
  if (n(raw.rebar_E) > 0) out.rebar_E = n(raw.rebar_E);
  const top = bars(raw.top);
  const bottom = bars(raw.bottom);
  if (top) out.top = top;
  if (bottom) out.bottom = bottom;
  if (raw.by_story === true) out.by_story = true;
  // Files saved before the two checks became one (`by_element`, `by_joint`) read as strict.
  if (raw.strict === true || raw.by_element === true || raw.by_joint === true) out.strict = true;
  if (raw.stay_cracked === true) out.stay_cracked = true;
  if (raw.triangles_as_quads === true) out.triangles_as_quads = true;
  if (raw.crack_beams === true) out.crack_beams = true;
  if (raw.rigid_vertical === true) out.rigid_vertical = true;
  for (const k of ["beam_cover_top", "beam_cover_bottom"] as const) if (raw[k] !== undefined && raw[k] !== null && n(raw[k]) >= 0) out[k] = n(raw[k]);
  const d = raw.designed;
  if (d && typeof d === "object" && Array.isArray(d.combos) && n(d.fy) > 0) {
    out.designed = { combos: d.combos.map((x: unknown) => String(x)), fy: n(d.fy) };
    if (n(d.phi) > 0) out.designed.phi = n(d.phi);
    if (d.ignore_beneficial_axial === true) out.designed.ignore_beneficial_axial = true;
    if (d.pattern_live_factor !== undefined && d.pattern_live_factor !== null && n(d.pattern_live_factor) >= 0) out.designed.pattern_live_factor = n(d.pattern_live_factor);
  }
  return out;
}

/** Restrained DOFs of a joint, in the order ux, uy, uz, rx, ry, rz. */
export function restraintsOf(m: Model, node: Id): boolean[] {
  return restraintFlags(m.supports.find((x) => x.node === node)?.fix ?? []);
}

/** The same of a support's `fix`. */
export function restraintFlags(fix: Fix): boolean[] {
  if (fix === "fixed") return [true, true, true, true, true, true];
  if (fix === "pinned") return [true, true, true, false, false, false];
  return DOFS.map((d) => fix.includes(d));
}

/** Joints joined by rigid links, one group per rigid body (only joints that have links). */
export function rigidBodies(m: Model): Id[][] {
  const root = new Map<Id, Id>();
  const find = (x: Id): Id => {
    let r = x;
    while (root.get(r) !== r) r = root.get(r)!;
    return r;
  };
  for (const l of m.links) {
    if (l.type !== "rigid") continue;
    for (const n of l.nodes) if (!root.has(n)) root.set(n, n);
    root.set(find(l.nodes[0]), find(l.nodes[1]));
  }
  const groups = new Map<Id, Id[]>();
  for (const n of m.nodes) {
    if (!root.has(n.id)) continue;
    const r = find(n.id);
    groups.set(r, [...(groups.get(r) ?? []), n.id]);
  }
  return [...groups.values()];
}

/**
 * Whether a rigid body's master restrained in `rm` (ux … rz) already holds a joint at `r` from it where `rs`
 * restrains it: the joint follows the master as u = u_m + θ_m × r, θ = θ_m, so u_x = u_xm + θy r_z - θz r_y is
 * held when the master's ux is and, for each term, the rotation is restrained or its arm is zero (within
 * `tol`); u_y and u_z likewise; a rotation when the master's is. The analysis uses the same rule.
 */
export function masterHolds(rm: boolean[], r: number[], rs: boolean[], tol: number): boolean {
  const zero = (a: number) => Math.abs(a) <= tol;
  const [x, y, z] = r;
  const held = [
    rm[0] && (zero(z) || rm[4]) && (zero(y) || rm[5]),
    rm[1] && (zero(x) || rm[5]) && (zero(z) || rm[3]),
    rm[2] && (zero(y) || rm[3]) && (zero(x) || rm[4]),
    rm[3],
    rm[4],
    rm[5],
  ];
  return rs.every((s, k) => !s || held[k]);
}

/**
 * Two joints of one rigid body with restraints when no joint's restraints hold all the others' (the
 * analysis allows restraints at one joint, or at more when one joint's hold them all, both fixed say), or
 * null. The positions are compared within 1e-9 of the model's size, as in the analysis.
 */
export function bodyRestraintConflict(m: Model): [Id, Id] | null {
  const bodies = rigidBodies(m);
  if (!bodies.length) return null;
  const at = new Map(m.nodes.map((n) => [n.id, [n.x, n.y, n.z]] as const));
  let size = 1;
  let far = 0;
  for (let k = 0; k < 3; k++) {
    const v = m.nodes.map((n) => [n.x, n.y, n.z][k]);
    size = Math.max(size, Math.max(...v) - Math.min(...v));
    far = Math.max(far, ...v.map(Math.abs));
  }
  const tol = Math.max(1e-9 * size, 64 * Number.EPSILON * far);
  for (const g of bodies) {
    const held = g.filter((n) => restraintsOf(m, n).some(Boolean));
    if (held.length < 2) continue;
    const holdsAt = (a: Id, b: Id) => {
      const [pa, pb] = [at.get(a)!, at.get(b)!];
      return masterHolds(restraintsOf(m, a), [0, 1, 2].map((k) => pb[k] - pa[k]), restraintsOf(m, b), tol);
    };
    if (held.some((a) => held.every((b) => b === a || holdsAt(a, b)))) continue;
    return [held[0], held.slice(1).find((b) => !holdsAt(held[0], b)) ?? held[1]];
  }
  return null;
}

function checkBodyRestraints(m: Model) {
  const c = bodyRestraintConflict(m);
  if (c) {
    throw new EditError("err.bodyConflict", { a: c[0], b: c[1] });
  }
}

/** The steel material a section's composite shape is transformed to (its frames take it), if any. */
export function compositeMaterial(m: Model, sectionId: Id): Id | undefined {
  return m.sections.find((s) => s.id === sectionId)?.shape?.material;
}

export function checkNewId(
  existing: Id[],
  oldId: Id | null,
  id: Id,
  what: "material" | "section" | "areaSection" | "pattern" | "case" | "combo" | "diaphragm" | "lineSpring" | "areaSpring" | "spectrumFunction" | "group" | "pierLabel" | "spandrelLabel" | "linkProperty" | "hingeProperty" | "hingeRule" | "loadSet" | "massSource" | "modal" | "monitor" | "timeFunction" | "groundMotion" | "recordSet",
) {
  const w = message(`err.what.${what}`);
  if (!id.trim()) throw new EditError("err.giveName", { what: w });
  if (id !== oldId && existing.includes(id)) throw new EditError("err.nameExists", { what: w, id });
}

export { checkBodyRestraints, clone, readCrackedCase, readCracking };
