import { FORCES } from "../types";
import type { ForceName, FrameLoad, Id, LoadDir, LoadPattern, Model } from "../types";
import { frameById, memberLength } from "./objects";
import { EditError, clone } from "./shared";

export type LoadMode = "add" | "replace" | "delete";

export function patternOf(model: Model, patternId: Id): LoadPattern {
  const c = model.load_patterns.find((x) => x.id === patternId);
  if (!c) throw new EditError("err.unknownPattern", { id: patternId });
  return c;
}

/** Joint forces and moments (global axes). "add" sums into existing loads of the pattern. */
export function setNodeLoads(
  m: Model,
  patternId: Id,
  nodes: Id[],
  values: Partial<Record<ForceName, number>>,
  mode: LoadMode,
): Model {
  const model = clone(m);
  const c = patternOf(model, patternId);
  const set = new Set(nodes);
  if (mode !== "add") c.node_loads = c.node_loads.filter((l) => !set.has(l.node));
  if (mode === "delete") return model;
  for (const n of nodes) {
    // Added to the joint's load of every step; a file's loads of one step (`step`) stay as they are.
    let load = c.node_loads.find((l) => l.node === n && !l.step);
    if (!load) {
      load = { node: n };
      c.node_loads.push(load);
    }
    for (const f of FORCES) {
      const v = (load[f] ?? 0) + (values[f] ?? 0);
      if (v !== 0) load[f] = v;
      else delete load[f];
    }
    if (FORCES.every((f) => !load![f])) c.node_loads = c.node_loads.filter((l) => l !== load);
  }
  return model;
}

/** A frame load without its frame (the same load is put on every selected frame). */
export type FrameLoadSpec =
  | { type: "uniform"; dir: LoadDir; w: number; from?: number; to?: number }
  | { type: "trapezoidal"; dir: LoadDir; w1: number; w2: number; from?: number; to?: number }
  | { type: "point"; dir: LoadDir; p: number; at: number };

/**
 * Member loads of one type (uniform, trapezoidal or point). "replace" and "delete" act on loads of the
 * same type on the same members in the same pattern. `relative` positions are fractions of the
 * length. A trapezoidal load varies linearly from w1 at `from` to w2 at `to` (one stretch of a trapezoidal load).
 */
export function setFrameLoads(
  m: Model,
  patternId: Id,
  frames: Id[],
  type: FrameLoadSpec["type"],
  spec: FrameLoadSpec | null,
  mode: LoadMode,
  relative = false,
): Model {
  const model = clone(m);
  const c = patternOf(model, patternId);
  const set = new Set(frames);
  if (mode !== "add") c.frame_loads = c.frame_loads.filter((l) => !(set.has(l.frame) && l.type === type));
  if (mode === "delete" || !spec) return model;
  for (const id of frames) {
    const e = frameById(model, id);
    if (!e) continue;
    const l = memberLength(model, id);
    const at = (v: number) => (relative ? v * l : v);
    let load: FrameLoad;
    if (spec.type === "uniform" || spec.type === "trapezoidal") {
      load = spec.type === "uniform" ? { type: "uniform", frame: id, dir: spec.dir, w: spec.w } : { type: "trapezoidal", frame: id, dir: spec.dir, w1: spec.w1, w2: spec.w2 };
      const from = spec.from === undefined ? 0 : at(spec.from);
      const to = spec.to === undefined ? l : at(spec.to);
      if (!(from >= 0 && to <= l * (1 + 1e-9) && from < to)) {
        throw new EditError("err.loadRange", { id, length: fmtLen(l) });
      }
      if (from > 1e-12) load.from = from;
      if (to < l * (1 - 1e-12)) load.to = to;
    } else {
      const x = at(spec.at);
      if (!(x >= 0 && x <= l * (1 + 1e-9))) throw new EditError("err.loadPoint", { id, length: fmtLen(l) });
      load = { type: "point", frame: id, dir: spec.dir, p: spec.p, at: Math.min(x, l) };
    }
    if (e.type === "truss") throw new EditError("err.trussLoad", { id });
    c.frame_loads.push(load);
  }
  return model;
}

const fmtLen = (l: number) => String(Math.round(l * 1e6) / 1e6);
