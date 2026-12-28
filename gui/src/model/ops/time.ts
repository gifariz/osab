// Edits of the time lists: time functions first; each checked as the solver
// checks the model (`solver/src/check/history.rs`), names unique in their list, renames followed into what names
// them, and a deletion refused while something uses it.

import { firstModal, isModal, massSourceIds, massSources, modalCases, sameMassSource } from "../caseSet";
import { areaHasWallReinforcement } from "../monitors";
import { stagedHistorySource } from "../stages";
import { asWritten, listAsWritten } from "../readBack";
import { sineFields } from "../records";
import { frameHasFiberAndMomentHinges, rayleighHasStiffnessPart } from "../hingeLibrary";
import type { BucklingCase, ComboItem, EnvelopeKind, GroundMotion, HistoryCase, HistoryLoad, Id, ModalDamping, Model, ProportionalDamping, RayleighDamping, RecordSet, TimeFunction } from "../types";
import { caseAndComboIds, combosUsing, isLargeCase, multiStepPattern, renameNotRun, upsertCombination } from "./cases";
import { EditError, checkNewId, clone } from "./shared";

/** The time functions' names. */
export const timeFunctionIds = (m: Pick<Model, "time_functions">): Id[] => (m.time_functions ?? []).map((f) => f.id);

/** What names a time function: ground motions (either component) and history case loads. */
export function functionUsers(m: Model, id: Id): Id[] {
  return [
    ...(m.ground_motions ?? []).filter((g) => g.h1 === id || g.h2 === id).map((g) => g.id),
    ...(m.history_cases ?? []).filter((c) => c.loads.some((l) => l.function === id)).map((c) => c.id),
  ];
}

const finite = (v: unknown) => typeof v === "number" && Number.isFinite(v);

/**
 * A function's own fields, as the solver checks them: exactly one of values, points or a record file (whose copy
 * is in values or points as its columns say); the step where values are at equal steps; numbers; points' times
 * never going back; a whole count of 1 or more.
 */
export function checkTimeFunction(f: TimeFunction) {
  const id = f.id;
  const hasValues = !!f.values?.length;
  const hasPoints = !!f.points?.length;
  // A sine wave: nothing else, its numbers in range (the solver's checks).
  if (f.sine) {
    if (hasValues || hasPoints || f.file !== undefined || f.dt !== undefined || f.skip || f.columns !== undefined || f.count !== undefined)
      throw new EditError("err.tfOne", { id });
    const s = sineFields(f.sine);
    if (!(finite(s.period) && s.period > 0 && finite(s.cycles) && s.cycles > 0)) throw new EditError("err.tfSinePositive", { id });
    if (!(Number.isInteger(s.steps_per_cycle) && s.steps_per_cycle >= 8)) throw new EditError("err.tfSineSteps", { id });
    if (!(finite(s.amplitude) && finite(s.phase) && finite(s.start) && finite(s.ramp_cycles) && s.ramp_cycles >= 0))
      throw new EditError("err.tfSineNumbers", { id });
    return;
  }
  let equal: boolean;
  if (f.file !== undefined) {
    const p = f.file;
    if (!p || p.includes("\\") || p.startsWith("/") || p.includes(":")) throw new EditError("err.tfPath", { id });
    if (f.columns === undefined) throw new EditError("err.tfColumns", { id });
    if (f.columns === "values" && hasPoints) throw new EditError("err.tfCopy", { id });
    if (f.columns === "time-value" && hasValues) throw new EditError("err.tfCopy", { id });
    equal = f.columns === "values";
  } else {
    if (f.skip || f.columns !== undefined || f.count !== undefined) throw new EditError("err.tfFileFields", { id });
    if (hasValues === hasPoints) throw new EditError("err.tfOne", { id });
    equal = hasValues;
  }
  if (equal && !(finite(f.dt) && f.dt! > 0)) throw new EditError("err.tfDt", { id });
  if (!equal && f.dt !== undefined) throw new EditError("err.tfDtPoints", { id });
  if ((f.values ?? []).some((v) => !finite(v)) || (f.points ?? []).some((p) => !finite(p[0]) || !finite(p[1]))) throw new EditError("err.tfNumbers", { id });
  if ((f.points ?? []).some((p, i, all) => i > 0 && p[0] < all[i - 1][0])) throw new EditError("err.tfBack", { id });
  if (f.skip !== undefined && !(Number.isInteger(f.skip) && f.skip >= 0)) throw new EditError("err.tfSkip", { id });
  if (f.count !== undefined && !(Number.isInteger(f.count) && f.count >= 1)) throw new EditError("err.tfCount", { id });
}

/** A function as kept: the fields it has, a skip of 0 left out, empty copies left out. */
function cleanFunction(f: TimeFunction, id: Id): TimeFunction {
  const out: TimeFunction = { id };
  if (f.dt !== undefined) out.dt = f.dt;
  if (f.values?.length) out.values = [...f.values];
  if (f.points?.length) out.points = f.points.map((p) => [p[0], p[1]]);
  if (f.file !== undefined) out.file = f.file;
  if (f.skip) out.skip = f.skip;
  if (f.columns !== undefined) out.columns = f.columns;
  if (f.count !== undefined) out.count = f.count;
  if (f.sine) out.sine = { ...sineFields(f.sine) };
  return out;
}

/** Adds (`oldId` null, at the end) or edits a time function; a rename follows into the motions and history loads. */
export function setTimeFunction(m: Model, oldId: Id | null, f: TimeFunction): Model {
  const id = String(f.id ?? "").trim();
  const ids = timeFunctionIds(m);
  checkNewId(ids, oldId, id, "timeFunction");
  if (oldId !== null && !ids.includes(oldId)) throw new EditError("err.unknownTimeFunction", { id: oldId });
  const clean = cleanFunction(f, id);
  checkTimeFunction(clean);
  const model = clone(m);
  const list = [...(model.time_functions ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.time_functions = list;
  if (oldId !== null && oldId !== id) {
    for (const g of model.ground_motions ?? []) {
      if (g.h1 === oldId) g.h1 = id;
      if (g.h2 === oldId) g.h2 = id;
    }
    for (const c of model.history_cases ?? []) for (const l of c.loads) if (l.function === oldId) l.function = id;
  }
  return model;
}

/** Deletes a time function; refused while a ground motion or a history case uses it. */
export function deleteTimeFunction(m: Model, id: Id): Model {
  if (!timeFunctionIds(m).includes(id)) throw new EditError("err.unknownTimeFunction", { id });
  const users = functionUsers(m, id);
  if (users.length) throw new EditError("err.timeFunctionInUse", { id, list: users.join(", ") });
  const model = clone(m);
  const list = (model.time_functions ?? []).filter((f) => f.id !== id);
  if (list.length) model.time_functions = list;
  else delete model.time_functions;
  return model;
}

// ---- History cases and buckling cases ----

const ENVELOPE_KINDS: readonly EnvelopeKind[] = ["primary", "frames", "shells", "stories", "piers", "components"];

/** Checks proportional (Rayleigh) damping (the solver's `check_proportional`). */
function checkProportional(id: Id, p: ProportionalDamping) {
  const ratioOk = (r: number) => finite(r) && r >= 0;
  const direct = p.mass !== undefined || p.stiffness !== undefined;
  const fitted = p.ratios !== undefined || p.periods !== undefined || p.frequencies !== undefined;
  let ok = false;
  if (direct && !fitted) ok = [p.mass, p.stiffness].every((c) => c === undefined || (finite(c) && c >= 0));
  if (fitted && !direct) {
    const at = (p.periods === undefined) !== (p.frequencies === undefined) ? (p.periods ?? p.frequencies) : undefined;
    ok = !!at && !!p.ratios && at.every((a) => finite(a) && a > 0) && at[0] !== at[1] && p.ratios.every(ratioOk);
  }
  if (!ok) throw new EditError("err.hcProportional", { id });
}

/** Exactly one damping form, ratios 0 or more, tables above 0 and increasing, overrides by mode from 1, optional max_frequency > 0 (direct only). */
function checkDamping(id: Id, d: ModalDamping, isDirect: boolean) {
  if (d.max_frequency !== undefined) {
    if (!isDirect) throw new EditError("err.hcMaxFreqDirectOnly", { id });
    if (!(finite(d.max_frequency) && d.max_frequency > 0)) throw new EditError("err.hcMaxFreqPositive", { id });
  }
  const forms = Number(d.ratio !== undefined) + Number(!!d.by_period?.length) + Number(!!d.by_frequency?.length) + Number(d.proportional !== undefined);
  if (forms !== 1) throw new EditError("err.hcDampingForm", { id });
  const ratioOk = (r: number) => finite(r) && r >= 0;
  if (d.ratio !== undefined && !ratioOk(d.ratio)) throw new EditError("err.hcDampingRatio", { id });
  for (const table of [d.by_period ?? [], d.by_frequency ?? []]) {
    if (table.some((p, i) => !(finite(p[0]) && p[0] > 0 && ratioOk(p[1])) || (i > 0 && p[0] <= table[i - 1][0]))) throw new EditError("err.hcDampingTable", { id });
  }
  if (d.proportional) checkProportional(id, d.proportional);
  if ((d.overrides ?? []).some((o) => !(Number.isInteger(o.mode) && o.mode >= 1) || !ratioOk(o.ratio))) throw new EditError("err.hcOverride", { id });
}

/** Checks Rayleigh damping on a direct history (mirrors solver/src/check/history.rs::check_rayleigh_damping). */
function checkRayleighDamping(id: Id, r: RayleighDamping, c: HistoryCase) {
  if (r.period_ratios !== undefined) {
    if (r.periods !== undefined || r.frequencies !== undefined || r.mass !== undefined || r.stiffness !== undefined) {
      throw new EditError("err.hcPeriodRatiosConflict", { id });
    }
    if (r.ratios === undefined) {
      throw new EditError("err.hcPeriodRatiosNeedsRatios", { id });
    }
    const [r1, r2] = r.period_ratios;
    if (!(finite(r1) && finite(r2) && r1 > 0 && r2 > 0 && r1 !== r2)) {
      throw new EditError("err.hcPeriodRatiosValues", { id });
    }
    const [z1, z2] = r.ratios;
    if (!(finite(z1) && z1 >= 0 && finite(z2) && z2 >= 0)) {
      throw new EditError("err.hcPeriodRatiosRatios", { id });
    }
    if (r.mode !== undefined && !(Number.isInteger(r.mode) && r.mode >= 1)) {
      throw new EditError("err.hcPeriodRatiosMode", { id });
    }
    if (c.modal === undefined || c.modal === "") {
      throw new EditError("err.hcPeriodRatiosNeedsModal", { id });
    }
    return;
  }
  if (r.mode !== undefined) {
    throw new EditError("err.hcModeNeedsPeriodRatios", { id });
  }
  checkProportional(id, r);
}

function massSourceLabel(m: Model, id: Id | undefined): string {
  if (id !== undefined) return id;
  return massSources(m)[0]?.id ?? "default";
}

const hasPDeltaLoads = (m: Model): boolean =>
  m.p_delta?.method === "loads" && (m.p_delta.loads?.length ?? 0) > 0;

/**
 * The history cases in an order where each history comes after any history it continues: the first history
 * whose continued history is already placed goes next, so cases that continue nothing (or a static case) keep
 * their order and nothing moves that need not move. A loop of histories is refused.
 */
export function orderHistoryCases(cases: HistoryCase[]): HistoryCase[] {
  const ids = new Set(cases.map((c) => c.id));
  const placed = new Set<Id>();
  const rest = [...cases];
  const out: HistoryCase[] = [];
  while (rest.length) {
    const k = rest.findIndex((c) => {
      const named = c.continue_from;
      return named === undefined || !ids.has(named) || placed.has(named);
    });
    if (k < 0) throw new EditError("err.namedLoop", { list: rest.map((c) => c.id).join(", ") });
    const [c] = rest.splice(k, 1);
    placed.add(c.id);
    out.push(c);
  }
  return out;
}

/**
 * The history cases a direct history may continue from: the model's nonlinear direct histories other than `id`
 * and those that (through their own `continue_from`) continue it.
 */
export function namableHistories(m: Model, id: Id | null): Id[] {
  const list = m.history_cases ?? [];
  const byId = new Map(list.map((c) => [c.id, c]));
  const dependsOn = (c: HistoryCase, target: Id): boolean => {
    const seen = new Set<Id>();
    for (let x: HistoryCase | undefined = c; x; ) {
      const named = x.continue_from;
      if (named === undefined || seen.has(named)) return false;
      if (named === target) return true;
      seen.add(named);
      x = byId.get(named);
    }
    return false;
  };
  return list
    .filter((c) => c.type === "direct" && c.nonlinear === true && c.id !== id && (id === null || !dependsOn(c, id)))
    .map((c) => c.id);
}

/** Whether the model has at least one link whose link property carries a nonlinear law. */
export function modelHasNonlinearLink(m: Pick<Model, "links" | "link_properties">): boolean {
  const byId = new Map((m.link_properties ?? []).map((p) => [p.id, p]));
  return m.links.some((l) => {
    const p = l.property !== undefined ? byId.get(l.property) : undefined;
    return !!p?.nonlinear && Object.keys(p.nonlinear).length > 0;
  });
}

/** First non-link nonlinearity that a fast modal history refuses, in the solver's exact order (`solver/src/check/fast_history.rs`). */
function checkFastModalModel(m: Model, id: Id) {
  for (const a of m.areas) {
    if (areaHasWallReinforcement(m, a)) throw new EditError("err.hcFastFiberWall", { id, object: a.id });
  }
  for (const f of m.frames) {
    if ((f.hinges?.length ?? 0) > 0) throw new EditError("err.hcFastFrameHinges", { id, object: f.id });
  }
  for (const sp of m.springs ?? []) {
    if (sp.one_sided && Object.keys(sp.one_sided).length > 0) {
      throw new EditError("err.hcFastJointSpring", { id, object: sp.node });
    }
  }
  const areaSpringProps = new Map((m.area_spring_props ?? []).map((p) => [p.id, p]));
  for (const a of m.areas) {
    const sp = a.area_spring !== undefined ? areaSpringProps.get(a.area_spring) : undefined;
    if (sp?.one_sided && Object.keys(sp.one_sided).length > 0) {
      throw new EditError("err.hcFastAreaSpring", { id, object: a.id });
    }
  }
  const lineSpringProps = new Map((m.line_spring_props ?? []).map((p) => [p.id, p]));
  for (const f of m.frames) {
    const sp = f.line_spring !== undefined ? lineSpringProps.get(f.line_spring) : undefined;
    if (sp?.one_sided && Object.keys(sp.one_sided).length > 0) {
      throw new EditError("err.hcFastLineSpring", { id, object: f.id });
    }
  }
  const linkProps = new Map((m.link_properties ?? []).map((p) => [p.id, p]));
  for (const l of m.links) {
    const p = l.property !== undefined ? (linkProps.get(l.property) as (typeof m.link_properties extends (infer T)[] | undefined ? T : never) & { fiber_hinge?: unknown }) : undefined;
    if (p?.fiber_hinge !== undefined) {
      throw new EditError("err.hcFastFiberHingeLink", { id, object: l.id });
    }
  }
  if (!modelHasNonlinearLink(m)) {
    throw new EditError("err.hcFastNoLinkLaw", { id });
  }
}

/**
 * A history case's checks, as the solver's `check_history_case`: modal or direct fields, start case,
 * P-Delta, integration, substeps, tolerance, mass source, modal case and its mass source, loads, output grid,
 * damping, envelopes and snapshots.
 */
export function checkHistoryCase(m: Model, c: HistoryCase, raw?: Pick<HistoryCase, "geometry" | "first_value">) {
  const id = c.id;
  const isDirect = c.type === "direct";
  const isNl = isDirect && c.nonlinear === true;
  const isFast = !isDirect && c.nonlinear === true;
  const rawFirstValue = raw !== undefined ? raw.first_value : c.first_value;
  const rawGeometry = raw !== undefined ? raw.geometry : c.geometry;
  if ((rawGeometry as string | undefined) === "large") {
    throw new EditError("err.hcLargeGeometry", { id });
  }

  if (!isDirect) {
    for (const [present, field] of [
      [c.factor !== undefined, "factor"],
      [c.iterations !== undefined, "iterations"],
      [c.line_search !== undefined, "line_search"],
      [c.on_no_balance !== undefined, "on_no_balance"],
      [rawFirstValue !== undefined, "first_value"],
    ] as const) {
      if (present) throw new EditError("err.hcDirectOnlyField", { id, field });
    }
    if (!isFast) {
      if (c.substeps !== undefined) throw new EditError("err.hcFieldNeedsNonlinear", { id, field: "substeps" });
      if (c.tolerance !== undefined) throw new EditError("err.hcFieldNeedsNonlinear", { id, field: "tolerance" });
      if (c.method !== undefined) throw new EditError("err.hcFieldNeedsNonlinear", { id, field: "method" });
    } else {
      if (c.method !== undefined && c.method !== "fast") {
        throw new EditError("err.hcFastMethodUnknown", { id, value: String(c.method) });
      }
      if (c.tolerance !== undefined && !(finite(c.tolerance) && c.tolerance > 0)) {
        throw new EditError("err.hcTolerance", { id });
      }
      if (c.start === "periodic") throw new EditError("err.hcFastPeriodic", { id });
      checkFastModalModel(m, id);
    }
  }

  if (isDirect) {
    if (c.method !== undefined) throw new EditError("err.hcMethodFastOnly", { id });
    if (c.start === "periodic") throw new EditError("err.hcDirectPeriodic", { id });
    if (c.mass_source !== undefined && !massSourceIds(m).includes(c.mass_source)) {
      throw new EditError("err.unknownMassSource", { id: c.mass_source });
    }
    let continuesHistory = false;
    if (c.continue_from !== undefined) {
      const histories = m.history_cases ?? [];
      const prevIdx = histories.findIndex((x) => x.id === c.continue_from);
      if (prevIdx >= 0) {
        const prev = histories[prevIdx];
        if (prev.type !== "direct" || prev.nonlinear !== true) {
          throw new EditError("err.hcContinueHistoryNotNonlinear", { id, name: c.continue_from });
        }
        const myIdx = histories.findIndex((x) => x.id === id);
        if (myIdx >= 0 && prevIdx >= myIdx) {
          throw new EditError("err.hcContinueHistoryOrder", { id, name: c.continue_from });
        }
        if (!isNl) throw new EditError("err.hcContinueNeedsNonlinear", { id });
        if (rawGeometry !== undefined && rawGeometry !== prev.geometry) {
          throw new EditError("err.hcContinueHistoryGeometry", { id, name: c.continue_from });
        }
        continuesHistory = true;
      } else {
        const target = m.load_cases.find((x) => x.id === c.continue_from && x.nonlinear !== undefined);
        if (!target) {
          throw new EditError("err.hcContinueNotNonlinear", { id, name: c.continue_from });
        }
        if (isLargeCase(target)) {
          throw new EditError("err.hcContinueLarge", { id, name: c.continue_from });
        }
        if (!isNl) throw new EditError("err.hcContinueNeedsNonlinear", { id });
      }
    }
    if (rawFirstValue !== undefined) {
      if (rawFirstValue !== "balanced" && rawFirstValue !== "applied") {
        throw new EditError("err.hcFirstValue", { id, value: String(rawFirstValue) });
      }
      if (!continuesHistory) {
        throw new EditError("err.hcFirstValueNeedsHistory", { id });
      }
    }
    if (c.geometry === "p-delta" && (!isNl || (c.continue_from === undefined && !hasPDeltaLoads(m)))) {
      throw new EditError("err.hcPdeltaNeedsStart", { id });
    }
    if (c.integration !== undefined) {
      if (c.integration.method === "newmark") {
        if (c.integration.gamma !== undefined && !(finite(c.integration.gamma) && c.integration.gamma >= 0.5)) {
          throw new EditError("err.hcNewmarkGamma", { id });
        }
        if (c.integration.beta !== undefined && !(finite(c.integration.beta) && c.integration.beta > 0)) {
          throw new EditError("err.hcNewmarkBeta", { id });
        }
      } else if (c.integration.method === "hht") {
        const a = c.integration.alpha;
        if (!(finite(a) && a >= -1 / 3 - 1e-12 && a <= 0)) {
          throw new EditError("err.hcAlpha", { id });
        }
      }
    }
    if (c.tolerance !== undefined && !(finite(c.tolerance) && c.tolerance > 0)) {
      throw new EditError("err.hcTolerance", { id });
    }
    if (c.iterations !== undefined && (c.iterations as { constant?: unknown }).constant !== undefined) {
      throw new EditError("err.hcIterationsConstant", { id });
    }
    if (!isNl) {
      for (const [present, field] of [
        [c.factor !== undefined, "factor"],
        [c.iterations !== undefined, "iterations"],
        [c.line_search !== undefined, "line_search"],
        [c.on_no_balance !== undefined, "on_no_balance"],
      ] as const) {
        if (present) throw new EditError("err.hcControlNeedsNonlinear", { id, field });
      }
    } else {
      if (c.factor !== undefined && c.factor !== "exact" && c.factor !== "kept") {
        throw new EditError("err.hcFactor", { id, value: String(c.factor) });
      }
      if (c.iterations !== undefined) {
        const it = c.iterations;
        for (const key of ["newton", "stall"] as const) {
          const v = it[key];
          if (v === undefined) continue;
          if (key === "stall" && v === "off") continue;
          if (!(typeof v === "number" && Number.isInteger(v) && v >= 1)) {
            throw new EditError("err.hcIterationsPositive", { id, field: `iterations.${key}` });
          }
        }
      }
      if (c.line_search !== undefined) {
        const ls = c.line_search;
        if (ls.trials !== undefined && !(Number.isInteger(ls.trials) && ls.trials >= 1)) {
          throw new EditError("err.hcLineSearchTrials", { id });
        }
        if ((ls.tolerance as unknown) === "off") {
          throw new EditError("err.hcLineSearchOff", { id });
        }
        if (ls.tolerance !== undefined && !(finite(ls.tolerance) && ls.tolerance > 0 && ls.tolerance < 1)) {
          throw new EditError("err.hcLineSearchTolerance", { id });
        }
      }
      if (c.on_no_balance !== undefined) {
        const nb = c.on_no_balance;
        if (nb !== "stop") {
          if (typeof nb !== "object" || nb === null || nb.action !== "carry") {
            throw new EditError("err.hcOnNoBalanceShape", { id });
          }
          if (!(finite(nb.limit) && nb.limit > 0)) {
            throw new EditError("err.hcOnNoBalanceLimit", { id });
          }
          if (!(Number.isInteger(nb.in_a_row) && nb.in_a_row >= 1)) {
            throw new EditError("err.hcOnNoBalanceInARow", { id });
          }
        }
      }
    }
  }

  const usesModal = !isDirect || c.modal !== undefined || c.damping?.modal !== undefined || c.damping?.rayleigh?.period_ratios !== undefined;
  if (usesModal) {
    const mc = c.modal !== undefined ? modalCases(m).find((x) => x.id === c.modal) : firstModal(m);
    if (!mc) throw new EditError(c.modal !== undefined ? "err.unknownModal" : "err.hcNoModal", { id: c.modal ?? id });
    if (isDirect && !sameMassSource(m, mc.mass_source, c.mass_source)) {
      throw new EditError("err.hcModalMassSource", {
        id,
        modal: mc.id,
        modalSource: massSourceLabel(m, mc.mass_source),
        caseSource: massSourceLabel(m, c.mass_source),
      });
    }
    if (mc.stiffness_from !== undefined) {
      const target = m.load_cases.find((x) => x.id === mc.stiffness_from);
      if (target?.cracked) {
        throw new EditError("err.historyModalCracked", { id, mc: mc.id, cr: target.id });
      }
      if (target?.nonlinear && !isDirect) {
        throw new EditError("err.modalUsedByHistoryNl", { id: mc.id, list: id, named: target.id });
      }
    }
    if (isDirect) {
      const stagedSrc = stagedHistorySource(m, id);
      if (stagedSrc !== undefined && mc.stiffness_from !== stagedSrc) {
        throw new EditError("err.hcStagedModalEnd", { id, modal: mc.id, source: stagedSrc });
      }
    }
  }

  if (!c.loads.length) throw new EditError("err.hcNoLoads", { id });
  const fns = timeFunctionIds(m);
  for (const l of c.loads) {
    const kinds = Number(l.motion !== undefined) + Number(l.dir !== undefined) + Number(l.pattern !== undefined);
    if (kinds !== 1) throw new EditError("err.hcLoadKind", { id });
    if (l.motion !== undefined) {
      if (!(m.ground_motions ?? []).some((g) => g.id === l.motion)) throw new EditError("err.hcUnknownMotion", { id, name: l.motion });
      if (l.function !== undefined) throw new EditError("err.hcMotionFunction", { id });
    } else {
      if (l.pattern !== undefined && !m.load_patterns.some((p) => p.id === l.pattern)) throw new EditError("err.unknownPattern", { id: l.pattern });
      if (l.function === undefined) throw new EditError("err.hcNeedsFunction", { id });
      if (!fns.includes(l.function)) throw new EditError("err.unknownTimeFunction", { id: l.function });
    }
    if (![l.scale ?? 1, l.angle ?? 0, l.arrival ?? 0].every(finite)) throw new EditError("err.hcLoadNumbers", { id });
    if (!(finite(l.time_factor ?? 1) && (l.time_factor ?? 1) > 0)) throw new EditError("err.hcTimeFactor", { id });
  }
  if (!(Number.isInteger(c.steps?.count) && c.steps.count >= 1 && finite(c.steps.dt) && c.steps.dt > 0)) throw new EditError("err.hcSteps", { id });

  if ((isDirect || isFast) && c.substeps !== undefined) {
    const max = c.substeps.max;
    const min = c.substeps.min;
    if (max !== undefined && !(finite(max) && max > 0)) {
      throw new EditError("err.hcSubstepsOrder", { id });
    }
    const effMax = max ?? c.steps.dt;
    if (min !== undefined && !(finite(min) && min > 0 && min <= effMax)) {
      throw new EditError("err.hcSubstepsOrder", { id });
    }
  }

  if (!isDirect && c.damping?.rayleigh) {
    if (c.damping.rayleigh.period_ratios !== undefined || c.damping.rayleigh.mode !== undefined) {
      throw new EditError("err.hcPeriodRatiosDirectOnly", { id });
    }
    throw new EditError("err.hcRayleighDirectOnly", { id });
  }
  if (isDirect && c.damping?.rayleigh) {
    checkRayleighDamping(id, c.damping.rayleigh, c);
    if (c.damping.rayleigh.hinges !== undefined) {
      const h = c.damping.rayleigh.hinges as string;
      if (h !== "undamped" && h !== "initial" && h !== "member") {
        throw new EditError("err.hcHingeDamping", { id, value: h });
      }
    }
    const hingeChoice = c.damping.rayleigh.hinges ?? "initial";
    if ((hingeChoice === "initial" || hingeChoice === "member") && rayleighHasStiffnessPart(c.damping.rayleigh)) {
      const bad = m.frames.find((f) => f.hinges?.length && frameHasFiberAndMomentHinges(m, f.hinges));
      if (bad) throw new EditError("err.hingeDampFiberAndMoment", { id: bad.id });
    }
  }
  if (c.damping?.modal) checkDamping(id, c.damping.modal, isDirect);

  if (!isDirect && c.output?.envelopes !== undefined) {
    throw new EditError("err.hcOutputDirectOnly", { id });
  }
  if (isDirect && c.output?.envelopes !== undefined) {
    for (const env of c.output.envelopes) {
      if (!ENVELOPE_KINDS.includes(env)) throw new EditError("err.hcEnvelope", { id, env });
    }
  }

  const s = c.output?.snapshots;
  if (s) {
    const unknown = (s.at_peak_of ?? []).find((x) => !(m.monitors ?? []).some((mon) => mon.id === x));
    if (unknown !== undefined) throw new EditError("err.hcSnapshotMonitor", { id, name: unknown });
    if ((s.times ?? []).some((t) => !(finite(t) && t >= 0))) throw new EditError("err.hcSnapshotTimes", { id });
  }
}

/** A load as kept: its kind's fields, the defaults (scale 1, angle 0, arrival 0, time factor 1) left out. */
function cleanLoad(l: HistoryLoad): HistoryLoad {
  const out: HistoryLoad = {};
  if (l.motion !== undefined) out.motion = l.motion;
  if (l.dir !== undefined) out.dir = l.dir;
  if (l.pattern !== undefined) out.pattern = l.pattern;
  if (l.function !== undefined) out.function = l.function;
  if (l.scale !== undefined && l.scale !== 1) out.scale = l.scale;
  if (l.angle) out.angle = l.angle;
  if (l.arrival) out.arrival = l.arrival;
  if (l.time_factor !== undefined && l.time_factor !== 1) out.time_factor = l.time_factor;
  return out;
}

function cleanProportional(p: ProportionalDamping): ProportionalDamping {
  const out: ProportionalDamping = {};
  if (p.mass !== undefined) out.mass = p.mass;
  if (p.stiffness !== undefined) out.stiffness = p.stiffness;
  if (p.periods !== undefined) out.periods = [p.periods[0], p.periods[1]];
  if (p.frequencies !== undefined) out.frequencies = [p.frequencies[0], p.frequencies[1]];
  if (p.ratios !== undefined) out.ratios = [p.ratios[0], p.ratios[1]];
  return out;
}

function cleanModalDamping(d: ModalDamping): ModalDamping {
  const modal: ModalDamping = {};
  if (d.ratio !== undefined) modal.ratio = d.ratio;
  if (d.by_period?.length) modal.by_period = d.by_period.map((p) => [p[0], p[1]]);
  if (d.by_frequency?.length) modal.by_frequency = d.by_frequency.map((p) => [p[0], p[1]]);
  if (d.proportional) modal.proportional = cleanProportional(d.proportional);
  if (d.overrides?.length) modal.overrides = d.overrides.map((o) => ({ mode: o.mode, ratio: o.ratio }));
  if (d.max_frequency !== undefined) modal.max_frequency = d.max_frequency;
  return modal;
}

/** A history case as kept: starts from `c` so unshown/unknown fields survive; defaults and empty lists left out. */
function cleanHistory(c: HistoryCase, id: Id): HistoryCase {
  const out = clone(c);
  const isDirect = c.type === "direct";
  out.id = id;
  out.type = isDirect ? "direct" : "modal";
  out.loads = c.loads.map(cleanLoad);
  out.steps = { count: c.steps.count, dt: c.steps.dt };

  if (c.modal !== undefined && c.modal !== "") out.modal = c.modal;
  else delete out.modal;

  if (!isDirect) {
    if (c.start === "periodic") out.start = "periodic";
    else delete out.start;
    if (c.nonlinear === true) out.nonlinear = true;
    else delete out.nonlinear;
    if (c.method !== undefined && c.method !== "") out.method = c.method;
    else delete out.method;
    if (c.substeps && (c.substeps.max !== undefined || c.substeps.min !== undefined)) {
      out.substeps = { ...(c.substeps.max !== undefined ? { max: c.substeps.max } : {}), ...(c.substeps.min !== undefined ? { min: c.substeps.min } : {}) };
    } else {
      delete out.substeps;
    }
    if (c.tolerance !== undefined) out.tolerance = c.tolerance;
    else delete out.tolerance;
    delete out.continue_from;
    delete out.geometry;
    delete out.first_value;
    delete out.mass_source;
    delete out.integration;
  } else {
    if (c.start === "periodic") out.start = "periodic";
    else delete out.start;
    if (c.nonlinear === true) out.nonlinear = true;
    else delete out.nonlinear;
    if (c.continue_from !== undefined && c.continue_from !== "") out.continue_from = c.continue_from;
    else delete out.continue_from;
    if (c.geometry === "p-delta") out.geometry = "p-delta";
    else delete out.geometry;
    if (c.first_value === "applied") out.first_value = "applied";
    else delete out.first_value;
    if (c.mass_source !== undefined && c.mass_source !== "") out.mass_source = c.mass_source;
    else delete out.mass_source;

    if (c.integration) {
      if (c.integration.method === "hht") {
        out.integration = { method: "hht", alpha: c.integration.alpha };
      } else {
        const g = c.integration.gamma;
        const b = c.integration.beta;
        const gDiff = g !== undefined && g !== 0.5;
        const bDiff = b !== undefined && b !== 0.25;
        if (gDiff || bDiff) {
          out.integration = { method: "newmark", ...(gDiff ? { gamma: g } : {}), ...(bDiff ? { beta: b } : {}) };
        } else {
          delete out.integration;
        }
      }
    } else {
      delete out.integration;
    }

    if (c.substeps && (c.substeps.max !== undefined || c.substeps.min !== undefined)) {
      out.substeps = { ...(c.substeps.max !== undefined ? { max: c.substeps.max } : {}), ...(c.substeps.min !== undefined ? { min: c.substeps.min } : {}) };
    } else {
      delete out.substeps;
    }

    if (c.tolerance !== undefined) out.tolerance = c.tolerance;
    else delete out.tolerance;

    if (c.factor !== undefined) out.factor = c.factor;
    else delete out.factor;

    if (c.iterations !== undefined) {
      const srcIt = c.iterations as Record<string, unknown>;
      const it: Record<string, unknown> = {};
      if (srcIt.constant !== undefined) it.constant = srcIt.constant;
      if (c.iterations.newton !== undefined) it.newton = c.iterations.newton;
      if (c.iterations.stall !== undefined) it.stall = c.iterations.stall;
      if (Object.keys(it).length > 0) out.iterations = it as HistoryCase["iterations"];
      else delete out.iterations;
    } else {
      delete out.iterations;
    }

    if (c.line_search !== undefined) {
      const ls: NonNullable<HistoryCase["line_search"]> = {};
      if (c.line_search.trials !== undefined) ls.trials = c.line_search.trials;
      if (c.line_search.tolerance !== undefined) ls.tolerance = c.line_search.tolerance;
      if (Object.keys(ls).length > 0) out.line_search = ls;
      else delete out.line_search;
    } else {
      delete out.line_search;
    }

    if (c.on_no_balance !== undefined) {
      out.on_no_balance =
        c.on_no_balance === "stop"
          ? "stop"
          : typeof c.on_no_balance === "object" && c.on_no_balance !== null
            ? { ...c.on_no_balance }
            : c.on_no_balance;
    } else {
      delete out.on_no_balance;
    }
  }

  const nextDamping: HistoryCase["damping"] = {};
  if (c.damping?.modal) nextDamping.modal = cleanModalDamping(c.damping.modal);
  if (c.damping?.rayleigh) {
    const src = c.damping.rayleigh;
    const r: RayleighDamping = cleanProportional(src);
    if (src.period_ratios !== undefined) r.period_ratios = [src.period_ratios[0], src.period_ratios[1]];
    if (src.mode !== undefined) r.mode = src.mode;
    if (src.fibers === "initial" || src.fibers === "tangent") r.fibers = src.fibers;
    if (src.hinges !== undefined && src.hinges !== "initial") {
      r.hinges = src.hinges;
    }
    nextDamping.rayleigh = r;
  }
  if (nextDamping.modal || nextDamping.rayleigh) out.damping = nextDamping;
  else delete out.damping;

  const nextOutput: NonNullable<HistoryCase["output"]> = c.output ? clone(c.output) : {};
  const s = c.output?.snapshots;
  if (s && (s.at_peak_of?.length || s.times?.length)) {
    nextOutput.snapshots = { ...(s.at_peak_of?.length ? { at_peak_of: [...s.at_peak_of] } : {}), ...(s.times?.length ? { times: [...s.times] } : {}) };
  } else {
    delete nextOutput.snapshots;
  }
  if (c.output?.envelopes !== undefined) {
    nextOutput.envelopes = [...c.output.envelopes];
  } else {
    delete nextOutput.envelopes;
  }
  if (Object.keys(nextOutput).length > 0) out.output = nextOutput;
  else delete out.output;

  return out;
}

function sameJsonValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== typeof b || a === null || b === null) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    return a.every((v, i) => sameJsonValue(v, b[i]));
  }
  if (typeof a === "object" && typeof b === "object") {
    const ka = Object.keys(a as Record<string, unknown>).filter((k) => (a as Record<string, unknown>)[k] !== undefined);
    const kb = Object.keys(b as Record<string, unknown>).filter((k) => (b as Record<string, unknown>)[k] !== undefined);
    if (ka.length !== kb.length) return false;
    return ka.every((k) => Object.prototype.hasOwnProperty.call(b, k) && sameJsonValue((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]));
  }
  return false;
}

/** Adds (`oldId` null) or edits a history case; its name is a case name; a rename follows into other histories, combinations and the cases not to run. */
export function setHistoryCase(m: Model, oldId: Id | null, c: HistoryCase): Model {
  const id = String(c.id ?? "").trim();
  checkNewId(caseAndComboIds(m), oldId, id, "case");
  if (isModal(m, id)) throw new EditError("err.modalName", { id });
  if (oldId !== null && !(m.history_cases ?? []).some((x) => x.id === oldId)) throw new EditError("err.unknownCase", { id: oldId });
  const clean = cleanHistory(c, id);

  const model = clone(m);
  const list = [...(model.history_cases ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) {
    clean.loads = listAsWritten<HistoryLoad>(list[i].loads, clean.loads, { scale: 1, angle: 0, arrival: 0, time_factor: 1 });
    list[i] = asWritten(list[i], clean, clean.type === "direct" ? { integration: { method: "newmark", gamma: 0.5, beta: 0.25 } } : {});
  }
  else list.push(clean);
  if (oldId !== null && oldId !== id) {
    for (const h of list) if (h.continue_from === oldId) h.continue_from = id;
    for (const k of model.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
    renameNotRun(model, oldId, id);
  }
  model.history_cases = orderHistoryCases(list);

  checkHistoryCase(model, clean, c);
  if (oldId !== null) {
    for (const dep of model.history_cases) {
      if (dep.id !== id && dep.continue_from === id) checkHistoryCase(model, dep);
    }
  }

  if (oldId !== null && oldId === id) {
    const existing = (m.history_cases ?? []).find((x) => x.id === oldId);
    const sameOrder =
      (m.history_cases ?? []).length === model.history_cases.length &&
      (m.history_cases ?? []).every((x, idx) => x.id === model.history_cases![idx].id);
    if (existing && sameOrder && sameJsonValue(existing, clean)) {
      return m;
    }
  }
  return model;
}

/** Deletes a history case; refused while another history or a combination uses it. */
export function deleteHistoryCase(m: Model, id: Id): Model {
  const dependents = (m.history_cases ?? []).filter((c) => c.id !== id && c.continue_from === id).map((c) => c.id);
  if (dependents.length) throw new EditError("err.caseInCase", { id, list: dependents.join(", ") });
  const users = combosUsing(m, "case", id);
  if (users.length) throw new EditError("err.caseInCombo", { id, list: users.join(", ") });
  const model = clone(m);
  const list = (model.history_cases ?? []).filter((c) => c.id !== id);
  if (list.length) model.history_cases = list;
  else delete model.history_cases;
  renameNotRun(model, id, null);
  return model;
}

/** Adds or edits a buckling case: loads, modes (whole, 1 or more), its start stiffness (the solver's checks). */
export function setBucklingCase(m: Model, oldId: Id | null, c: BucklingCase): Model {
  const id = String(c.id ?? "").trim();
  checkNewId(caseAndComboIds(m), oldId, id, "case");
  if (isModal(m, id)) throw new EditError("err.modalName", { id });
  if (!c.loads.length) throw new EditError("err.bkNoLoads", { id });
  for (const l of c.loads) {
    if (!m.load_patterns.some((p) => p.id === l.pattern)) throw new EditError("err.unknownPattern", { id: l.pattern });
    if (!finite(l.scale)) throw new EditError("err.caseScale");
  }
  const modes = c.modes ?? 6;
  if (!(Number.isInteger(modes) && modes >= 1)) throw new EditError("err.modes");
  if (c.stiffness_from !== undefined) {
    if (c.stiffness !== undefined) throw new EditError("err.modalStiffness", { id });
    const target = m.load_cases.find((x) => x.id === c.stiffness_from);
    if (!target || (!target.nonlinear && !target.cracked)) throw new EditError("err.bucklingStiffnessFrom", { id, named: c.stiffness_from });
    if (isLargeCase(target)) throw new EditError("err.bucklingStiffnessLarge", { id, named: c.stiffness_from });
    if (target.cracked) {
      const mp = multiStepPattern(m, target);
      if (mp !== undefined) throw new EditError("err.crackedMultiStepTarget", { id, named: c.stiffness_from, pattern: mp });
    }
  }
  const clean: BucklingCase = { id, loads: c.loads.map((l) => ({ pattern: l.pattern, scale: l.scale })), modes, ...(c.stiffness_from !== undefined ? { stiffness_from: c.stiffness_from } : {}), ...(c.stiffness === "unstressed" ? { stiffness: "unstressed" as const } : {}) };
  const model = clone(m);
  const list = [...(model.buckling_cases ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) {
    clean.loads = listAsWritten(list[i].loads, clean.loads, { scale: 1 });
    list[i] = asWritten(list[i], clean, { modes: 6 });
  }
  else list.push(clean);
  model.buckling_cases = list;
  if (oldId !== null && oldId !== id) renameNotRun(model, oldId, id);
  return model;
}

export function deleteBucklingCase(m: Model, id: Id): Model {
  const model = clone(m);
  const list = (model.buckling_cases ?? []).filter((c) => c.id !== id);
  if (list.length) model.buckling_cases = list;
  else delete model.buckling_cases;
  renameNotRun(model, id, null);
  return model;
}

// ---- Ground motions and record sets ----

/** The ground motions' names. */
export const motionIds = (m: Pick<Model, "ground_motions">): Id[] => (m.ground_motions ?? []).map((g) => g.id);

/** Adds or edits a ground motion: one or two functions, a unit above 0, a scale (the solver's checks); a rename follows into history loads and record sets. */
export function setGroundMotion(m: Model, oldId: Id | null, g: GroundMotion): Model {
  const id = String(g.id ?? "").trim();
  const ids = motionIds(m);
  checkNewId(ids, oldId, id, "groundMotion");
  if (oldId !== null && !ids.includes(oldId)) throw new EditError("err.unknownMotion", { id: oldId });
  const fns = timeFunctionIds(m);
  for (const f of [g.h1, ...(g.h2 !== undefined ? [g.h2] : [])]) if (!fns.includes(f)) throw new EditError("err.unknownTimeFunction", { id: f });
  const unit = g.unit ?? 1;
  const scale = g.scale ?? 1;
  if (!(finite(unit) && unit > 0)) throw new EditError("err.motionUnit", { id });
  if (!finite(scale)) throw new EditError("err.motionScale", { id });
  const clean: GroundMotion = { id, h1: g.h1, ...(g.h2 !== undefined ? { h2: g.h2 } : {}), ...(unit !== 1 ? { unit } : {}), ...(scale !== 1 ? { scale } : {}) };
  const model = clone(m);
  const list = [...(model.ground_motions ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = asWritten(list[i], clean, { unit: 1, scale: 1 });
  else list.push(clean);
  model.ground_motions = list;
  if (oldId !== null && oldId !== id) {
    for (const c of model.history_cases ?? []) for (const l of c.loads) if (l.motion === oldId) l.motion = id;
    for (const s of model.record_sets ?? []) s.motions = s.motions.map((x) => (x === oldId ? id : x));
  }
  return model;
}

/** Deletes a ground motion; refused while a history case or a record set uses it. */
export function deleteGroundMotion(m: Model, id: Id): Model {
  if (!motionIds(m).includes(id)) throw new EditError("err.unknownMotion", { id });
  const users = [...(m.history_cases ?? []).filter((c) => c.loads.some((l) => l.motion === id)), ...(m.record_sets ?? []).filter((s) => s.motions.includes(id))].map((x) => x.id);
  if (users.length) throw new EditError("err.motionInUse", { id, list: users.join(", ") });
  const model = clone(m);
  const list = (model.ground_motions ?? []).filter((g) => g.id !== id);
  if (list.length) model.ground_motions = list;
  else delete model.ground_motions;
  return model;
}

/** A record set's checks (the solver's): motions that exist, a spectrum function as target, numbers in range, a mean combination. */
function checkRecordSet(m: Model, s: RecordSet) {
  const id = s.id;
  if (!s.motions.length) throw new EditError("err.setNoMotions", { id });
  const unknown = s.motions.find((x) => !motionIds(m).includes(x));
  if (unknown !== undefined) throw new EditError("err.unknownMotion", { id: unknown });
  if (!(m.spectrum_functions ?? []).some((f) => f.id === s.target.function)) throw new EditError("err.unknownFunction", { id: s.target.function });
  if (!finite(s.target.scale) || !(finite(s.damping) && s.damping >= 0)) throw new EditError("err.setNumbers", { id });
  if (!(finite(s.periods[0]) && finite(s.periods[1]) && s.periods[0] > 0 && s.periods[1] > s.periods[0])) throw new EditError("err.setPeriods", { id });
  if (!(finite(s.ratio) && s.ratio > 0)) throw new EditError("err.setRatio", { id });
  if (s.mean !== undefined && !m.load_combinations.some((c) => c.id === s.mean && c.type === "mean")) throw new EditError("err.setMean", { id, name: s.mean });
}

/**
 * The acceptance checks over set `id`'s mean combination, when no other set has the same one: a check is over a record
 * set's mean, so the set and its mean stay while there are any.
 */
function keepMean(m: Model, id: Id, next: Id | undefined) {
  const mean = (m.record_sets ?? []).find((s) => s.id === id)?.mean;
  if (mean === undefined || mean === next || (m.record_sets ?? []).some((s) => s.id !== id && s.mean === mean)) return;
  const users = (m.acceptance?.checks ?? []).filter((c) => c.over === mean).map((c) => c.id);
  if (users.length) throw new EditError("err.setInUse", { id, mean, list: users.join(", ") });
}

/** Adds or edits a record set; every field written (the solver writes its defaults too). Its mean stays while a check is over it. */
export function setRecordSet(m: Model, oldId: Id | null, s: RecordSet): Model {
  const id = String(s.id ?? "").trim();
  const ids = (m.record_sets ?? []).map((x) => x.id);
  checkNewId(ids, oldId, id, "recordSet");
  if (oldId !== null && !ids.includes(oldId)) throw new EditError("err.unknownRecordSet", { id: oldId });
  const clean: RecordSet = { id, motions: [...s.motions], target: { function: s.target.function, scale: s.target.scale }, spectrum: s.spectrum, damping: s.damping, periods: [s.periods[0], s.periods[1]], ratio: s.ratio, ...(s.mean !== undefined ? { mean: s.mean } : {}) };
  checkRecordSet(m, clean);
  if (oldId !== null) keepMean(m, oldId, clean.mean);
  const model = clone(m);
  const list = [...(model.record_sets ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.record_sets = list;
  return model;
}

/** Deletes a record set; refused while an acceptance check is over its mean combination. */
export function deleteRecordSet(m: Model, id: Id): Model {
  keepMean(m, id, undefined);
  const model = clone(m);
  const list = (model.record_sets ?? []).filter((s) => s.id !== id);
  if (list.length) model.record_sets = list;
  else delete model.record_sets;
  return model;
}

/** The history cases that load one of these motions (a record set's records), in the model's order. */
export const casesOfMotions = (m: Model, motions: Id[]): Id[] => (m.history_cases ?? []).filter((c) => c.loads.some((l) => l.motion !== undefined && motions.includes(l.motion))).map((c) => c.id);

/**
 * A record set's combinations, made for the user: per history case a linear add of the gravity
 * case or combination (if any) and the case, named `<set>-<case>`; then the mean of those, named `mean`, with its
 * rule `of`; the set then names its mean. Combinations of these names are replaced. The acceptance checks over the set's
 * earlier mean are over the new one, unless another set has the earlier one too.
 */
export function makeSetCombinations(m: Model, a: { set: Id; gravity: Id | null; cases: Id[]; mean: Id; of: "peaks" | "extremes" }): Model {
  const s = (m.record_sets ?? []).find((x) => x.id === a.set);
  if (!s) throw new EditError("err.unknownRecordSet", { id: a.set });
  if (!a.cases.length) throw new EditError("err.setNoCases", { id: a.set });
  for (const c of a.cases) if (!(m.history_cases ?? []).some((x) => x.id === c)) throw new EditError("err.unknownCase", { id: c });
  const gravity = a.gravity === null ? null : m.load_combinations.some((c) => c.id === a.gravity) ? { combo: a.gravity, scale: 1 } : { case: a.gravity, scale: 1 };
  if (gravity && gravity.case !== undefined && !caseAndComboIds(m).includes(gravity.case)) throw new EditError("err.unknownCase", { id: gravity.case });
  const parts = a.cases.map((c) => (gravity ? `${a.set}-${c}` : c));
  const made = new Set([...(gravity ? parts : []), a.mean]);
  let model = clone(m);
  model.load_combinations = model.load_combinations.filter((c) => !made.has(c.id));
  if (model.record_sets) for (const x of model.record_sets) if (x.id === a.set) delete x.mean;
  a.cases.forEach((c, i) => {
    if (gravity) model = upsertCombination(model, null, { id: parts[i], type: "linear-add", items: [gravity as ComboItem, { case: c, scale: 1 }] });
  });
  model = upsertCombination(model, null, { id: a.mean, type: "mean", of: a.of, items: parts.map((p) => (gravity ? { combo: p, scale: 1 } : { case: p, scale: 1 })) });
  for (const x of model.record_sets ?? []) if (x.id === a.set) x.mean = a.mean;
  if (s.mean !== undefined && !(model.record_sets ?? []).some((x) => x.mean === s.mean)) for (const c of model.acceptance?.checks ?? []) if (c.over === s.mean) c.over = a.mean;
  return model;
}

/** The scaling tool's factors written into the motions (each motion's `scale`; 1 left out). */
export function applyMotionScales(m: Model, factors: [Id, number][]): Model {
  let model = m;
  for (const [id, scale] of factors) {
    const g = (model.ground_motions ?? []).find((x) => x.id === id);
    if (!g) throw new EditError("err.unknownMotion", { id });
    model = setGroundMotion(model, id, { ...g, scale });
  }
  return model === m ? clone(m) : model;
}
