import { shapeProblem } from "../area";
import { dist, drawOrderReversed, pos } from "../geometry";
import { pruneGroups } from "../groups";
import { drawnFrameInsertion } from "../insertion";
import type { Frame, FrameKind, Id, Model, ModelNode, Vec3 } from "../types";
import { aboveBaseLevel, defaultDiaphragm, oneElement } from "./settings";
import { EditError, SAME_POINT, checkBodyRestraints, clone, compositeMaterial, rigidBodies } from "./shared";

/** Names of new objects: joints plain numbers, frames M (member), links K, areas A, each plus a number. */
export const FRAME_NAME = "M";
export const LINK_NAME = "K";
export const AREA_NAME = "A";

export const nodeById = (m: Model, id: Id) => m.nodes.find((n) => n.id === id);
export const frameById = (m: Model, id: Id) => m.frames.find((e) => e.id === id);

export function memberLength(m: Model, id: Id): number {
  const e = frameById(m, id);
  const a = e && nodeById(m, e.nodes[0]);
  const b = e && nodeById(m, e.nodes[1]);
  return a && b ? dist(pos(a), pos(b)) : 0;
}

/**
 * Frame loads keep their fraction of the length on frames whose length changed (`before`: lengths by
 * frame before the edit). Changes `m` in place: call it on the edit's own copy.
 */
export function keepLoadFractions(m: Model, before: Map<Id, number>) {
  const round = (v: number) => Math.round(v * 1e9) / 1e9;
  for (const p of m.load_patterns) {
    for (const l of p.frame_loads) {
      const [a, b] = [before.get(l.frame), memberLength(m, l.frame)];
      if (!a || !b || Math.abs(a - b) <= SAME_POINT) continue;
      const s = (v: number) => round((v * b) / a);
      if (l.type === "point") l.at = s(l.at);
      else {
        if (l.from !== undefined) l.from = s(l.from);
        if (l.to !== undefined) l.to = s(l.to);
      }
    }
  }
}

/**
 * Joins joints into others (from -> to): objects, loads, supports, springs and masses move to the kept
 * joint (a support, spring or mass only where the kept joint has none).
 */
export function mergeJoints(m: Model, into: Map<Id, Id>): Model {
  const to = (id: Id) => into.get(id) ?? id;
  const model = clone(m);
  for (const o of [...model.frames, ...model.links]) o.nodes = [to(o.nodes[0]), to(o.nodes[1])];
  for (const a of model.areas) a.nodes = a.nodes.map(to);
  for (const p of model.load_patterns) for (const l of p.node_loads) l.node = to(l.node);
  for (const key of ["supports", "springs", "masses"] as const) {
    const list = model[key] as { node: Id }[] | undefined;
    if (!list) continue;
    const has = new Set(list.filter((x) => !into.has(x.node)).map((x) => x.node));
    const out: { node: Id }[] = [];
    for (const x of list) {
      if (!into.has(x.node)) out.push(x);
      else if (!has.has(to(x.node))) {
        has.add(to(x.node));
        out.push({ ...x, node: to(x.node) });
      }
    }
    (model as unknown as Record<string, unknown>)[key] = out;
  }
  model.nodes = model.nodes.filter((n) => !into.has(n.id));
  return model;
}

export function linkLength(m: Model, id: Id): number {
  const l = m.links.find((x) => x.id === id);
  const a = l && nodeById(m, l.nodes[0]);
  const b = l && nodeById(m, l.nodes[1]);
  return a && b ? dist(pos(a), pos(b)) : 0;
}

export function findNodeAt(m: Model, p: Vec3, except?: Id): ModelNode | undefined {
  return m.nodes.find((n) => n.id !== except && dist(pos(n), p) <= SAME_POINT);
}

/** Largest number used by ids like "12" or "C12" (prefix ""), plus one. */
export function nextNumber(ids: Id[], prefix: string): number {
  let max = 0;
  const re = new RegExp(`^${prefix}(\\d+)$`);
  for (const id of ids) {
    const m = re.exec(id);
    if (m) max = Math.max(max, parseInt(m[1], 10));
  }
  return max + 1;
}

/** Spatial hash bucket size (>> SAME_POINT) for O(1) point-collision lookup on large models. */
const GRID_CELL = 1e-3;
function gridKey(ix: number, iy: number, iz: number): string {
  return `${ix},${iy},${iz}`;
}

export class NodeSpatialIndex {
  private readonly buckets = new Map<string, ModelNode[]>();
  constructor(nodes: readonly ModelNode[]) {
    for (const n of nodes) this.add(n);
  }
  add(n: ModelNode): void {
    const k = gridKey(Math.floor(n.x / GRID_CELL), Math.floor(n.y / GRID_CELL), Math.floor(n.z / GRID_CELL));
    const list = this.buckets.get(k);
    if (list) list.push(n);
    else this.buckets.set(k, [n]);
  }
  findNear(p: Vec3, except?: Id): ModelNode | undefined {
    const ix = Math.floor(p[0] / GRID_CELL);
    const iy = Math.floor(p[1] / GRID_CELL);
    const iz = Math.floor(p[2] / GRID_CELL);
    for (let dx = -1; dx <= 1; dx++) {
      for (let dy = -1; dy <= 1; dy++) {
        for (let dz = -1; dz <= 1; dz++) {
          const list = this.buckets.get(gridKey(ix + dx, iy + dy, iz + dz));
          if (!list) continue;
          for (const n of list) {
            if (n.id !== except && dist(pos(n), p) <= SAME_POINT) return n;
          }
        }
      }
    }
    return undefined;
  }
}

/** Mutates `model` in place to add a joint at p, or returns the joint already there. */
export function addNodeInPlace(
  model: Model,
  p: Vec3,
  opts: { free?: boolean; id?: Id; index?: NodeSpatialIndex } = {},
): { id: Id; created: boolean } {
  const found = opts.index ? opts.index.findNear(p) : findNodeAt(model, p);
  if (found) return { id: found.id, created: false };
  const id = opts.id ?? String(nextNumber(model.nodes.map((n) => n.id), ""));
  const c = p.map((v) => Math.round(v * 1e9) / 1e9) as Vec3;
  const node: ModelNode = { id, x: c[0], y: c[1], z: c[2] };
  if (opts.free) {
    node.in_mesh = true;
    node.special = true;
  }
  Object.assign(node, drawnNodeDefaults(model, c));
  model.nodes.push(node);
  opts.index?.add(node);
  return { id, created: true };
}

/**
 * Adds a joint at p, or returns the joint already there. A new joint at a story level above the base
 * gets the default diaphragm; a joint drawn on its own (`free`: the Joint tool, Joint by Coordinates) is
 * special and included in the mesh.
 */
export function addNode(m: Model, p: Vec3, opts: { free?: boolean } = {}): { model: Model; id: Id; created: boolean } {
  const found = findNodeAt(m, p);
  if (found) return { model: m, id: found.id, created: false };
  const model = clone(m);
  const { id, created } = addNodeInPlace(model, p, opts);
  return { model, id, created };
}

/** What a new joint at p gets: the default diaphragm at a story level above the base. */
export function drawnNodeDefaults(m: Model, p: Vec3): Pick<ModelNode, "diaphragm"> {
  const d = defaultDiaphragm(m);
  return d && aboveBaseLevel(m, p[2]) ? { diaphragm: d } : {};
}

/**
 * What a new frame with a section between a and b gets: automatic end offsets (rigid-zone factor 0) and the
 * drawn insertion point (a column at 5, a beam at 8; the drawing only). The example models get it too.
 */
export function drawnFrameDefaults(m: Model, a: Vec3, b: Vec3): Pick<Frame, "end_offsets" | "insertion"> {
  const ins = drawnFrameInsertion(m, a, b);
  return { end_offsets: "auto", ...(ins ? { insertion: ins } : {}) };
}

export interface FrameProps {
  type: FrameKind;
  material: Id;
  /** "" draws a null frame (section "None"). */
  section: Id;
}

/** Mutates `model` in place to add a frame between joints a and b. */
export function addFrameInPlace(
  model: Model,
  a: Id,
  b: Id,
  props: FrameProps,
  opts: { id?: Id; angle?: number; keepEndOrder?: boolean } = {},
): Id {
  const na = nodeById(model, a);
  const nb = nodeById(model, b);
  if (!na || !nb) throw new EditError("err.unknownJoint");
  if (a === b || dist(pos(na), pos(nb)) <= SAME_POINT) throw new EditError("err.memberSameJoint");
  if (model.frames.some((e) => (e.nodes[0] === a && e.nodes[1] === b) || (e.nodes[0] === b && e.nodes[1] === a))) {
    throw new EditError("err.memberExists");
  }
  const isNull = props.section === "";
  if (!isNull && !model.sections.some((s) => s.id === props.section)) throw new EditError("err.defineSection");
  if (!isNull && !model.materials.some((s) => s.id === props.material)) throw new EditError("err.defineMaterial");
  if (props.type === "truss" && model.sections.find((s) => s.id === props.section)?.nonprismatic) throw new EditError("err.npTrussDraw", { section: props.section });
  const nodes: [Id, Id] = !opts.keepEndOrder && drawOrderReversed(pos(na), pos(nb)) ? [b, a] : [a, b];
  const id = opts.id ?? FRAME_NAME + nextNumber(model.frames.map((e) => e.id), FRAME_NAME);
  const frame: Frame = isNull
    ? { id, type: "frame", nodes, material: "", section: "" }
    : {
        id,
        type: props.type,
        nodes,
        material: compositeMaterial(model, props.section) ?? props.material,
        section: props.section,
        ...drawnFrameDefaults(model, pos(na), pos(nb)),
      };
  if (opts.angle) frame.angle = opts.angle;
  model.frames.push(frame);
  return id;
}

/**
 * Adds a member between two joints. End i follows the end-order rule (whatever the click order); the
 * name is M plus a number (its label, C / B / D by its type, comes from labels.ts). Section "" draws a
 * null frame (no material, no stiffness).
 */
export function addFrame(m: Model, a: Id, b: Id, props: FrameProps): { model: Model; id: Id } {
  const model = clone(m);
  const id = addFrameInPlace(model, a, b, props);
  return { model, id };
}

/**
 * Special joint on or off for joints (Assign > Special Joint). Turned off, a joint with nothing attached
 * is deleted at once, with whatever is assigned to it.
 */
export function setSpecial(m: Model, nodes: Id[], value: boolean): Model {
  const ns = new Set(nodes);
  const model = clone(m);
  for (const n of model.nodes) {
    if (!ns.has(n.id)) continue;
    if (value) n.special = true;
    else delete n.special;
  }
  if (value) return model;
  const used = new Set([...m.frames, ...m.links, ...m.areas].flatMap((o) => o.nodes));
  const free = nodes.filter((id) => !used.has(id));
  return free.length ? deleteObjects(model, free, []) : model;
}

/**
 * Joints of the given frames, links and areas that nothing else uses and that are not special: an edit
 * that deletes or moves those objects away deletes these joints too, whatever is assigned to them.
 */
export function leftAlone(m: Model, frames: Set<Id>, links: Set<Id>, areas: Set<Id>): Id[] {
  const freed = new Set<Id>();
  const used = new Set<Id>();
  for (const e of m.frames) for (const n of e.nodes) (frames.has(e.id) ? freed : used).add(n);
  for (const l of m.links) for (const n of l.nodes) (links.has(l.id) ? freed : used).add(n);
  for (const a of m.areas) for (const n of a.nodes) (areas.has(a.id) ? freed : used).add(n);
  return m.nodes.filter((n) => freed.has(n.id) && !used.has(n.id) && !n.special).map((n) => n.id);
}

/** Mutates `model` in place to delete joints, members, links and areas. */
export function deleteObjectsInPlace(model: Model, nodes: Id[], frames: Id[], links: Id[] = [], areas: Id[] = []): void {
  const nodeSet = new Set(nodes);
  const elemSet = new Set(frames);
  const linkSet = new Set(links);
  const areaSet = new Set(areas);
  for (const e of model.frames) if (nodeSet.has(e.nodes[0]) || nodeSet.has(e.nodes[1])) elemSet.add(e.id);
  for (const l of model.links) if (nodeSet.has(l.nodes[0]) || nodeSet.has(l.nodes[1])) linkSet.add(l.id);
  for (const a of model.areas) if (a.nodes.some((n) => nodeSet.has(n))) areaSet.add(a.id);
  for (const n of leftAlone(model, elemSet, linkSet, areaSet)) nodeSet.add(n);
  model.nodes = model.nodes.filter((n) => !nodeSet.has(n.id));
  model.frames = model.frames.filter((e) => !elemSet.has(e.id));
  model.links = model.links.filter((l) => !linkSet.has(l.id));
  model.areas = model.areas.filter((a) => !areaSet.has(a.id));
  model.supports = model.supports.filter((s) => !nodeSet.has(s.node));
  model.springs = model.springs.filter((s) => !nodeSet.has(s.node));
  if (model.masses) model.masses = model.masses.filter((s) => !nodeSet.has(s.node));
  for (const c of model.load_patterns) {
    c.node_loads = c.node_loads.filter((l) => !nodeSet.has(l.node));
    c.frame_loads = c.frame_loads.filter((l) => !elemSet.has(l.frame));
    c.area_loads = c.area_loads.filter((l) => !areaSet.has(l.area));
    if (c.wind?.area_cp) c.wind.area_cp = c.wind.area_cp.filter((x) => !areaSet.has(x.area));
  }
  pruneGroups(model);
}

/**
 * Deletes joints, members, links and areas. A deleted joint takes its members, links, areas, support,
 * springs and loads with it, a deleted area its wind pressure coefficient; joints left with nothing attached go
 * too unless special.
 */
export function deleteObjects(m: Model, nodes: Id[], frames: Id[], links: Id[] = [], areas: Id[] = []): Model {
  const model = clone(m);
  deleteObjectsInPlace(model, nodes, frames, links, areas);
  return model;
}

/**
 * Adds a rigid link between two joints (end order, names K1, K2…). The joints then move as one
 * rigid body.
 */
export function addLink(m: Model, a: Id, b: Id, property: Id | null = null): { model: Model; id: Id } {
  const na = nodeById(m, a);
  const nb = nodeById(m, b);
  if (!na || !nb) throw new EditError("err.unknownJoint");
  if (a === b || dist(pos(na), pos(nb)) <= SAME_POINT) throw new EditError("err.linkSamePoint");
  if (property !== null && !(m.link_properties ?? []).some((p) => p.id === property)) throw new EditError("err.linkPropertyUnknown", { id: property });
  if (property === null && rigidBodies(m).some((g) => g.includes(a) && g.includes(b))) {
    throw new EditError("err.linkLoop", { a, b });
  }
  // A linear link keeps its ends as drawn (its local axis 1 runs from the first joint to the second).
  const nodes: [Id, Id] = property === null && drawOrderReversed(pos(na), pos(nb)) ? [b, a] : [a, b];
  const id = LINK_NAME + nextNumber([...m.links.map((l) => l.id), ...m.frames.map((e) => e.id)], LINK_NAME);
  const model = clone(m);
  model.links.push(property === null ? { id, type: "rigid", nodes } : { id, type: "linear", nodes, property });
  checkBodyRestraints(model);
  return { model, id };
}

/** Moves a joint. The caller re-applies the end-order rule (members may need reversing). */
export function moveNode(m: Model, id: Id, p: Vec3): Model {
  return moveNodes(m, [id], () => p);
}

/** Mutates `model` in place to update selected joint positions together, validating collisions, frames, and areas. */
export function moveNodesInPlace(model: Model, ids: Id[], position: (n: ModelNode) => Vec3): void {
  const selected = new Set(ids);
  const byId = new Map<Id, ModelNode>(model.nodes.map((n) => [n.id, n]));
  const moved: ModelNode[] = [];
  for (const id of selected) {
    const n = byId.get(id);
    if (!n) throw new EditError("err.unknownJoint");
    moved.push(n);
  }
  for (const n of moved) [n.x, n.y, n.z] = position(n);
  const spatial = new NodeSpatialIndex(model.nodes);
  for (const n of moved) {
    const other = spatial.findNear(pos(n), n.id);
    if (other) throw new EditError("err.jointAtPoint", { id: other.id });
  }
  for (const e of model.frames) {
    if (!e.nodes.some((id) => selected.has(id))) continue;
    const a = byId.get(e.nodes[0])!;
    const b = byId.get(e.nodes[1])!;
    if (dist(pos(a), pos(b)) <= SAME_POINT) throw new EditError("err.zeroLength", { id: e.id });
  }
  for (const a of model.areas) {
    if (!a.nodes.some((id) => selected.has(id))) continue;
    const problem = shapeProblem(a.nodes.map((x) => pos(byId.get(x)!)), !oneElement(model, a));
    if (problem) throw new EditError("err.areaShape", { problem });
  }
}

/** Update all selected positions together so frames and areas are checked in their final shape. */
export function moveNodes(m: Model, ids: Id[], position: (n: ModelNode) => Vec3): Model {
  const model = clone(m);
  moveNodesInPlace(model, ids, position);
  return model;
}

/** Makes links rigid (`property` null) or linear with a link property (and optionally a local-axes angle). */
export function setLinkProperty(m: Model, links: Id[], property: Id | null, angle?: number): Model {
  if (property !== null && !(m.link_properties ?? []).some((p) => p.id === property)) throw new EditError("err.linkPropertyUnknown", { id: property });
  const set = new Set(links);
  const model = clone(m);
  for (const l of model.links) {
    if (!set.has(l.id)) continue;
    if (property === null) {
      if (l.type === "rigid") continue;
      // A rigid link must not close a loop of rigid links.
      const others = { ...model, links: model.links.filter((x) => x.id !== l.id) };
      if (rigidBodies(others).some((g) => g.includes(l.nodes[0]) && g.includes(l.nodes[1]))) throw new EditError("err.linkLoop", { a: l.nodes[0], b: l.nodes[1] });
      l.type = "rigid";
      delete l.property;
      delete l.angle;
    } else {
      l.type = "linear";
      l.property = property;
      if (angle !== undefined) {
        if (!Number.isFinite(angle)) throw new EditError("err.linkStiffness");
        if (angle) l.angle = angle;
        else delete l.angle;
      }
    }
  }
  checkBodyRestraints(model);
  return model;
}
