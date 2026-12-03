import { DOFS } from "../types";
import type { Fix, Id, JointMass, MassSource, ModalCase, Model, PDelta, Spring } from "../types";
import { caseAndComboIds, renameNotRun } from "./cases";
import type { LoadMode } from "./loads";
import { EditError, checkBodyRestraints, clone } from "./shared";

export function fixFromFlags(flags: boolean[]): Fix | null {
  if (flags.every((f) => !f)) return null;
  if (flags.every((f) => f)) return "fixed";
  if (flags.slice(0, 3).every((f) => f) && flags.slice(3).every((f) => !f)) return "pinned";
  return DOFS.filter((_, i) => flags[i]);
}

/** Sets the restraints of joints (all false = no support). */
export function setRestraints(m: Model, nodes: Id[], flags: boolean[]): Model {
  const fix = fixFromFlags(flags);
  const set = new Set(nodes);
  const model = clone(m);
  model.supports = model.supports.filter((s) => !set.has(s.node));
  if (fix) for (const n of nodes) model.supports.push({ node: n, fix: Array.isArray(fix) ? [...fix] : fix });
  checkBodyRestraints(model);
  return model;
}

/** Spring stiffness of a joint, in the order ux, uy, uz, rx, ry, rz (0 = none). */
export function springsOf(m: Model, node: Id): number[] {
  const s = m.springs.find((x) => x.node === node);
  return DOFS.map((d) => s?.[d] ?? 0);
}

/**
 * Joint springs (global axes): "add" sums into the joints'
 * springs, "replace" sets them, "delete" removes them.
 */
export function setSprings(m: Model, nodes: Id[], values: number[], mode: LoadMode): Model {
  if (mode !== "delete" && !values.every((v) => Number.isFinite(v) && v >= 0)) {
    throw new EditError("err.springsNegative");
  }
  const model = clone(m);
  for (const n of nodes) {
    const base = mode === "add" ? springsOf(model, n) : DOFS.map(() => 0);
    const next = mode === "delete" ? base : base.map((v, i) => v + values[i]);
    const i = model.springs.findIndex((x) => x.node === n);
    const spring: Spring = { node: n };
    DOFS.forEach((d, k) => {
      if (next[k]) spring[d] = next[k];
    });
    const keep = next.some((v) => v > 0);
    if (i >= 0 && keep) model.springs[i] = spring;
    else if (i >= 0) model.springs.splice(i, 1);
    else if (keep) model.springs.push(spring);
  }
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
  return Object.keys(out).length ? out : undefined;
}

/** P-Delta options as the model keeps them: none is left out, the mass method has no loads. */
export function cleanPDelta(raw: PDelta): PDelta | undefined {
  if (raw.method === "mass") return { method: "mass" };
  if (raw.method !== "loads") return undefined;
  const loads = (raw.loads ?? []).filter((l) => l && l.pattern).map((l) => ({ pattern: String(l.pattern), scale: Number(l.scale ?? 1) }));
  return { method: "loads", loads };
}

/** Define > P-Delta Options: the method and, for the iterative one, its load (at least one pattern). */
export function setPDelta(m: Model, pd: PDelta): Model {
  if (pd.method === "loads") {
    if (!pd.loads?.length) throw new EditError("err.pDeltaNoLoads");
    for (const l of pd.loads) {
      if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError("err.massPattern", { id: l.pattern });
      if (!Number.isFinite(l.scale)) throw new EditError("err.pDeltaScale");
    }
  }
  const model = clone(m);
  const clean = cleanPDelta(pd);
  if (clean) model.p_delta = clean;
  else delete model.p_delta;
  return model;
}

/** Define > Mass Source and Modal Case: the mass source, and the modal case (null = none). */
export function setMassSource(m: Model, source: MassSource, modal: ModalCase | null): Model {
  for (const l of source.loads ?? []) {
    if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError("err.massPattern", { id: l.pattern });
    if (!Number.isFinite(l.scale)) throw new EditError("err.massScale");
  }
  if (modal && !(Number.isInteger(modal.modes) && modal.modes >= 1)) throw new EditError("err.modes");
  if (modal && caseAndComboIds(m).includes(modal.id)) throw new EditError("err.modalName", { id: modal.id });
  if (modal?.type === "ritz") {
    if (!modal.starts?.length) throw new EditError("err.ritzStarts");
    for (const s of modal.starts) {
      if (s.pattern !== undefined && !m.load_patterns.some((p) => p.id === s.pattern)) throw new EditError("err.massPattern", { id: s.pattern });
      if (s.cycles !== undefined && !(Number.isInteger(s.cycles) && s.cycles >= 0)) throw new EditError("err.ritzCycles");
    }
  }
  if (!modal && m.spectrum_cases?.length) throw new EditError("err.modalForSpectrum", { list: m.spectrum_cases.map((c) => c.id).join(", ") });
  const model = clone(m);
  const src = cleanMassSource(source);
  if (src) model.mass_source = src;
  else delete model.mass_source;
  if (modal) {
    model.modal = { id: modal.id.trim() || "Modal", modes: modal.modes };
    if (modal.type === "ritz") {
      model.modal.type = "ritz";
      model.modal.starts = modal.starts!.map((s) => ({ ...(s.accel ? { accel: s.accel } : { pattern: s.pattern }), ...(s.cycles ? { cycles: s.cycles } : {}) }));
    }
  }
  else delete model.modal;
  if (m.modal && m.modal.id !== model.modal?.id) renameNotRun(model, m.modal.id, model.modal?.id ?? null);
  return model;
}
