// The status of a case after a run, one rule for every place a case is picked (results picker, tables, the
// explorer, Load Cases to Run, the run's notice). A nonlinear static case that stopped short of its load has
// results at the level it reached; a case that continues it (or takes its stiffness, or a combination that adds
// it) has results too, but of a partial load: none of them may look finished.

import { firstModal, isModal } from "./caseSet";
import { crackedOfCase, namedCase } from "./ops/cases";
import type { Id, Model, Results } from "./types";

export type CaseStatus =
  /** Results of its whole load. */
  | { kind: "finished" }
  /** A nonlinear static case that stopped at `level` (0 to 1) of its load; its results are at that level. */
  | { kind: "stopped"; level: number }
  /** A case with steps (a pushover) that stopped before its end (its target or its whole load): why; its saved steps are those it reached. */
  | { kind: "stoppedEarly"; reason: string }
  /** Results that rest on `via`, which stopped: continuing it, on its end stiffness, or adding its results. */
  | { kind: "afterStopped"; via: Id; how: "continues" | "stiffness" | "combination" }
  /** A cracked case that did not converge (or a case on its stiffness). */
  | { kind: "notConverged" }
  /** Left out of the run, with the run's reason. */
  | { kind: "failed"; reason: string }
  /** A combination left out because its part `via` has no results. */
  | { kind: "leftOut"; via: Id }
  /** No results (not run yet, or set not to run). */
  | { kind: "notRun" };

/** Below this a level is a stop (the run reports 1 for a case that reached its whole load). */
const WHOLE = 1 - 1e-12;

/** The level a nonlinear static case reached when it stopped short of its load (undefined: finished or no level). */
export function stoppedLevel(r: Results, id: Id): number | undefined {
  const c = r.cases.find((x) => x.id === id && !x.combination);
  // A case with steps: its level is the load factor it reached (any value under displacement control); whether it
  // stopped is its own field (`stoppedReason`).
  if (c?.saved) return undefined;
  return c?.level !== undefined && c.level < WHOLE ? c.level : undefined;
}

/** Why a case with steps stopped before its end (undefined: it reached its end, or it has no steps). */
export function stoppedReason(r: Results, id: Id): string | undefined {
  return r.cases.find((x) => x.id === id && !x.combination && x.stopped !== undefined)?.stopped;
}

/** Whether case `id` stopped short: of its load, or before the end of its steps. */
const stoppedShort = (r: Results, id: Id) => stoppedLevel(r, id) !== undefined || stoppedReason(r, id) !== undefined;

/** Whether the run's notes report that cracked case `id` did not converge. */
export function crackedUnconverged(r: Results, id: Id): boolean {
  const prefix = `Warning: cracked case ${id} did not converge`;
  return (r.notes ?? []).some((n) => n.startsWith(prefix));
}

/** Whether the run has results of case or combination `id`. */
const hasResults = (m: Model, r: Results, id: Id) =>
  r.cases.some((c) => c.id === id) ||
  (!!r.modal && firstModal(m)?.id === id) ||
  (r.other_modal ?? []).some((o) => o.id === id && isModal(m, id)) ||
  (r.buckling ?? []).some((b) => b.id === id);

/** Reason from a case or combination whose `stopped` starts with `"not run: "` (e.g. after a stopped staged case). */
export function notRunStoppedReason(c: { stopped?: string } | undefined): string | undefined {
  return typeof c?.stopped === "string" && c.stopped.startsWith("not run: ") ? c.stopped.slice("not run: ".length) : undefined;
}

/** The status of load case, spectrum case, modal case or combination `id` after the run that gave `r`. */
export function caseStatus(m: Model, r: Results | null, id: Id): CaseStatus {
  if (!r) return { kind: "notRun" };
  const failed = r.failed?.find((f) => f.case === id);
  if (failed) return { kind: "failed", reason: failed.reason };
  const notRunCase = r.cases.find((x) => x.id === id && notRunStoppedReason(x) !== undefined);
  if (notRunCase) return { kind: "failed", reason: notRunStoppedReason(notRunCase)! };
  const combo = m.load_combinations.find((k) => k.id === id);
  if (!hasResults(m, r, id)) {
    const missing = combo && partsOf(m, combo.id).find((p) => p.kind === "case" && !hasResults(m, r, p.id));
    return missing ? { kind: "leftOut", via: missing.id } : { kind: "notRun" };
  }
  const level = stoppedLevel(r, id);
  if (level !== undefined) return { kind: "stopped", level };
  const reason = stoppedReason(r, id);
  if (reason !== undefined) return { kind: "stoppedEarly", reason };
  if (crackedUnconverged(r, id)) return { kind: "notConverged" };
  const cr = crackedOfCase(m, id);
  if (cr !== undefined && crackedUnconverged(r, cr)) return { kind: "notConverged" };
  if (combo) {
    for (const p of partsOf(m, combo.id)) {
      if (p.kind !== "case") continue;
      const s = caseStatus(m, r, p.id);
      if (s.kind === "stopped" || s.kind === "stoppedEarly") return { kind: "afterStopped", via: p.id, how: "combination" };
      if (s.kind === "afterStopped") return { kind: "afterStopped", via: s.via, how: "combination" };
    }
    return { kind: "finished" };
  }
  const c = m.load_cases.find((x) => x.id === id);
  if (c) {
    const via = stoppedBefore(m, r, c.id);
    if (via) return { kind: "afterStopped", via, how: c.nonlinear?.continue_from !== undefined ? "continues" : "stiffness" };
  }
  const h = (m.history_cases ?? []).find((x) => x.id === id);
  if (h) {
    const via = stoppedBefore(m, r, h.id);
    if (via) return { kind: "afterStopped", via, how: "continues" };
  }
  return { kind: "finished" };
}

/** The case that `id` (a static load case or a history case) names as its predecessor. */
function predecessorOf(m: Model, id: Id): Id | undefined {
  const c = m.load_cases.find((x) => x.id === id);
  if (c) return namedCase(c);
  return (m.history_cases ?? []).find((x) => x.id === id)?.continue_from;
}

/** The first case up the chain of named cases (continue from, stiffness from) of `id` that stopped short. */
function stoppedBefore(m: Model, r: Results, id: Id): Id | undefined {
  const seen = new Set<Id>([id]);
  for (let named = predecessorOf(m, id); named !== undefined && !seen.has(named); ) {
    if (stoppedShort(r, named)) return named;
    seen.add(named);
    named = predecessorOf(m, named);
  }
  return undefined;
}

/** Every case and combination a combination adds, nested ones too, in order (each once). */
function partsOf(m: Model, combo: Id): { kind: "case" | "combo"; id: Id }[] {
  const out: { kind: "case" | "combo"; id: Id }[] = [];
  const seen = new Set<string>();
  const walk = (id: Id) => {
    for (const it of m.load_combinations.find((k) => k.id === id)?.items ?? []) {
      const part = it.case !== undefined ? { kind: "case" as const, id: it.case } : { kind: "combo" as const, id: it.combo! };
      const key = `${part.kind}:${part.id}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(part);
      if (part.kind === "combo") walk(part.id);
    }
  };
  walk(combo);
  return out;
}

/** Whether a status is of results of the whole load (only "finished"). */
export const isFinished = (s: CaseStatus) => s.kind === "finished";
