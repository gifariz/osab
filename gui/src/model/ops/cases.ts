import { PATTERN_TYPES } from "../types";
import type { Asce716Seismic, Asce716Wind, Id, LoadCase, LoadCombination, LoadPattern, Model, PatternType, Results, SeismicSpectrum, WindLoad } from "../types";
import { patternOf } from "./loads";
import { withStories } from "./settings";
import { EditError, checkNewId, clone, readCrackedCase } from "./shared";

/** Names of load cases and combinations (they share one name space). */
/** Names of load cases (linear static and response spectrum) and combinations: one list, no repeats. */
export const caseAndComboIds = (m: Model) => [...m.load_cases.map((x) => x.id), ...(m.spectrum_cases ?? []).map((x) => x.id), ...m.load_combinations.map((x) => x.id)];

/** A load pattern's settings (Define > Load Patterns). */
export interface PatternSpec {
  id: Id;
  type: PatternType;
  self_weight?: number;
}

/** The case that belongs to a pattern: the same name, applying only that pattern once. */
const ownCase = (m: Model, pattern: Id) =>
  m.load_cases.find((c) => c.id === pattern && c.loads.length === 1 && c.loads[0].pattern === pattern && c.loads[0].scale === 1);

/**
 * Adds a load pattern (with a load case of the same name applying it, when that name is free) or edits
 * one. Renaming follows into the cases and the mass source, and renames the pattern's own case too when
 * the new name is free. A pattern that is no longer of type Wind loses its user wind loads.
 */
export function upsertLoadPattern(m: Model, oldId: Id | null, spec: PatternSpec): Model {
  const id = spec.id.trim();
  checkNewId(m.load_patterns.map((x) => x.id), oldId, id, "pattern");
  if (!PATTERN_TYPES.includes(spec.type)) throw new EditError("err.patternType");
  if (spec.self_weight !== undefined && !Number.isFinite(spec.self_weight)) throw new EditError("err.selfWeightNumber");
  const model = clone(m);
  let p = oldId === null ? undefined : model.load_patterns.find((x) => x.id === oldId);
  const free = (name: Id) => !caseAndComboIds(model).includes(name) && model.modal?.id !== name;
  if (p) {
    if (oldId !== id) {
      const own = ownCase(model, oldId!);
      for (const c of model.load_cases) for (const l of c.loads) if (l.pattern === oldId) l.pattern = id;
      for (const l of model.mass_source?.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const l of model.p_delta?.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const s of model.shell_load_sets ?? []) for (const l of s.loads) if (l.pattern === oldId) l.pattern = id;
      for (const s of model.modal?.starts ?? []) if (s.pattern === oldId) s.pattern = id;
      if (own && free(id)) {
        own.id = id;
        for (const k of model.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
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
  return model;
}

/**
 * Deletes a load pattern and its own case. Refused while another case applies it, the mass source takes
 * it, or a combination uses its own case.
 */
export function deleteLoadPattern(m: Model, id: Id): Model {
  const own = ownCase(m, id);
  const users = m.load_cases.filter((c) => c !== own && c.loads.some((l) => l.pattern === id)).map((c) => c.id);
  if (users.length) throw new EditError("err.patternInCase", { id, list: users.join(", ") });
  if (m.mass_source?.loads?.some((l) => l.pattern === id)) throw new EditError("err.patternInMass", { id });
  if (m.p_delta?.loads?.some((l) => l.pattern === id)) throw new EditError("err.patternInPDelta", { id });
  const sets = (m.shell_load_sets ?? []).filter((s) => s.loads.some((l) => l.pattern === id)).map((s) => s.id);
  if (sets.length) throw new EditError("err.patternInLoadSet", { id, list: sets.join(", ") });
  if (m.modal?.starts?.some((s) => s.pattern === id)) throw new EditError("err.patternInRitz", { id });
  const combos = own ? combosUsing(m, "case", own.id) : [];
  if (combos.length) throw new EditError("err.caseInCombo", { id, list: combos.join(", ") });
  const model = clone(m);
  model.load_patterns = model.load_patterns.filter((x) => x.id !== id);
  if (own) model.load_cases = model.load_cases.filter((x) => x.id !== own.id);
  return model;
}

/** Adds or edits a linear static load case: patterns times scale factors. Renaming follows into the combinations. */
export function setLoadCase(m: Model, oldId: Id | null, c: LoadCase): Model {
  const id = c.id.trim();
  checkNewId(caseAndComboIds(m), oldId, id, "case");
  if (m.modal?.id === id) throw new EditError("err.modalName", { id });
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
  if (i >= 0) model.load_cases[i] = clean;
  else model.load_cases.push(clean);
  if (oldId !== null && oldId !== id) for (const k of model.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
  if (oldId !== null && oldId !== id) renameNotRun(model, oldId, id);
  return model;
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
 * values are checked as the solver checks them (solver/src/seismic.rs and wind.rs, `check`).
 */
export function setCodeLoads(m: Model, patternId: Id, kind: CodeLoads, spec: Asce716Seismic | SeismicSpectrum | Asce716Wind | null): Model {
  const model = clone(m);
  const p = patternOf(model, patternId);
  if (p.type !== "wind" && p.type !== "seismic") throw new EditError("err.autoType", { id: patternId });
  clearAuto(p);
  if (!spec) return model;
  if ((kind === "kds41-17-00" && p.type !== "seismic") || (kind === "kds41-12-00" && p.type !== "wind")) throw new EditError("err.autoCode", { id: patternId });
  const stories = new Set((withStories(m).stories ?? []).map((s) => s.id));
  for (const st of [spec.top_story, spec.bottom_story]) if (st !== undefined && !stories.has(st)) throw new EditError("err.windStory", { id: st });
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

export function deleteLoadCase(m: Model, id: Id): Model {
  const users = combosUsing(m, "case", id);
  if (users.length) throw new EditError("err.caseInCombo", { id, list: users.join(", ") });
  const model = clone(m);
  model.load_cases = model.load_cases.filter((x) => x.id !== id);
  renameNotRun(model, id, null);
  return model;
}

/** The cases a run can leave out, in the order they run: load cases, the modal case, spectrum cases. */
export function runCaseIds(m: Model): Id[] {
  return [...m.load_cases.map((c) => c.id), ...(m.modal ? [m.modal.id] : []), ...(m.spectrum_cases ?? []).map((c) => c.id)];
}

/** A case renamed (or deleted: `id` null) in the list of cases not to run; changes `m` in place. */
export function renameNotRun(m: Model, oldId: Id, id: Id | null) {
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

/** The cases (of `runCaseIds`) that have results: load and spectrum cases among them, the modal case with modal results. */
export function finishedCases(m: Model, r: Results | null): Set<Id> {
  const ids = new Set<Id>();
  if (!r) return ids;
  for (const c of r.cases) if (!c.combination) ids.add(c.id);
  if (r.modal && m.modal) ids.add(m.modal.id);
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
 * What deleting the results of `ids` deletes: those cases, the spectrum cases with the modal case (they
 * are made from its modes), and every combination that uses one. `modal`: the modal results go too.
 */
export function resultsToDelete(m: Model, ids: Id[]): { ids: Set<Id>; modal: boolean } {
  const modal = m.modal !== undefined && ids.includes(m.modal.id);
  const cases = [...ids, ...(modal ? (m.spectrum_cases ?? []).map((c) => c.id) : [])];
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
 * Adds or edits a load combination. Renaming updates the combinations that use it. Every part must
 * exist, scale factors must be numbers, and a combination may not contain itself.
 */
export function upsertCombination(m: Model, oldId: Id | null, combo: LoadCombination): Model {
  checkNewId(caseAndComboIds(m), oldId, combo.id, "combo");
  if (!combo.items.length) throw new EditError("err.comboEmpty");
  for (const it of combo.items) {
    const ok =
      it.case !== undefined
        ? m.load_cases.some((c) => c.id === it.case) || (m.spectrum_cases ?? []).some((c) => c.id === it.case)
        : m.load_combinations.some((c) => c.id === it.combo);
    if (!ok) throw new EditError("err.comboUnknownPart", { id: (it.case ?? it.combo)! });
    if (!Number.isFinite(it.scale)) throw new EditError("err.comboScale");
  }
  const model = clone(m);
  const clean: LoadCombination = { id: combo.id, type: combo.type, items: combo.items.map((it) => ({ ...it })) };
  const i = oldId === null ? -1 : model.load_combinations.findIndex((x) => x.id === oldId);
  if (i >= 0) model.load_combinations[i] = clean;
  else model.load_combinations.push(clean);
  if (oldId !== null && oldId !== combo.id) {
    for (const k of model.load_combinations) for (const it of k.items) if (it.combo === oldId) it.combo = combo.id;
  }
  // No loops: walk down from the edited combination.
  const byId = new Map(model.load_combinations.map((k) => [k.id, k]));
  const reaches = (from: Id, seen: Set<Id>): boolean =>
    (byId.get(from)?.items ?? []).some((it) => it.combo !== undefined && (it.combo === combo.id || (!seen.has(it.combo) && (seen.add(it.combo), reaches(it.combo, seen)))));
  if (reaches(combo.id, new Set())) throw new EditError("err.comboLoop", { id: combo.id });
  return model;
}

export function deleteCombination(m: Model, id: Id): Model {
  const users = combosUsing(m, "combo", id);
  if (users.length) throw new EditError("err.comboInCombo", { id, list: users.join(", ") });
  const model = clone(m);
  model.load_combinations = model.load_combinations.filter((x) => x.id !== id);
  return model;
}
