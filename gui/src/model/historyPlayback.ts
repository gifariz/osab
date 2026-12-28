// Playing a history case's deformed shape (Display > Deformed, Animate): the steps it plays in time order, the
// step shown at each moment of the playback, the clock (speed and loop), and the one scale of the whole history.
// Pure: the player (ui/historyPlayer.ts) and the tests use it.

import type { Id, StepTable } from "./types";

/** A step the playback shows: its row in the case's step table, its number and its time. */
export interface PlayFrame {
  row: number;
  number: number;
  time: number;
}

/** The playback speeds offered, as multiples of real time (1: one second of the case in one second). */
export const PLAY_SPEEDS = [0.1, 0.25, 0.5, 1, 2, 4] as const;

/** A drawn deformed shape's largest displacement, as a share of the model's size (times the scale). */
export const DEFORMED_SHARE = 0.08;

/** Whether a case is played rather than swung: a case whose steps are times (a history case). */
export const playable = (c: { steps?: { coordinate: string } } | undefined) => c?.steps?.coordinate === "time";

/**
 * The steps a history case plays, in time order (equal times by number): every saved row, or only the rows that
 * keep their values (`keptOnly`: where the others cannot be made, the browser). Max and Min are no rows of the
 * table, so they never play.
 */
export function playFrames(table: StepTable, keptOnly: boolean): PlayFrame[] {
  const out: PlayFrame[] = [];
  table.rows.forEach((r, row) => {
    if (keptOnly && (r.flags & 1) === 0) return;
    out.push({ row, number: r.number, time: r.time });
  });
  return out.sort((a, b) => a.time - b.time || a.number - b.number);
}

/** The frame shown at case time `t`: the last one at or before it (the first before the case starts). */
export function frameAt(frames: PlayFrame[], t: number): number {
  let [lo, hi] = [0, frames.length - 1];
  if (hi < 0) return -1;
  if (t < frames[0].time) return 0;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (frames[mid].time <= t) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/**
 * The case time `wall` seconds of playback after `t`, at `speed` times real time. Past the last step it goes on
 * from the first when looping; otherwise it stops at the last (`done`).
 */
export function advance(frames: PlayFrame[], t: number, wall: number, speed: number, loop: boolean): { t: number; done: boolean } {
  if (!frames.length) return { t, done: true };
  const [first, last] = [frames[0].time, frames[frames.length - 1].time];
  const next = Math.max(first, t) + wall * speed;
  if (next <= last) return { t: next, done: false };
  const span = last - first;
  if (!loop || !(span > 0)) return { t: last, done: !loop };
  return { t: first + ((next - first) % span), done: false };
}

/** The case time a frame starts the playback at (its own time). */
export const timeOf = (frames: PlayFrame[], i: number) => frames[Math.max(0, Math.min(frames.length - 1, i))]?.time ?? 0;

/**
 * The largest displacement over the whole history, from its Max and Min: at each joint the largest size of each
 * direction, combined. It is at least the largest of any one step, so no step is drawn bigger than the usual size.
 */
export function envelopePeak(max: { node: Id; ux: number; uy: number; uz: number }[], min: { node: Id; ux: number; uy: number; uz: number }[]): number {
  const lo = new Map(min.map((d) => [d.node, d]));
  let peak = 0;
  for (const a of max) {
    const b = lo.get(a.node) ?? a;
    peak = Math.max(peak, Math.hypot(Math.max(Math.abs(a.ux), Math.abs(b.ux)), Math.max(Math.abs(a.uy), Math.abs(b.uy)), Math.max(Math.abs(a.uz), Math.abs(b.uz))));
  }
  return peak;
}

/** The largest displacement of a step's translations (`u`: six values per joint). */
export function stepPeak(u: ArrayLike<number>): number {
  let peak = 0;
  for (let i = 0; i + 2 < u.length; i += 6) peak = Math.max(peak, Math.hypot(u[i], u[i + 1], u[i + 2]));
  return peak;
}

/** The one factor every step is drawn at: the peak at the usual share of the model's size, times the scale. */
export const historyScale = (size: number, peak: number, scale: number) => (peak > 0 ? ((DEFORMED_SHARE * size) / peak) * scale : 0);

/** A step's six values per joint in the order of `joints` (a joint the step does not have: at rest). */
export function packShape(shape: ({ node: Id } & Record<"ux" | "uy" | "uz" | "rx" | "ry" | "rz", number>)[], joints: Map<Id, number>): Float32Array {
  const u = new Float32Array(6 * joints.size);
  for (const d of shape) {
    const i = joints.get(d.node);
    if (i === undefined) continue;
    u.set([d.ux, d.uy, d.uz, d.rx ?? 0, d.ry ?? 0, d.rz ?? 0], 6 * i);
  }
  return u;
}

/** The displacement an area contour shows: its size, or one direction. */
export type ContourComponent = "U" | "UX" | "UY" | "UZ";

/** Joint `j`'s value of a contour in a step's values (`u`: six per joint). */
export function stepContourValue(u: ArrayLike<number>, j: number, c: ContourComponent): number {
  const o = 6 * j;
  return c === "U" ? Math.hypot(u[o], u[o + 1], u[o + 2]) : u[o + (c === "UX" ? 0 : c === "UY" ? 1 : 2)];
}

/**
 * The fixed colour range of each contour over the whole history, from its Max and Min: a direction's least Min to
 * its largest Max; the size's 0 to the largest size (each direction's larger size at a joint, combined: no step
 * is above it). Every step is coloured on it, so colours compare between steps and the legend never jumps.
 */
export function contourRanges(
  max: { node: Id; ux: number; uy: number; uz: number }[],
  min: { node: Id; ux: number; uy: number; uz: number }[],
): Record<ContourComponent, { min: number; max: number }> {
  const out: Record<ContourComponent, { min: number; max: number }> = {
    U: { min: 0, max: envelopePeak(max, min) },
    UX: { min: Infinity, max: -Infinity },
    UY: { min: Infinity, max: -Infinity },
    UZ: { min: Infinity, max: -Infinity },
  };
  for (const list of [max, min]) {
    for (const d of list) {
      for (const [c, v] of [["UX", d.ux], ["UY", d.uy], ["UZ", d.uz]] as const) {
        out[c].min = Math.min(out[c].min, v);
        out[c].max = Math.max(out[c].max, v);
      }
    }
  }
  for (const c of ["UX", "UY", "UZ"] as const) if (out[c].min > out[c].max) out[c] = { min: 0, max: 0 };
  return out;
}

/** The ranges over steps' values themselves (a history without a Max and Min). */
export function stepRanges(steps: ArrayLike<number>[]): Record<ContourComponent, { min: number; max: number }> {
  const out = { U: { min: 0, max: 0 }, UX: { min: Infinity, max: -Infinity }, UY: { min: Infinity, max: -Infinity }, UZ: { min: Infinity, max: -Infinity } };
  for (const u of steps) {
    for (let j = 0; 6 * j + 2 < u.length; j++) {
      out.U.max = Math.max(out.U.max, stepContourValue(u, j, "U"));
      for (const c of ["UX", "UY", "UZ"] as const) {
        const v = stepContourValue(u, j, c);
        out[c].min = Math.min(out[c].min, v);
        out[c].max = Math.max(out[c].max, v);
      }
    }
  }
  for (const c of ["UX", "UY", "UZ"] as const) if (out[c].min > out[c].max) out[c] = { min: 0, max: 0 };
  return out;
}
