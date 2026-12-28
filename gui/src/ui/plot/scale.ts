// The plot panel's arithmetic: the ranges of the curves, "nice" ticks,
// data to pixels and back, and the point nearest to the pointer. Pure, so the panel only draws.

/** A point of a curve: x, y (a row whose x or y is not a finite number is left out of ranges and lines). */
export type Point = [number, number];

export interface Range {
  min: number;
  max: number;
}

const finite = (p: Point) => Number.isFinite(p[0]) && Number.isFinite(p[1]);

/**
 * The range of one axis over every curve's finite points, widened to take in zero (a pushover curve and a history
 * start there; the eye reads a size against zero). Equal values (or none) get a range of their own around them.
 */
export function rangeOf(curves: Point[][], axis: 0 | 1, withZero = true): Range {
  let min = withZero ? 0 : Infinity;
  let max = withZero ? 0 : -Infinity;
  for (const c of curves)
    for (const p of c)
      if (finite(p)) {
        min = Math.min(min, p[axis]);
        max = Math.max(max, p[axis]);
      }
  if (!Number.isFinite(min)) return { min: -1, max: 1 };
  if (max - min > 0) return { min, max };
  const a = Math.abs(min) || 1;
  return { min: min - a, max: max + a };
}

/** A step of 1, 2 or 5 times a power of ten, about `span / count` long. */
export function niceStep(span: number, count = 5): number {
  if (!(span > 0) || !Number.isFinite(span)) return 1;
  const raw = span / Math.max(1, count);
  const p = Math.pow(10, Math.floor(Math.log10(raw)));
  const f = raw / p;
  return (f < 1.5 ? 1 : f < 3.5 ? 2 : f < 7.5 ? 5 : 10) * p;
}

/** The range widened out to whole steps, and the ticks on it (each a whole number of steps, no binary noise). */
export function ticks(r: Range, count = 5): { range: Range; ticks: number[] } {
  const step = niceStep(r.max - r.min, count);
  const lo = Math.floor(r.min / step + 1e-9);
  const hi = Math.ceil(r.max / step - 1e-9);
  const out: number[] = [];
  // Rounded through the step's own decimals, so 0.1 * 3 is 0.3, not 0.30000000000000004.
  const decimals = Math.max(0, -Math.floor(Math.log10(step)) + 1);
  for (let k = lo; k <= hi; k++) out.push(Number((k * step).toFixed(decimals)) + 0);
  return { range: { min: out[0], max: out[out.length - 1] }, ticks: out };
}

/**
 * Ticks of a log axis: `range` in log10 units; the values 1, 2 and 5 times the powers of ten inside it (1 only when
 * the range spans more than two decades), at their log10 positions, and the range widened to whole decades.
 */
export function logTicks(r: Range): { range: Range; ticks: { at: number; value: number }[] } {
  const lo = Math.floor(r.min + 1e-9);
  const hi = Math.ceil(r.max - 1e-9);
  const steps = hi - lo > 2 ? [1] : [1, 2, 5];
  const out: { at: number; value: number }[] = [];
  for (let k = lo; k <= hi; k++)
    for (const s of steps) {
      const value = Number((s * Math.pow(10, k)).toPrecision(6));
      const at = Math.log10(value);
      if (at <= hi + 1e-9) out.push({ at, value });
    }
  return { range: { min: lo, max: hi === lo ? lo + 1 : hi }, ticks: out };
}

/** A map from a range to pixels (`from` to `to`; y runs upwards when `to` < `from`), and back. */
export interface Scale {
  (v: number): number;
  invert(px: number): number;
}

export function linear(r: Range, from: number, to: number): Scale {
  const k = (to - from) / (r.max - r.min || 1);
  const s = ((v: number) => from + (v - r.min) * k) as Scale;
  s.invert = (px: number) => r.min + (px - from) / k;
  return s;
}

/**
 * The index of the point nearest to the pointer at pixel (px, py), over every curve (the cursor is a point's index:
 * a saved step, the same along every curve of a case). Distance in pixels; null when no curve has a finite point.
 */
export function nearest(curves: Point[][], sx: Scale, sy: Scale, px: number, py: number): number | null {
  let best: number | null = null;
  let bestD = Infinity;
  for (const c of curves)
    c.forEach((p, i) => {
      if (!finite(p)) return;
      const d = Math.hypot(sx(p[0]) - px, sy(p[1]) - py);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
  return best;
}

/**
 * The points of a curve worth drawing at these scales: walked in the curve's own order,
 * the points that fall in the same column (half a drawing unit: a screen pixel or less at the panel's sizes) one
 * after another are kept as at most four, the first, the
 * lowest, the highest and the last, in the order they came. A curve that goes back in x keeps its shape (each new
 * column starts a new run); a missing point is kept, so the line still breaks there. Only what is drawn is thinned:
 * the cursor, the readout and the copied values read the true rows.
 */
export function thin(points: Point[], sx: Scale): Point[] {
  const out: Point[] = [];
  let run: Point[] = [];
  let column = NaN;
  const flush = () => {
    if (run.length <= 4) {
      out.push(...run);
    } else {
      let lo = 0;
      let hi = 0;
      run.forEach((p, i) => {
        if (p[1] < run[lo][1]) lo = i;
        if (p[1] > run[hi][1]) hi = i;
      });
      const keep = [...new Set([0, lo, hi, run.length - 1])].sort((a, b) => a - b);
      for (const i of keep) out.push(run[i]);
    }
    run = [];
  };
  for (const p of points) {
    if (!finite(p)) {
      flush();
      out.push(p);
      column = NaN;
      continue;
    }
    const c = Math.floor(sx(p[0]) * 2);
    if (c !== column) {
      flush();
      column = c;
    }
    run.push(p);
  }
  flush();
  return out;
}

/** The SVG path of a curve: its finite points joined, a break where a point is missing. */
export function pathOf(points: Point[], sx: Scale, sy: Scale): string {
  let d = "";
  let pen = false;
  for (const p of points) {
    if (!finite(p)) {
      pen = false;
      continue;
    }
    d += `${pen ? "L" : "M"}${round(sx(p[0]))} ${round(sy(p[1]))}`;
    pen = true;
  }
  return d;
}

const round = (v: number) => Math.round(v * 100) / 100;

/** The curves as tab-separated text for a spreadsheet: one block per curve, its label, then x and y per row. */
export function curvesText(curves: { label: string; points: Point[] }[], x: string, y: string): string {
  return curves.map((c) => [c.label, `${x}\t${y}`, ...c.points.map((p) => `${p[0]}\t${p[1]}`)].join("\n")).join("\n\n");
}
