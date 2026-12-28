// The frame diagram window's values (right-click a frame on the member force diagram): what each component shows,
// values along the frame straight between output stations, the largest and least with their places, the loads that
// the diagrams' steps stand for and the end forces that hold the frame, and the deflection relative to a reference.
// Pure: the window (ui/dialogs/FrameDiagramDialog.tsx) and the tests use it.

import type { Component } from "./types";

/** Major: V2 and M3 (plane 1-2); minor: V3 and M2 (plane 1-3); axial: P and T. */
export type DiagramPlane = "major" | "minor" | "axial";

export const PLANES: Record<DiagramPlane, { shear: Component; moment: Component; axis: 0 | 1 | 2 }> = {
  major: { shear: "V2", moment: "M3", axis: 1 },
  minor: { shear: "V3", moment: "M2", axis: 2 },
  axial: { shear: "P", moment: "T", axis: 0 },
};

/**
 * The value at `x` along the frame, straight between output stations; outside them, the nearer end's. At a
 * station given twice (a jump at a point load) it is the first, the value just before the jump.
 */
export function valueAt(xs: number[], vs: number[], x: number): number {
  const n = xs.length;
  if (!n) return 0;
  if (x <= xs[0]) return vs[0];
  if (x > xs[n - 1]) return vs[n - 1];
  // The first station at or past x: on it, its value; else straight from the one before.
  let i = 0;
  while (xs[i] < x) i++;
  if (xs[i] === x) return vs[i];
  return vs[i - 1] + ((vs[i] - vs[i - 1]) * (x - xs[i - 1])) / (xs[i] - xs[i - 1]);
}

/** The largest and the least value and where each is first reached. */
export function extremes(xs: number[], vs: number[]): { max: { v: number; x: number }; min: { v: number; x: number } } {
  let [iMax, iMin] = [0, 0];
  vs.forEach((v, i) => {
    if (v > vs[iMax]) iMax = i;
    if (v < vs[iMin]) iMin = i;
  });
  return { max: { v: vs[iMax] ?? 0, x: xs[iMax] ?? 0 }, min: { v: vs[iMin] ?? 0, x: xs[iMin] ?? 0 } };
}

/** A distributed load over [x0, x1] (force per length, along the plane's axis, + along it), or a point load. */
export interface EquivalentLoads {
  blocks: { x0: number; x1: number; w: number }[];
  points: { x: number; p: number }[];
  /** The forces that hold the frame at its two ends (on the frame, + along the axis), and the moments (+ turning from the frame's axis 1 to the plane's axis). */
  ends: { shearI: number; shearJ: number; momentI: number; momentJ: number };
}

/**
 * The loads along the frame that its shear (or axial force) diagram stands for: between two stations the load is
 * -dV/dx (the force on the cut's +1 face is V along the axis), a jump at a station is a point load -(V after - V
 * before); equal neighbouring blocks are joined, nought ones left out. The end forces: -V and -M at end I, V and M
 * at end J (the moment's sign: + turning from axis 1 to the plane's axis).
 */
export function equivalentLoads(xs: number[], shear: number[], moment: number[]): EquivalentLoads {
  const n = xs.length;
  const blocks: EquivalentLoads["blocks"] = [];
  const points: EquivalentLoads["points"] = [];
  const big = Math.max(1e-30, ...shear.map(Math.abs));
  const span = n > 1 ? Math.max(1e-30, xs[n - 1] - xs[0]) : 1;
  const tiny = (1e-9 * big) / span;
  for (let i = 0; i + 1 < n; i++) {
    const dx = xs[i + 1] - xs[i];
    const dv = shear[i + 1] - shear[i];
    if (dx <= 0) {
      if (Math.abs(dv) > 1e-9 * big) points.push({ x: xs[i], p: -dv });
      continue;
    }
    const w = Math.abs(dv / dx) < tiny ? 0 : -dv / dx;
    const last = blocks[blocks.length - 1];
    if (last && last.x1 === xs[i] && Math.abs(last.w - w) <= 1e-6 * Math.max(Math.abs(w), Math.abs(last.w), tiny)) last.x1 = xs[i + 1];
    else blocks.push({ x0: xs[i], x1: xs[i + 1], w });
  }
  return {
    blocks: blocks.filter((b) => b.w !== 0),
    points,
    ends: n ? { shearI: -shear[0], shearJ: shear[n - 1], momentI: -moment[0], momentJ: moment[n - 1] } : { shearI: 0, shearJ: 0, momentI: 0, momentJ: 0 },
  };
}

/** What the deflection is measured from. */
export type DeflectionReference = "absolute" | "frameMin" | "ends" | "storyMin";

/**
 * The deflection relative to a reference: itself (absolute), less its least value along the frame, less the straight
 * line between its two ends (relative to the beam's ends), or less the least of the story's joints (`storyMin`).
 */
export function relativeDeflection(xs: number[], d: number[], ref: DeflectionReference, storyMin = 0): number[] {
  const n = d.length;
  if (!n) return [];
  switch (ref) {
    case "absolute":
      return d.slice();
    case "frameMin": {
      const lo = Math.min(...d);
      return d.map((v) => v - lo);
    }
    case "storyMin":
      return d.map((v) => v - storyMin);
    case "ends": {
      const [x0, x1] = [xs[0], xs[n - 1]];
      const [d0, d1] = [d[0], d[n - 1]];
      return d.map((v, i) => v - (x1 > x0 ? d0 + ((d1 - d0) * (xs[i] - x0)) / (x1 - x0) : d0));
    }
  }
}

/** The location cursor kept on the clear part (the first and last output stations). */
export const clampLocation = (xs: number[], x: number) => (xs.length ? Math.min(xs[xs.length - 1], Math.max(xs[0], Number.isFinite(x) ? x : xs[0])) : 0);
