// What a run's checks tell the user before it starts: whether the solver refuses the model (Check Model then shows it
// as an error and offers no run), and the memory figures of the "not enough memory" question in words that agree
// with what the solver compares.

import { message } from "./messages";
import type { Issue } from "./check";
import type { SolverError } from "./types";

/**
 * What a run may use of the free memory (GB, 1024³ bytes): all but a tenth of it, and at least 1 GB left for the
 * rest of the computer (`usable` in solver/src/numerics/resources.rs). The run fits when its need is at most this.
 */
export function usableGb(free: number): number {
  return Math.max(0, free - Math.max(free / 10, 1));
}

/** Two amounts in GB as text: one decimal, or two where one would show different amounts as equal. */
export function gbTexts(a: number, b: number): [string, string] {
  const one = [a.toFixed(1), b.toFixed(1)] as [string, string];
  return one[0] === one[1] && a !== b ? [a.toFixed(2), b.toFixed(2)] : one;
}

/** The kinds of solver errors that mean the model itself is refused (it can never run as it is). */
const REFUSED = new Set(["invalid", "json"]);

/**
 * Check Model's line for an estimate that failed: an error when the solver refuses the model (an invalid or
 * unreadable model: a run would stop with the same message), else null (the memory line says it was not worked out).
 */
export function refusedIssue(e: Pick<SolverError, "kind" | "message">): Issue | null {
  return REFUSED.has(e.kind) ? { level: "error", message: message("md2.refused", { why: e.message }) } : null;
}
