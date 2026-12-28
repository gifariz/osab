// Merging frames (Edit > Merge Frames): frames joined end to end in a straight line, with the same assignments,
// become one frame each chain. The inverse of Divide Frames: the merged frame has the chain's end releases and
// given end offsets at its own ends, the insertion point's joint offsets of the chain's ends, and every load of
// the chain's frames at its place along it (stretches of a distributed load that meet with the same value and
// slope become one). Pieces of a nonprismatic object join when their parts of its variation meet, and the merged
// frame carries the joined part (none when it is the whole object). Joints left between them with nothing attached
// and nothing assigned are deleted. Rules and sources: docs/SOURCES.md.

import { dist, pos, pointSegment } from "./geometry";
import { joinDistance } from "./frameEdit";
import { endOffsets } from "./offsets";
import { FRAME_NAME, nextNumber } from "./ops";
import type { Frame, FrameInsertion, FrameLoad, Id, Model, Vec3 } from "./types";

const clone = <T>(v: T): T => structuredClone(v);
const round = (v: number) => Math.round(v * 1e9) / 1e9;

/** A value as text with the keys of every object in order (absent and undefined alike), for comparing. */
function stable(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(stable).join(",")}]`;
  if (v && typeof v === "object") {
    const o = v as Record<string, unknown>;
    const keys = Object.keys(o).filter((k) => o[k] !== undefined).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${stable(o[k])}`).join(",")}}`;
  }
  return JSON.stringify(v);
}

/**
 * A frame's assignments that must match along a chain, with the defaults left out (absent = default). A
 * nonprismatic frame's part of its variation is compared by `partsJoin` instead.
 */
function shared(f: Frame, varying: boolean): string {
  const { id: _id, label: _label, nodes: _nodes, releases: _rel, end_offsets: offsets, insertion, ...rest } = f;
  const r: Record<string, unknown> = { ...rest };
  if (varying) delete r.nonprismatic_part;
  if (r.angle === 0) delete r.angle;
  if (r.in_mesh === true) delete r.in_mesh;
  if (r.cracking === false) delete r.cracking;
  if (r.modifiers) {
    const mods = Object.fromEntries(Object.entries(r.modifiers as Record<string, number>).filter(([, v]) => v !== 1));
    if (Object.keys(mods).length) r.modifiers = mods;
    else delete r.modifiers;
  }
  r.offsets = offsets === "auto" ? "auto" : "given";
  if (insertion) {
    const { offset_i: _oi, offset_j: _oj, ...ins } = insertion;
    r.insertion = ins;
  }
  return stable(r);
}

const zero3: Vec3 = [0, 0, 0];

/**
 * Whether nonprismatic frame b runs on from a in one object's variation: both carry a part of the same object (the
 * same clear length, given), b's starts where a's ends, and they run the same way. Frames without a part each carry
 * a whole variation and do not join.
 */
function partsJoin(a: Frame["nonprismatic_part"], b: Frame["nonprismatic_part"]): boolean {
  if (!a || !b || !(a.length > 0) || Math.abs(a.length - b.length) > 1e-9 * Math.max(a.length, 1)) return false;
  if (Math.abs(a.to - b.from) > 1e-9) return false;
  const [da, db] = [Math.sign(a.to - a.from), Math.sign(b.to - b.from)];
  return !da || !db || da === db;
}

/** Merge Frames' result: the model, the merged frames and the selected frames left as they were, how many merged. */
export interface MergeFramesResult {
  model: Model;
  ids: Id[];
  merged: number;
}

/**
 * Edit > Merge Frames on the selected frames. Two selected frames meeting at a joint join there when they run on in
 * one direction (end j of one is end i of the other) in a straight line (the joint within the joining distance, 1 mm,
 * of the line between their far ends), and they have the same section, material, type, axes angle, modifiers,
 * insertion point, line spring, labels, cracking and mesh options, output stations, automatic end offsets on both or
 * on neither, and no end release and no given end offset at the joint. Each chain so joined becomes one frame; a chain whose merged
 * frame would repeat a frame, or whose insertion point's joint offsets do not lie on one line, is left as it is.
 */
export function mergeFrames(m: Model, ids: Id[]): MergeFramesResult {
  const join = joinDistance(m);
  const chosen = new Set(ids);
  const sel = m.frames.filter((f) => chosen.has(f.id));
  const joint = new Map(m.nodes.map((n) => [n.id, n]));
  const at = (id: Id) => pos(joint.get(id)!);
  const len = (f: Frame) => dist(at(f.nodes[0]), at(f.nodes[1]));
  const varying = new Set(m.sections.filter((s) => s.nonprismatic).map((s) => s.id));
  const key = new Map(sel.map((f) => [f.id, shared(f, varying.has(f.section))]));
  const given = (f: Frame) => (f.end_offsets && f.end_offsets !== "auto" ? f.end_offsets : { i: 0, j: 0 });
  // At each joint, the selected frames ending (j) and starting (i) there.
  const ending = new Map<Id, Frame[]>();
  const starting = new Map<Id, Frame[]>();
  for (const f of sel) {
    ending.set(f.nodes[1], [...(ending.get(f.nodes[1]) ?? []), f]);
    starting.set(f.nodes[0], [...(starting.get(f.nodes[0]) ?? []), f]);
  }
  // Two frames join at a joint when each is the other's only selected frame running on in a straight line there.
  const straight = (joint: Id, f: Frame, g: Frame) => {
    const { d, t } = pointSegment(at(joint), at(f.nodes[0]), at(g.nodes[1]));
    return d <= join && t > 0 && t < 1;
  };
  const next = new Map<Id, Frame>();
  const prev = new Map<Id, Frame>();
  for (const [joint, ins] of ending) {
    const outs = starting.get(joint) ?? [];
    for (const f of ins) {
      const on = outs.filter((g) => straight(joint, f, g));
      if (on.length !== 1) continue;
      const g = on[0];
      if (ins.filter((h) => straight(joint, h, g)).length !== 1) continue;
      if (key.get(f.id) !== key.get(g.id)) continue;
      if (varying.has(f.section) && !partsJoin(f.nonprismatic_part, g.nonprismatic_part)) continue;
      if (f.releases?.j?.length || g.releases?.i?.length) continue;
      if (given(f).j !== 0 || given(g).i !== 0) continue;
      const oj = f.insertion?.offset_j ?? zero3;
      const oi = g.insertion?.offset_i ?? zero3;
      if (oj.some((v, k) => Math.abs(v - oi[k]) > 1e-9)) continue;
      next.set(f.id, g);
      prev.set(g.id, f);
    }
  }

  const model = clone(m);
  let nextFrame = nextNumber(model.frames.map((f) => f.id), FRAME_NAME);
  const pairKey = (a: Id, b: Id) => (a < b ? `${a}|${b}` : `${b}|${a}`);
  const between = new Set(model.frames.map((f) => pairKey(f.nodes[0], f.nodes[1])));
  const out: Id[] = [];
  const done = new Set<Id>();
  const mergedOf = new Map<Id, { id: Id; starts: Map<Id, number> }>();
  const lengthOf = new Map<Id, number>();
  const inner = new Set<Id>();
  let merged = 0;
  // The merged frame in its chain's first frame's place; the chain's other frames go.
  const replaced = new Map<Id, Frame>();
  const gone = new Set<Id>();
  // Merged nonprismatic frames: their part goes when it is the whole object's variation over their own clear length.
  const wholeCheck: { id: Id; total: number }[] = [];
  for (const f of sel) {
    if (done.has(f.id) || prev.has(f.id)) continue;
    const chain: Frame[] = [f];
    for (let g = next.get(f.id); g && !chain.includes(g); g = next.get(g.id)) chain.push(g);
    for (const c of chain) done.add(c.id);
    if (chain.length < 2) {
      out.push(f.id);
      continue;
    }
    const first = chain[0];
    const last = chain[chain.length - 1];
    const [A, B] = [at(first.nodes[0]), at(last.nodes[1])];
    const starts = new Map<Id, number>();
    let s = 0;
    for (const c of chain) {
      starts.set(c.id, s);
      s += len(c);
    }
    const total = s;
    // The whole chain on one line, its insertion offsets too.
    const inLine = chain.slice(1).every((c) => pointSegment(at(c.nodes[0]), A, B).d <= join);
    const ins = first.insertion;
    const oi = ins?.offset_i ?? zero3;
    const oj = last.insertion?.offset_j ?? zero3;
    const line = (t: number) => oi.map((v, k) => v + t * (oj[k] - v));
    const onLine = chain.every((c, k) => {
      const t0 = starts.get(c.id)! / total;
      const t1 = (starts.get(c.id)! + len(c)) / total;
      const [a, b] = [c.insertion?.offset_i ?? zero3, c.insertion?.offset_j ?? zero3];
      const want0 = line(t0);
      const want1 = line(t1);
      // A local offset along 1 lies at the chain's ends only.
      if (ins && !ins.global) {
        if (k > 0) want0[0] = 0;
        if (k < chain.length - 1) want1[0] = 0;
      }
      return a.every((v, q) => Math.abs(v - want0[q]) <= 1e-6) && b.every((v, q) => Math.abs(v - want1[q]) <= 1e-6);
    });
    if (!inLine || !onLine || between.has(pairKey(first.nodes[0], last.nodes[1]))) {
      out.push(...chain.map((c) => c.id));
      continue;
    }
    const id = FRAME_NAME + nextFrame++;
    const g: Frame = { ...clone(first), id, nodes: [first.nodes[0], last.nodes[1]] };
    const rel = { ...(first.releases?.i?.length ? { i: [...first.releases.i] } : {}), ...(last.releases?.j?.length ? { j: [...last.releases.j] } : {}) };
    if (rel.i || rel.j) g.releases = rel;
    else delete g.releases;
    if (first.end_offsets !== "auto") {
      const o = { i: given(first).i, j: given(last).j };
      if (o.i || o.j) g.end_offsets = o;
      else delete g.end_offsets;
    }
    if (ins) {
      const merged: FrameInsertion = { ...ins };
      delete merged.offset_i;
      delete merged.offset_j;
      if (oi.some((v) => v !== 0)) merged.offset_i = [...oi] as Vec3;
      if (oj.some((v) => v !== 0)) merged.offset_j = [...oj] as Vec3;
      g.insertion = merged;
    }
    if (varying.has(first.section)) {
      const [p, q] = [first.nonprismatic_part!, last.nonprismatic_part!];
      g.nonprismatic_part = { from: p.from, to: q.to, length: p.length };
      wholeCheck.push({ id, total });
    }
    replaced.set(first.id, g);
    for (const c of chain.slice(1)) gone.add(c.id);
    between.add(pairKey(g.nodes[0], g.nodes[1]));
    for (const c of chain.slice(1)) inner.add(c.nodes[0]);
    for (const c of chain) mergedOf.set(c.id, { id, starts });
    lengthOf.set(id, total);
    out.push(id);
    merged++;
  }
  if (!merged) return { model: m, ids: out, merged: 0 };
  model.frames = model.frames.flatMap((f) => (gone.has(f.id) ? [] : [replaced.get(f.id) ?? f]));
  let autoOffsets: Map<Id, [number, number]> | undefined;
  for (const { id, total } of wholeCheck) {
    const g = model.frames.find((f) => f.id === id)!;
    const p = g.nonprismatic_part!;
    const o = g.end_offsets;
    const [oi, oj] = o === "auto" ? ((autoOffsets ??= endOffsets(model)).get(id) ?? [0, 0]) : o ? [o.i, o.j] : [0, 0];
    const clear = Math.max(total - oi - oj, 0);
    if (Math.abs(p.from) <= 1e-9 && Math.abs(p.to - 1) <= 1e-9 && Math.abs(p.length - clear) <= 1e-9 * Math.max(clear, 1)) delete g.nonprismatic_part;
  }
  const lengths = new Map(m.frames.filter((f) => mergedOf.has(f.id)).map((f) => [f.id, len(f)]));

  // Loads at their place along the merged frame; stretches that meet with the same value and slope become one.
  for (const pat of model.load_patterns) {
    if (!pat.frame_loads.some((l) => mergedOf.has(l.frame))) continue;
    const list: (FrameLoad | Id)[] = [];
    const byFrame = new Map<Id, FrameLoad[]>();
    for (const l of pat.frame_loads) {
      const mg = mergedOf.get(l.frame);
      if (!mg) {
        list.push(l);
        continue;
      }
      if (!byFrame.has(mg.id)) {
        byFrame.set(mg.id, []);
        list.push(mg.id);
      }
      byFrame.get(mg.id)!.push(shifted(l, mg.starts.get(l.frame)!, lengths.get(l.frame)!, mg.id));
    }
    pat.frame_loads = list.flatMap((x) => (typeof x === "string" ? joined(byFrame.get(x)!, lengthOf.get(x)!) : [x]));
  }
  for (const grp of model.groups ?? []) {
    if (!grp.frames?.some((x) => mergedOf.has(x))) continue;
    const list: Id[] = [];
    for (const x of grp.frames) {
      const y = mergedOf.get(x)?.id ?? x;
      if (!list.includes(y)) list.push(y);
    }
    grp.frames = list;
  }
  // Joints between merged frames with nothing attached and nothing assigned.
  const used = new Set([...model.frames, ...model.links, ...model.areas].flatMap((o) => o.nodes));
  const assigned = new Set<Id>([
    ...model.supports.map((x) => x.node),
    ...model.springs.map((x) => x.node),
    ...(model.masses ?? []).map((x) => x.node),
    ...model.load_patterns.flatMap((p) => p.node_loads.map((l) => l.node)),
  ]);
  const drop = new Set([...inner].filter((n) => !used.has(n) && !assigned.has(n) && !joint.get(n)?.special));
  if (drop.size) {
    model.nodes = model.nodes.filter((n) => !drop.has(n.id));
    for (const grp of model.groups ?? []) if (grp.nodes) grp.nodes = grp.nodes.filter((n) => !drop.has(n));
  }
  return { model, ids: out, merged };
}

/** A load of a chain's frame (length `len`, starting `s` along the chain) on the merged frame. */
function shifted(l: FrameLoad, s: number, len: number, frame: Id): FrameLoad {
  if (l.type === "point") return { ...l, frame, at: round(s + l.at) };
  return { ...l, frame, from: round(s + (l.from ?? 0)), to: round(s + (l.to ?? len)) };
}

/**
 * Loads on a merged frame of length `len`: distributed stretches in one direction that meet, with the same value at
 * the meeting point and the same slope, become one; one that covers the whole frame has no `from` and `to`.
 */
function joined(loads: FrameLoad[], len: number): FrameLoad[] {
  const eps = 1e-9 * Math.max(len, 1);
  const out: FrameLoad[] = [];
  for (const l of loads) {
    if (l.type !== "point") {
      const k = out.findIndex((o) => o.type === l.type && o.dir === l.dir && Math.abs((o.to ?? len) - (l.from ?? 0)) <= eps && meets(o, l));
      if (k >= 0) {
        const o = out[k] as Exclude<FrameLoad, { type: "point" }>;
        out[k] = o.type === "uniform" ? { ...o, to: l.to } : { ...o, w2: (l as typeof o).w2, to: l.to };
        continue;
      }
    }
    out.push(l);
  }
  return out.map((l) => {
    if (l.type === "point" || !((l.from ?? 0) <= eps && (l.to ?? len) >= len - eps)) return l;
    const { from: _f, to: _t, ...rest } = l;
    return rest as FrameLoad;
  });
}

/** Two distributed stretches (a then b) that continue each other: the same value where they meet, the same slope. */
function meets(a: FrameLoad, b: FrameLoad): boolean {
  if (a.type === "uniform" && b.type === "uniform") return Math.abs(a.w - b.w) <= 1e-9 * Math.max(Math.abs(a.w), 1);
  if (a.type !== "trapezoidal" || b.type !== "trapezoidal") return false;
  const [la, lb] = [(a.to ?? 0) - (a.from ?? 0), (b.to ?? 0) - (b.from ?? 0)];
  if (!(la > 0 && lb > 0)) return false;
  const tol = 1e-9 * Math.max(Math.abs(a.w1), Math.abs(a.w2), Math.abs(b.w2), 1);
  return Math.abs(a.w2 - b.w1) <= tol && Math.abs((a.w2 - a.w1) / la - (b.w2 - b.w1) / lb) <= tol / Math.min(la, lb) * 10;
}
