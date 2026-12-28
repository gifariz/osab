// The equilibrium check as the app shows it. The solver gives each case the plain unbalance (`relative_error`,
// `residual`) and the same with each joint and element forgiven only its own round-off (`*_beyond_roundoff`,
// docs/SOURCES.md); the app judges the latter. Results written before that rule have only the plain numbers,
// which are then judged as they are.

import type { CaseResult } from "./types";

/** A case passes the app's check when both numbers are at most this. */
export const EQUILIBRIUM_LIMIT = 1e-6;

/** Internal forces so many times the loads that the round-off forgiven could hide a lost load of the limit
 * above (the solver's `Equilibrium::AMPLIFIED`, 1e-6 / (16 eps)). */
export const AMPLIFIED = 1e-6 / (16 * Number.EPSILON);

export interface Judged {
  error: number;
  residual: number;
  /** The limit used to judge `error` and `residual` (`equilibrium.limit` when present, else `EQUILIBRIUM_LIMIT`). */
  limit: number;
  ok: boolean;
  /** Internal forces reach so many times the loads (shown only when the round-off forgiven could hide a lost
   * load of the limit), or null. */
  amplified: number | null;
}

type Equilibrium = NonNullable<CaseResult["equilibrium"]>;

export function judged(e: Equilibrium): Judged {
  // A NaN reaches the app as null (JSON has no NaN); it must fail, never fall back to the plain number.
  const newer = e.error_beyond_roundoff !== undefined || e.residual_beyond_roundoff !== undefined;
  const error = num(newer ? e.error_beyond_roundoff : e.relative_error);
  const residual = num(newer ? e.residual_beyond_roundoff : e.residual);
  // NaN fails (a comparison with NaN is false).
  const limit = typeof e.limit === "number" && Number.isFinite(e.limit) && e.limit > 0 ? e.limit : EQUILIBRIUM_LIMIT;
  const ok = error <= limit && residual <= limit;
  const a = e.amplification;
  const amplified = typeof a === "number" && !(a <= AMPLIFIED) ? a : null;
  return { error, residual, limit, ok, amplified };
}

/** A number as written, NaN for null or a missing value. */
function num(v: number | null | undefined): number {
  return typeof v === "number" ? v : NaN;
}
