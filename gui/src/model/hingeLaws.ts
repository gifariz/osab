// Pure rules and helpers for plastic link laws and frame hinge properties/assignments
//.

import type { Quantity } from "../units/units";
import type { HingeDirection, HingeProperty, HingeYield, LinkDir } from "./types";

/** Frame hinge directions in the order shown in the dialog. */
export const HINGE_DIRS: readonly HingeDirection[] = ["M3", "M2", "T", "P", "V2", "V3"];

/** True for rotational (moment-rotation) hinge directions; false for force-deformation directions. */
export const isMomentHinge = (dir: HingeDirection): boolean => dir === "M3" || dir === "M2" || dir === "T";

/** The saved hinge property `type` implied by its direction. */
export const hingeTypeOf = (dir: HingeDirection): "moment-rotation" | "force-deformation" =>
  isMomentHinge(dir) ? "moment-rotation" : "force-deformation";

/** Unit quantity of a hinge property's deformation axis. */
export const hingeDeformQuantity = (dir: HingeDirection): Quantity => (isMomentHinge(dir) ? "rotation" : "displacement");

/** Unit quantity of a hinge property's force/moment axis. */
export const hingeForceQuantity = (dir: HingeDirection): Quantity => (isMomentHinge(dir) ? "moment" : "force");

/** Unit quantity of a link direction's deformation axis. */
export const linkDeformQuantity = (dir: LinkDir): Quantity => (dir.startsWith("U") ? "displacement" : "rotation");

/** Unit quantity of a link direction's force/moment axis. */
export const linkForceQuantity = (dir: LinkDir): Quantity => (dir.startsWith("U") ? "force" : "moment");

/** Default plastic link backbone points in model base units (m/kN for U1-U3, rad/kN·m for R1-R3). */
export function defaultPlasticPoints(dir: LinkDir): [number, number][] {
  if (dir.startsWith("U")) {
    return [
      [-0.02, -100],
      [-0.005, -80],
      [0, 0],
      [0.005, 80],
      [0.02, 100],
    ];
  }
  return [
    [-0.04, -100],
    [-0.01, -80],
    [0, 0],
    [0.01, 80],
    [0.04, 100],
  ];
}

/** Default B, C, D, E points for a new frame hinge property (relative force and plastic rotation/deformation). */
export function defaultHingePoints(): [number, number][] {
  return [
    [0, 1],
    [0.02, 1.1],
    [0.02, 0.2],
    [0.04, 0.2],
  ];
}

/** Whether a hinge property's force/moment axis is relative to its yield value. */
export const isHingeRelForce = (p: Pick<HingeProperty, "relative">): boolean =>
  Boolean(p.relative?.moment || p.relative?.force);

/** Whether a hinge property's deformation/rotation axis is relative to its yield value. */
export const isHingeRelDeform = (p: Pick<HingeProperty, "relative">): boolean =>
  Boolean(p.relative?.rotation || p.relative?.deformation);

/** Read yield force/moment from a HingeYield (accepting both canonical `moment` and alias `force`). */
export const yieldForceOf = (y?: HingeYield): number | undefined => y?.moment ?? y?.force;

/** Read yield deformation/rotation from a HingeYield (accepting both canonical `rotation` and alias `deformation`). */
export const yieldDeformOf = (y?: HingeYield): number | undefined => y?.rotation ?? y?.deformation;

/** Effective yield force/moment: row override if given, else property default. */
export const effectiveYieldForce = (p: Pick<HingeProperty, "yield">, override?: HingeYield): number | undefined =>
  yieldForceOf(override) ?? yieldForceOf(p.yield);

/** Effective yield deformation/rotation: row override if given, else property default. */
export const effectiveYieldDeform = (p: Pick<HingeProperty, "yield">, override?: HingeYield): number | undefined =>
  yieldDeformOf(override) ?? yieldDeformOf(p.yield);

/**
 * Validates a plastic link backbone (matching `solver/src/check/nonlinear.rs::check_plastic`):
 * - all finite numbers
 * - deformations strictly increasing
 * - contains exact (0, 0)
 * - at least one point on each side of (0, 0)
 * - forces match their side's sign or are 0
 * - first point on each side of (0, 0) has a non-zero force
 */
export function validatePlasticPoints(points: [number, number][]): boolean {
  if (!Array.isArray(points) || points.length < 3) return false;
  for (const p of points) {
    if (!Array.isArray(p) || p.length !== 2 || !Number.isFinite(p[0]) || !Number.isFinite(p[1])) return false;
  }
  for (let i = 1; i < points.length; i++) {
    if (!(points[i][0] > points[i - 1][0])) return false;
  }
  const zero = points.findIndex(([d, f]) => d === 0 && f === 0);
  if (zero <= 0 || zero + 1 >= points.length) return false;
  for (let i = 0; i < zero; i++) if (points[i][1] > 0) return false;
  for (let i = zero + 1; i < points.length; i++) if (points[i][1] < 0) return false;
  if (points[zero - 1][1] === 0 || points[zero + 1][1] === 0) return false;
  return true;
}

/**
 * Validates one side (B, C, D, E) of a frame hinge backbone (matching `solver/src/check/nonlinear.rs::check_hinge_side`):
 * - at least 2 points (B and C), all finite
 * - magnitudes >= 0 (or all <= 0 when `allowNegative` is true and B's force < 0)
 * - B force > 0; C deformation > 0
 * - deformations non-decreasing from B (= 0) through C, D, E
 * - a vertical drop (d === prevD) must strictly fall in force, cannot repeat at the same d,
 *   and any following point must be strictly past prevD * (1 + 1e-3)
 */
export function validateHingeSide(raw: [number, number][], allowNegative = false): boolean {
  if (!Array.isArray(raw) || raw.length < 2) return false;
  for (const p of raw) {
    if (!Array.isArray(p) || p.length !== 2 || !Number.isFinite(p[0]) || !Number.isFinite(p[1])) return false;
  }
  const negate = allowNegative && raw[0][1] < 0;
  const pts: [number, number][] = negate
    ? raw.map(([d, f]) => [-d, -f])
    : raw;
  if (negate) {
    if (raw.some(([d, f]) => d > 0 || f > 0)) return false;
  } else {
    if (raw.some(([d, f]) => d < 0 || f < 0)) return false;
  }
  if (!(pts[0][1] > 0)) return false;
  if (!(pts[1][0] > 0)) return false;
  let prevD = 0;
  let prevF = pts[0][1];
  let justDropped = false;
  for (let k = 1; k < pts.length; k++) {
    const [d, f] = pts[k];
    if (d < prevD) return false;
    if (d === prevD) {
      if (justDropped) return false;
      if (!(f < prevF)) return false;
      justDropped = true;
      prevF = f;
    } else {
      if (justDropped && d <= prevD * (1 + 1e-3)) return false;
      justDropped = false;
      prevD = d;
      prevF = f;
    }
  }
  return true;
}

/** Normalizes a hinge negative side to positive magnitudes for editing/display. */
export function hingeSideMagnitudes(raw: [number, number][]): [number, number][] {
  if (raw.length && raw[0][1] < 0) return raw.map(([d, f]) => [Math.abs(d), Math.abs(f)]);
  return raw.map(([d, f]) => [d, f]);
}

/**
 * Builds the full negative-to-positive preview curve for `PlotPanel` from B-C-D-E points.
 * `scaleDeform` and `scaleForce` convert table values into plot coordinates (e.g. yield * display factor, or 1).
 */
export function hingePreviewCurve(
  pos: [number, number][],
  neg: [number, number][] | undefined,
  scaleDeform: number,
  scaleForce: number,
): [number, number][] {
  const posClean: [number, number][] = pos.map(([d, f], i) => [(i === 0 ? 0 : d) * scaleDeform, f * scaleForce]);
  const negSrc = neg ? hingeSideMagnitudes(neg) : pos;
  const negClean: [number, number][] = negSrc
    .map(([d, f], i): [number, number] => [i === 0 ? 0 : -d * scaleDeform, -f * scaleForce])
    .reverse();
  return [...negClean, [0, 0], ...posClean];
}
