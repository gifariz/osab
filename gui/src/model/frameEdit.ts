// Dividing frames (Edit > Divide Frames). Returns a new model.
//
// The pieces of a divided frame follow the analysis's own split of a frame at a joint along it, so a divided
// frame analyses as the whole frame did: end releases stay at the frame's own ends (end i on the first piece,
// end j on the last), each piece gets the part of given end offsets that lies on it, joint offsets of the
// insertion point follow a straight line from end i to end j, and each load goes to the pieces it lies on (a
// distributed load cut at the joints, its value at a cut on the straight line between its ends; a point load on
// the piece it lies on, at a joint between two pieces on the one before). A nonprismatic frame's pieces each carry
// their part of its variation, as the analysis's own split gives them. Every other assignment is kept on every
// piece. Rules and sources: docs/SOURCES.md.

import { dist, dot, pos, pointSegment, sub } from "./geometry";
import { gridCrossings } from "./gridSystems";
import { endOffsets } from "./offsets";
import { FRAME_NAME, gridOf, nextNumber } from "./ops";
import type { Frame, FrameInsertion, FrameLoad, Id, Model, ModelNode, Vec3 } from "./types";

const clone = <T>(v: T): T => structuredClone(v);
const round = (v: number) => Math.round(v * 1e9) / 1e9;

const METRES: Record<string, number> = { mm: 0.001, cm: 0.01, in: 0.0254, ft: 0.3048 };

/** The joining distance, 1 mm in the model's length unit: the analysis joins frames and joints closer than this. */
export const joinDistance = (m: Model): number => 1e-3 / (METRES[m.units.length.toLowerCase()] ?? 1);

/** Joints by position, for finding one within the joining distance of a point. */
class JointFinder {
  private cells = new Map<string, ModelNode[]>();
  constructor(
    nodes: ModelNode[],
    private size: number,
  ) {
    for (const n of nodes) this.add(n);
  }
  private cell(p: Vec3, d: Vec3 = [0, 0, 0]) {
    return p.map((v, k) => Math.floor(v / this.size) + d[k]).join(",");
  }
  add(n: ModelNode) {
    const k = this.cell(pos(n));
    this.cells.set(k, [...(this.cells.get(k) ?? []), n]);
  }
  /** The joint nearest p within r (r at most the cell size). */
  near(p: Vec3, r: number): ModelNode | undefined {
    let best: ModelNode | undefined;
    let bd = r;
    for (let i = -1; i <= 1; i++)
      for (let j = -1; j <= 1; j++)
        for (let k = -1; k <= 1; k++)
          for (const n of this.cells.get(this.cell(p, [i, j, k])) ?? []) {
            const d = dist(pos(n), p);
            if (d <= bd) [best, bd] = [n, d];
          }
    return best;
  }
}

/** Items by the cells of a uniform grid that their boxes touch, for finding the ones near a box quickly. */
class Cells {
  private map = new Map<string, number[]>();
  /** Items whose boxes cover too many cells: met by every box. */
  private big: number[] = [];
  private all: number[] = [];
  constructor(private size: number) {}
  private range(box: number[][]) {
    const r = box.map(([lo, hi]) => [Math.floor(lo / this.size), Math.floor(hi / this.size)]);
    return { r, count: r.reduce((n, [a, b]) => n * (b - a + 1), 1) };
  }
  private cells(r: number[][], visit: (key: string) => void) {
    const [[x0, x1], [y0, y1], [z0, z1]] = r;
    for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) for (let z = z0; z <= z1; z++) visit(`${x},${y},${z}`);
  }
  add(item: number, box: number[][]) {
    this.all.push(item);
    const { r, count } = this.range(box);
    if (count > 4096) return void this.big.push(item);
    this.cells(r, (k) => {
      const list = this.map.get(k);
      if (list) list.push(item);
      else this.map.set(k, [item]);
    });
  }
  /** The items whose boxes may meet this one. */
  near(box: number[][]): Set<number> {
    const { r, count } = this.range(box);
    if (count > 4096) return new Set(this.all);
    const out = new Set<number>(this.big);
    this.cells(r, (k) => {
      for (const i of this.map.get(k) ?? []) out.add(i);
    });
    return out;
  }
}

/** How Divide Frames divides. */
export type DivideFramesSpec =
  /** Into n pieces of equal length. */
  | { kind: "count"; n: number }
  /** At the selected joints on the frames and where the selected frames meet or cross one another. */
  | { kind: "crossings"; frames: Id[]; nodes: Id[] }
  /** Where the frames cross the visible grid lines. */
  | { kind: "grid" };

/** What a divide did: the pieces made (and the frames left whole), and the frames it could not divide. */
export interface DivideFramesResult {
  model: Model;
  ids: Id[];
  divided: number;
  skipped: Id[];
  /** Trusses left whole: a break point with no joint there (equal lengths, grid lines). */
  trusses: Id[];
}

/** A point a frame is divided at: its distance from end i, and a joint already there or a new point. */
interface Stop {
  s: number;
  node?: Id;
  at?: Vec3;
  /** A crossing of two frames: both use one joint. */
  key?: string;
}

/**
 * The insertion of the piece of a frame from fraction t0 to t1 of its length: joint offsets follow a straight line
 * from end i to end j; a local offset along axis 1 stays at the frame's own ends (`first`, `last`).
 */
export function insertionPiece(ins: FrameInsertion, t0: number, t1: number, first: boolean, last: boolean): FrameInsertion {
  const oi = ins.offset_i ?? [0, 0, 0];
  const oj = ins.offset_j ?? [0, 0, 0];
  const at = (t: number, end: boolean): Vec3 => {
    const o = [0, 1, 2].map((k) => round(oi[k] + t * (oj[k] - oi[k]))) as Vec3;
    if (!ins.global && !end) o[0] = 0;
    return o;
  };
  const out: FrameInsertion = { ...ins };
  delete out.offset_i;
  delete out.offset_j;
  const a = at(t0, first);
  const b = at(t1, last);
  if (a.some((v) => v !== 0)) out.offset_i = a;
  if (b.some((v) => v !== 0)) out.offset_j = b;
  return out;
}

/**
 * A frame's load on its piece from s0 to s1 (distances from end i; `len` the frame's length), as the analysis cuts
 * a frame's loads at the joints along it: the stretch of a distributed load on the piece (`from` and `to` both
 * given unless it covers the whole piece), its value at the cuts on the line between the load's ends; a point load
 * on the piece it lies on, at a joint between two pieces on the one before (on the first and last pieces also
 * before and past the frame's ends, at the end).
 */
export function loadOnPiece(l: FrameLoad, s0: number, s1: number, len: number, first: boolean, last: boolean, frame: Id): FrameLoad | null {
  const eps = 1e-9 * Math.max(len, 1);
  if (l.type === "point") {
    const inside = (first || l.at > s0 + eps) && (last || l.at <= s1 + eps);
    return inside ? { ...l, frame, at: round(Math.min(Math.max(l.at - s0, 0), s1 - s0)) } : null;
  }
  const from = l.from ?? 0;
  const to = l.to ?? len;
  const a = Math.max(from, s0);
  const b = Math.min(to, s1);
  if (!(b - a > eps)) return null;
  const range = a - s0 <= eps && s1 - b <= eps ? {} : { from: round(a - s0), to: round(b - s0) };
  if (l.type === "uniform") return { type: "uniform", frame, dir: l.dir, w: l.w, ...range };
  const w = (x: number) => (to - from > eps ? l.w1 + ((l.w2 - l.w1) * (x - from)) / (to - from) : l.w1);
  return { type: "trapezoidal", frame, dir: l.dir, w1: round(w(a)), w2: round(w(b)), ...range };
}

/**
 * The piece of frame f from s0 to s1 (distances from end i; `len` its length) between joints `nodes`: the frame's
 * assignments, the end releases of the frame's own ends it has, the part of given end offsets lying on it, its
 * insertion's joint offsets on the line between the frame's. Automatic end offsets stay automatic.
 */
export function framePiece(f: Frame, id: Id, nodes: [Id, Id], s0: number, s1: number, len: number, first: boolean, last: boolean): Frame {
  const p: Frame = { ...clone(f), id, nodes };
  const rel = {
    ...(first && f.releases?.i?.length ? { i: [...f.releases.i] } : {}),
    ...(last && f.releases?.j?.length ? { j: [...f.releases.j] } : {}),
  };
  if (rel.i || rel.j) p.releases = rel;
  else delete p.releases;
  const o = f.end_offsets;
  if (o && o !== "auto") {
    const lp = s1 - s0;
    const i = round(Math.min(Math.max(o.i - s0, 0), lp));
    const j = round(Math.min(Math.max(s1 - (len - o.j), 0), lp));
    if (i > 0 || j > 0) p.end_offsets = { i, j };
    else delete p.end_offsets;
  }
  if (f.insertion) p.insertion = insertionPiece(f.insertion, s0 / len, s1 / len, first, last);
  return p;
}

/**
 * The part of a nonprismatic object's variation on the piece from s0 to s1 (distances from end i) of a frame of
 * length `len` with end offsets `oi`, `oj` (automatic ones as worked out) and its own part `part` (absent: the
 * whole variation over its clear length). The variation runs over the clear length: a point s carries the share
 * (s - oi) / clear of it, the ends' shares inside the offsets, on the frame's own part; `length` is the object's
 * clear length (a part's 0 meaning the frame's own).
 */
export function nonprismaticPiece(part: Frame["nonprismatic_part"], s0: number, s1: number, len: number, oi: number, oj: number): NonNullable<Frame["nonprismatic_part"]> {
  const clear = Math.max(len - oi - oj, 0);
  const whole = part ?? { from: 0, to: 1, length: clear };
  const share = (s: number) => whole.from + (clear > 0 ? Math.min(Math.max((s - oi) / clear, 0), 1) : 0) * (whole.to - whole.from);
  return { from: share(s0), to: share(s1), length: whole.length > 0 ? whole.length : clear };
}

/**
 * Edit > Divide Frames. `count`: each frame into n pieces of equal length. `crossings`: each frame at the selected
 * joints within the joining distance of it, at the ends of the other selected frames lying on it, and where it
 * crosses another selected frame within the joining distance (both at one joint, at the point on the frame that
 * comes first in the model). `grid`: where each frame crosses a visible grid line. A joint within the joining
 * distance of a point is used there; break points closer than that to each other or to an end make no piece.
 * A frame whose piece would repeat a frame between the same joints, or have no length clear of given end
 * offsets, stays whole (`skipped`). A truss carries axial force only, so a new joint along it would be held by
 * nothing sideways: with equal lengths or at grid lines it is divided only where every break point has a joint
 * already there, else it stays whole (`trusses`). At joints and crossings it is divided as any frame: the analysis
 * joins a frame at the joints lying on it and where it crosses another frame anyway. A nonprismatic frame's pieces
 * each get their part of its variation (`nonprismaticPiece`).
 */
export function divideFrames(m: Model, ids: Id[], spec: DivideFramesSpec): DivideFramesResult {
  const join = joinDistance(m);
  const byId = new Map(m.frames.map((f) => [f.id, f]));
  const joint = new Map(m.nodes.map((n) => [n.id, n]));
  const frames = [...new Set(ids)].map((id) => byId.get(id)).filter((f): f is Frame => !!f);
  const ends = (f: Frame): [Vec3, Vec3] => [pos(joint.get(f.nodes[0])!), pos(joint.get(f.nodes[1])!)];
  const lengthOf = (f: Frame) => dist(...ends(f));
  const stops = new Map<Id, Stop[]>(frames.map((f) => [f.id, []]));
  const skipped = new Set<Id>();
  const trusses = new Set<Id>();
  const inside = (s: number, len: number) => s > join && s < len - join;
  const lerp = (a: Vec3, b: Vec3, t: number): Vec3 => [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])];
  const varying = new Set(m.sections.filter((s) => s.nonprismatic).map((s) => s.id));
  let autoOffsets: Map<Id, [number, number]> | undefined;

  if (spec.kind === "count") {
    const n = Math.floor(spec.n);
    for (const f of frames) {
      const [a, b] = ends(f);
      const len = dist(a, b);
      if (n < 2) continue;
      if (len / n <= join) {
        skipped.add(f.id);
        continue;
      }
      for (let k = 1; k < n; k++) stops.get(f.id)!.push({ s: (len * k) / n, at: lerp(a, b, k / n) });
    }
  } else if (spec.kind === "grid") {
    const g = gridOf(m);
    for (const f of frames) {
      const [a, b] = ends(f);
      const len = dist(a, b);
      for (const t of gridCrossings(g, a, b)) if (inside(t * len, len)) stops.get(f.id)!.push({ s: t * len, at: lerp(a, b, t) });
    }
  } else {
    const order = new Map(m.frames.map((f, i) => [f.id, i]));
    const chosen = new Set(spec.frames);
    const cutters = frames.filter((f) => chosen.has(f.id));
    const box = (f: Frame) => {
      const [a, b] = ends(f);
      return [0, 1, 2].map((k) => [Math.min(a[k], b[k]) - join, Math.max(a[k], b[k]) + join]);
    };
    // Cells about a typical frame's length, so a frame touches a few of them.
    const lengths = frames.map(lengthOf).sort((x, y) => x - y);
    const cells = Math.max(10 * join, lengths[Math.floor(lengths.length / 2)] ?? 0);
    // The selected joints and the other selected frames' ends lying on a frame.
    const points = [...new Set([...spec.nodes, ...cutters.flatMap((g) => g.nodes)])].map((id) => joint.get(id)).filter((n): n is ModelNode => !!n);
    const pointCells = new Cells(cells);
    points.forEach((n, i) => pointCells.add(i, [[n.x, n.x], [n.y, n.y], [n.z, n.z]]));
    for (const f of frames) {
      const [a, b] = ends(f);
      const len = dist(a, b);
      const list = stops.get(f.id)!;
      for (const i of pointCells.near(box(f))) {
        const n = points[i];
        if (f.nodes.includes(n.id)) continue;
        const { d, t } = pointSegment(pos(n), a, b);
        if (d <= join && inside(t * len, len)) list.push({ s: t * len, node: n.id });
      }
    }
    // Two frames crossing inside both: one joint, at the point on the frame first in the model.
    const boxes = cutters.map(box);
    const frameCells = new Cells(cells);
    boxes.forEach((bx, i) => frameCells.add(i, bx));
    for (let x = 0; x < cutters.length; x++)
      for (const y of frameCells.near(boxes[x])) {
        if (y <= x) continue;
        const [f, g] = [cutters[x], cutters[y]];
        const [bf, bg] = [boxes[x], boxes[y]];
        if (bf.some((r, k) => r[1] < bg[k][0] || bg[k][1] < r[0])) continue;
        const [a, b] = ends(f);
        const [c, d] = ends(g);
        const u = sub(b, a);
        const v = sub(d, c);
        const w = sub(a, c);
        const [A, B, C, D, E] = [dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w)];
        const den = A * C - B * B;
        if (!(den > 1e-12 * A * C)) continue;
        const s = (B * E - C * D) / den;
        const t = (A * E - B * D) / den;
        const [lf, lg] = [Math.sqrt(A), Math.sqrt(C)];
        if (!inside(s * lf, lf) || !inside(t * lg, lg)) continue;
        const P = lerp(a, b, s);
        const Q = lerp(c, d, t);
        if (dist(P, Q) > join) continue;
        const at = order.get(f.id)! <= order.get(g.id)! ? P : Q;
        const key = `${f.id}|${g.id}`;
        stops.get(f.id)!.push({ s: dot(sub(at, a), u) / lf, at, key });
        stops.get(g.id)!.push({ s: dot(sub(at, c), v) / lg, at, key });
      }
  }

  const model = clone(m);
  const finder = new JointFinder(model.nodes, join);
  // The joints there before (not those made for other frames now, so the order of the frames does not matter).
  const before = new JointFinder(m.nodes, join);
  let nextJoint = nextNumber(model.nodes.map((n) => n.id), "");
  let nextFrame = nextNumber(model.frames.map((f) => f.id), FRAME_NAME);
  const created = new Set<Id>();
  const byKey = new Map<string, Id>();
  const jointAt = (st: Stop): Id => {
    if (st.node) return st.node;
    const shared = st.key ? byKey.get(st.key) : undefined;
    if (shared) return shared;
    let id = finder.near(st.at!, join)?.id;
    if (!id) {
      id = String(nextJoint++);
      const c = st.at!.map((v) => round(v)) as Vec3;
      // No diaphragm of its own: it takes the floors' it lies in, as the analysis's own joints along a frame do.
      const node: ModelNode = { id, x: c[0], y: c[1], z: c[2] };
      model.nodes.push(node);
      finder.add(node);
      created.add(id);
    }
    if (st.key) byKey.set(st.key, id);
    return id;
  };
  const pairKey = (a: Id, b: Id) => (a < b ? `${a}|${b}` : `${b}|${a}`);
  const between = new Set(model.frames.map((f) => pairKey(f.nodes[0], f.nodes[1])));

  const out: Id[] = [];
  let divided = 0;
  const piecesOf = new Map<Id, { ids: Id[]; cuts: number[]; len: number; frames: Frame[] }>();
  for (const f of frames) {
    const len = lengthOf(f);
    // Break points in order; one closer than the joining distance to the one before is dropped (a joint already
    // there wins over a new point).
    const sorted = [...stops.get(f.id)!].sort((x, y) => x.s - y.s);
    const kept: Stop[] = [];
    for (const st of sorted) {
      if (!inside(st.s, len)) continue;
      const prev = kept[kept.length - 1];
      if (prev && st.s - prev.s <= join) {
        if (st.node && !prev.node) kept[kept.length - 1] = st;
        continue;
      }
      kept.push(st);
    }
    if (!kept.length) {
      out.push(f.id);
      continue;
    }
    if (f.type === "truss" && spec.kind !== "crossings" && kept.some((st) => !st.node && !before.near(st.at!, join))) {
      trusses.add(f.id);
      out.push(f.id);
      continue;
    }
    const cuts = [0, ...kept.map((st) => st.s), len];
    const o = f.end_offsets;
    if (o && o !== "auto") {
      const clear = cuts.slice(1).every((s1, k) => {
        const s0 = cuts[k];
        const i = Math.min(Math.max(o.i - s0, 0), s1 - s0);
        const j = Math.min(Math.max(s1 - (len - o.j), 0), s1 - s0);
        return s1 - s0 - i - j > 1e-9 * Math.max(len, 1);
      });
      if (!clear) {
        skipped.add(f.id);
        out.push(f.id);
        continue;
      }
    }
    const nodes = [f.nodes[0], ...kept.map(jointAt), f.nodes[1]];
    const pairs = nodes.slice(1).map((n, k) => pairKey(nodes[k], n));
    if (new Set(nodes).size !== nodes.length || pairs.some((p) => between.has(p))) {
      skipped.add(f.id);
      out.push(f.id);
      continue;
    }
    between.delete(pairKey(f.nodes[0], f.nodes[1]));
    for (const p of pairs) between.add(p);
    const last = cuts.length - 2;
    const pieces = cuts.slice(1).map((s1, k) => framePiece(f, FRAME_NAME + nextFrame++, [nodes[k], nodes[k + 1]], cuts[k], s1, len, k === 0, k === last));
    if (varying.has(f.section)) {
      const o = f.end_offsets;
      const [oi, oj] = o === "auto" ? ((autoOffsets ??= endOffsets(m)).get(f.id) ?? [0, 0]) : o ? [o.i, o.j] : [0, 0];
      pieces.forEach((p, k) => (p.nonprismatic_part = nonprismaticPiece(f.nonprismatic_part, cuts[k], cuts[k + 1], len, oi, oj)));
    }
    piecesOf.set(f.id, { ids: pieces.map((p) => p.id), cuts, len, frames: pieces });
    out.push(...pieces.map((p) => p.id));
    divided++;
  }

  // The pieces in the frame's place in the list; loads and groups follow them.
  if (divided) model.frames = model.frames.flatMap((f) => piecesOf.get(f.id)?.frames ?? [f]);
  for (const pat of model.load_patterns) {
    if (!pat.frame_loads.some((l) => piecesOf.has(l.frame))) continue;
    pat.frame_loads = pat.frame_loads.flatMap((l) => {
      const p = piecesOf.get(l.frame);
      if (!p) return [l];
      const last = p.ids.length - 1;
      return p.ids.map((id, k) => loadOnPiece(l, p.cuts[k], p.cuts[k + 1], p.len, k === 0, k === last, id)).filter((x): x is FrameLoad => !!x);
    });
  }
  for (const g of model.groups ?? []) {
    if (!g.frames?.some((id) => piecesOf.has(id))) continue;
    g.frames = g.frames.flatMap((id) => piecesOf.get(id)?.ids ?? [id]);
  }
  // Joints made for a frame that then stayed whole.
  const used = new Set(model.frames.flatMap((f) => f.nodes));
  if ([...created].some((id) => !used.has(id))) model.nodes = model.nodes.filter((n) => !created.has(n.id) || used.has(n.id));
  return { model, ids: out, divided, skipped: [...skipped], trusses: [...trusses] };
}
