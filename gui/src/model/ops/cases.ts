import { PATTERN_TYPES } from "../types";
import type { Key } from "../messages";
import { firstModal, isModal, massSources, modalCases, modalIds, modalOf } from "../caseSet";
import { effectiveAreaHinges } from "../hingeLibrary";
import { MONITOR_DOFS, isControlMonitor } from "../monitors";
import { checkStagedChains, cleanStage, isStagedCase, renamePatternInStages, resolveStageGroup, stageDisplayName, stagePatternUses } from "../stages";
import { sectionNotionalSize } from "./props";
import type { Asce716Seismic, Asce716Wind, CaseControl, Id, LoadCase, LoadCombination, LoadPattern, Model, PatternType, Results, SaveSteps, SeismicSpectrum, WindLoad } from "../types";import { patternOf } from "./loads";
import { withStories } from "./settings";
import { EditError, checkNewId, clone, readCrackedCase } from "./shared";

/** Names of load cases and combinations (they share one name space). */
/** Names of load cases (linear static and response spectrum) and combinations: one list, no repeats. */
export const caseAndComboIds = (m: Model) => [
  ...m.load_cases.map((x) => x.id),
  ...(m.spectrum_cases ?? []).map((x) => x.id),
  ...(m.history_cases ?? []).map((x) => x.id),
  ...(m.buckling_cases ?? []).map((x) => x.id),
  ...m.load_combinations.map((x) => x.id),
];

/** A load pattern's settings (Define > Load Patterns). */
export interface PatternSpec {
  id: Id;
  type: PatternType;
  self_weight?: number;
}

/** The case that belongs to a pattern: the same name, applying only that pattern once. */
const ownCase = (m: Model, pattern: Id) =>
  m.load_cases.find((c) => !isStagedCase(c) && c.id === pattern && c.loads.length === 1 && c.loads[0].pattern === pattern && c.loads[0].scale === 1);

/** Mutates `model` in place to add or edit a load pattern. */
export function upsertLoadPatternInPlace(model: Model, oldId: Id | null, spec: PatternSpec): void {
  const id = spec.id.trim();
  checkNewId(model.load_patterns.map((x) => x.id), oldId, id, "pattern");
  if (!PATTERN_TYPES.includes(spec.type)) throw new EditError("err.patternType");
  if (spec.self_weight !== undefined && !Number.isFinite(spec.self_weight)) throw new EditError("err.selfWeightNumber");
  let p = oldId === null ? undefined : model.load_patterns.find((x) => x.id === oldId);
  const free = (name: Id) => !caseAndComboIds(model).includes(name) && !isModal(model, name);
  if (p) {
    if (oldId !== id) {
      const own = ownCase(model, oldId!);
      for (const c of model.load_cases) for (const l of c.loads) if (l.pattern === oldId) l.pattern = id;
      renamePatternInStages(model, oldId!, id);
      for (const src of massSources(model)) for (const l of src.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const l of model.p_delta?.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const s of model.shell_load_sets ?? []) for (const l of s.loads) if (l.pattern === oldId) l.pattern = id;
      for (const mc of modalCases(model)) for (const s of mc.starts ?? []) if (s.pattern === oldId) s.pattern = id;
      for (const c of model.history_cases ?? []) for (const l of c.loads) if (l.pattern === oldId) l.pattern = id;
      for (const c of model.buckling_cases ?? []) for (const l of c.loads) if (l.pattern === oldId) l.pattern = id;
      if (own && free(id)) {
        renameLoadCaseReferences(model, own.id, id);
        own.id = id;
      }
      p.id = id;
    }
  } else {
    p = { id, type: spec.type, node_loads: [], frame_loads: [], area_loads: [] };
    model.load_patterns.push(p);
    if (free(id)) model.load_cases.push({ id, loads: [{ pattern: id, scale: 1 }] });
  }
  p.type = spec.type;
  if (spec.self_weight !== undefined) {
    if (spec.self_weight) p.self_weight = spec.self_weight;
    else delete p.self_weight;
  }
  // Automatic lateral loads belong to Wind and Seismic patterns only, each kind to its own type.
  if (!keepsAuto(p)) clearAuto(p);
  if (p.type !== "wind") delete p.reversible;
  if (p.type !== "wind") delete p.wind;
  if (p.type !== "seismic") delete p.seismic;
  if (p.type !== "seismic") delete p.seismic_spectrum;
}

/**
 * Adds a load pattern (with a load case of the same name applying it, when that name is free) or edits
 * one. Renaming follows into the cases and the mass source, and renames the pattern's own case too when
 * the new name is free. A pattern that is no longer of type Wind loses its user wind loads.
 */
export function upsertLoadPattern(m: Model, oldId: Id | null, spec: PatternSpec): Model {
  const model = clone(m);
  upsertLoadPatternInPlace(model, oldId, spec);
  return model;
}

/** Mutates `model` in place to delete a load pattern and its own case. */
export function deleteLoadPatternInPlace(model: Model, id: Id): void {
  const own = ownCase(model, id);
  const users = model.load_cases.filter((c) => c !== own && c.loads.some((l) => l.pattern === id)).map((c) => c.id);
  if (users.length) throw new EditError("err.patternInCase", { id, list: users.join(", ") });
  const stageUsers = stagePatternUses(model, id);
  if (stageUsers.length) throw new EditError("err.patternInStage", { id, list: stageUsers.join(", ") });
  if (massSources(model).some((src) => src.loads?.some((l) => l.pattern === id))) throw new EditError("err.patternInMass", { id });
  if (model.p_delta?.loads?.some((l) => l.pattern === id)) throw new EditError("err.patternInPDelta", { id });
  const sets = (model.shell_load_sets ?? []).filter((s) => s.loads.some((l) => l.pattern === id)).map((s) => s.id);
  if (sets.length) throw new EditError("err.patternInLoadSet", { id, list: sets.join(", ") });
  if (modalCases(model).some((mc) => mc.starts?.some((s) => s.pattern === id))) throw new EditError("err.patternInRitz", { id });
  const timed = [...(model.history_cases ?? []).filter((c) => c.loads.some((l) => l.pattern === id)), ...(model.buckling_cases ?? []).filter((c) => c.loads.some((l) => l.pattern === id))].map((c) => c.id);
  if (timed.length) throw new EditError("err.patternInCase", { id, list: timed.join(", ") });
  if (own) {
    const next = deleteLoadCase(model, own.id);
    Object.assign(model, next);
  }
  model.load_patterns = model.load_patterns.filter((x) => x.id !== id);
}

/**
 * Deletes a load pattern and its own case. Refused while another case applies it, the mass source takes
 * it, or a case or combination uses its own case.
 */
export function deleteLoadPattern(m: Model, id: Id): Model {
  const model = clone(m);
  deleteLoadPatternInPlace(model, id);
  return model;
}

/**
 * A static load case as the Load Cases form gives it: its kind fields are set when given (null removes one) and
 * kept from the edited case when absent, so callers that do not know them keep them.
 */
export type LoadCaseSpec = Omit<LoadCase, "nonlinear" | "stiffness_from" | "stiffness"> & {
  nonlinear?: LoadCase["nonlinear"] | null;
  stiffness_from?: Id | null;
  stiffness?: LoadCase["stiffness"] | null;
};

/**
 * Adds or edits a static load case's patterns and scale factors, and (when given) whether it is a nonlinear static
 * case (from zero or continuing an earlier one, with or without its own P-Delta) or a linear case on a nonlinear
 * case's end stiffness. Renaming follows into the cases and combinations. The format's checks of the nonlinear
 * fields are made here; a case named by another one is moved before it (`orderCases`).
 */
export function setLoadCase(m: Model, oldId: Id | null, c: LoadCaseSpec): Model {
  const id = c.id.trim();
  checkNewId(caseAndComboIds(m), oldId, id, "case");
  if (isModal(m, id)) throw new EditError("err.modalName", { id });
  for (const l of c.loads) {
    if (!m.load_patterns.some((p) => p.id === l.pattern)) throw new EditError("err.unknownPattern", { id: l.pattern });
    if (!Number.isFinite(l.scale)) throw new EditError("err.caseScale");
  }
  if (c.cracked) {
    if (!m.cracking) throw new EditError("err.crackedNoSettings");
    const { tolerance, max_iterations } = c.cracked;
    if (tolerance !== undefined && !(tolerance > 0)) throw new EditError("err.crackedTolerance");
    if (max_iterations !== undefined && !(Number.isInteger(max_iterations) && max_iterations >= 1)) throw new EditError("err.crackedIterations");
  }
  const model = clone(m);
  const clean: LoadCase = { id, loads: c.loads.map((l) => ({ pattern: l.pattern, scale: l.scale })), ...(c.cracked ? { cracked: readCrackedCase(c.cracked) } : {}) };
  const i = oldId === null ? -1 : model.load_cases.findIndex((x) => x.id === oldId);
  const previous = i >= 0 ? model.load_cases[i] : undefined;
  const nonlinear = c.nonlinear === undefined ? previous?.nonlinear : c.nonlinear === null ? undefined : cleanNonlinear(c.nonlinear);
  const stiffnessFrom = c.stiffness_from === undefined ? previous?.stiffness_from : c.stiffness_from === null ? undefined : String(c.stiffness_from);
  if (nonlinear !== undefined) clean.nonlinear = nonlinear;
  if (stiffnessFrom !== undefined) clean.stiffness_from = stiffnessFrom;
  const stiffness = c.stiffness === undefined ? previous?.stiffness : c.stiffness === null ? undefined : c.stiffness;
  if (stiffness !== undefined) {
    if (stiffness !== "unstressed" || clean.nonlinear || clean.stiffness_from !== undefined || clean.cracked) throw new EditError("err.unstressedLinear", { id });
    clean.stiffness = stiffness;
  }
  if (previous && oldId === id && JSON.stringify(previous) === JSON.stringify(clean)) {
    return m;
  }
  if (i >= 0) model.load_cases[i] = clean;
  else model.load_cases.push(clean);
  if (oldId !== null && oldId !== id) renameLoadCaseReferences(model, oldId, id);
  if (clean.cracked && clean.stiffness_from !== undefined) {
    throw new EditError("err.crackedStiffnessFrom", { id });
  }
  // Only an edit that sets a kind field (or edits a cracked/nonlinear case) checks them.
  if (
    c.nonlinear !== undefined ||
    c.stiffness_from !== undefined ||
    c.cracked !== undefined ||
    previous?.cracked !== undefined ||
    previous?.nonlinear !== undefined
  ) {
    checkNonlinearCase(model, clean);
    checkCaseDependents(model, clean);
    checkNamedCases(model);
  checkStagedChains(model);
    model.load_cases = orderCases(model.load_cases);
  }
  return model;
}

/** A nonlinear static case's settings as kept: preserves existing/extra fields, `geometry` when "p-delta" or "large", and solution controls. */
function cleanNonlinear(n: NonNullable<LoadCase["nonlinear"]>): NonNullable<LoadCase["nonlinear"]> {
  if (n.geometry !== undefined && n.geometry !== "none" && n.geometry !== "p-delta" && n.geometry !== "large") {
    throw new EditError("err.nonlinearGeometry");
  }
  const out: NonNullable<LoadCase["nonlinear"]> = { ...clone(n) };
  if (n.continue_from) out.continue_from = String(n.continue_from);
  else delete out.continue_from;
  if (n.geometry === "p-delta" || n.geometry === "large") out.geometry = n.geometry;
  else delete out.geometry;
  if (n.control) out.control = cleanControl(n.control);
  else delete out.control;
  if (n.save) out.save = cleanSave(n.save);
  else delete out.save;
  if (n.events !== undefined) out.events = n.events;
  else delete out.events;
  if (n.max_steps !== undefined) out.max_steps = n.max_steps;
  else delete out.max_steps;
  if (n.tolerance !== undefined) out.tolerance = n.tolerance;
  else delete out.tolerance;
  if (n.iterations !== undefined) {
    const it: NonNullable<NonNullable<LoadCase["nonlinear"]>["iterations"]> = {};
    if (n.iterations.constant !== undefined) it.constant = n.iterations.constant;
    if (n.iterations.newton !== undefined) it.newton = n.iterations.newton;
    if (n.iterations.stall !== undefined) it.stall = n.iterations.stall;
    if (Object.keys(it).length > 0) out.iterations = it;
    else delete out.iterations;
  } else {
    delete out.iterations;
  }
  if (Array.isArray(n.stages)) {
    out.stages = n.stages.map(cleanStage);
    if (n.save_stages === "each") out.save_stages = "each";
    else delete out.save_stages;
    if (typeof n.stage_steps === "number" && Number.isInteger(n.stage_steps) && n.stage_steps > 1) out.stage_steps = n.stage_steps;
    else delete out.stage_steps;
  } else {
    delete out.stages;
    delete out.save_stages;
    delete out.stage_steps;
  }
  return out;
}

/** Displacement control as kept: its type, a joint and direction or a monitor, the target. */
function cleanControl(c: CaseControl): CaseControl {
  if (c.type !== "displacement" && c.type !== "conjugate") throw new EditError("err.controlType");
  const out: Omit<CaseControl, "target"> = { type: c.type };
  if (c.monitor !== undefined && c.monitor !== "") out.monitor = String(c.monitor);
  else {
    if (c.joint !== undefined) out.joint = String(c.joint);
    if (c.dof !== undefined) out.dof = c.dof;
  }
  return { ...out, target: c.target };
}

/** Saved steps as the solver writes them: `min_steps` and `max_steps` always, `positive_only` only when true. */
function cleanSave(s: SaveSteps): SaveSteps {
  return { min_steps: s.min_steps ?? 10, max_steps: s.max_steps ?? 100, ...(s.positive_only ? { positive_only: true } : {}) };
}

/** Whether a load case saves several steps (displacement control or saved steps): a case with steps. */
export const hasSteps = (c: Pick<LoadCase, "nonlinear">): boolean => !!(c.nonlinear?.control || c.nonlinear?.save);

/**
 * The checks of a nonlinear case's control and saving (the solver's `check_control`): a joint that exists and its
 * direction, or a monitor of a displacement (a joint's, or terms); the target a number; at least one saved step,
 * `max_steps` not below `min_steps`; and no combination names a case with steps (not in this version).
 */
function checkControl(m: Model, c: LoadCase) {
  const n = c.nonlinear;
  if (!n) return;
  const control = n.control;
  if (control) {
    if (control.monitor !== undefined) {
      const mon = (m.monitors ?? []).find((x) => x.id === control.monitor);
      if (!mon) throw new EditError("err.controlMonitor", { id: c.id, monitor: control.monitor });
      if (!isControlMonitor(mon)) throw new EditError("err.controlMonitorKind", { id: c.id, monitor: control.monitor });
    } else {
      if (control.joint === undefined || control.dof === undefined) throw new EditError("err.controlWhat", { id: c.id });
      if (!m.nodes.some((x) => x.id === control.joint)) throw new EditError("err.controlJoint", { id: c.id, joint: control.joint });
      if (!MONITOR_DOFS.includes(control.dof)) throw new EditError("err.controlWhat", { id: c.id });
    }
    if (!Number.isFinite(control.target)) throw new EditError("err.controlTarget", { id: c.id });
    if (control.target === 0) throw new EditError("err.controlTargetZero", { id: c.id });
  }
  const save = n.save;
  if (save) {
    const whole = (v: number | undefined) => v === undefined || (Number.isInteger(v) && v >= 0);
    if (!whole(save.min_steps) || !whole(save.max_steps)) throw new EditError("err.saveWhole", { id: c.id });
    const min = save.min_steps ?? 10;
    const max = save.max_steps ?? 100;
    if (min < 1) throw new EditError("err.saveMin", { id: c.id });
    if (max < min) throw new EditError("err.saveMax", { id: c.id, max, min });
  }
  if (hasSteps(c)) {
    const byId = new Map(m.load_combinations.map((k) => [k.id, k]));
    for (const k of m.load_combinations) {
      if (!comboLeafCases(byId, k.id).includes(c.id)) continue;
      const p = steppedComboProblem(m, k.id, c.id);
      if (p) throw new EditError(p.key, p.params);
    }
  }
}

/** The case a load case names: the nonlinear static case it continues from or takes its stiffness from. */
export const namedCase = (c: LoadCase): Id | undefined => c.nonlinear?.continue_from ?? c.stiffness_from;

/** The format's checks of one case's own nonlinear settings. */
function checkNonlinearCase(m: Model, c: LoadCase) {
  if (!c.nonlinear) return;
  const nl = c.nonlinear;
  checkControl(m, c);
  if (nl.events !== undefined && nl.events !== "on" && nl.events !== "off") {
    throw new EditError("err.nlEvents", { id: c.id });
  }
  if (nl.tolerance !== undefined && !(Number.isFinite(nl.tolerance) && nl.tolerance > 0)) {
    throw new EditError("err.nlTolerance", { id: c.id });
  }
  if (nl.iterations !== undefined) {
    for (const key of ["constant", "newton", "stall"] as const) {
      const v = nl.iterations[key];
      if (v !== undefined && !(typeof v === "number" && Number.isInteger(v) && v >= 1)) {
        throw new EditError("err.nlIterationsPositive", { id: c.id, field: `nonlinear.iterations.${key}` });
      }
    }
  }
  if (c.stiffness_from !== undefined) throw new EditError("err.nonlinearStiffnessFrom", { id: c.id });
  if (c.cracked) throw new EditError("err.nonlinearCracked", { id: c.id });
  if (isLargeCase(c)) checkLargeCase(m, c);
  if (nl.time_effects === true) checkTimeEffectsCase(m, c);
  for (const l of c.loads) {
    const p = m.load_patterns.find((x) => x.id === l.pattern);
    const steps = p ? patternSteps(p) : 1;
    if (steps > 1) throw new EditError("err.nonlinearMultiStep", { id: c.id, pattern: l.pattern, n: steps });
  }
}

/** Checks a nonlinear static case with time effects (mirrors the permanent rules of `solver/src/check/time.rs`). */
function checkTimeEffectsCase(m: Model, c: LoadCase) {
  const nl = c.nonlinear;
  if (!nl || nl.time_effects !== true) return;
  if (!Array.isArray(nl.stages) || nl.stages.length === 0) {
    throw new EditError("err.timeEffectsNeedStages", { id: c.id });
  }
  const ts = nl.time_steps;
  if (ts === undefined || !Number.isInteger(ts) || ts < 1 || ts === 2) {
    throw new EditError("err.timeStepsInvalid", { id: c.id });
  }
  const frameById = new Map(m.frames.map((f) => [f.id, f]));
  const matById = new Map(m.materials.map((mat) => [mat.id, mat]));
  const secById = new Map(m.sections.map((sec) => [sec.id, sec]));

  for (let si = 0; si < nl.stages.length; si++) {
    const s = nl.stages[si];
    const stage = stageDisplayName(s, si);
    const entries: { frames: Id[]; age?: number; section?: Id }[] = [];
    for (const a of s.add ?? []) {
      const g = resolveStageGroup(m, a.group);
      if (g) entries.push({ frames: g.frames, age: a.age ?? 0 });
    }
    for (const ch of s.change ?? []) {
      const g = resolveStageGroup(m, ch.group);
      if (g) entries.push({ frames: g.frames, section: ch.section });
    }
    for (const entry of entries) {
      for (const fid of entry.frames) {
        const f = frameById.get(fid);
        if (!f) continue;
        const mat = matById.get(f.material);
        const tm = mat?.time;
        if (!mat || !tm || !(tm.aging || tm.creep || tm.shrinkage)) continue;
        const sec = secById.get(entry.section ?? f.section);
        if (!sec) continue;
        if (tm.creep || tm.shrinkage) {
          if (!(mat.fc !== undefined && mat.fc > 0)) {
            throw new EditError("err.timeNeedsFc", { id: c.id, stage, material: mat.id });
          }
          if (sectionNotionalSize(sec) === undefined) {
            throw new EditError("err.timeNeedsNotionalSize", { id: c.id, stage, section: sec.id });
          }
        }
        if (entry.age === 0 && (tm.aging === true || tm.code === "ceb-fip-2010")) {
          throw new EditError("err.timeAgeZero", { id: c.id, stage, frame: f.id });
        }
      }
    }
  }
}

/** Checks a large-displacement nonlinear static case (mirrors `solver/src/check/large.rs`). */
function checkLargeCase(m: Model, c: LoadCase) {
  const nl = c.nonlinear;
  if (!nl) return;
  if (Array.isArray(nl.stages)) throw new EditError("err.largeStage", { id: c.id });
  if (nl.continue_from !== undefined) throw new EditError("err.largeContinueFrom", { id: c.id });
  const hingeEntries = new Map<Id, { behaviour?: string }>();
  for (const p of m.hinge_properties ?? []) hingeEntries.set(p.id, p);
  for (const r of m.hinge_rules ?? []) hingeEntries.set(r.id, r);
  const hingedFrame = m.frames.find((f) =>
    (f.hinges ?? []).some((h) => {
      const entry = hingeEntries.get(h.property);
      return !entry || entry.behaviour !== "capacity";
    }),
  );
  if (hingedFrame) throw new EditError("err.largeFrameHinges", { id: c.id, frame: hingedFrame.id });
  const secById = new Map(m.area_sections.map((s) => [s.id, s]));
  const fiberWallIds = new Set<Id>();
  for (const p of m.hinge_properties ?? []) {
    if (p.type === "fiber-wall" && p.behaviour !== "capacity") fiberWallIds.add(p.id);
  }
  for (const r of m.hinge_rules ?? []) {
    if (r.type === "fiber-wall" && r.behaviour !== "capacity") fiberWallIds.add(r.id);
  }
  const fiberWallArea = m.areas.find((a) => {
    const sec = secById.get(a.section);
    if (a.wall_reinforcement) return true;
    if (a.hinges === undefined && sec?.wall_reinforcement) return true;
    return fiberWallIds.size > 0 && effectiveAreaHinges(a, sec).some((h) => fiberWallIds.has(h.property));
  });
  if (fiberWallArea) throw new EditError("err.largeFiberWalls", { id: c.id, area: fiberWallArea.id });
  const fiberLinkProp = (m.link_properties ?? []).find(
    (p) => (p as typeof p & { fiber_hinge?: unknown }).fiber_hinge !== undefined,
  );
  if (fiberLinkProp) throw new EditError("err.largeFiberHinges", { id: c.id, prop: fiberLinkProp.id });
  if (m.p_delta?.method === "mass") throw new EditError("err.largePDeltaMass", { id: c.id });
}

/** Whether a load pattern's automatic loads take their periods from the modes (solver/src/model/patterns.rs). */
export function patternNeedsModes(p: LoadPattern): boolean {
  return (
    p.seismic?.period === "program" ||
    p.seismic_spectrum?.period === "program" ||
    !!(p.wind && ((p.wind.flexible && p.wind.gd === undefined) || (p.wind.high_rise && (p.wind.across || p.wind.torsion)) || p.wind.response))
  );
}

/** First pattern in `c.loads` with more than 1 step, or undefined. */
export function multiStepPattern(m: Model, c: LoadCase): Id | undefined {
  for (const l of c.loads) {
    const p = m.load_patterns.find((x) => x.id === l.pattern);
    if (p && patternSteps(p) > 1) return l.pattern;
  }
  return undefined;
}

/** If case `id` (load, modal, buckling, or spectrum via its modal) takes its stiffness from a cracked case, returns that cracked case's id. */
export function crackedOfCase(m: Model, id: Id): Id | undefined {
  const isCracked = (cid: Id | undefined) => (cid !== undefined && m.load_cases.some((x) => x.id === cid && !!x.cracked) ? cid : undefined);
  const lc = m.load_cases.find((x) => x.id === id);
  if (lc) return isCracked(lc.stiffness_from);
  const mc = modalCases(m).find((x) => x.id === id);
  if (mc) return isCracked(mc.stiffness_from);
  const bk = (m.buckling_cases ?? []).find((x) => x.id === id);
  if (bk) return isCracked(bk.stiffness_from);
  const sp = (m.spectrum_cases ?? []).find((x) => x.id === id);
  if (sp) return isCracked(modalOf(m, sp)?.stiffness_from);
  return undefined;
}

/** Checks that changing `c` does not break load, modal, buckling, or history cases that name `c.id`. */
function checkCaseDependents(m: Model, c: LoadCase) {
  const id = c.id;
  const contUsers = [
    ...m.load_cases.filter((x) => x.id !== id && x.nonlinear?.continue_from === id).map((x) => x.id),
    ...(m.history_cases ?? []).filter((x) => x.continue_from === id).map((x) => x.id),
  ];
  const stiffUsers = [
    ...m.load_cases.filter((x) => x.id !== id && x.stiffness_from === id).map((x) => x.id),
    ...modalCases(m).filter((x) => x.stiffness_from === id).map((x) => x.id),
    ...(m.buckling_cases ?? []).filter((x) => x.stiffness_from === id).map((x) => x.id),
  ];
  if (!c.nonlinear && !c.cracked) {
    const all = [...new Set([...contUsers, ...stiffUsers])];
    if (all.length) throw new EditError("err.caseNamedByOthers", { id, list: all.join(", ") });
  } else if (c.cracked && !c.nonlinear) {
    if (contUsers.length) throw new EditError("err.caseNamedByOthers", { id, list: contUsers.join(", ") });
    if (stiffUsers.length) {
      const mp = multiStepPattern(m, c);
      if (mp !== undefined) throw new EditError("err.crackedMultiStepInUse", { id, pattern: mp, list: stiffUsers.join(", ") });
    }
  } else if (isLargeCase(c)) {
    const all = [...new Set([...contUsers, ...stiffUsers])];
    if (all.length) throw new EditError("err.caseNamedByOthersLarge", { id, list: all.join(", ") });
  }
}

/** Every case's `continue_from` names a nonlinear static case; `stiffness_from` names a nonlinear static or single-step cracked case. */
function checkNamedCases(m: Model) {
  for (const c of m.load_cases) {
    if (c.cracked && c.stiffness_from !== undefined) throw new EditError("err.crackedStiffnessFrom", { id: c.id });
    const cont = c.nonlinear?.continue_from;
    if (cont !== undefined) {
      if (cont === c.id) throw new EditError("err.namedSelf", { id: c.id });
      const target = m.load_cases.find((x) => x.id === cont);
      if (!target) throw new EditError("err.namedUnknown", { id: c.id, named: cont });
      if (!target.nonlinear) throw new EditError("err.namedNotNonlinear", { id: c.id, named: cont });
      if (isLargeCase(target)) throw new EditError("err.namedLarge", { id: c.id, named: cont });
    }
    const stiff = c.stiffness_from;
    if (stiff !== undefined) {
      if (stiff === c.id) throw new EditError("err.namedSelf", { id: c.id });
      const target = m.load_cases.find((x) => x.id === stiff);
      if (!target) throw new EditError("err.namedUnknown", { id: c.id, named: stiff });
      if (!target.nonlinear && !target.cracked) throw new EditError("err.namedNotStiffness", { id: c.id, named: stiff });
      if (isLargeCase(target)) throw new EditError("err.namedLarge", { id: c.id, named: stiff });
      if (target.cracked) {
        const mp = multiStepPattern(m, target);
        if (mp !== undefined) throw new EditError("err.crackedMultiStepTarget", { id: c.id, named: stiff, pattern: mp });
        if (c.loads.some((l) => {
          const p = m.load_patterns.find((x) => x.id === l.pattern);
          return p ? patternNeedsModes(p) : false;
        })) {
          throw new EditError("err.caseCrackedAutoModes", { id: c.id, cr: stiff });
        }
      }
    }
  }
}

/**
 * The load cases in an order where each case comes after the case it names (the format asks for a named case
 * listed earlier): the first case whose named case is already placed goes next, so cases that name nothing keep
 * their order and a model without named cases is unchanged. A loop of named cases is refused.
 */
export function orderCases(cases: LoadCase[]): LoadCase[] {
  const ids = new Set(cases.map((c) => c.id));
  const placed = new Set<Id>();
  const rest = [...cases];
  const out: LoadCase[] = [];
  while (rest.length) {
    const k = rest.findIndex((c) => {
      const named = namedCase(c);
      return named === undefined || !ids.has(named) || placed.has(named);
    });
    if (k < 0) throw new EditError("err.namedLoop", { list: rest.map((c) => c.id).join(", ") });
    const [c] = rest.splice(k, 1);
    placed.add(c.id);
    out.push(c);
  }
  return out;
}

function dependsOnCase(byId: Map<Id, LoadCase>, c: LoadCase, target: Id): boolean {
  const seen = new Set<Id>();
  for (let x: LoadCase | undefined = c; x; ) {
    const named = namedCase(x);
    if (named === undefined || seen.has(named)) return false;
    if (named === target) return true;
    seen.add(named);
    x = byId.get(named);
  }
  return false;
}

/** Whether a load case is a nonlinear static case with large displacements (`geometry: "large"`). */
export const isLargeCase = (c: Pick<LoadCase, "nonlinear"> | undefined): boolean =>
  c?.nonlinear?.geometry === "large";

/**
 * The cases a nonlinear static or history case may continue from: the model's nonlinear static cases (excluding
 * large-displacement cases) other than `id` and those that (through their own named cases) depend on it.
 * Never includes cracked cases.
 */
export function continuableCases(m: Model, id: Id | null): Id[] {
  const byId = new Map(m.load_cases.map((c) => [c.id, c]));
  return m.load_cases
    .filter((c) => c.nonlinear && !isLargeCase(c) && c.id !== id && (id === null || !dependsOnCase(byId, c, id)))
    .map((c) => c.id);
}

/**
 * The cases a linear static, modal, or buckling case may take its stiffness from: nonlinear static cases
 * (including construction stages, excluding large-displacement cases) plus cracked static cases, excluding `id`
 * and cases depending on `id`.
 */
export function stiffnessCases(m: Model, id: Id | null): Id[] {
  const byId = new Map(m.load_cases.map((c) => [c.id, c]));
  return m.load_cases
    .filter(
      (c) =>
        ((!!c.nonlinear && !isLargeCase(c)) || !!c.cracked) &&
        c.id !== id &&
        (id === null || !dependsOnCase(byId, c, id)),
    )
    .map((c) => c.id);
}

/** Alias kept for compatibility: nonlinear static cases that may be continued. */
export const namableCases = continuableCases;

/**
 * How many steps a load pattern applies (the solver's `LoadPattern::steps`, solver/src/prepare/patterns.rs): the
 * most of its user wind load sets and joint load steps, its seismic directions, and its code wind's cases (KDS
 * 41 12 00: 2 with the across-wind load, 2 more with torsion on a high-rise building; else 12 with all cases).
 */
export function patternSteps(p: LoadPattern): number {
  const sets = Math.max(1, ...(p.wind_loads ?? []).map((w) => Math.max(w.set ?? 1, 1)), ...p.node_loads.map((l) => l.step ?? 1));
  const dirs = Math.max(p.seismic?.directions?.length ?? 1, 1);
  const spectrum = Math.max(p.seismic_spectrum?.directions?.length ?? 1, 1);
  let winds = 1;
  if (p.wind) {
    if (p.auto === "kds41-12-00") winds = 1 << (Number(!!p.wind.across) + Number(!!p.wind.torsion && !!p.wind.high_rise));
    else if (p.wind.all_cases) winds = 12;
  }
  return Math.max(sets, dirs, spectrum, winds);
}

/** A free name for the nonlinear static case made from combination `combo`: "C-NL", else "C-NL2", "C-NL3", … */
export function nonlinearCaseName(m: Model, combo: Id): Id {
  const taken = new Set([...caseAndComboIds(m), ...modalIds(m)]);
  for (let k = 1; ; k++) {
    const id = `${combo}-NL${k === 1 ? "" : k}`;
    if (!taken.has(id)) return id;
  }
}

/**
 * Combinations > Make a Nonlinear Case: a nonlinear static case (from zero) applying the combination's factored
 * load patterns, the right analysis of the summed loads (a combination only adds results). Only Linear Add
 * combinations of linear static cases can be made one: nested combinations multiply their factors and the same
 * pattern's factors add. Refused: an Envelope or SRSS (inside too), a response spectrum case, a case that is
 * nonlinear, cracked or on a nonlinear case's stiffness, a multi-step pattern.
 */
export function nonlinearCaseFromCombination(m: Model, combo: Id, id: Id = nonlinearCaseName(m, combo)): Model {
  const factors = new Map<Id, number>();
  const walk = (comboId: Id, scale: number) => {
    const k = m.load_combinations.find((x) => x.id === comboId);
    if (!k) throw new EditError("err.comboUnknownPart", { id: comboId });
    if (k.type !== "linear-add") throw new EditError("err.comboToNlType", { id: comboId });
    for (const it of k.items) {
      if (it.combo !== undefined) {
        walk(it.combo, scale * it.scale);
        continue;
      }
      const caseId = it.case!;
      if ((m.spectrum_cases ?? []).some((s) => s.id === caseId)) throw new EditError("err.comboToNlSpectrum", { id: caseId });
      const c = m.load_cases.find((x) => x.id === caseId);
      if (!c) throw new EditError("err.comboUnknownPart", { id: caseId });
      if (c.nonlinear || c.stiffness_from !== undefined) throw new EditError("err.comboToNlNamed", { id: caseId });
      if (c.cracked) throw new EditError("err.comboToNlCracked", { id: caseId });
      for (const l of c.loads) factors.set(l.pattern, (factors.get(l.pattern) ?? 0) + scale * it.scale * l.scale);
    }
  };
  walk(combo, 1);
  const loads = [...factors].filter(([, s]) => s !== 0).map(([pattern, scale]) => ({ pattern, scale }));
  if (!loads.length) throw new EditError("err.comboToNlEmpty", { id: combo });
  return setLoadCase(m, null, { id, loads, nonlinear: {}, stiffness_from: null });
}

/** Where user wind loads act and how they reach a semi-rigid diaphragm (absent = the defaults). */
export interface WindSettings {
  wind_point?: "coordinates";
  wind_semi_rigid?: LoadPattern["wind_semi_rigid"];
}

/**
 * The user wind loads of a Wind pattern (story forces Fx, Fy, Mz per story and diaphragm, at its centre
 * of mass or at (x, y)) and their settings; an empty list removes them.
 */
export function setWindLoads(m: Model, patternId: Id, rows: WindLoad[], settings: WindSettings = {}): Model {
  const model = clone(m);
  const p = patternOf(model, patternId);
  if (p.type !== "wind" && p.type !== "seismic") throw new EditError("err.windNotWind", { id: patternId });
  const seismic = p.type === "seismic";
  const stories = new Set((withStories(m).stories ?? []).map((s) => s.id));
  const dias = new Set((m.diaphragms ?? []).map((d) => d.id));
  const clean: WindLoad[] = [];
  for (const r of rows) {
    if (!stories.has(r.story)) throw new EditError("err.windStory", { id: r.story });
    if (!dias.has(r.diaphragm)) throw new EditError("err.diaphragmUnknown", { id: r.diaphragm });
    const vals = [r.fx ?? 0, r.fy ?? 0, r.mz ?? 0, r.x, r.y];
    if (!vals.every(Number.isFinite)) throw new EditError("err.windNumbers");
    const w: WindLoad = { story: r.story, diaphragm: r.diaphragm, x: r.x, y: r.y };
    for (const k of ["fx", "fy", "mz"] as const) if (r[k]) w[k] = r[k];
    if (r.set !== undefined && r.set !== 1) {
      if (!(Number.isInteger(r.set) && r.set >= 1)) throw new EditError("err.windSet");
      w.set = r.set;
    }
    if (seismic && r.ecc_ratio) {
      if (!Number.isFinite(r.ecc_ratio)) throw new EditError("err.windNumbers");
      if (r.ecc_ratio < 0) throw new EditError("err.seismicEcc");
      w.ecc_ratio = r.ecc_ratio;
    }
    clean.push(w);
  }
  clearAuto(p);
  if (clean.length) {
    p.auto = seismic ? "user-seismic" : "user-wind";
    p.wind_loads = clean;
    if (settings.wind_point) p.wind_point = settings.wind_point;
    if (settings.wind_semi_rigid) p.wind_semi_rigid = settings.wind_semi_rigid;
  }
  return model;
}

/**
 * Whether a pattern's automatic lateral loads fit its type: each kind belongs to Wind or Seismic patterns
 * with its own settings (user loads: `wind_loads` rows; ASCE 7-16: `wind` or `seismic`; ASCE 7-22: `wind`
 * or `seismic_spectrum`; KDS 41 17 00: `seismic_spectrum`, seismic only; KDS 41 12 00: `wind`, wind only).
 */
function keepsAuto(p: LoadPattern): boolean {
  if (p.type === "wind") return p.auto === "user-wind" || ((p.auto === "asce7-16" || p.auto === "asce7-22" || p.auto === "kds41-12-00") && !!p.wind);
  if (p.type === "seismic") return p.auto === "user-seismic" || (p.auto === "asce7-16" && !!p.seismic) || ((p.auto === "asce7-22" || p.auto === "kds41-17-00") && !!p.seismic_spectrum);
  return false;
}

/** Removes a pattern's automatic lateral loads (user loads and every code's settings). */
function clearAuto(p: LoadPattern) {
  delete p.auto;
  delete p.wind_loads;
  delete p.wind_point;
  delete p.wind_semi_rigid;
  delete p.seismic;
  delete p.seismic_spectrum;
  delete p.wind;
}

/** The codes of automatic lateral loads (not user loads). */
export type CodeLoads = "asce7-16" | "asce7-22" | "kds41-17-00" | "kds41-12-00";

/**
 * A Wind or Seismic pattern's code loads: `wind` on a Wind pattern; on a Seismic one `seismic` (ASCE 7-16) or
 * `seismic_spectrum` (ASCE 7-22, KDS 41 17 00); null removes them (no automatic loads). KDS 41 17 00 goes on
 * Seismic patterns only, KDS 41 12 00 on Wind ones. Story, diaphragm and area names must be the model's; the
 * values are checked as the solver checks them (solver/src/check/seismic.rs and wind.rs).
 */
export function setCodeLoads(m: Model, patternId: Id, kind: CodeLoads, spec: Asce716Seismic | SeismicSpectrum | Asce716Wind | null): Model {
  const model = clone(m);
  const p = patternOf(model, patternId);
  if (p.type !== "wind" && p.type !== "seismic") throw new EditError("err.autoType", { id: patternId });
  clearAuto(p);
  if (!spec) return model;
  if ((kind === "kds41-17-00" && p.type !== "seismic") || (kind === "kds41-12-00" && p.type !== "wind")) throw new EditError("err.autoCode", { id: patternId });
  const levels = (withStories(m).stories ?? []).map((s) => s.id);
  const stories = new Set(levels);
  for (const st of [spec.top_story, spec.bottom_story]) if (st !== undefined && !stories.has(st)) throw new EditError("err.windStory", { id: st });
  // Missing: the base and the top story.
  const [bottom, top] = [spec.bottom_story ?? levels[0], spec.top_story ?? levels[levels.length - 1]];
  if (levels.length > 1 && levels.indexOf(top) <= levels.indexOf(bottom)) throw new EditError("err.storyRange");
  const nums = Object.values(spec).filter((v) => typeof v === "number") as number[];
  if (!nums.every(Number.isFinite)) throw new EditError("err.windNumbers");
  p.auto = kind;
  if (p.type === "wind") {
    const w = spec as Asce716Wind;
    checkCodeWind(m, kind, w, stories);
    p.wind = structuredClone(w);
  } else {
    const q = spec as Asce716Seismic & SeismicSpectrum;
    if (!(q.r > 0 && Number.isFinite(q.ie) && q.ie > 0)) throw new EditError("err.seismicR");
    const period = q.period ?? "user";
    if (period === "user" && !(q.t !== undefined && q.t > 0)) throw new EditError("err.seismicPeriod");
    // The period from the modes is at most Cu Ta: it needs Ct and x as the approximate one does.
    if (period !== "user" && !((q.ct ?? 0) > 0 && (q.x ?? 0) > 0)) throw new EditError("err.seismicCt");
    if (!q.dir && !q.directions?.length) throw new EditError("err.seismicDirections");
    if (q.ecc_ratio !== undefined && !(q.ecc_ratio >= 0)) throw new EditError("err.seismicEcc");
    const seen = new Set<string>();
    // A diaphragm is known by the list or by the joints and areas naming it (as the solver takes it).
    const dias = new Set([...(m.diaphragms ?? []).map((d) => d.id), ...m.nodes.map((n) => n.diaphragm), ...(m.areas ?? []).map((a) => a.diaphragm)]);
    for (const o of q.ecc_overrides ?? []) {
      if (!stories.has(o.story)) throw new EditError("err.windStory", { id: o.story });
      if (!dias.has(o.diaphragm)) throw new EditError("err.windDiaphragm", { id: o.diaphragm });
      if (!(Number.isFinite(o.distance) && o.distance >= 0)) throw new EditError("err.seismicEcc");
      const key = JSON.stringify([o.story, o.diaphragm]);
      if (seen.has(key)) throw new EditError("err.eccTwice", { story: o.story, diaphragm: o.diaphragm });
      seen.add(key);
    }
    if (kind === "asce7-16") {
      if (!(q.ss >= 0) || !(q.s1 >= 0) || !(q.tl > 0)) throw new EditError("err.seismicValues");
      if ([q.fa, q.fv].some((v) => v !== undefined && !(v > 0))) throw new EditError("err.seismicFaFv");
      p.seismic = structuredClone(q);
    } else {
      if (q.s1 !== undefined && !(q.s1 >= 0)) throw new EditError("err.seismicS1");
      if (kind === "asce7-22" && q.method === 1) {
        const pts = q.spectrum ?? [];
        if (!((q.sds ?? 0) > 0)) throw new EditError("err.seismicSds");
        if (pts.length < 2 || pts.some(([x, v]) => !(x >= 0 && v >= 0)) || pts.some((pt, i) => i > 0 && !(pt[0] > pts[i - 1][0]))) throw new EditError("err.seismicSpectrum");
      } else if (kind === "asce7-22" || q.zone === undefined) {
        if (!((q.sds ?? 0) > 0 && (q.sd1 ?? 0) > 0)) throw new EditError("err.seismicSdsSd1");
      } else if (q.zone === "User" && !((q.s ?? 0) > 0)) throw new EditError("err.seismicZoneS");
      if (q.deep_stiff_site && q.zone === undefined) throw new EditError("err.deepSite");
      if ((kind === "kds41-17-00" || q.method !== 1) && !((q.tl ?? 0) > 0)) throw new EditError("err.seismicTl");
      p.seismic_spectrum = structuredClone(q);
    }
  }
  return model;
}

/** The checks of a pattern's wind settings beyond its numbers being numbers. */
function checkCodeWind(m: Model, kind: CodeLoads, w: Asce716Wind, stories: Set<Id>) {
  if (!(w.speed > 0)) throw new EditError("err.windSpeed");
  const positive: (keyof Asce716Wind)[] = ["kzt", "ke", "gust", "kd", "importance", "damping", "damping_across", "damping_torsion", "damping_accel", "damping_accel_across", "damping_accel_torsion", "ce", "gd", "beta", "height", "width", "depth", "frequency_x", "frequency_y"];
  for (const k of positive) if (w[k] !== undefined && !((w[k] as number) > 0)) throw new EditError("err.windPositive");
  for (const k of ["scale_along", "scale_across", "scale_torsion"] as const) if (w[k] !== undefined && !(w[k]! >= 0)) throw new EditError("err.windPositive");
  if (w.parapet !== undefined && !(w.parapet >= 0)) throw new EditError("err.windPositive");
  const frames = w.exposure_from === "frames" || w.exposure_from === "areas-and-frames";
  if (frames && !(w.solidity !== undefined && w.solidity > 0 && w.solidity <= 0.7)) throw new EditError("err.windSolidity");
  if (kind === "kds41-12-00" && w.exposure_from && w.flexible && w.gd === undefined) throw new EditError("err.windFlexibleGd");
  const areas = new Map((m.areas ?? []).map((a) => [a.id, a]));
  for (const c of w.area_cp ?? []) {
    const a = areas.get(c.area);
    if (!a) throw new EditError("err.windArea", { id: c.area });
    if (a.opening) throw new EditError("err.windOpening", { id: c.area });
    if (!Number.isFinite(c.cp)) throw new EditError("err.windNumbers");
  }
  const dias = new Set((m.diaphragms ?? []).map((d) => d.id));
  for (const r of w.widths ?? []) {
    if (!stories.has(r.story)) throw new EditError("err.windStory", { id: r.story });
    if (!dias.has(r.diaphragm)) throw new EditError("err.windDiaphragm", { id: r.diaphragm });
    if (!(r.width >= 0 && r.depth >= 0)) throw new EditError("err.windWidth", { story: r.story, diaphragm: r.diaphragm });
  }
}

/** A pattern's ASCE 7-16 loads (`setCodeLoads` with that code). */
export function setAsce716(m: Model, patternId: Id, spec: Asce716Seismic | Asce716Wind | null): Model {
  return setCodeLoads(m, patternId, "asce7-16", spec);
}

/** Combinations that use a load case or combination directly. */
export function combosUsing(m: Model, kind: "case" | "combo", id: Id): Id[] {
  return m.load_combinations.filter((k) => k.items.some((it) => (kind === "case" ? it.case : it.combo) === id)).map((k) => k.id);
}

function renameLoadCaseReferences(m: Model, oldId: Id, id: Id) {
  for (const c of m.load_cases) {
    if (c.nonlinear?.continue_from === oldId) c.nonlinear.continue_from = id;
    if (c.stiffness_from === oldId) c.stiffness_from = id;
  }
  for (const mc of modalCases(m)) if (mc.stiffness_from === oldId) mc.stiffness_from = id;
  for (const b of m.buckling_cases ?? []) if (b.stiffness_from === oldId) b.stiffness_from = id;
  for (const h of m.history_cases ?? []) if (h.continue_from === oldId) h.continue_from = id;
  for (const k of m.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
  renameNotRun(m, oldId, id);
}

/** A load case or combination renamed in the design of the cracked cases' bars; changes `m` in place. */
function renameInDesign(m: Model, oldId: Id, id: Id) {
  const d = m.cracking?.designed;
  if (d) d.combos = d.combos.map((x) => (x === oldId ? id : x));
}

/** Refuses to delete a load case or combination that the design of the cracked cases' bars names. */
function neededByDesign(m: Model, id: Id) {
  if (m.cracking?.designed?.combos.includes(id)) throw new EditError("err.designComboInUse", { id });
}

export function deleteLoadCase(m: Model, id: Id): Model {
  neededByDesign(m, id);
  const combos = combosUsing(m, "case", id);
  if (combos.length) throw new EditError("err.caseInCombo", { id, list: combos.join(", ") });
  const users = m.load_cases.filter((c) => c.id !== id && (c.nonlinear?.continue_from === id || c.stiffness_from === id)).map((c) => c.id);
  if (users.length) throw new EditError("err.caseInCase", { id, list: users.join(", ") });
  const modal = modalCases(m).filter((mc) => mc.stiffness_from === id).map((mc) => mc.id);
  if (modal.length) throw new EditError("err.caseInModal", { id, list: modal.join(", ") });
  const buckling = (m.buckling_cases ?? []).filter((b) => b.stiffness_from === id).map((b) => b.id);
  if (buckling.length) throw new EditError("err.caseInCase", { id, list: buckling.join(", ") });
  const histories = (m.history_cases ?? []).filter((h) => h.continue_from === id).map((h) => h.id);
  if (histories.length) throw new EditError("err.caseInCase", { id, list: histories.join(", ") });
  const model = clone(m);
  model.load_cases = model.load_cases.filter((x) => x.id !== id);
  renameNotRun(model, id, null);
  return model;
}

/** The cases a run can leave out, in the order they run: load cases, modal cases, spectrum cases, buckling cases. */
export function runCaseIds(m: Model): Id[] {
  return [
    ...m.load_cases.map((c) => c.id),
    ...modalIds(m),
    ...(m.spectrum_cases ?? []).map((c) => c.id),
    ...(m.buckling_cases ?? []).map((c) => c.id),
  ];
}

/** A case renamed (or deleted: `id` null) in the list of cases not to run; changes `m` in place. */
export function renameNotRun(m: Model, oldId: Id, id: Id | null) {
  if (id !== null) renameInDesign(m, oldId, id);
  if (!m.not_run?.includes(oldId)) return;
  m.not_run = m.not_run.flatMap((x) => (x !== oldId ? [x] : id === null ? [] : [id]));
  if (!m.not_run.length) delete m.not_run;
}

/** Analyze > Load Cases to Run: the cases set not to run (at least one case must run). */
export function setNotRun(m: Model, notRun: Id[]): Model {
  const all = runCaseIds(m);
  for (const id of notRun) if (!all.includes(id)) throw new EditError("err.unknownCase", { id });
  if (all.length && all.every((id) => notRun.includes(id))) throw new EditError("err.nothingToRun");
  const model = clone(m);
  const list = all.filter((id) => notRun.includes(id));
  if (list.length) model.not_run = list;
  else delete model.not_run;
  return model;
}

/** The cases (of `runCaseIds`) that have results: load and spectrum cases among them, the modal cases with modal results. */
export function finishedCases(m: Model, r: Results | null): Set<Id> {
  const ids = new Set<Id>();
  if (!r) return ids;
  for (const c of r.cases) if (!c.combination) ids.add(c.id);
  const first = firstModal(m);
  if (r.modal && first) ids.add(first.id);
  for (const o of r.other_modal ?? []) if (isModal(m, o.id)) ids.add(o.id);
  return ids;
}

/**
 * The model a run analyses: the cases set not to run are left out, except those that have results
 * already, which run again so that their results stay (and combinations over old and new cases work).
 */
export function modelForRun(m: Model, r: Results | null): Model {
  if (!m.not_run?.length) return m;
  const done = finishedCases(m, r);
  const notRun = m.not_run.filter((id) => !done.has(id));
  const { not_run: _, ...rest } = m;
  return notRun.length ? { ...rest, not_run: notRun } : rest;
}

/**
 * What deleting the results of `ids` deletes: those cases, the spectrum cases with their modal case (they
 * are made from its modes), and every combination that uses one. `modal`: the first modal case's results go too.
 */
export function resultsToDelete(m: Model, ids: Id[]): { ids: Set<Id>; modal: boolean } {
  const first = firstModal(m);
  const modal = first !== undefined && ids.includes(first.id);
  const spectrum = (m.spectrum_cases ?? []).filter((c) => {
    const mc = modalOf(m, c);
    return mc !== undefined && ids.includes(mc.id);
  });
  const cases = [...ids, ...spectrum.map((c) => c.id)];
  return { ids: new Set([...cases, ...combosNotRun(m, cases)]), modal };
}

/**
 * Combinations without results when `notRun` is left out: those with a part that does not run, nested
 * too. The modal case runs anyway while a spectrum case runs.
 */
export function combosNotRun(m: Model, notRun: Id[]): Id[] {
  const off = new Set(notRun);
  const dropped = new Set<Id>();
  for (let changed = true; changed; ) {
    changed = false;
    for (const k of m.load_combinations) {
      if (dropped.has(k.id)) continue;
      if (k.items.some((it) => (it.case !== undefined ? off.has(it.case) : it.combo !== undefined && dropped.has(it.combo)))) {
        dropped.add(k.id);
        changed = true;
      }
    }
  }
  return m.load_combinations.filter((k) => dropped.has(k.id)).map((k) => k.id);
}

/**
 * Cases set not to run (`off`) that still run because a running case needs them (transitively):
 * the static case another continues or takes its stiffness from (cracked too), the modal case of a
 * running spectrum or history case, and the static case a history starts from.
 * Maps each such off case id -> list of running case ids that need it.
 */
export function runsAnywayReasons(m: Model, off: Id[]): Map<Id, Id[]> {
  const offSet = new Set(off);
  const reasons = new Map<Id, Set<Id>>();
  const addNeed = (dep: Id | undefined, by: Id) => {
    if (dep === undefined || !offSet.has(dep)) return false;
    let s = reasons.get(dep);
    if (!s) {
      s = new Set();
      reasons.set(dep, s);
    }
    if (s.has(by)) return false;
    s.add(by);
    return true;
  };
  const isRunning = (id: Id) => !offSet.has(id) || reasons.has(id);
  for (let changed = true; changed; ) {
    changed = false;
    for (const c of m.load_cases) {
      if (!isRunning(c.id)) continue;
      if (addNeed(c.nonlinear?.continue_from, c.id)) changed = true;
      if (addNeed(c.stiffness_from, c.id)) changed = true;
    }
    for (const mc of modalCases(m)) {
      if (!isRunning(mc.id)) continue;
      if (addNeed(mc.stiffness_from, mc.id)) changed = true;
    }
    for (const b of m.buckling_cases ?? []) {
      if (addNeed(b.stiffness_from, b.id)) changed = true;
    }
    for (const sp of m.spectrum_cases ?? []) {
      if (!isRunning(sp.id)) continue;
      if (addNeed(modalOf(m, sp)?.id, sp.id)) changed = true;
    }
    for (const h of m.history_cases ?? []) {
      if (addNeed(h.continue_from, h.id)) changed = true;
      const usesModal = h.type !== "direct" || h.modal !== undefined || h.damping?.modal !== undefined || h.damping?.rayleigh?.period_ratios !== undefined;
      if (usesModal && addNeed(modalOf(m, h)?.id, h.id)) changed = true;
    }
  }
  return new Map([...reasons].map(([k, v]) => [k, [...v]]));
}

/**
 * Checks whether a combination involving a cracked case or its dependents obeys the solver's rule
 * (engine/src/cracked_floors/combos.rs):
 * - All leaves on ONE cracked case -> any combination type is allowed.
 * - Mixed with anything else (including the cracked case itself) -> Linear Add of single-valued cases/combos only.
 * - Direct cracked case (no dependents) -> Linear Add only.
 */
export function crackedComboProblem(m: Model, combo: LoadCombination): { key: Key; params: Record<string, string> } | null {
  const byId = new Map(m.load_combinations.map((k) => [k.id, k]));
  byId.set(combo.id, combo);
  const leaves: Id[] = [];
  const walkLeaves = (cid: Id, seen: Set<Id>) => {
    if (seen.has(cid)) return;
    seen.add(cid);
    const k = byId.get(cid);
    if (!k) return;
    for (const it of k.items) {
      if (it.case !== undefined) leaves.push(it.case);
      else if (it.combo !== undefined) walkLeaves(it.combo, seen);
    }
  };
  walkLeaves(combo.id, new Set());
  const isCrackedCase = (id: Id) => m.load_cases.some((c) => c.id === id && !!c.cracked);
  const touchesCracked = leaves.some((id) => isCrackedCase(id) || crackedOfCase(m, id) !== undefined);
  if (!touchesCracked) return null;

  let firstDep: { id: Id; cr: Id } | undefined;
  for (const id of leaves) {
    const cr = crackedOfCase(m, id);
    if (cr !== undefined) {
      firstDep = { id, cr };
      break;
    }
  }
  if (!firstDep) {
    if (combo.type !== "linear-add") return { key: "err.comboCrackedLinearAdd", params: { id: combo.id } };
    return null;
  }
  const other = leaves.find((id) => crackedOfCase(m, id) !== firstDep!.cr);
  if (other === undefined) return null; // all leaves on the same cracked case -> any type allowed

  const isSingleValuedLinearAdd = (cid: Id, seen: Set<Id>): boolean => {
    if (seen.has(cid)) return true;
    seen.add(cid);
    const k = byId.get(cid);
    if (!k || k.type !== "linear-add") return false;
    return k.items.every((it) => {
      if (it.case !== undefined) {
        if ((m.spectrum_cases ?? []).some((s) => s.id === it.case)) return false;
        if ((m.history_cases ?? []).some((h) => h.id === it.case)) return false;
        const lc = m.load_cases.find((x) => x.id === it.case);
        if (lc && (hasSteps(lc) || multiStepPattern(m, lc) !== undefined)) return false;
        return true;
      }
      if (it.combo !== undefined) return isSingleValuedLinearAdd(it.combo, seen);
      return true;
    });
  };
  if (!isSingleValuedLinearAdd(combo.id, new Set())) {
    return { key: "err.comboCrackedMixed", params: { id: combo.id, dep: firstDep.id, cr: firstDep.cr, other } };
  }
  return null;
}

/** Collects all leaf case IDs referenced by combination `rootId` (directly or through nested combinations). */
function comboLeafCases(byId: Map<Id, LoadCombination>, rootId: Id): Id[] {
  const leaves: Id[] = [];
  const seen = new Set<Id>();
  const walk = (cid: Id) => {
    if (seen.has(cid)) return;
    seen.add(cid);
    const k = byId.get(cid);
    if (!k) return;
    for (const it of k.items) {
      if (it.case !== undefined) leaves.push(it.case);
      else if (it.combo !== undefined) walk(it.combo);
    }
  };
  walk(rootId);
  return leaves;
}

/**
 * Checks the solver's rule for combinations containing a case with saved steps:
 * a stepped case may be combined with static cases (taking its max/min),
 * but not together with a response spectrum or time-history case, directly or through another combination.
 */
function steppedComboProblem(
  m: Model,
  comboId: Id,
  steppedCaseOverride?: Id,
): { key: Key; params: Record<string, string> } | null {
  const byId = new Map(m.load_combinations.map((k) => [k.id, k]));
  const isStepped = (id: Id) =>
    id === steppedCaseOverride || m.load_cases.some((c) => c.id === id && hasSteps(c));
  const isSpecOrHistory = (id: Id) =>
    (m.spectrum_cases ?? []).some((s) => s.id === id) ||
    (m.history_cases ?? []).some((h) => h.id === id);
  const leaves = comboLeafCases(byId, comboId);
  const stepped = leaves.find(isStepped);
  if (!stepped) return null;
  const other = leaves.find(isSpecOrHistory);
  if (!other) return null;
  return { key: "err.comboWithSteps", params: { combo: comboId, id: stepped, other } };
}

/**
 * Adds or edits a load combination. Renaming updates the combinations that use it. Every part must
 * exist, scale factors must be numbers, and a combination may not contain itself.
 */
export function upsertCombination(m: Model, oldId: Id | null, combo: LoadCombination): Model {
  checkNewId(caseAndComboIds(m), oldId, combo.id, "combo");
  if (!combo.items.length) throw new EditError("err.comboEmpty");
  if (combo.type === "mean" && combo.of !== "peaks" && combo.of !== "extremes") throw new EditError("err.meanOf", { id: combo.id });
  if (combo.type !== "mean" && combo.of !== undefined) throw new EditError("err.ofOnlyMean", { id: combo.id });
  for (const it of combo.items) {
    const ok =
      it.case !== undefined
        ? m.load_cases.some((c) => c.id === it.case) || (m.spectrum_cases ?? []).some((c) => c.id === it.case) || (m.history_cases ?? []).some((c) => c.id === it.case)
        : m.load_combinations.some((c) => c.id === it.combo);
    if (!ok) throw new EditError("err.comboUnknownPart", { id: (it.case ?? it.combo)! });
    if (!Number.isFinite(it.scale)) throw new EditError("err.comboScale");
  }
  const set = combo.type === "mean" ? undefined : (m.record_sets ?? []).find((s) => s.mean !== undefined && s.mean === oldId);
  if (set) throw new EditError("err.setMean", { id: set.id, name: combo.id });
  const model = clone(m);
  const clean: LoadCombination = { id: combo.id, type: combo.type, items: combo.items.map((it) => ({ ...it })), ...(combo.of !== undefined ? { of: combo.of } : {}) };
  const i = oldId === null ? -1 : model.load_combinations.findIndex((x) => x.id === oldId);
  if (i >= 0) model.load_combinations[i] = clean;
  else model.load_combinations.push(clean);
  if (oldId !== null && oldId !== combo.id) {
    for (const k of model.load_combinations) for (const it of k.items) if (it.combo === oldId) it.combo = combo.id;
    for (const s of model.record_sets ?? []) if (s.mean === oldId) s.mean = combo.id;
    for (const c of model.acceptance?.checks ?? []) if (c.over === oldId) c.over = combo.id;
    renameInDesign(model, oldId, combo.id);
  }
  // No loops: walk down from the edited combination.
  const byId = new Map(model.load_combinations.map((k) => [k.id, k]));
  const reaches = (from: Id, seen: Set<Id>): boolean =>
    (byId.get(from)?.items ?? []).some((it) => it.combo !== undefined && (it.combo === combo.id || (!seen.has(it.combo) && (seen.add(it.combo), reaches(it.combo, seen)))));
  if (reaches(combo.id, new Set())) throw new EditError("err.comboLoop", { id: combo.id });
  const stProblem = steppedComboProblem(model, clean.id);
  if (stProblem) throw new EditError(stProblem.key, stProblem.params);
  for (const k of model.load_combinations) {
    if (k.id === clean.id || !reaches(k.id, new Set())) continue;
    const parentProblem = steppedComboProblem(model, k.id);
    if (parentProblem) throw new EditError(parentProblem.key, parentProblem.params);
  }
  const crProblem = crackedComboProblem(model, clean);
  if (crProblem) throw new EditError(crProblem.key, crProblem.params);
  return model;
}

export function deleteCombination(m: Model, id: Id): Model {
  neededByDesign(m, id);
  const users = [...combosUsing(m, "combo", id), ...(m.record_sets ?? []).filter((s) => s.mean === id).map((s) => s.id)];
  if (users.length) throw new EditError("err.comboInCombo", { id, list: users.join(", ") });
  const model = clone(m);
  model.load_combinations = model.load_combinations.filter((x) => x.id !== id);
  return model;
}
