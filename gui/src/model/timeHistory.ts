// Time functions, ground motions, record sets, history and buckling cases in the app (file format 3; the
// solver's `model/history.rs`): read as the file gives them (names as text,
// every other field kept, so a field the solver refuses is refused by the solver, by name), and whether a model
// uses them (format 3).

import type { BucklingCase, GroundMotion, HistoryCase, Id, Model, RecordSet, TimeFunction } from "./types";
import { sinePoints } from "./records";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Raw = any;

const text = (v: unknown): Id => String(v ?? "");
const clone = <T>(v: T): T => structuredClone(v);
/** A name field as text when the file gives one. */
function name<T extends object>(o: T, k: keyof T) {
  const v = o[k] as unknown;
  if (v !== undefined && v !== null) (o as Record<keyof T, unknown>)[k] = text(v);
}
const list = (v: unknown): Raw[] => (Array.isArray(v) ? v.filter((x) => x && typeof x === "object") : []);

function readFunction(raw: Raw): TimeFunction {
  const f = clone(raw) as TimeFunction;
  f.id = text(raw.id);
  if (typeof f.file === "string") f.file = f.file.replace(/\\/g, "/");
  return f;
}

function readMotion(raw: Raw): GroundMotion {
  const m = clone(raw) as GroundMotion;
  for (const k of ["id", "h1", "h2"] as const) name(m, k);
  return m;
}

function readSet(raw: Raw): RecordSet {
  const s = clone(raw) as RecordSet;
  name(s, "id");
  name(s, "mean");
  if (Array.isArray(s.motions)) s.motions = s.motions.map(text);
  if (s.target && typeof s.target === "object") name(s.target, "function");
  return s;
}

/** Stripped obsolete direct-history settings from the last file read (`consumeStrippedHistory` takes it once). */
export interface StrippedHistorySettings {
  cases: Id[];
  constant: boolean;
  lineSearchOff: boolean;
}

let strippedHistory: StrippedHistorySettings | null = null;
export function noteStrippedHistory(info: StrippedHistorySettings | null) {
  strippedHistory = info;
}
export function consumeStrippedHistory(): StrippedHistorySettings | null {
  const s = strippedHistory;
  strippedHistory = null;
  return s;
}

function readHistory(raw: Raw, stripped?: { cases: Id[]; constant: boolean; lineSearchOff: boolean }): HistoryCase {
  const c = clone(raw) as HistoryCase;
  name(c, "id");
  name(c, "modal");
  name(c, "continue_from");
  name(c, "mass_source");
  if (Array.isArray(c.loads)) for (const l of c.loads) for (const k of ["motion", "pattern", "function"] as const) name(l, k);
  const peaks = c.output?.snapshots?.at_peak_of;
  if (Array.isArray(peaks)) c.output!.snapshots!.at_peak_of = peaks.map(text);
  if (c.type === "direct") {
    let touched = false;
    const it = c.iterations as Record<string, unknown> | undefined;
    if (it && typeof it === "object" && "constant" in it && it.constant !== undefined) {
      delete it.constant;
      touched = true;
      if (stripped) stripped.constant = true;
      if (Object.keys(it).length === 0) delete c.iterations;
    }
    const ls = c.line_search as Record<string, unknown> | undefined;
    if (ls && typeof ls === "object" && ls.tolerance === "off") {
      delete ls.tolerance;
      touched = true;
      if (stripped) stripped.lineSearchOff = true;
      if (Object.keys(ls).length === 0) delete c.line_search;
    }
    if (touched && stripped && !stripped.cases.includes(c.id)) stripped.cases.push(c.id);
  }
  return c;
}

function readBuckling(raw: Raw): BucklingCase {
  const c = clone(raw) as BucklingCase;
  name(c, "id");
  name(c, "stiffness_from");
  if (Array.isArray(c.loads)) for (const l of c.loads) name(l, "pattern");
  return c;
}

/** The time lists of a file, each only when it has items (a model without them stays as it was). */
export function readTimeLists(raw: Raw): Pick<Model, "time_functions" | "ground_motions" | "record_sets" | "history_cases" | "buckling_cases"> {
  noteStrippedHistory(null);
  const out: Pick<Model, "time_functions" | "ground_motions" | "record_sets" | "history_cases" | "buckling_cases"> = {};
  const fns = list(raw?.time_functions);
  if (fns.length) out.time_functions = fns.map(readFunction);
  const motions = list(raw?.ground_motions);
  if (motions.length) out.ground_motions = motions.map(readMotion);
  const sets = list(raw?.record_sets);
  if (sets.length) out.record_sets = sets.map(readSet);
  const cases = list(raw?.history_cases);
  if (cases.length) {
    const stripped = { cases: [] as Id[], constant: false, lineSearchOff: false };
    out.history_cases = cases.map((rawCase) => readHistory(rawCase, stripped));
    if (stripped.cases.length) noteStrippedHistory(stripped);
  }
  const buckling = list(raw?.buckling_cases);
  if (buckling.length) out.buckling_cases = buckling.map(readBuckling);
  return out;
}

/** Whether a model uses a time field (file format 3): any of the lists, or a `mean` combination. */
export function usesTime(m: Partial<Pick<Model, "time_functions" | "ground_motions" | "record_sets" | "history_cases" | "buckling_cases" | "load_combinations">>): boolean {
  return (
    !!m.time_functions?.length ||
    !!m.ground_motions?.length ||
    !!m.record_sets?.length ||
    !!m.history_cases?.length ||
    !!m.buckling_cases?.length ||
    (m.load_combinations ?? []).some((c) => c.type === "mean" || c.of !== undefined)
  );
}

/** A time function's step and length (s): its `dt` and duration, or its points' smallest spacing and last time; null with no values. */
export function functionGrid(f: TimeFunction): { step: number; length: number } | null {
  if (f.values?.length && f.dt) return { step: f.dt, length: (f.values.length - 1) * f.dt };
  const p = f.sine ? sinePoints(f.sine) : (f.points ?? []);
  if (p.length < 2) return null;
  let step = Infinity;
  for (let i = 1; i < p.length; i++) if (p[i][0] > p[i - 1][0]) step = Math.min(step, p[i][0] - p[i - 1][0]);
  return Number.isFinite(step) ? { step, length: p[p.length - 1][0] } : null;
}

/**
 * The records under a history case's loads, on the case's time (each function's step and length times its load's
 * time factor, its end moved by the arrival): the smallest step and the latest end; null when no function has values.
 */
export function recordGrid(m: Pick<Model, "time_functions" | "ground_motions">, loads: HistoryCase["loads"]): { step: number; end: number } | null {
  let step = Infinity;
  let end = -Infinity;
  for (const l of loads) {
    const motion = l.motion !== undefined ? (m.ground_motions ?? []).find((g) => g.id === l.motion) : undefined;
    const names = motion ? [motion.h1, motion.h2] : [l.function];
    for (const name of names) {
      const f = name === undefined ? undefined : (m.time_functions ?? []).find((x) => x.id === name);
      const g = f && functionGrid(f);
      if (!g) continue;
      const tf = l.time_factor ?? 1;
      step = Math.min(step, g.step * tf);
      end = Math.max(end, (l.arrival ?? 0) + g.length * tf);
    }
  }
  return Number.isFinite(step) ? { step, end } : null;
}

/**
 * The output grid's two warnings: a step longer than a record's misses peaks; a case shorter
 * than its records stops before their end.
 */
export function gridWarnings(m: Pick<Model, "time_functions" | "ground_motions">, c: Pick<HistoryCase, "loads" | "steps">): { coarse?: { step: number }; short?: { end: number } } {
  const r = recordGrid(m, c.loads);
  if (!r) return {};
  const out: { coarse?: { step: number }; short?: { end: number } } = {};
  if (c.steps.dt > r.step * (1 + 1e-9)) out.coarse = { step: r.step };
  if (c.steps.count * c.steps.dt < r.end * (1 - 1e-9)) out.short = { end: r.end };
  return out;
}

/** The output grid the records propose: their smallest step and enough steps to reach their end. */
export function proposedGrid(m: Pick<Model, "time_functions" | "ground_motions">, loads: HistoryCase["loads"]): { count: number; dt: number } | null {
  const r = recordGrid(m, loads);
  return r ? { dt: r.step, count: Math.max(1, Math.ceil(r.end / r.step - 1e-9)) } : null;
}

/**
 * The period range a record set proposes from the modal results (the user may type others): 0.2 times the smaller
 * and 2.0 times the larger of the two horizontal first-mode periods, a first mode in X or Y being the mode with the
 * largest mass ratio in that direction. Null without modal results.
 */
export function proposedPeriods(modes: { period: number; mass_ratio: number[] }[] | undefined): { tx: number; ty: number; range: [number, number] } | null {
  if (!modes?.length) return null;
  const first = (d: 0 | 1) => modes.reduce((best, m) => (m.mass_ratio[d] > best.mass_ratio[d] ? m : best), modes[0]).period;
  const tx = first(0);
  const ty = first(1);
  if (!(tx > 0 && ty > 0)) return null;
  return { tx, ty, range: [0.2 * Math.min(tx, ty), 2.0 * Math.max(tx, ty)] };
}

/** Whether the model has at least one frame M2 or M3 hinge assignment (excludes fiber-frame and capacity-only hinges). */
export function hasFrameHinges(
  m: Pick<Model, "frames"> & Partial<Pick<Model, "hinge_properties" | "hinge_rules">>,
): boolean {
  const byId = new Map<Id, { type?: string; behaviour?: string; direction?: string }>();
  for (const p of m.hinge_properties ?? []) byId.set(p.id, p);
  for (const r of m.hinge_rules ?? []) byId.set(r.id, r);
  return m.frames.some((f) =>
    (f.hinges ?? []).some((h) => {
      const entry = byId.get(h.property);
      if (!entry) return false;
      const kind = entry.type ?? "single";
      return (kind === "single" || kind === "moment-rotation") && entry.behaviour !== "capacity" && (entry.direction === "M2" || entry.direction === "M3");
    }),
  );
}

/** Whether the direct history form shows the hinge damping choice (Rayleigh damping on and at least one frame M2 or M3 hinge). */
export function showHingeDamping(
  m: Pick<Model, "frames"> & Partial<Pick<Model, "hinge_properties" | "hinge_rules">>,
  hasRayleigh: boolean,
): boolean {
  return hasRayleigh && hasFrameHinges(m);
}

/** Drops every direct-history-only field from a saved case before saving it as a modal history.
 * Keeps `nonlinear`, `substeps` and `tolerance`, which mean the same in both types. */
export function stripDirectOnlyFields(hc: HistoryCase): HistoryCase {
  const out: HistoryCase = { ...hc };
  delete out.continue_from;
  delete out.geometry;
  delete out.first_value;
  delete out.mass_source;
  delete out.integration;
  delete out.factor;
  delete out.iterations;
  delete out.line_search;
  delete out.on_no_balance;
  return out;
}

/** Drops every modal-history-only field from a saved case before saving it as a direct history. */
export function stripModalOnlyFields(hc: HistoryCase): HistoryCase {
  const out: HistoryCase = { ...hc };
  delete out.start;
  delete out.method;
  return out;
}
