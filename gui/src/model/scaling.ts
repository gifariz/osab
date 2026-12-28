// The scaling of a record set: the records' spectra (worked out by
// the engine's `record_spectrum`) against the target over the set's period range. Pure: the period grid, the
// target read at a period, the factors (one per record matched to the target, then one for the set; or one for the
// set alone) that bring the set's mean to `ratio` times the target at its lowest point in the range, and the check.

/** Periods spread evenly in log between `lo` and `hi` (s), `n` of them, with the given periods added (sorted, each once). */
export function periodGrid(lo: number, hi: number, n: number, extra: number[] = []): number[] {
  const out = new Set<number>();
  for (let i = 0; i < n; i++) out.add(Number((lo * Math.pow(hi / lo, i / (n - 1))).toPrecision(6)));
  for (const t of extra) if (t > 0) out.add(t);
  return [...out].sort((a, b) => a - b);
}

/** A spectrum function's value at period `t`: straight lines between its points, held beyond its ends. */
export function valueAt(points: [number, number][], t: number): number {
  if (!points.length) return NaN;
  if (t <= points[0][0]) return points[0][1];
  for (let i = 1; i < points.length; i++) {
    const [a, va] = points[i - 1];
    const [b, vb] = points[i];
    if (t <= b) return b === a ? vb : va + ((vb - va) * (t - a)) / (b - a);
  }
  return points[points.length - 1][1];
}

/** The indices of the periods in the range [t1, t2] (both ends in). */
const inRange = (periods: number[], range: [number, number]) => periods.map((t, i) => (t >= range[0] * (1 - 1e-12) && t <= range[1] * (1 + 1e-12) ? i : -1)).filter((i) => i >= 0);

/** The mean of the records' spectra, each times its factor, period by period. */
export function meanSpectrum(spectra: number[][], factors: number[]): number[] {
  return spectra[0].map((_, k) => spectra.reduce((s, sp, i) => s + factors[i] * sp[k], 0) / spectra.length);
}

/** The check: the lowest ratio of the mean to the target in the range, where it is, and whether it reaches `ratio`. */
export function check(mean: number[], target: number[], periods: number[], range: [number, number], ratio: number): { ok: boolean; lowest: number; at: number } {
  let lowest = Infinity;
  let at = NaN;
  for (const k of inRange(periods, range)) {
    const r = mean[k] / target[k];
    if (r < lowest) {
      lowest = r;
      at = periods[k];
    }
  }
  return { ok: lowest >= ratio * (1 - 1e-9), lowest, at };
}

/**
 * The factors that scale a set: `"each"`, each record first matched to the target over the range (its factor the
 * geometric mean of target / record there), then one factor for the set; `"set"`, one factor for the set alone. The
 * set's factor brings the mean's lowest point in the range to exactly `ratio` times the target. Spectra are the
 * records at factor 1, all on the same periods as the target.
 */
export function scaleFactors(spectra: number[][], target: number[], periods: number[], range: [number, number], ratio: number, mode: "each" | "set"): number[] {
  const ks = inRange(periods, range);
  if (!ks.length || !spectra.length) return spectra.map(() => NaN);
  const own = spectra.map((sp) => (mode === "set" ? 1 : Math.exp(ks.reduce((s, k) => s + Math.log(target[k] / sp[k]), 0) / ks.length)));
  const mean = meanSpectrum(spectra, own);
  const set = Math.max(...ks.map((k) => (ratio * target[k]) / mean[k]));
  return own.map((f) => f * set);
}
