// A frame piece of a deformed or mode shape as a cubic curve (Results pane, Cubic curve): the displacement between
// its two ends interpolated from the ends' displacements and rotations alone, as the beam's shape with no load
// between its ends (cubic Hermite functions across the axis, linear along it). Member loads between the ends are
// left out of the curve (it shows the shape of end actions only); the stations' own displacements are what the
// straight-line drawing shows. At an end with a bending release the member's own end rotation is not the joint's:
// the curve then takes the slope that makes its bending zero at that end (in the released plane only), which is
// the end-actions-only shape of a released member. docs/SOURCES.md, "Cubic curve".

import type { Disp, Vec3 } from "../model/types";

/** Segments a cubic curve is drawn with. */
export const CUBIC_SEGMENTS = 16;

/**
 * The bending releases at a piece's two ends, with the member's local axes 2 and 3: M3 frees the bending in the
 * 1-2 plane (along local 2), M2 the bending in the 1-3 plane (along local 3).
 */
export interface CurveReleases {
  axes: [Vec3, Vec3];
  i: ("M2" | "M3")[];
  j: ("M2" | "M3")[];
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const lin = (...terms: [number, Vec3][]): Vec3 => terms.reduce<Vec3>((s, [c, v]) => [s[0] + c * v[0], s[1] + c * v[1], s[2] + c * v[2]], [0, 0, 0]);

/**
 * The points of a piece from `a` to `b` (undeformed) whose ends move by `da` and `db` (displacements and rotations,
 * global axes), the displacements times `k`: `n` + 1 points, each with where it is drawn (`p`) and its displacement
 * (`d`, the motion an animation swings). The slope across the axis at an end is its rotation times the axis
 * (rotation x axis), so a rotation about local 3 lifts the curve along local 2 and one about local 2 lowers it
 * along local 3; the part along the axis is linear between the ends. A piece of no length is its two ends.
 */
export function cubicPoints(a: Vec3, b: Vec3, da: Disp, db: Disp, k: number, n = CUBIC_SEGMENTS, released?: CurveReleases): { p: Vec3; d: Vec3 }[] {
  const axis = sub(b, a);
  const L = Math.hypot(...axis);
  const ua: Vec3 = [da.ux, da.uy, da.uz];
  const ub: Vec3 = [db.ux, db.uy, db.uz];
  if (!(L > 0)) return [{ p: lin([1, a], [k, ua]), d: lin([k, ua]) }, { p: lin([1, b], [k, ub]), d: lin([k, ub]) }];
  const e1: Vec3 = [axis[0] / L, axis[1] / L, axis[2] / L];
  // Across the axis: each end's displacement without its part along the axis, and its slope.
  const across = (u: Vec3): Vec3 => lin([1, u], [-dot(u, e1), e1]);
  const [ta, tb] = [across(ua), across(ub)];
  // (Rotations missing from older results count as none.)
  let [sa, sb] = [cross([da.rx ?? 0, da.ry ?? 0, da.rz ?? 0], e1), cross([db.rx ?? 0, db.ry ?? 0, db.rz ?? 0], e1)];
  // A released end: in the released plane the slope that makes the curvature zero there (both ends: a straight line).
  for (const [e, m] of released ? ([[released.axes[0], "M3"], [released.axes[1], "M2"]] as const) : []) {
    const [ri, rj] = [released!.i.includes(m), released!.j.includes(m)];
    if (!ri && !rj) continue;
    const chord = (dot(tb, e) - dot(ta, e)) / L;
    const [s0, s1] = [dot(sa, e), dot(sb, e)];
    const [n0, n1] = ri && rj ? [chord, chord] : ri ? [(3 * chord - s1) / 2, s1] : [s0, (3 * chord - s0) / 2];
    sa = lin([1, sa], [n0 - s0, e]);
    sb = lin([1, sb], [n1 - s1, e]);
  }
  const [aa, ab] = [dot(ua, e1), dot(ub, e1)];
  const out: { p: Vec3; d: Vec3 }[] = [];
  for (let i = 0; i <= n; i++) {
    const x = i / n;
    const h1 = 1 - 3 * x * x + 2 * x ** 3;
    const h2 = L * (x - 2 * x * x + x ** 3);
    const h3 = 3 * x * x - 2 * x ** 3;
    const h4 = L * (x ** 3 - x * x);
    const u = lin([h1, ta], [h2, sa], [h3, tb], [h4, sb], [(1 - x) * aa + x * ab, e1]);
    const d = lin([k, u]);
    out.push({ p: lin([1, a], [x, axis], [1, d]), d });
  }
  return out;
}
