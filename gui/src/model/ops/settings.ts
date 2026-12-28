import { convexCorners } from "../area";
import { pos } from "../geometry";
import { letters, makeGrid, round } from "../grid";
import { DEFAULT_BUBBLE, mainUnused, updateGridStoryRanges } from "../gridSystems";
import { DEFAULT_ANGLE_LIMITS } from "../objectTypes";
import type { AngleLimits, Area, Cracking, Diaphragm, Dimension, Grid, GridLine, GridSystem, Id, MeshSettings, Model, ModelNode, OutputStations } from "../types";
import { unitSystemOf, type UnitSystem } from "../../units/units";
import { keepLoadFractions, memberLength } from "./objects";
import { EditError, SAME_POINT, checkNewId, clone, readCracking } from "./shared";

/** How cracked load cases converge, from the cracking settings: on the whole model, by story, or strict. */
export type ConvergeBy = "global" | "story" | "strict";
export function convergeBy(c: Cracking | undefined): ConvergeBy {
  return c?.strict ? "strict" : c?.by_story ? "story" : "global";
}

/**
 * Sets the model's cracking settings (null removes them; refused while a load case is cracked). Covers at
 * least 0, a bar diameter above 0, bars with an area and a spacing above 0, a ratio and modulus not negative.
 */
export function setCracking(m: Model, c: Cracking | null): Model {
  if (!c) {
    const used = m.load_cases.find((x) => x.cracked);
    if (used) throw new EditError("err.crackingUsed", { id: used.id });
    const model = clone(m);
    delete model.cracking;
    return model;
  }
  if (!(c.cover_top >= 0) || !(c.cover_bottom >= 0) || !(c.bar_diameter > 0)) throw new EditError("err.crackingCover");
  if (c.min_tension_ratio !== undefined && !(c.min_tension_ratio >= 0)) throw new EditError("err.crackingRatio");
  if (c.rebar_E !== undefined && !(c.rebar_E > 0)) throw new EditError("err.crackingModulus");
  for (const b of [c.top, c.bottom]) if (b && !(b.bar_area > 0 && b.spacing > 0)) throw new EditError("err.crackingBars");
  for (const v of [c.beam_cover_top, c.beam_cover_bottom]) if (v !== undefined && !(v >= 0)) throw new EditError("err.crackingBeamCover");
  if (c.designed) {
    const d = c.designed;
    if (!d.combos.length) throw new EditError("err.designNoCombos");
    for (const id of d.combos) if (!m.load_combinations.some((x) => x.id === id) && !m.load_cases.some((x) => x.id === id)) throw new EditError("err.designCombo", { id });
    if (!(d.fy > 0) || (d.phi !== undefined && !(d.phi > 0 && d.phi <= 1))) throw new EditError("err.designFy");
  }
  const model = clone(m);
  model.cracking = readCracking(c);
  return model;
}

/**
 * Assign > Frame Assignments > Output Stations: the frames' output stations, a largest spacing (> 0) or a least number (a whole
 * number, 1 or more); null clears them (the middle of the clear length, the default).
 */
export function setFrameOutputStations(m: Model, frames: Id[], stations: OutputStations | null): Model {
  if (stations && "max_spacing" in stations && !(Number.isFinite(stations.max_spacing) && stations.max_spacing > 0)) throw new EditError("err.outputSpacing");
  if (stations && "min_number" in stations && !(Number.isInteger(stations.min_number) && stations.min_number >= 1)) throw new EditError("err.outputNumber");
  const set = new Set(frames);
  const model = clone(m);
  for (const f of model.frames) {
    if (!set.has(f.id)) continue;
    if (stations) f.output_stations = { ...stations };
    else delete f.output_stations;
  }
  return model;
}

/**
 * Assign > Floor / Beam Cracking: whether the frames are considered in cracked load cases when the cracking settings
 * let beams crack (`true`; not considered, keeping their full stiffness there, is the default and is not written).
 */
export function setFrameCracking(m: Model, frames: Id[], consider: boolean): Model {
  const set = new Set(frames);
  const model = clone(m);
  for (const f of model.frames) {
    if (!set.has(f.id)) continue;
    if (consider) f.cracking = true;
    else delete f.cracking;
  }
  return model;
}

/**
 * Assign > Floor / Beam Cracking: whether the areas are considered in cracked load cases (`true`; not considered,
 * keeping their full stiffness there, is the default and is not written). Openings are skipped.
 */
export function setAreaCracking(m: Model, areas: Id[], consider: boolean): Model {
  const set = new Set(areas);
  const model = clone(m);
  for (const a of model.areas) {
    if (!set.has(a.id) || a.opening) continue;
    if (consider) a.cracking = true;
    else delete a.cracking;
  }
  return model;
}

/** The diaphragm new floors and story joints get: the model's first one (D1 in a new model). */
export const defaultDiaphragm = (m: Model): Id | undefined => m.diaphragms?.[0]?.id;

/** A new model's diaphragms: D1, semi-rigid (new floors and story joints get it; it ties nothing, make it rigid to tie them). */
export const newDiaphragms = (): Diaphragm[] => [{ id: "D1", semi_rigid: true }];

/** Whether a height is a story level of the grid above the base. */
export function aboveBaseLevel(m: Model, z: number): boolean {
  const stories = gridOf(m).stories;
  const base = Math.min(...stories.map((s) => s.z));
  return z > base + SAME_POINT && stories.some((s) => Math.abs(s.z - z) <= SAME_POINT);
}

/** The beam torsion factor (null = none: torsion modifiers as given); above 0. */
export function setBeamTorsionFactor(m: Model, factor: number | null): Model {
  const model = clone(m);
  if (factor === null) {
    delete model.beam_torsion_factor;
    return model;
  }
  if (!(factor > 0)) throw new EditError("err.beamTorsion");
  model.beam_torsion_factor = factor;
  return model;
}

/**
 * Two angle limits for object types (degrees; null = the defaults, 1 and 20). Types follow
 * at once; names stay. The floor/wall limit also decides floor or wall in the analysis.
 */
export function setAngleLimits(m: Model, limits: AngleLimits | null): Model {
  const model = clone(m);
  if (!limits || (limits.column === DEFAULT_ANGLE_LIMITS.column && limits.beam_floor === DEFAULT_ANGLE_LIMITS.beam_floor)) {
    delete model.angle_limits;
    return model;
  }
  const { column, beam_floor } = limits;
  if (!(column > 0 && beam_floor > 0 && column + beam_floor <= 90)) throw new EditError("err.angleLimits");
  model.angle_limits = { column, beam_floor };
  return model;
}

/**
 * Auto-mesh settings of the model: settings (missing fields = the defaults) or null for the defaults (no
 * `mesh` in the file). Areas analysed as one element are set per area (*Assign > Area Mesh Options*).
 */
export function setMeshSettings(m: Model, mesh: MeshSettings | null): Model {
  if (mesh) {
    for (const v of [mesh.floor_size, mesh.wall_size]) if (v !== undefined && !(v > 0 && Number.isFinite(v))) throw new EditError("err.meshSize");
  }
  const model = clone(m);
  if (mesh === null) delete model.mesh;
  else model.mesh = clone(mesh);
  return model;
}

/**
 * *Include in mesh* on joints (only matters for joints with nothing attached; undefined = the
 * default, no) and on frames (undefined = the default, yes; false = floors are not meshed along it).
 */
export function setInMesh(m: Model, nodes: Id[], frames: Id[], value: boolean | undefined): Model {
  const ns = new Set(nodes);
  const fs = new Set(frames);
  const model = clone(m);
  for (const n of model.nodes) {
    if (!ns.has(n.id)) continue;
    if (value === undefined || value === false) delete n.in_mesh;
    else n.in_mesh = true;
  }
  for (const f of model.frames) {
    if (!fs.has(f.id)) continue;
    if (value === undefined || value === true) delete f.in_mesh;
    else f.in_mesh = false;
  }
  return model;
}

/** Default maximum mesh size, 1.25 m, in the model's length unit (as the mesh step). */
export function defaultMeshSize(length: string): number {
  return { mm: 1250, cm: 125, ft: 4, in: 48 }[length.toLowerCase()] ?? 1.25;
}

// Joints by id, per joint list (models are not changed in place).
const jointMaps = new WeakMap<ModelNode[], Map<Id, ModelNode>>();
const jointOf = (m: Model, id: Id) => {
  let map = jointMaps.get(m.nodes);
  if (!map) jointMaps.set(m.nodes, (map = new Map(m.nodes.map((n) => [n.id, n]))));
  return map.get(id);
};

/**
 * An area set to no auto mesh that cannot be one element: more than 4 corners, or 4 corners with one of 180 degrees
 * or more (a joint on a straight edge, a dart). The mesh step meshes it with the model's settings and says so in
 * its notes.
 */
export function noMeshPolygon(m: Model, a: Pick<Area, "mesh"> & { nodes?: Id[] }): boolean {
  const n = a.nodes?.length ?? 0;
  if (a.mesh !== "none" || n < 4) return false;
  if (n > 4) return true;
  const p = a.nodes!.map((id) => jointOf(m, id));
  return p.every((q) => q !== undefined) && !convexCorners(p.map((q) => pos(q!)));
}

/** Whether an area is set to no auto mesh and is analysed so (one element). */
export const unmeshedArea = (m: Model, a: Pick<Area, "mesh" | "nodes">): boolean => a.mesh === "none" && !noMeshPolygon(m, a);

/**
 * Whether an area becomes exactly one shell element (3 or 4 corners, convex). Openings and null areas
 * never become elements, and an area with a stored mesh gets its stored elements, so they may be any flat
 * polygon.
 */
export const oneElement = (m: Model, a: Pick<Area, "section" | "opening" | "mesh" | "user_mesh"> & { nodes?: Id[] }): boolean =>
  !!a.section && !a.opening && !a.user_mesh && a.mesh === "none" && !noMeshPolygon(m, a);

/**
 * Active degrees of freedom: a space frame (all six), a plane frame in the X-Z plane (UX, UZ,
 * RY only; the solver's `"dimension": "2D"`) or a plane grid in the X-Y plane (UZ, RX, RY only, a floor with
 * its beams; `"grid"`). Models are always drawn in 3D.
 */
/** What a run does when the structure has no stiffness in some direction: go on with a warning, or stop. */
export function setOnInstability(m: Model, v: "continue" | "stop"): Model {
  const model = clone(m);
  if (v === "stop") model.on_instability = "stop";
  else delete model.on_instability;
  return model;
}

/**
 * Analyze > Analysis Options: the frames' and areas' insertion offsets as each says (the default), or moving the
 * drawing only (every element between its joints, whatever its own stiffness transform).
 */
export function setInsertionOffsets(m: Model, drawingOnly: boolean): Model {
  const model = clone(m);
  if (drawingOnly) model.insertion_offsets = "drawing-only";
  else delete model.insertion_offsets;
  return model;
}

/**
 * Analyze > Analysis Options: shells with their drilling stiffness (the default), or without: no shell then resists
 * a joint's turn about its normal (a beam framing into a wall in its plane acts as pinned there).
 */
export function setDrillingStiffness(m: Model, on: boolean): Model {
  const model = clone(m);
  if (on) delete model.drilling_stiffness;
  else model.drilling_stiffness = "off";
  return model;
}

/**
 * Analyze > Analysis Options: edge constraints (the default), or none: a joint lying on an edge of a shell element
 * is then left loose (listed in a warning when the model is meshed).
 */
export function setEdgeTies(m: Model, on: boolean): Model {
  const model = clone(m);
  if (on) delete model.edge_ties;
  else model.edge_ties = "off";
  return model;
}

/**
 * Analyze > Analysis Options: walls with their material's Poisson coupling (the default), or without: every wall
 * element then has no coupling between its two in-plane directions (the same moduli and shear modulus); floors keep it.
 */
export function setWallPoisson(m: Model, on: boolean): Model {
  const model = clone(m);
  if (on) delete model.wall_poisson;
  else model.wall_poisson = "off";
  return model;
}

/**
 * Analyze > Other Options: simplified rectangular wall element (`"simplified"`) or the default shell (left out).
 */
export function setWallElement(m: Model, simplified: boolean): Model {
  const model = clone(m);
  if (simplified) model.wall_element = "simplified";
  else delete model.wall_element;
  return model;
}

/**
 * Analyze > Other Options: simplified rectangular slab element (`"simplified"`) or the default shell (left out).
 */
export function setSlabElement(m: Model, simplified: boolean): Model {
  const model = clone(m);
  if (simplified) model.slab_element = "simplified";
  else delete model.slab_element;
  return model;
}

export function setDimension(m: Model, dimension: Dimension): Model {
  const model = clone(m);
  model.dimension = dimension;
  return model;
}

/** Plane frame (X-Z) on or off (space frame). */
export const setPlaneFrame = (m: Model, plane: boolean): Model => setDimension(m, plane ? "2D" : "3D");

/** Language-file key naming a model's active degrees of freedom. */

export function setGrid(m: Model, grid: Grid): Model {
  const model = clone(m);
  model.gui = { ...(model.gui ?? {}), grid: clone(grid) };
  return model;
}

/**
 * The model as the solver and the file get it: the grid's stories written as `stories` (diaphragms are per
 * story; a joint between levels belongs to the story above). A model without a grid keeps its own.
 */
export function withStories(m: Model): Model {
  const g = m.gui?.grid;
  if (!g?.stories.length) return m;
  return { ...m, stories: g.stories.map((s) => ({ id: s.label, z: s.z })) };
}

/** Adds a diaphragm, rigid or semi-rigid (Define > Diaphragms). */
/** A joint's diaphragm value that keeps it out of its floors' diaphragm. */
export const DISCONNECT = "disconnect";

export function addDiaphragm(m: Model, name: Id, semiRigid = false): Model {
  const id = name.trim();
  if (id.toLowerCase() === DISCONNECT) throw new EditError("err.diaphragmDisconnect");
  checkNewId((m.diaphragms ?? []).map((d) => d.id), null, id, "diaphragm");
  const model = clone(m);
  model.diaphragms = [...(model.diaphragms ?? []), { id, ...(semiRigid ? { semi_rigid: true } : {}) }];
  return model;
}

/** Makes a diaphragm rigid or semi-rigid. */
export function setDiaphragmSemiRigid(m: Model, id: Id, semiRigid: boolean): Model {
  const model = clone(m);
  const d = (model.diaphragms ?? []).find((x) => x.id === id);
  if (!d) throw new EditError("err.diaphragmUnknown", { id });
  if (semiRigid) d.semi_rigid = true;
  else delete d.semi_rigid;
  return model;
}

/** Deletes a diaphragm and its assignments (refused while user wind loads act on it). */
export function deleteDiaphragm(m: Model, id: Id): Model {
  const users = m.load_patterns.filter((p) => p.wind_loads?.some((w) => w.diaphragm === id)).map((p) => p.id);
  if (users.length) throw new EditError("err.diaphragmInWind", { id, list: users.join(", ") });
  const model = clone(m);
  model.diaphragms = (model.diaphragms ?? []).filter((d) => d.id !== id);
  for (const o of [...model.nodes, ...model.areas]) if (o.diaphragm === id) delete o.diaphragm;
  // Seismic eccentricity overwrites of the diaphragm go with it.
  for (const p of model.load_patterns)
    for (const spec of [p.seismic, p.seismic_spectrum] as ({ ecc_overrides?: { diaphragm: Id }[] } | undefined)[]) {
      if (!spec?.ecc_overrides) continue;
      spec.ecc_overrides = spec.ecc_overrides.filter((o) => o.diaphragm !== id);
      if (!spec.ecc_overrides.length) delete spec.ecc_overrides;
    }
  return model;
}

/** Mutates `model` in place to assign a diaphragm (or none) to joints and areas. */
export function setDiaphragmInPlace(model: Model, nodes: Id[], areas: Id[], diaphragm: Id | null): void {
  const disconnect = diaphragm === DISCONNECT;
  if (diaphragm && !disconnect && !(model.diaphragms ?? []).some((d) => d.id === diaphragm)) throw new EditError("err.diaphragmUnknown", { id: diaphragm });
  const [ns, as] = [new Set(nodes), new Set(disconnect ? [] : areas)];
  // Disconnect is a joint's choice only; areas keep theirs.
  for (const n of model.nodes) {
    if (!ns.has(n.id)) continue;
    if (diaphragm) n.diaphragm = diaphragm;
    else delete n.diaphragm;
  }
  for (const a of model.areas) {
    if (!as.has(a.id)) continue;
    if (diaphragm) a.diaphragm = diaphragm;
    else delete a.diaphragm;
  }
}

/** Assigns a diaphragm (or none) to joints and areas (Assign > Diaphragm). */
export function setDiaphragm(m: Model, nodes: Id[], areas: Id[], diaphragm: Id | null): Model {
  const model = clone(m);
  setDiaphragmInPlace(model, nodes, areas, diaphragm);
  return model;
}

/** Most grid lines one direction gets from the joints when the file has no grid. */
export const MAX_DERIVED_LINES = 50;

/**
 * The model's grid, or one made from the model when the file has none: its story levels (else every height of
 * its joints), and per direction a line at every joint coordinate when there are at most MAX_DERIVED_LINES,
 * else at the joints of columns and walls when those are few enough, else none.
 */
export function gridOf(m: Model): Grid {
  if (m.gui?.grid) return m.gui.grid;
  const uniq = (v: number[]) => [...new Set(v.map((x) => Math.round(x * 1e6) / 1e6))].sort((a, b) => a - b);
  const zs = uniq(m.nodes.map((n) => n.z));
  // Joints of columns and walls (objects standing within the column angle limit of vertical).
  const lim = (m.angle_limits ?? DEFAULT_ANGLE_LIMITS).column;
  const byId = new Map(m.nodes.map((n) => [n.id, n]));
  let standing: ModelNode[] | null = null;
  const upright = () => {
    if (standing) return standing;
    const out: ModelNode[] = [];
    for (const o of [...m.frames, ...m.areas]) {
      const ns = o.nodes.map((id) => byId.get(id)).filter((n): n is ModelNode => !!n);
      if (ns.length < 2) continue;
      const dz = Math.max(...ns.map((n) => n.z)) - Math.min(...ns.map((n) => n.z));
      // The two corners farthest apart in plan.
      let [a, b, dxy] = [ns[0], ns[0], 0];
      for (const p of ns) for (const q of ns) if (Math.hypot(p.x - q.x, p.y - q.y) > dxy) [a, b, dxy] = [p, q, Math.hypot(p.x - q.x, p.y - q.y)];
      // A column: nearly vertical; a wall: its corners on one line in plan.
      const column = ns.length === 2 && Math.atan2(dxy, dz) * (180 / Math.PI) < lim;
      const wall = ns.length > 2 && dxy > 0 && ns.every((n) => Math.abs((n.x - a.x) * (b.y - a.y) - (n.y - a.y) * (b.x - a.x)) <= 1e-6 * dxy * Math.max(1, dxy));
      if (dz > 1e-9 && (column || wall)) out.push(...ns);
    }
    return (standing = out);
  };
  const lines = (k: "x" | "y") => {
    const all = uniq(m.nodes.map((n) => n[k]));
    if (all.length <= MAX_DERIVED_LINES) return all.length ? all : [0];
    const some = uniq(upright().map((n) => n[k]));
    return some.length <= MAX_DERIVED_LINES ? some : [];
  };
  const g = makeGrid([], [], []);
  g.x = lines("x").map((coord, i) => ({ label: letters(i), coord }));
  g.y = lines("y").map((coord, i) => ({ label: String(i + 1), coord }));
  // The model's own story levels when it has them (a converted file); else one per height of joints.
  const levels = [...(m.stories ?? [])].sort((a, b) => a.z - b.z);
  g.stories = levels.length ? levels.map((s) => ({ label: s.id, z: s.z })) : (zs.length ? zs : [0]).map((z, i) => ({ label: i === 0 ? "Base" : `Story${i}`, z }));
  return g;
}

/**
 * The model with the joints on moved grid lines moved with them (old ordinate -> new, by X and by Y): frame loads keep
 * their fraction of the length; areas whose joints moved lose their stored mesh.
 */
export function glueJoints(m: Model, xs: Map<number, number>, ys: Map<number, number>): Model {
  if (!xs.size && !ys.size) return m;
  const to = (map: Map<number, number>, v: number) => {
    for (const [a, b] of map) if (Math.abs(a - v) < 1e-6) return b;
    return undefined;
  };
  const before = new Map(m.frames.map((f) => [f.id, memberLength(m, f.id)]));
  const out: Model = structuredClone(m);
  const movedNodes = new Set<string>();
  for (const n of out.nodes) {
    const x = to(xs, n.x);
    const y = to(ys, n.y);
    if (x !== undefined) n.x = x;
    if (y !== undefined) n.y = y;
    if (x !== undefined || y !== undefined) movedNodes.add(n.id);
  }
  for (const a of out.areas) if (a.user_mesh && a.nodes.some((n) => movedNodes.has(n))) delete a.user_mesh;
  keepLoadFractions(out, before);
  return out;
}

type GridLineOrigin = { orig?: number };

export interface GridTableEdit {
  next: Omit<Grid, "stories"> & { bubble: number };
  glueX: Map<number, number>;
  glueY: Map<number, number>;
}

/** The edited grid and the main grid line moves, or null when they leave the stored grid as it was. */
export function gridTableOf(
  g: Grid,
  sysList: GridSystem[],
  size: number | null,
  pl: { label: string; z: number | null }[],
  glue: boolean,
  main: { xs: GridLineOrigin[]; ys: GridLineOrigin[] },
): GridTableEdit | null {
  // An unused main grid needs no name.
  const [first, ...others] = sysList;
  const sysNames = (mainUnused({ ...first, systems: others }) ? others : sysList).map((x) => x.name);
  if (sysNames.some((n) => !n)) throw new EditError("sg.noSystemName");
  const sameName = sysNames.find((n, i) => sysNames.indexOf(n) !== i);
  if (sameName) throw new EditError("sg.systemTwice", { id: sameName });
  if (size === null || !(size > 0)) throw new EditError("sg.bubbleSize");
  if (pl.some((p) => p.z === null || !p.label)) throw new EditError("sg.planes");
  const x = sysList[0].x;
  const y = sysList[0].y;
  // The grid as the file keeps it (only what differs from the defaults), compared with what it was.
  const shape = (gr: Partial<Grid>) =>
    JSON.stringify({
      name: gr.name && gr.name !== "G1" ? gr.name : undefined,
      x: gr.x,
      y: gr.y,
      general: gr.general?.length ? gr.general : undefined,
      systems: gr.systems?.length ? gr.systems : undefined,
      planes: gr.planes?.length ? gr.planes : undefined,
      bubble: gr.bubble !== undefined && Math.abs(gr.bubble - DEFAULT_BUBBLE) > 1e-9 ? gr.bubble : undefined,
    });
  const next = {
    name: sysList[0].name,
    x,
    y,
    general: sysList[0].general,
    systems: sysList.slice(1),
    planes: pl.map((p) => ({ label: p.label, z: round(p.z!) })),
    bubble: round(size),
  };
  const gridChanged = shape(next) !== shape(g);

  // Glue: the joints on a moved X or Y line of the main grid move with it.
  const moved = (rows: GridLineOrigin[], lines: GridLine[]) => {
    const out = new Map<number, number>();
    rows.forEach((r, i) => {
      if (r.orig !== undefined && Math.abs(r.orig - lines[i].coord) > 1e-9) out.set(r.orig, lines[i].coord);
    });
    return out;
  };
  const glueX = glue ? moved(main.xs, x) : new Map<number, number>();
  const glueY = glue ? moved(main.ys, y) : new Map<number, number>();

  return gridChanged ? { next, glueX, glueY } : null;
}

/** Apply the grid to the model after any changes to its stories. */
export function applyGridTable(out: Model, { next, glueX, glueY }: GridTableEdit, storyNames?: ReadonlyMap<Id, Id | undefined>): Model {
  const { x, y } = next;
  const now = gridOf(out);
  const grid: Grid = { ...now, x, y };
  for (const k of ["name", "general", "systems", "planes", "bubble"] as const) delete grid[k];
  if (next.name && next.name !== "G1") grid.name = next.name;
  if (next.general?.length) grid.general = next.general;
  if (next.systems?.length) grid.systems = storyNames ? updateGridStoryRanges(next.systems, storyNames) : next.systems;
  if (next.planes?.length) grid.planes = next.planes;
  if (Math.abs(next.bubble - DEFAULT_BUBBLE) > 1e-9) grid.bubble = next.bubble;
  const levels = grid.stories.map((st) => st.label);
  for (const sy of grid.systems ?? [])
    for (const lv of [sy.top, sy.bottom]) if (lv && !levels.includes(lv)) throw new EditError("sg.noStory", { id: lv, system: sy.name });
  if (
    new Set([
      ...grid.stories.map((s) => s.label),
      ...(grid.planes ?? []).map((p) => p.label),
    ]).size !==
    grid.stories.length + (grid.planes?.length ?? 0)
  )
    throw new EditError("sg.planeName");
  return glueJoints(setGrid(out, grid), glueX, glueY);
}

/** The model with its display units set (undo and redo keep the chosen units). */
export function withUnits(model: Model, system: UnitSystem): Model {
  if (unitSystemOf(model.gui?.units) === system) return model;
  return { ...model, gui: { ...model.gui, units: system } };
}
