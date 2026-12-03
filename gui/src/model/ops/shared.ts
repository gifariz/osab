import { message, type Key, type MessageParams } from "../messages";
import { DOFS } from "../types";
import type { CrackedCase, Cracking, CrackingBars, Dof, Id, Model } from "../types";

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
  const s = m.supports.find((x) => x.node === node);
  if (!s) return [false, false, false, false, false, false];
  if (s.fix === "fixed") return [true, true, true, true, true, true];
  if (s.fix === "pinned") return [true, true, true, false, false, false];
  return DOFS.map((d) => (s.fix as Dof[]).includes(d));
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

/** Joints of one rigid body that both have restraints (the solver allows one), or null. */
export function bodyRestraintConflict(m: Model): [Id, Id] | null {
  for (const g of rigidBodies(m)) {
    const held = g.filter((n) => restraintsOf(m, n).some(Boolean));
    if (held.length > 1) return [held[0], held[1]];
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
  what: "material" | "section" | "areaSection" | "pattern" | "case" | "combo" | "diaphragm" | "lineSpring" | "areaSpring" | "spectrumFunction" | "group" | "pierLabel" | "spandrelLabel" | "linkProperty" | "loadSet",
) {
  const w = message(`err.what.${what}`);
  if (!id.trim()) throw new EditError("err.giveName", { what: w });
  if (id !== oldId && existing.includes(id)) throw new EditError("err.nameExists", { what: w, id });
}

export { checkBodyRestraints, clone, readCrackedCase, readCracking };
