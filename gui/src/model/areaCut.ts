// Dividing and merging areas (Edit > Divide Areas, Edit > Merge Floor Areas). Each returns a new model.
//
// Divide: floors cut along the selected frames (optionally extended to the floor's edges) or along lines through
// the selected joints at an angle; quadrilaterals and triangles divided into n by m, or at points on their edges
// (visible grid lines, selected joints, selected frames). Merge: floors that share edges become one area, the
// assignments of one of them chosen.

import { analysisOrder, areaAxes, isFloor, shapeProblem } from "./area";
import { add, dot, norm, pos, scale, sub } from "./geometry";
import { gridCrossings } from "./gridSystems";
import { angleLimitsOf } from "./objectTypes";
import { AREA_NAME, drawnNodeDefaults, findNodeAt, gridOf, leftAlone, nextNumber, nodeById, oneElement } from "./ops";
import type { Area, Id, Model, Vec3 } from "./types";

type P2 = [number, number];

const clone = <T>(v: T): T => structuredClone(v);

/** An area's plane: a corner, two in-plane axes and the normal (the area's local axes). */
interface Plane {
  o: Vec3;
  e1: Vec3;
  e2: Vec3;
  n: Vec3;
}

const planeOf = (p: Vec3[]): Plane => {
  const [e1, e2, n] = areaAxes(p);
  return { o: p[0], e1, e2, n };
};
const to2 = (pl: Plane, q: Vec3): P2 => [dot(sub(q, pl.o), pl.e1), dot(sub(q, pl.o), pl.e2)];
const to3 = (pl: Plane, u: P2): Vec3 => add(pl.o, add(scale(pl.e1, u[0]), scale(pl.e2, u[1])));

const size2 = (poly: P2[]) => {
  const xs = poly.map((p) => p[0]);
  const ys = poly.map((p) => p[1]);
  return Math.max(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys), 1e-9);
};

/** Distance from q to the segment a-b (2D). */
function segDist(q: P2, a: P2, b: P2): number {
  const d: P2 = [b[0] - a[0], b[1] - a[1]];
  const l2 = d[0] * d[0] + d[1] * d[1];
  const t = l2 > 0 ? Math.min(1, Math.max(0, ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2)) : 0;
  return Math.hypot(q[0] - a[0] - t * d[0], q[1] - a[1] - t * d[1]);
}

/** q strictly inside the polygon (not within tol of its boundary). */
function strictlyInside(poly: P2[], q: P2, tol: number): boolean {
  for (let i = 0; i < poly.length; i++) if (segDist(q, poly[i], poly[(i + 1) % poly.length]) <= tol) return false;
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > q[1] !== yj > q[1] && q[0] < ((xj - xi) * (q[1] - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

const same = (a: P2, b: P2, tol: number) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= tol;

/**
 * Splits a simple polygon along the line through `a` with direction `d`: at each chord (a stretch of the line
 * inside the polygon, from boundary to boundary) for which `keep(t0, t1)` holds, t measured along the unit
 * direction from `a`. Returns the pieces, in the polygon's turning direction.
 */
export function cutPolygon(poly: P2[], a: P2, d: P2, keep: (t0: number, t1: number) => boolean): P2[][] {
  const len = Math.hypot(d[0], d[1]);
  if (!(len > 0) || poly.length < 3) return [poly];
  const u: P2 = [d[0] / len, d[1] / len];
  const nrm: P2 = [-u[1], u[0]];
  const tol = 1e-7 * size2(poly);
  const side = (p: P2) => {
    const s = (p[0] - a[0]) * nrm[0] + (p[1] - a[1]) * nrm[1];
    return Math.abs(s) <= tol ? 0 : s;
  };
  // The boundary with the line's crossings put in.
  const ring: P2[] = [];
  const on: P2[] = [];
  for (let i = 0; i < poly.length; i++) {
    const p = poly[i];
    const q = poly[(i + 1) % poly.length];
    const sp = side(p);
    const sq = side(q);
    ring.push(p);
    if (sp === 0) on.push(p);
    if (sp * sq < 0) {
      const f = sp / (sp - sq);
      const x: P2 = [p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])];
      ring.push(x);
      on.push(x);
    }
  }
  const tOf = (p: P2) => (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1];
  const pts = on.map((p) => ({ p, t: tOf(p) })).sort((x, y) => x.t - y.t);
  const chords: [P2, P2][] = [];
  for (let k = 0; k + 1 < pts.length; k++) {
    const [A, B] = [pts[k], pts[k + 1]];
    if (B.t - A.t <= tol) continue;
    const mid: P2 = [(A.p[0] + B.p[0]) / 2, (A.p[1] + B.p[1]) / 2];
    if (strictlyInside(poly, mid, tol) && keep(A.t, B.t)) chords.push([A.p, B.p]);
  }
  let pieces: P2[][] = [ring];
  for (const [A, B] of chords) {
    const mid: P2 = [(A[0] + B[0]) / 2, (A[1] + B[1]) / 2];
    const next: P2[][] = [];
    for (const piece of pieces) {
      const ia = piece.findIndex((p) => same(p, A, tol));
      const ib = piece.findIndex((p) => same(p, B, tol));
      if (ia < 0 || ib < 0 || !strictlyInside(piece, mid, tol)) {
        next.push(piece);
        continue;
      }
      const walk = (from: number, to: number) => {
        const out: P2[] = [];
        for (let k = from; ; k = (k + 1) % piece.length) {
          out.push(piece[k]);
          if (k === to) break;
        }
        return out;
      };
      next.push(walk(ia, ib), walk(ib, ia));
    }
    pieces = next;
  }
  return pieces.filter((p) => p.length >= 3);
}

/** Joints added during one edit: at a point a joint is already at, that one. */
class Joints {
  private next: number;
  constructor(private m: Model) {
    this.next = nextNumber(m.nodes.map((n) => n.id), "");
  }
  at(p: Vec3): Id {
    const found = findNodeAt(this.m, p);
    if (found) return found.id;
    const id = String(this.next++);
    const c = p.map((v) => Math.round(v * 1e9) / 1e9) as Vec3;
    this.m.nodes.push({ id, x: c[0], y: c[1], z: c[2], ...drawnNodeDefaults(this.m, c) });
    return id;
  }
}

const nextAreaName = (m: Model) => AREA_NAME + nextNumber(m.areas.map((a) => a.id), AREA_NAME);

/**
 * Replaces an area by pieces (corner points, in the area's turning direction): each piece keeps the area's
 * assignments (not a stored mesh), its area loads and its groups. None when a piece cannot be analysed (the area
 * stays as it is). Returns the pieces' ids, or null.
 */
function replaceArea(model: Model, area: Area, corners: Vec3[][]): Id[] | null {
  const meshed = !oneElement(model, area);
  if (corners.some((c) => shapeProblem(c, meshed))) return null;
  const joints = new Joints(model);
  const ids: Id[] = [];
  for (const c of corners) {
    const nodes = c.map((p) => joints.at(p));
    if (new Set(nodes).size !== nodes.length) return null;
    const piece: Area = { ...clone(area), id: nextAreaName(model), nodes: analysisOrder(nodes, c) };
    delete piece.user_mesh;
    model.areas.push(piece);
    ids.push(piece.id);
  }
  model.areas = model.areas.filter((a) => a.id !== area.id);
  for (const pat of model.load_patterns) {
    const loads = pat.area_loads.filter((l) => l.area === area.id);
    if (!loads.length) continue;
    pat.area_loads = pat.area_loads.filter((l) => l.area !== area.id);
    for (const id of ids) for (const l of loads) pat.area_loads.push({ ...l, area: id });
  }
  for (const g of model.groups ?? []) if (g.areas?.includes(area.id)) g.areas = [...g.areas.filter((x) => x !== area.id), ...ids];
  return ids;
}

/** How Divide Areas divides. */
export type DivideSpec =
  | { kind: "frames"; frames: Id[]; extend: boolean }
  | { kind: "joints"; nodes: Id[]; angle: number }
  | { kind: "count"; n1: number; n2: number }
  | { kind: "points"; grid: boolean; nodes: Id[]; frames: Id[] };

/** What a divide did: the pieces made (and the areas left whole), and the areas it could not divide. */
export interface DivideResult {
  model: Model;
  ids: Id[];
  divided: number;
  skipped: Id[];
}

/**
 * Edit > Divide Areas. `frames`: floors cut along each selected frame that lies in their plane and runs across
 * them from edge to edge (with `extend`, along its whole line). `joints`: floors cut along a line through each
 * selected joint in them, at `angle` degrees from global X (seen from above), from edge to edge. `count`:
 * quadrilaterals and triangles into n1 by n2 (a triangle n1 by n1). `points`: quadrilaterals and triangles
 * divided at points on their edges: crossings with the visible grid lines, selected joints, crossings with the
 * selected frames (a quadrilateral along lines to the matching point of the opposite edge, a triangle to the
 * opposite corner). Areas that cannot be divided so stay as they are (`skipped`).
 */
export function divideAreasBy(m: Model, ids: Id[], spec: DivideSpec): DivideResult {
  const model = clone(m);
  const out: Id[] = [];
  const skipped: Id[] = [];
  let divided = 0;
  const lim = angleLimitsOf(model).beam_floor;
  for (const id of ids) {
    const area = model.areas.find((a) => a.id === id);
    if (!area) continue;
    const p = area.nodes.map((n) => pos(nodeById(model, n)!));
    const floor = isFloor(p, lim);
    let pieces: Vec3[][] | null = null;
    if (spec.kind === "frames" || spec.kind === "joints") {
      if (!floor) {
        skipped.push(id);
        out.push(id);
        continue;
      }
      pieces = cutFloor(model, p, spec);
    } else if (p.length !== 3 && p.length !== 4) {
      skipped.push(id);
      out.push(id);
      continue;
    } else if (spec.kind === "count") {
      pieces = byCount(p, spec.n1, spec.n2);
    } else {
      pieces = byPoints(model, p, spec);
    }
    if (!pieces || pieces.length < 2) {
      out.push(id);
      continue;
    }
    const made = replaceArea(model, area, pieces);
    if (!made) {
      skipped.push(id);
      out.push(id);
      continue;
    }
    divided++;
    out.push(...made);
  }
  return { model, ids: out, divided, skipped };
}

/** A floor (corners p) cut along the selected frames or along lines through the selected joints. */
function cutFloor(m: Model, p: Vec3[], spec: Extract<DivideSpec, { kind: "frames" | "joints" }>): Vec3[][] | null {
  const pl = planeOf(p);
  const poly = p.map((q) => to2(pl, q));
  const tolPlane = 1e-6 * Math.max(size2(poly), 1);
  const inPlane = (q: Vec3) => Math.abs(dot(sub(q, pl.o), pl.n)) <= tolPlane;
  let pieces: P2[][] = [poly];
  const cut = (a: P2, d: P2, keep: (t0: number, t1: number) => boolean) => {
    pieces = pieces.flatMap((piece) => cutPolygon(piece, a, d, keep));
  };
  const tol = 1e-7 * size2(poly);
  if (spec.kind === "frames") {
    for (const fid of spec.frames) {
      const f = m.frames.find((x) => x.id === fid);
      if (!f) continue;
      const [A, B] = f.nodes.map((n) => pos(nodeById(m, n)!));
      if (!inPlane(A) || !inPlane(B)) continue;
      const a = to2(pl, A);
      const b = to2(pl, B);
      const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
      if (!(len > tol)) continue;
      cut(a, [b[0] - a[0], b[1] - a[1]], spec.extend ? () => true : (t0, t1) => t0 >= -tol && t1 <= len + tol);
    }
  } else {
    const r = (spec.angle * Math.PI) / 180;
    const dir: Vec3 = [Math.cos(r), Math.sin(r), 0];
    const d: P2 = [dot(dir, pl.e1), dot(dir, pl.e2)];
    if (!(Math.hypot(d[0], d[1]) > 1e-9)) return null;
    for (const nid of spec.nodes) {
      const n = nodeById(m, nid);
      if (!n || !inPlane(pos(n))) continue;
      const a = to2(pl, pos(n));
      // The chord through the joint (t = 0 at the joint).
      cut(a, d, (t0, t1) => t0 <= tol && t1 >= -tol);
    }
  }
  return pieces.map((piece) => piece.map((q) => to3(pl, q)));
}

/** n1 x n2 pieces (n1 along edge 1-2); a triangle n1 x n1 triangles. */
function byCount(p: Vec3[], n1: number, n2: number): Vec3[][] {
  if (p.length === 3) {
    const at = (i: number, j: number): Vec3 => {
      const [l2, l3] = [i / n1, j / n1];
      const l1 = 1 - l2 - l3;
      return add(add(scale(p[0], l1), scale(p[1], l2)), scale(p[2], l3));
    };
    const out: Vec3[][] = [];
    for (let j = 0; j < n1; j++)
      for (let i = 0; i + j < n1; i++) {
        out.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
        if (i + j + 1 < n1) out.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
      }
    return out;
  }
  const us = Array.from({ length: n1 + 1 }, (_, i) => i / n1);
  const vs = Array.from({ length: n2 + 1 }, (_, j) => j / n2);
  return quadGrid(p, us, vs);
}

/** The point of a quadrilateral at (u, v): u along edge 1-2, v along edge 1-4 (bilinear). */
const quadAt = (p: Vec3[], u: number, v: number): Vec3 =>
  add(add(scale(p[0], (1 - u) * (1 - v)), scale(p[1], u * (1 - v))), add(scale(p[2], u * v), scale(p[3], (1 - u) * v)));

function quadGrid(p: Vec3[], us: number[], vs: number[]): Vec3[][] {
  const out: Vec3[][] = [];
  for (let j = 0; j + 1 < vs.length; j++)
    for (let i = 0; i + 1 < us.length; i++) out.push([quadAt(p, us[i], vs[j]), quadAt(p, us[i + 1], vs[j]), quadAt(p, us[i + 1], vs[j + 1]), quadAt(p, us[i], vs[j + 1])]);
  return out;
}

/** Points strictly inside an area's edges: per edge, the parameters (0 at its start, 1 at its end). */
function edgePoints(m: Model, p: Vec3[], spec: Extract<DivideSpec, { kind: "points" }>): number[][] {
  const n = p.length;
  const span = Math.max(...p.map((a) => Math.max(...p.map((b) => norm(sub(a, b))))));
  const tol = 1e-6 * Math.max(span, 1);
  const out: number[][] = p.map(() => []);
  const addAt = (k: number, s: number) => {
    const len = norm(sub(p[(k + 1) % n], p[k]));
    if (s * len > tol && (1 - s) * len > tol) out[k].push(s);
  };
  for (let k = 0; k < n; k++) {
    const A = p[k];
    const B = p[(k + 1) % n];
    const AB = sub(B, A);
    const L = norm(AB);
    if (!(L > tol)) continue;
    // Each visible grid line is a vertical plane; where an edge crosses it.
    if (spec.grid) for (const s of gridCrossings(gridOf(m), A, B)) addAt(k, s);
    for (const nid of spec.nodes) {
      const q = nodeById(m, nid);
      if (!q) continue;
      const s = dot(sub(pos(q), A), AB) / (L * L);
      if (norm(sub(pos(q), add(A, scale(AB, s)))) <= tol) addAt(k, s);
    }
    for (const fid of spec.frames) {
      const f = m.frames.find((x) => x.id === fid);
      if (!f) continue;
      const [C, D] = f.nodes.map((id) => pos(nodeById(m, id)!));
      // The closest points of the two segments; a crossing when they meet.
      const CD = sub(D, C);
      const w = sub(A, C);
      const a = dot(AB, AB);
      const b = dot(AB, CD);
      const c = dot(CD, CD);
      const dd = dot(AB, w);
      const e = dot(CD, w);
      const den = a * c - b * b;
      if (!(Math.abs(den) > 1e-12 * a * c)) continue;
      const s = (b * e - c * dd) / den;
      const t = (a * e - b * dd) / den;
      if (t < -1e-9 || t > 1 + 1e-9) continue;
      const P = add(A, scale(AB, s));
      const Q = add(C, scale(CD, t));
      if (norm(sub(P, Q)) <= tol) addAt(k, s);
    }
  }
  return out;
}

/** A quadrilateral or triangle divided at points on its edges. */
function byPoints(m: Model, p: Vec3[], spec: Extract<DivideSpec, { kind: "points" }>): Vec3[][] | null {
  const pts = edgePoints(m, p, spec);
  if (pts.every((l) => !l.length)) return null;
  const uniq = (v: number[]) => [...v].sort((x, y) => x - y).filter((x, i, a) => i === 0 || x - a[i - 1] > 1e-9);
  if (p.length === 4) {
    const us = uniq([0, 1, ...pts[0], ...pts[2].map((s) => 1 - s)]);
    const vs = uniq([0, 1, ...pts[3].map((s) => 1 - s), ...pts[1]]);
    return quadGrid(p, us, vs);
  }
  // A triangle: each point joined to the opposite corner, piece by piece.
  let tris: Vec3[][] = [p];
  for (let k = 0; k < 3; k++)
    for (const s of pts[k]) {
      const P = add(p[k], scale(sub(p[(k + 1) % 3], p[k]), s));
      tris = tris.flatMap((t) => splitTriangleAt(t, P));
    }
  return tris;
}

/** A triangle split in two by the line from P (on one of its edges, not a corner) to the opposite corner. */
function splitTriangleAt(t: Vec3[], P: Vec3): Vec3[][] {
  const span = Math.max(norm(sub(t[1], t[0])), norm(sub(t[2], t[1])), norm(sub(t[0], t[2])));
  const tol = 1e-6 * Math.max(span, 1);
  for (let k = 0; k < 3; k++) {
    const A = t[k];
    const B = t[(k + 1) % 3];
    const C = t[(k + 2) % 3];
    const AB = sub(B, A);
    const s = dot(sub(P, A), AB) / dot(AB, AB);
    if (s * norm(AB) <= tol || (1 - s) * norm(AB) <= tol) continue;
    if (norm(sub(P, add(A, scale(AB, s)))) > tol) continue;
    return [
      [A, P, C],
      [P, B, C],
    ];
  }
  return [t];
}

/** One merged floor of Merge Floor Areas: the areas merged, the area whose assignments it takes, its corners. */
export interface MergeGroup {
  areas: Id[];
  from: Id;
  nodes: Id[];
}

/** Why a group of selected floors cannot be merged. */
export type MergeProblem = "notFloors" | "notFlat" | "hole" | "shape";

export interface MergePlan {
  groups: MergeGroup[];
  /** Selected floors that share no edge with another selected floor (left as they are). */
  alone: Id[];
  /** Groups that cannot be merged, with why. */
  refused: { areas: Id[]; why: MergeProblem }[];
}

/**
 * Edit > Merge Floor Areas, worked out: the selected floors (not openings) that share edges make groups; each
 * group becomes one area whose outline is the group's outer edges (common edges removed; a corner of one floor
 * lying on another's edge counts as on that edge). A group must lie in one plane, have one outline (no hole) and
 * give an area that can be analysed. Its assignments come from `from` when it is in the group, else from the
 * group's first floor.
 */
export function planMerge(m: Model, ids: Id[], from?: Id): MergePlan {
  const lim = angleLimitsOf(m).beam_floor;
  const pt = (n: Id) => pos(nodeById(m, n)!);
  const floors = ids
    .map((id) => m.areas.find((a) => a.id === id))
    .filter((a): a is Area => !!a && !a.opening && isFloor(a.nodes.map(pt), lim));
  const plan: MergePlan = { groups: [], alone: [], refused: [] };
  if (floors.length < 2) {
    plan.alone = floors.map((a) => a.id);
    return plan;
  }
  // Each floor's outline with the other floors' corners that lie on its edges put in.
  const corners = new Set(floors.flatMap((a) => a.nodes));
  const span = (a: Area) => {
    const p = a.nodes.map(pt);
    return Math.max(...p.map((x) => Math.max(...p.map((y) => norm(sub(x, y))))));
  };
  const rings = new Map<Id, Id[]>();
  for (const a of floors) {
    const tol = 1e-6 * Math.max(span(a), 1);
    const ring: Id[] = [];
    for (let k = 0; k < a.nodes.length; k++) {
      const i = a.nodes[k];
      const j = a.nodes[(k + 1) % a.nodes.length];
      ring.push(i);
      const A = pt(i);
      const AB = sub(pt(j), A);
      const L2 = dot(AB, AB);
      const on: [number, Id][] = [];
      for (const n of corners) {
        if (n === i || n === j) continue;
        const q = pt(n);
        const s = dot(sub(q, A), AB) / L2;
        if (s <= 1e-9 || s >= 1 - 1e-9) continue;
        if (norm(sub(q, add(A, scale(AB, s)))) <= tol) on.push([s, n]);
      }
      on.sort((x, y) => x[0] - y[0]);
      ring.push(...on.map(([, n]) => n));
    }
    rings.set(a.id, ring);
  }
  // Edges: an edge two floors share is common.
  const key = (a: Id, b: Id) => (a < b ? `${a}|${b}` : `${b}|${a}`);
  const users = new Map<string, Id[]>();
  for (const [id, ring] of rings)
    for (let k = 0; k < ring.length; k++) {
      const e = key(ring[k], ring[(k + 1) % ring.length]);
      users.set(e, [...(users.get(e) ?? []), id]);
    }
  // Groups: floors joined through common edges.
  const parent = new Map(floors.map((a) => [a.id, a.id]));
  const root = (x: Id): Id => (parent.get(x) === x ? x : root(parent.get(x)!));
  for (const u of users.values()) if (u.length === 2) parent.set(root(u[0]), root(u[1]));
  const groups = new Map<Id, Id[]>();
  for (const a of floors) groups.set(root(a.id), [...(groups.get(root(a.id)) ?? []), a.id]);
  for (const members of groups.values()) {
    if (members.length < 2) {
      plan.alone.push(...members);
      continue;
    }
    const source = from && members.includes(from) ? from : members[0];
    const srcArea = m.areas.find((a) => a.id === source)!;
    // One plane.
    const pl = planeOf(srcArea.nodes.map(pt));
    const all = members.flatMap((id) => rings.get(id)!);
    const sz = Math.max(...members.map((id) => span(m.areas.find((a) => a.id === id)!)));
    if (all.some((n) => Math.abs(dot(sub(pt(n), pl.o), pl.n)) > 1e-6 * Math.max(sz, 1))) {
      plan.refused.push({ areas: members, why: "notFlat" });
      continue;
    }
    // The outline: edges only one floor of the group uses, each in its floor's direction, chained.
    const next = new Map<Id, Id[]>();
    let count = 0;
    for (const id of members) {
      const ring = rings.get(id)!;
      for (let k = 0; k < ring.length; k++) {
        const [i, j] = [ring[k], ring[(k + 1) % ring.length]];
        if ((users.get(key(i, j)) ?? []).filter((x) => members.includes(x)).length !== 1) continue;
        next.set(i, [...(next.get(i) ?? []), j]);
        count++;
      }
    }
    if ([...next.values()].some((v) => v.length !== 1)) {
      plan.refused.push({ areas: members, why: "hole" });
      continue;
    }
    const start = next.keys().next().value as Id;
    const outline: Id[] = [];
    for (let n = start; outline.length <= count; n = next.get(n)![0]) {
      outline.push(n);
      if (next.get(n)![0] === start) break;
    }
    if (outline.length !== count) {
      plan.refused.push({ areas: members, why: "hole" });
      continue;
    }
    // Corners in a straight line with their neighbours are kept (joints there may carry other objects).
    const pts = outline.map(pt);
    if (shapeProblem(pts, !oneElement(m, srcArea))) {
      plan.refused.push({ areas: members, why: "shape" });
      continue;
    }
    plan.groups.push({ areas: members, from: source, nodes: analysisOrder(outline, pts) });
  }
  return plan;
}

/**
 * Merges the planned groups: each becomes one area with its source floor's assignments and area loads (the other
 * floors' loads go), in the groups the floors were in; joints left with nothing attached and nothing assigned
 * (no restraint, spring, mass or load) are deleted. Returns the new areas' ids.
 */
export function mergeFloorAreas(m: Model, plan: MergePlan): { model: Model; ids: Id[] } {
  const model = clone(m);
  const ids: Id[] = [];
  const gone = new Set<Id>();
  for (const g of plan.groups) {
    const src = model.areas.find((a) => a.id === g.from)!;
    const merged: Area = { ...clone(src), id: nextAreaName(model), nodes: g.nodes };
    delete merged.user_mesh;
    model.areas.push(merged);
    ids.push(merged.id);
    for (const id of g.areas) gone.add(id);
    for (const pat of model.load_patterns) {
      const loads = pat.area_loads.filter((l) => l.area === g.from);
      pat.area_loads = pat.area_loads.filter((l) => !g.areas.includes(l.area));
      for (const l of loads) pat.area_loads.push({ ...l, area: merged.id });
    }
    for (const grp of model.groups ?? [])
      if (grp.areas?.some((x) => g.areas.includes(x))) grp.areas = [...grp.areas.filter((x) => !g.areas.includes(x)), merged.id];
  }
  const freed = new Set(leftAlone(model, new Set(), new Set(), gone));
  model.areas = model.areas.filter((a) => !gone.has(a.id));
  const assigned = new Set<Id>([
    ...model.supports.map((s) => s.node),
    ...model.springs.map((s) => s.node),
    ...(model.masses ?? []).map((s) => s.node),
    ...model.load_patterns.flatMap((p) => p.node_loads.map((l) => l.node)),
  ]);
  const drop = new Set([...freed].filter((n) => !assigned.has(n)));
  if (drop.size) {
    model.nodes = model.nodes.filter((n) => !drop.has(n.id));
    for (const grp of model.groups ?? []) if (grp.nodes) grp.nodes = grp.nodes.filter((n) => !drop.has(n));
  }
  return { model, ids };
}

/** The plane of an area's corners for drawing it flat: 2D coordinates of each corner (the area's local axes). */
export function flatCorners(m: Model, ref: Id, nodes: Id[]): P2[] {
  const a = m.areas.find((x) => x.id === ref)!;
  const pl = planeOf(a.nodes.map((n) => pos(nodeById(m, n)!)));
  return nodes.map((n) => to2(pl, pos(nodeById(m, n)!)));
}

