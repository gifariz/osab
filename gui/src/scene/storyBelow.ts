// Plan views: the columns and walls of the story below, drawn with their outlines at the plan's level. A
// column is its section's outline at its joint, filled; a wall is a band as thick as its section along its plan line.
// Wall pieces on one line are joined into one band, and bands meeting at a corner or crossing each other are
// drawn as one outline (the edges inside another band are left out).

import { add, localAxes, pos, scale } from "../model/geometry";
import { frameCentroidOffsets } from "../model/insertion";
import { objectTypes } from "../model/objectTypes";
import type { Id, Model, Vec3 } from "../model/types";
import { endOffsets } from "../model/offsets";
import { capTriangles, frameEndFaces, sectionFaces } from "./areas";
import { nodeOf } from "./lookup";

type P = [number, number];

/** One outline edge in plan, and the object it belongs to. */
export interface BelowEdge {
  a: Vec3;
  b: Vec3;
  kind: "frame" | "area";
  id: Id;
}

/** A column's filled section in plan: triangles (x, y, z per corner) at the plan's level. */
export interface BelowFill {
  positions: number[];
  id: Id;
}

/** A wall's plan line: centre line from `a` to `b`, its thickness and the areas it stands for. */
interface WallLine {
  a: P;
  b: P;
  t: number;
  ids: Id[];
}

const dot = (u: P, v: P) => u[0] * v[0] + u[1] * v[1];
const cross = (u: P, v: P) => u[0] * v[1] - u[1] * v[0];
const minus = (u: P, v: P): P => [u[0] - v[0], u[1] - v[1]];
const plus = (u: P, v: P): P => [u[0] + v[0], u[1] + v[1]];
const times = (u: P, s: number): P => [u[0] * s, u[1] * s];
const len = (u: P) => Math.hypot(u[0], u[1]);

/**
 * The story below a plan at height `at`: objects reaching into the space between the next lower story level
 * (`below`; none: everything lower) and `at`. Returns the outline edges at height `at`. `tol`: the length
 * under which points are the same. `fills`, when given, receives each column's section as filled triangles.
 */
export function storyBelowEdges(m: Model, at: number, below: number | null, tol: number, skipFrame: (id: Id) => boolean, skipArea: (id: Id) => boolean, fills?: BelowFill[]): BelowEdge[] {
  const types = objectTypes(m);
  const lo = below ?? -Infinity;
  const inStory = (zs: number[]) => Math.min(...zs) < at - tol && Math.max(...zs) > lo + tol;
  const out: BelowEdge[] = [];

  // Columns: the section outline at the column's end nearer the plan, moved to the plan's height.
  let offsets: Map<Id, [number, number]> | undefined;
  for (const f of m.frames) {
    if (types.frames.get(f.id) !== "column" || skipFrame(f.id)) continue;
    const na = nodeOf(m, f.nodes[0]);
    const nb = nodeOf(m, f.nodes[1]);
    const sec = m.sections.find((s) => s.id === f.section);
    if (!na || !nb || !sec || !inStory([na.z, nb.z])) continue;
    const [, ax2, ax3] = localAxes(pos(na), pos(nb), f.angle ?? 0);
    // The section at the end nearer the plan (a nonprismatic column's variation there).
    const near: 0 | 1 = Math.abs(nb.z - at) <= Math.abs(na.z - at) ? 1 : 0;
    if (sec.nonprismatic) offsets ??= endOffsets(m);
    const faces = sec.nonprismatic ? frameEndFaces(m, f, near, offsets!.get(f.id) ?? [0, 0]) : sectionFaces(m, sec);
    const pts = faces.flatMap((x) => x.outer);
    if (!pts.length) continue;
    const span = (k: 0 | 1): [number, number] => [Math.min(...pts.map((q) => q[k])), Math.max(...pts.map((q) => q[k]))];
    const [ci, cj] = frameCentroidOffsets(m, f, { h: span(0), v: span(1) });
    const [end, off] = near === 1 ? [pos(nb), cj] : [pos(na), ci];
    const base = add(end, off);
    const place = ([h, v]: P): Vec3 => {
      const q = add(base, add(scale(ax2, v), scale(ax3, h)));
      return [q[0], q[1], at];
    };
    for (const face of faces) {
      if (fills) {
        const corners = [face.outer, ...face.holes].flat();
        fills.push({ positions: capTriangles(face).flatMap((tri) => tri.flatMap((i) => place(corners[i]))), id: f.id });
      }
      for (const ring of [face.outer, ...face.holes]) {
        for (let k = 0; k < ring.length; k++) out.push({ a: place(ring[k]), b: place(ring[(k + 1) % ring.length]), kind: "frame", id: f.id });
      }
    }
  }

  // Walls: each wall's plan line (its two corners farthest apart in plan) with its section's thickness.
  const lines: WallLine[] = [];
  for (const ar of m.areas) {
    if (types.areas.get(ar.id) !== "wall" || skipArea(ar.id)) continue;
    const ps = ar.nodes.map((id) => nodeOf(m, id));
    if (ps.some((n) => !n) || !inStory(ps.map((n) => n!.z))) continue;
    const xy = ps.map((n): P => [n!.x, n!.y]);
    let best: [P, P] = [xy[0], xy[0]];
    for (let i = 0; i < xy.length; i++) for (let j = i + 1; j < xy.length; j++) if (len(minus(xy[i], xy[j])) > len(minus(best[0], best[1]))) best = [xy[i], xy[j]];
    if (len(minus(best[0], best[1])) <= tol) continue;
    const t = m.area_sections.find((s) => s.id === ar.section)?.thickness ?? 0;
    lines.push({ a: best[0], b: best[1], t, ids: [ar.id] });
  }
  for (const e of wallOutline(joinCollinear(lines, tol), tol)) out.push({ a: [e.a[0], e.a[1], at], b: [e.b[0], e.b[1], at], kind: "area", id: e.id });
  return out;
}

/** Wall pieces on one line with the same thickness, overlapping or touching, joined into one line. */
export function joinCollinear(lines: WallLine[], tol: number): WallLine[] {
  const parent = lines.map((_, i) => i);
  const root = (i: number): number => (parent[i] === i ? i : (parent[i] = root(parent[i])));
  const dir = (w: WallLine) => times(minus(w.b, w.a), 1 / len(minus(w.b, w.a)));
  // Pieces sorted by their box, so only neighbours are compared.
  const order = lines.map((_, i) => i).sort((i, j) => Math.min(lines[i].a[0], lines[i].b[0]) - Math.min(lines[j].a[0], lines[j].b[0]));
  for (let x = 0; x < order.length; x++) {
    const p = lines[order[x]];
    const d = dir(p);
    const pMax = Math.max(p.a[0], p.b[0]);
    for (let y = x + 1; y < order.length; y++) {
      const q = lines[order[y]];
      if (Math.min(q.a[0], q.b[0]) > pMax + tol) break;
      if (Math.abs(p.t - q.t) > tol) continue;
      // Parallel and on the same line.
      if (Math.abs(cross(d, minus(q.a, p.a))) > tol || Math.abs(cross(d, minus(q.b, p.a))) > tol) continue;
      // Overlapping or touching along it.
      const [s0, s1] = [dot(minus(q.a, p.a), d), dot(minus(q.b, p.a), d)];
      const pl = len(minus(p.b, p.a));
      if (Math.max(s0, s1) < -tol || Math.min(s0, s1) > pl + tol) continue;
      parent[root(order[y])] = root(order[x]);
    }
  }
  const groups = new Map<number, WallLine[]>();
  lines.forEach((w, i) => groups.set(root(i), [...(groups.get(root(i)) ?? []), w]));
  return [...groups.values()].map((g) => {
    const o = g[0].a;
    const d = dir(g[0]);
    const s = g.flatMap((w) => [dot(minus(w.a, o), d), dot(minus(w.b, o), d)]);
    return { a: plus(o, times(d, Math.min(...s))), b: plus(o, times(d, Math.max(...s))), t: g[0].t, ids: g.flatMap((w) => w.ids) };
  });
}

/** Distance from a point to a segment. */
function toSegment(p: P, a: P, b: P): number {
  const ab = minus(b, a);
  const l2 = dot(ab, ab);
  const s = l2 > 0 ? Math.max(0, Math.min(1, dot(minus(p, a), ab) / l2)) : 0;
  return len(minus(p, plus(a, times(ab, s))));
}

/**
 * The outline of the wall bands: each band a rectangle (an end meeting another wall reaches to that wall's
 * far face, so corners close), its edges cut where other bands cross them, and the pieces inside another band
 * left out. A wall without thickness is its line.
 */
export function wallOutline(lines: WallLine[], tol: number): { a: P; b: P; id: Id }[] {
  interface Band {
    c: P[];
    d: P;
    n: P;
    o: P;
    l: number;
    h: number;
    id: Id;
    box: [number, number, number, number];
  }
  const bands: Band[] = [];
  const out: { a: P; b: P; id: Id }[] = [];
  for (const w of lines) {
    const l = len(minus(w.b, w.a));
    const d = times(minus(w.b, w.a), 1 / l);
    const n: P = [-d[1], d[0]];
    if (w.t <= tol) {
      out.push({ a: w.a, b: w.b, id: w.ids[0] });
      continue;
    }
    // An end on another wall (not parallel) reaches half that wall's thickness further.
    const reach = (p: P) => {
      let r = 0;
      for (const v of lines) {
        if (v === w || v.t <= tol) continue;
        const dv = minus(v.b, v.a);
        if (Math.abs(cross(d, times(dv, 1 / len(dv)))) < 1e-6) continue;
        if (toSegment(p, v.a, v.b) <= tol) r = Math.max(r, v.t / 2);
      }
      return r;
    };
    const [ra, rb] = [reach(w.a), reach(w.b)];
    const o = minus(w.a, times(d, ra));
    const e = plus(w.b, times(d, rb));
    const h = w.t / 2;
    const c: P[] = [minus(o, times(n, h)), minus(e, times(n, h)), plus(e, times(n, h)), plus(o, times(n, h))];
    const xs = c.map((q) => q[0]);
    const ys = c.map((q) => q[1]);
    bands.push({ c, d, n, o, l: l + ra + rb, h, id: w.ids[0], box: [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)] });
  }
  const overlaps = (p: Band, q: Band) => p.box[0] <= q.box[2] + tol && q.box[0] <= p.box[2] + tol && p.box[1] <= q.box[3] + tol && q.box[1] <= p.box[3] + tol;
  const inside = (p: P, q: Band) => {
    const r = minus(p, q.o);
    const s = dot(r, q.d);
    return s > tol && s < q.l - tol && Math.abs(dot(r, q.n)) < q.h - tol;
  };
  for (const band of bands) {
    const others = bands.filter((q) => q !== band && overlaps(band, q));
    for (let k = 0; k < 4; k++) {
      const [a, b] = [band.c[k], band.c[(k + 1) % 4]];
      const ab = minus(b, a);
      // Where the other bands' edges cross this edge.
      const cuts = [0, 1];
      for (const q of others) {
        for (let j = 0; j < 4; j++) {
          const [p0, p1] = [q.c[j], q.c[(j + 1) % 4]];
          const pq = minus(p1, p0);
          const den = cross(ab, pq);
          if (Math.abs(den) < 1e-12) continue;
          const s = cross(minus(p0, a), pq) / den;
          const u = cross(minus(p0, a), ab) / den;
          if (s > 0 && s < 1 && u >= 0 && u <= 1) cuts.push(s);
        }
      }
      cuts.sort((x, y) => x - y);
      for (let i = 0; i + 1 < cuts.length; i++) {
        if (cuts[i + 1] - cuts[i] < 1e-9) continue;
        const [p, q] = [plus(a, times(ab, cuts[i])), plus(a, times(ab, cuts[i + 1]))];
        const mid = times(plus(p, q), 0.5);
        if (others.some((x) => inside(mid, x))) continue;
        out.push({ a: p, b: q, id: band.id });
      }
    }
  }
  return out;
}
