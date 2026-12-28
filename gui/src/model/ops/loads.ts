import { modelUnits } from "../../units/display";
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
 * The stretch of a distributed load on a frame of length `l`, as the model keeps it: distances from end i, an end of
 * the load at the frame's own end left out. Null when it does not lie on the frame.
 */
export function stretchOnFrame(from: number | undefined, to: number | undefined, l: number): { from?: number; to?: number } | null {
  const a = from ?? 0;
  const b = to ?? l;
  if (!(a >= 0 && b <= l * (1 + 1e-9) && a < b)) return null;
  return { ...(a > 1e-12 ? { from: a } : {}), ...(b < l * (1 - 1e-12) ? { to: b } : {}) };
}

/** The distance of a point load from end i of a frame of length `l`; null when it does not lie on the frame. */
export const pointOnFrame = (at: number, l: number): number | null => (at >= 0 && at <= l * (1 + 1e-9) ? Math.min(at, l) : null);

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
    const params = { id, length: relative ? "1" : lengthText(model, l) };
    let load: FrameLoad;
    if (spec.type === "uniform" || spec.type === "trapezoidal") {
      const place = stretchOnFrame(spec.from === undefined ? undefined : at(spec.from), spec.to === undefined ? undefined : at(spec.to), l);
      if (!place) throw new EditError("err.loadRange", params);
      load =
        spec.type === "uniform"
          ? { type: "uniform", frame: id, dir: spec.dir, w: spec.w, ...place }
          : { type: "trapezoidal", frame: id, dir: spec.dir, w1: spec.w1, w2: spec.w2, ...place };
    } else {
      const x = pointOnFrame(at(spec.at), l);
      if (x === null) throw new EditError("err.loadPoint", params);
      load = { type: "point", frame: id, dir: spec.dir, p: spec.p, at: x };
    }
    if (e.type === "truss") throw new EditError("err.trussLoad", { id });
    c.frame_loads.push(load);
  }
  return model;
}

/** A frame's length in the units shown. */
function lengthText(model: Model, l: number): string {
  const U = modelUnits(model);
  return `${Math.round(U.value(l, "distance") * 1e6) / 1e6} ${U.label("distance")}`;
}
