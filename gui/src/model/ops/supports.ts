import { CHORD_STIFFNESSES, DOFS } from "../types";
import type { Dof, Fix, GeometricStiffness, Id, JointMass, MassSource, Model, OneSided, PDelta, Spring } from "../types";
import type { LoadMode } from "./loads";
import { EditError, checkBodyRestraints, clone, restraintFlags } from "./shared";

export function fixFromFlags(flags: boolean[]): Fix | null {
  if (flags.every((f) => !f)) return null;
  if (flags.every((f) => f)) return "fixed";
  if (flags.slice(0, 3).every((f) => f) && flags.slice(3).every((f) => !f)) return "pinned";
  return DOFS.filter((_, i) => flags[i]);
}

/** Mutates `model` in place to set the restraints of joints (all false = no support). */
export function setRestraintsInPlace(model: Model, nodes: Id[], flags: boolean[], checkBody = true): void {
  const fix = fixFromFlags(flags);
  const set = new Set(nodes);
  // Joints that have these restraints already keep them, at their place in the list.
  const had = new Set(model.supports.filter((s) => set.has(s.node) && restraintFlags(s.fix).every((f, i) => f === flags[i])).map((s) => s.node));
  model.supports = model.supports.filter((s) => !set.has(s.node) || had.has(s.node));
  if (fix) for (const n of nodes) if (!had.has(n)) model.supports.push({ node: n, fix: Array.isArray(fix) ? [...fix] : fix });
  if (checkBody) checkBodyRestraints(model);
}

/** Sets the restraints of joints (all false = no support). */
export function setRestraints(m: Model, nodes: Id[], flags: boolean[]): Model {
  const model = clone(m);
  setRestraintsInPlace(model, nodes, flags, true);
  return model;
}

/** Spring stiffness of a joint, in the order ux, uy, uz, rx, ry, rz (0 = none). */
export function springsOf(m: Model, node: Id): number[] {
  const s = m.springs.find((x) => x.node === node);
  return DOFS.map((d) => s?.[d] ?? 0);
}

/** The joint spring directions that may act one way only in nonlinear static cases (file format 2): translations. */
export const ONE_SIDED_DOFS = ["ux", "uy", "uz"] as const;
export type OneSidedDof = (typeof ONE_SIDED_DOFS)[number];

/** Mutates `model` in place for joint springs. */
export function setSpringsInPlace(model: Model, nodes: Id[], values: number[], mode: LoadMode, sides?: Partial<Record<OneSidedDof, OneSided>>): void {
  if (mode !== "delete" && !values.every((v) => Number.isFinite(v) && v >= 0)) {
    throw new EditError("err.springsNegative");
  }
  for (const [d, s] of Object.entries(sides ?? {})) {
    if (!(ONE_SIDED_DOFS as readonly string[]).includes(d)) throw new EditError("err.springSideDir", { dir: d.toUpperCase() });
    if (s !== "compression" && s !== "tension") throw new EditError("err.springSideKind", { dir: d.toUpperCase() });
  }
  for (const n of nodes) {
    const base = mode === "add" ? springsOf(model, n) : DOFS.map(() => 0);
    const next = mode === "delete" ? base : base.map((v, i) => v + values[i]);
    const i = model.springs.findIndex((x) => x.node === n);
    const spring: Spring = { node: n };
    DOFS.forEach((d, k) => {
      if (next[k]) spring[d] = next[k];
    });
    if (sides && mode !== "delete") {
      for (const d of Object.keys(sides)) if (!((spring[d as Dof] ?? 0) > 0)) throw new EditError("err.springSideStiffness", { dir: d.toUpperCase(), node: n });
    }
    // A one-sided direction needs positive stiffness, so drop its side when the stiffness goes to zero.
    const wanted = sides && mode !== "delete" ? sides : (model.springs[i]?.one_sided ?? {});
    const kept = Object.entries(wanted).filter(([d, s]) => s !== undefined && (spring[d as Dof] ?? 0) > 0);
    if (kept.length) spring.one_sided = Object.fromEntries(kept);
    const keep = next.some((v) => v > 0);
    if (i >= 0 && keep) model.springs[i] = spring;
    else if (i >= 0) model.springs.splice(i, 1);
    else if (keep) model.springs.push(spring);
  }
}

/**
 * Joint springs (global axes): "add" sums into the joints' springs, "replace" sets them, "delete" removes them.
 * `sides`, when given (not with "delete"), makes the joints' one-sided directions exactly these ({}: none), each on
 * a direction the joint then has a stiffness in; when absent a joint keeps its sides where the stiffness stays.
 */
export function setSprings(m: Model, nodes: Id[], values: number[], mode: LoadMode, sides?: Partial<Record<OneSidedDof, OneSided>>): Model {
  const model = clone(m);
  setSpringsInPlace(model, nodes, values, mode, sides);
  return model;
}

/** Added mass of a joint, in the order ux, uy, uz, rx, ry, rz (0 = none). */
export function massesOf(m: Model, node: Id): number[] {
  const s = m.masses?.find((x) => x.node === node);
  return DOFS.map((d) => s?.[d] ?? 0);
}

/** Added joint masses: "add" sums, "replace" sets, "delete" removes. */
export function setJointMasses(m: Model, nodes: Id[], values: number[], mode: LoadMode): Model {
  if (mode !== "delete" && !values.every((v) => Number.isFinite(v) && v >= 0)) throw new EditError("err.massNegative");
  const model = clone(m);
  const list = [...(model.masses ?? [])];
  for (const n of nodes) {
    const base = mode === "add" ? massesOf(model, n) : DOFS.map(() => 0);
    const next = mode === "delete" ? base.map(() => 0) : base.map((v, i) => v + values[i]);
    const i = list.findIndex((x) => x.node === n);
    const jm: JointMass = { node: n };
    DOFS.forEach((d, k) => {
      if (next[k]) jm[d] = next[k];
    });
    const keep = next.some((v) => v > 0);
    if (i >= 0 && keep) list[i] = jm;
    else if (i >= 0) list.splice(i, 1);
    else if (keep) list.push(jm);
  }
  if (list.length) model.masses = list;
  else delete model.masses;
  return model;
}

/** A mass source with only the fields that differ from the defaults. */
export function cleanMassSource(raw: MassSource): MassSource | undefined {
  const out: MassSource = {};
  for (const k of ["elements", "joint_masses", "lateral_only", "lump_at_stories"] as const) if (raw[k] === false) out[k] = false;
  const loads = (raw.loads ?? []).filter((l) => l && l.pattern).map((l) => ({ pattern: String(l.pattern), scale: Number(l.scale ?? 1) }));
  if (loads.length) out.loads = loads;
  if (raw.frame_mass === "pieces") out.frame_mass = "pieces";
  return Object.keys(out).length ? out : undefined;
}

/**
 * P-Delta options as the model keeps them: none is left out, the mass method has no loads, the consistent
 * geometric stiffness (the default) is left out.
 */
export function cleanPDelta(raw: PDelta): PDelta | undefined {
  const g = CHORD_STIFFNESSES.find((c) => c === raw.geometric_stiffness);
  const chord: Partial<PDelta> = g ? { geometric_stiffness: g } : {};
  if (raw.method === "mass") return { method: "mass", ...chord };
  if (raw.method !== "loads") return chord.geometric_stiffness ? { method: "none", ...chord } : undefined;
  const loads = (raw.loads ?? []).filter((l) => l && l.pattern).map((l) => ({ pattern: String(l.pattern), scale: Number(l.scale ?? 1) }));
  return { method: "loads", loads, ...chord };
}

/**
 * Analyze > Other Options: the frames' geometric stiffness wherever it is used (P-Delta from loads, a
 * nonlinear case's own P-Delta, buckling): consistent (the default), the chord over the flexible length only,
 * or the chord over the whole member from joint to joint (end offsets included).
 */
export function setGeometricStiffness(m: Model, g: GeometricStiffness): Model {
  const model = clone(m);
  const clean = cleanPDelta({ ...(m.p_delta ?? { method: "none" }), geometric_stiffness: g === "consistent" ? undefined : g });
  if (clean) model.p_delta = clean;
  else delete model.p_delta;
  return model;
}

/** Define > P-Delta Options: the method and, for the iterative one, its load (at least one pattern). */
export function setPDelta(m: Model, pd: PDelta): Model {
  if (pd.method === "mass") {
    const largeCase = m.load_cases.find((c) => c.nonlinear?.geometry === "large");
    if (largeCase) throw new EditError("err.largePDeltaMass", { id: largeCase.id });
  }
  if (pd.method === "loads") {
    if (!pd.loads?.length) throw new EditError("err.pDeltaNoLoads");
    for (const l of pd.loads) {
      if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError("err.massPattern", { id: l.pattern });
      if (!Number.isFinite(l.scale)) throw new EditError("err.pDeltaScale");
    }
  }
  const model = clone(m);
  const clean = cleanPDelta({ ...pd, geometric_stiffness: pd.geometric_stiffness ?? m.p_delta?.geometric_stiffness });
  if (clean) model.p_delta = clean;
  else delete model.p_delta;
  return model;
}

