// Pure edit operations: each takes a model and returns a new one (the input is never changed).

import { FileUnitsError, noteConversion, toKnM } from "./fileUnits";
import { t, type Key } from "../i18n";
import { convexCorners, isFloor, shapeProblem } from "./area";
import { deckDepth, newDeck, readDeck } from "./deck";
import { MATERIAL_TYPES, STRENGTHS, guessMaterialType } from "./materials";
import { drawOrderReversed, dist, pos } from "./geometry";
import { letters, makeGrid } from "./grid";
import { modifierProblem, readModifiers, withModifiers } from "./modifiers";
import { drawnFrameInsertion } from "./insertion";
import { DEFAULT_ANGLE_LIMITS } from "./objectTypes";
import type { UnitSystem } from "../units/units";
import { rectangle } from "./sections";
import type { ShapeSpec } from "./sectionShapes";
import { pruneGroups, readGroup } from "./groups";
import { readWallLabel } from "./wallLabels";
import { readSpectrumCase, readSpectrumFunction } from "./spectrum";
import {
  AREA_MODIFIERS,
  AUTO_LATERAL,
  DOFS,
  FORCES,
  FRAME_MODIFIERS,
  RELEASES,
  type AngleLimits,
  type BeamBars,
  type Results,
  type Area,
  type AreaLoad,
  type AreaSection,
  type ComboItem,
  type Dimension,
  type Dof,
  type LoadCombination,
  type Diaphragm,
  type Frame,
  type OutputStations,
  type FrameKind,
  type FrameModifier,
  type Release,
  type Releases,
  type EndOffsets,
  type FrameModifiers,
  type AreaModifiers,
  type Fix,
  type ForceName,
  type Grid,
  type Id,
  type Link,
  type LoadCase,
  type ShellLoadSet,
  type CrackedCase,
  type Cracking,
  type CrackingBars,
  type LoadDir,
  type LoadPattern,
  type NodeLoad,
  type PatternType,
  type WindLoad,
  PATTERN_TYPES,
  type Material,
  type FrameLoad,
  type FrameInsertion,
  type AreaInsertion,
  type LineSpringProp,
  type AreaSpringProp,
  type MeshSettings,
  type Model,
  type ModelNode,
  type Nonprismatic,
  type Section,
  type SectionShape,
  type Spring,
  type JointMass,
  type MassSource,
  type ModalCase,
  RITZ_ACCELS,
  type RitzStart,
  type PDelta,
  type Vec3,
  type Asce716Seismic,
  type Asce716Wind,
  type SeismicSpectrum,
  LINK_DIRS,
  type LinkDir,
  type LinkProperty,
} from "./types";

/** Names of new objects: joints plain numbers, frames M (member), links K, areas A, each plus a number. */
export const FRAME_NAME = "M";
export const LINK_NAME = "K";
export const AREA_NAME = "A";

/** Two joints closer than this (model length units) are the same joint. */
export const SAME_POINT = 1e-6;

export class EditError extends Error {}

const clone = <T>(v: T): T => structuredClone(v);


/** A frame's insertion point from a file; absent when it is the default (centroid, nothing else). */
export function readFrameInsertion(raw: unknown): FrameInsertion | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const r = raw as Record<string, unknown>;
  const p = Math.round(Number(r.point ?? 10));
  const out: FrameInsertion = { point: p >= 1 && p <= 11 ? p : 10 };
  if (r.mirror2 === true) out.mirror2 = true;
  if (r.mirror3 === true) out.mirror3 = true;
  const vec = (v: unknown): Vec3 | undefined => {
    if (!Array.isArray(v)) return undefined;
    const o = [0, 1, 2].map((k) => Number(v[k]) || 0) as Vec3;
    return o.some((x) => x !== 0) ? o : undefined;
  };
  const oi = vec(r.offset_i);
  const oj = vec(r.offset_j);
  if (oi) out.offset_i = oi;
  if (oj) out.offset_j = oj;
  if (r.global === true) out.global = true;
  if (r.transform === true) out.transform = true;
  return Object.keys(out).length === 1 && out.point === 10 ? undefined : out;
}

/** An area's insertion point from a file; absent when it is the default (middle, no transform). */
export function readAreaInsertion(raw: unknown): AreaInsertion | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const r = raw as Record<string, unknown>;
  const point = r.point === "top" || r.point === "bottom" ? r.point : "middle";
  const out: AreaInsertion = { point, ...(r.transform === true ? { transform: true } : {}) };
  return point === "middle" && !out.transform ? undefined : out;
}

/**
 * The model file format this app reads and writes (the solver's `MODEL_FORMAT`). Files without `version` are
 * older ones; their old field names are read below. A change to the file's layout raises it, with an upgrade
 * step for the files before (docs/MODEL_FORMAT.md, *File format version*).
 */
export const MODEL_FORMAT = 1;

/**
 * Fills defaults and turns numeric ids into text, like the solver does when it reads a file. The result has
 * the current `version`, so a saved file carries it. A file from a newer OSAB is refused.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function normalizeModel(raw: any): Model {
  // A file in other units (lb and in, kip and ft …) is read into kN and m, the app's units.
  try {
    const c = toKnM(raw);
    raw = c.model;
    noteConversion(c.from);
  } catch (e) {
    if (e instanceof FileUnitsError) throw new EditError(t(e.kind === "units" ? "err.fileUnitsUnknown" : "err.fileUnitsFields", { units: e.units, detail: e.detail }));
    throw e;
  }
  const id = (v: unknown) => String(v ?? "");
  const num = (v: unknown) => (typeof v === "number" ? v : Number(v ?? 0));
  const version = raw?.version;
  if (typeof version === "number" && version > MODEL_FORMAT) throw new EditError(t("err.newerFormat", { v: version, max: MODEL_FORMAT }));
  const m: Model = {
    version: MODEL_FORMAT,
    title: raw?.title ?? "",
    dimension: raw?.dimension === "2D" || raw?.dimension === "grid" || raw?.dimension === "gravity" ? raw.dimension : "3D",
    units: { force: raw?.units?.force ?? "kN", length: raw?.units?.length ?? "m" },
    materials: (raw?.materials ?? []).map((x: Material) => {
      // An orthotropic material may leave out E, G and nu: they are its e1, g12 and u12.
      const o = x.orthotropic && typeof x.orthotropic === "object" ? x.orthotropic : undefined;
      const three = (v: unknown) => (Array.isArray(v) ? v.map(num) : [NaN, NaN, NaN]) as [number, number, number];
      const ortho = o ? { E: three(o.E), nu: three(o.nu), G: three(o.G) } : undefined;
      const E = x.E ?? ortho?.E[0];
      const mat: Material = { id: id(x.id), type: MATERIAL_TYPES.some(([k]) => k === x.type) ? x.type : guessMaterialType(num(E)), E: num(E) };
      if (x.G !== undefined && x.G !== null) mat.G = num(x.G);
      else if (ortho) mat.G = ortho.G[0];
      if (x.nu !== undefined && x.nu !== null) mat.nu = num(x.nu);
      else if (ortho) mat.nu = ortho.nu[0];
      if (x.weight) mat.weight = num(x.weight);
      for (const k of STRENGTHS[mat.type!]) if (Number(x[k]) > 0) mat[k] = num(x[k]);
      if (mat.type === "concrete" && Number(x.fr) > 0) mat.fr = num(x.fr);
      if (ortho) mat.orthotropic = ortho;
      return mat;
    }),
    sections: (raw?.sections ?? []).map((s: Section) => {
      const sec: Section = { id: id(s.id), A: num(s.A), I22: num(s.I22), I33: num(s.I33), J: num(s.J) };
      if (s.As2) sec.As2 = num(s.As2);
      if (s.As3) sec.As3 = num(s.As3);
      const mods = readModifiers(FRAME_MODIFIERS, s.modifiers);
      if (mods) sec.modifiers = mods;
      if (num(s.depth) > 0) sec.depth = num(s.depth);
      if (num(s.width) > 0) sec.width = num(s.width);
      if (num(s.I23)) sec.I23 = num(s.I23);
      if (Array.isArray(s.centroid_offset)) sec.centroid_offset = [num(s.centroid_offset[0]), num(s.centroid_offset[1])];
      if (num(s.self_weight) > 0) sec.self_weight = num(s.self_weight);
      if (s.shape && typeof s.shape === "object" && typeof (s.shape as ShapeSpec).type === "string") sec.shape = clone(s.shape);
      if (s.stiff_zone === true) sec.stiff_zone = true;
      const bb = readBeamBars(s.beam_bars);
      if (bb) sec.beam_bars = bb;
      if (s.nonprismatic && Array.isArray(s.nonprismatic.segments)) sec.nonprismatic = clone(s.nonprismatic);
      return sec;
    }),
    nodes: (raw?.nodes ?? []).map((n: ModelNode) => {
      const node: ModelNode = { id: id(n.id), x: num(n.x), y: num(n.y), z: num(n.z) };
      if (typeof n.in_mesh === "boolean") node.in_mesh = n.in_mesh;
      if (n.special === true) node.special = true;
      if (n.diaphragm) node.diaphragm = id(n.diaphragm);
      if (n.label) node.label = id(n.label);
      return node;
    }),
    frames: (raw?.frames ?? raw?.elements ?? []).map((e: Frame) => {
      const el: Frame = {
        id: id(e.id),
        type: e.type === "truss" ? "truss" : "frame",
        nodes: [id(e.nodes?.[0]), id(e.nodes?.[1])],
        material: id(e.material),
        section: id(e.section),
      };
      if (e.angle) el.angle = num(e.angle);
      if (typeof e.in_mesh === "boolean") el.in_mesh = e.in_mesh;
      const mods = readModifiers(FRAME_MODIFIERS, e.modifiers);
      if (mods) el.modifiers = mods;
      const rel = cleanReleases(e.releases);
      if (rel) el.releases = rel;
      if (e.end_offsets === "auto") el.end_offsets = "auto";
      else if (e.end_offsets && typeof e.end_offsets === "object") el.end_offsets = { i: num(e.end_offsets.i), j: num(e.end_offsets.j) };
      if (e.rigid_zone) el.rigid_zone = num(e.rigid_zone);
      const ins = readFrameInsertion(e.insertion);
      if (ins) el.insertion = ins;
      if (e.line_spring) el.line_spring = id(e.line_spring);
      if (e.pier) el.pier = id(e.pier);
      if (e.spandrel) el.spandrel = id(e.spandrel);
      if (e.cracking === false) el.cracking = false;
      if (e.nonprismatic_part && typeof e.nonprismatic_part === "object") el.nonprismatic_part = clone(e.nonprismatic_part);
      const os = readOutputStations(e.output_stations);
      if (os) el.output_stations = os;
      if (e.object) el.object = id(e.object);
      if (e.label) el.label = id(e.label);
      return el;
    }),
    supports: (raw?.supports ?? []).map((s: { node: unknown; fix: Fix }) => ({ node: id(s.node), fix: s.fix })),
    ...readPatternsAndCases(raw),
    load_combinations: (raw?.load_combinations ?? []).map((c: LoadCombination) => ({
      id: id(c.id),
      type: c.type,
      items: (c.items ?? []).map((it: ComboItem) =>
        it.combo !== undefined && it.combo !== null ? { combo: id(it.combo), scale: num(it.scale) } : { case: id(it.case), scale: num(it.scale) },
      ),
    })),
    springs: (raw?.springs ?? []).map((sp: Spring) => {
      const out: Spring = { node: id(sp.node) };
      for (const d of DOFS) if (sp[d]) out[d] = num(sp[d]);
      return out;
    }),
    ...(Array.isArray(raw?.masses) && raw.masses.length
      ? {
          masses: raw.masses.map((sp: JointMass) => {
            const out: JointMass = { node: id(sp.node) };
            for (const d of DOFS) if (sp[d]) out[d] = num(sp[d]);
            return out;
          }),
        }
      : {}),
    ...(raw?.mass_source && typeof raw.mass_source === "object" ? { mass_source: cleanMassSource(readMassSource(raw.mass_source)) } : {}),
    ...(raw?.modal && typeof raw.modal === "object" ? { modal: readModal(raw.modal) } : {}),
    links: (raw?.links ?? []).map((l: Link) => ({
      id: id(l.id),
      type: l.type === "linear" ? ("linear" as const) : ("rigid" as const),
      nodes: [id(l.nodes?.[0]), id(l.nodes?.[1])] as [Id, Id],
      ...(l.type === "linear" && l.property !== undefined ? { property: id(l.property) } : {}),
      ...(l.type === "linear" && l.angle ? { angle: Number(l.angle) } : {}),
      ...(l.label ? { label: id(l.label) } : {}),
    })),
    ...(Array.isArray(raw?.link_properties) && raw.link_properties.length ? { link_properties: raw.link_properties.map(readLinkProperty) } : {}),
    area_sections: (raw?.area_sections ?? []).map((s: AreaSection) => {
      const mods = readModifiers(AREA_MODIFIERS, s.modifiers);
      const deck = s.property_type === "deck" ? readDeck(s.deck) : null;
      return {
        id: id(s.id),
        type: s.type,
        material: id(s.material),
        thickness: num(s.thickness),
        ...(s.property_type === "wall" || s.property_type === "slab" ? { property_type: s.property_type } : {}),
        ...((s.slab_type === "drop" || s.slab_type === "stiff") && s.property_type !== "wall" && !deck ? { slab_type: s.slab_type } : {}),
        ...(s.one_way === true && s.type === "membrane" ? { one_way: true } : {}),
        ...(s.stiff_zone === true && !deck ? { stiff_zone: true } : {}),
        ...(mods ? { modifiers: mods } : {}),
        // A deck (with its data) is always a one-way Membrane.
        ...(deck ? { type: "membrane" as const, property_type: "deck" as const, one_way: true, deck } : {}),
      };
    }),
    areas: (raw?.areas ?? []).map((a: Area) => {
      const out: Area = { id: id(a.id), nodes: (a.nodes ?? []).map(id), section: a.opening ? "" : id(a.section) };
      if (a.label) out.label = id(a.label);
      if (a.angle) out.angle = num(a.angle);
      if (a.opening) out.opening = true;
      if (a.mesh === "none") out.mesh = "none";
      else if (a.mesh && typeof a.mesh === "object") out.mesh = { size: num(a.mesh.size) };
      if (typeof a.edge_restraints === "boolean") out.edge_restraints = a.edge_restraints;
      const mods = readModifiers(AREA_MODIFIERS, a.modifiers);
      if (mods) out.modifiers = mods;
      if (a.diaphragm) out.diaphragm = id(a.diaphragm);
      const ins = readAreaInsertion(a.insertion);
      if (ins) out.insertion = ins;
      if (a.area_spring && !a.opening) out.area_spring = id(a.area_spring);
      if (a.pier && !a.opening) out.pier = id(a.pier);
      if (a.spandrel && !a.opening) out.spandrel = id(a.spandrel);
      if (a.cracking === false && !a.opening) out.cracking = false;
      if (a.load_set && !a.opening) out.load_set = id(a.load_set);
      if (a.user_mesh && Array.isArray(a.user_mesh.joints) && Array.isArray(a.user_mesh.elements)) {
        out.user_mesh = {
          joints: a.user_mesh.joints.map((p) => [num(p[0]), num(p[1]), num(p[2])] as Vec3),
          elements: a.user_mesh.elements.map((e) => e.map(num)),
        };
      }
      return out;
    }),
  };
  // Spring properties: stiffness values above 0 (zero and negative ones left out).
  const springProps = <T extends { id: Id }>(list: unknown, keys: readonly string[]): T[] | undefined => {
    if (!Array.isArray(list) || !list.length) return undefined;
    return list.map((p: Record<string, unknown>) => {
      const out: Record<string, unknown> = { id: id(p.id) };
      for (const k of keys) if (num(p[k]) > 0) out[k] = num(p[k]);
      return out as T;
    });
  };
  const lsp = springProps<LineSpringProp>(raw?.line_spring_props, ["u1", "u2", "u3", "r1"]);
  if (lsp) m.line_spring_props = lsp;
  const asp = springProps<AreaSpringProp>(raw?.area_spring_props, ["u1", "u2", "u3"]);
  if (asp) m.area_spring_props = asp;
  if (Array.isArray(raw?.spectrum_functions) && raw.spectrum_functions.length) m.spectrum_functions = raw.spectrum_functions.map(readSpectrumFunction);
  if (Array.isArray(raw?.shell_load_sets) && raw.shell_load_sets.length) {
    m.shell_load_sets = raw.shell_load_sets.map((s: ShellLoadSet) => ({
      id: id(s.id),
      loads: (s.loads ?? []).map((l) => ({ pattern: id(l.pattern), q: num(l.q) })),
    }));
  }
  if (Array.isArray(raw?.spectrum_cases) && raw.spectrum_cases.length) m.spectrum_cases = raw.spectrum_cases.map(readSpectrumCase);
  if (Array.isArray(raw?.not_run) && raw.not_run.length) m.not_run = raw.not_run.map(id);
  const pDelta = raw?.p_delta && typeof raw.p_delta === "object" ? cleanPDelta(readPDelta(raw.p_delta)) : undefined;
  if (pDelta) m.p_delta = pDelta;
  if (raw?.cracking && typeof raw.cracking === "object") m.cracking = readCracking(raw.cracking);
  if (Array.isArray(raw?.groups) && raw.groups.length) m.groups = raw.groups.map(readGroup);
  if (Array.isArray(raw?.pier_labels) && raw.pier_labels.length) m.pier_labels = raw.pier_labels.map((l: Record<string, unknown>) => readWallLabel(l, "pier"));
  if (Array.isArray(raw?.spandrel_labels) && raw.spandrel_labels.length) m.spandrel_labels = raw.spandrel_labels.map((l: Record<string, unknown>) => readWallLabel(l, "spandrel"));
  if (Array.isArray(raw?.diaphragms)) {
    m.diaphragms = raw.diaphragms.map((d: { id: unknown; semi_rigid?: unknown }) => ({ id: id(d.id), ...(d.semi_rigid === true ? { semi_rigid: true } : {}) }));
  }
  if (Array.isArray(raw?.stories) && raw.stories.length) m.stories = raw.stories.map((s: { id: unknown; z: unknown }) => ({ id: id(s.id), z: num(s.z) }));
  // Older files: "off" (no meshing for the whole model) is read as every area set to no mesh.
  if (raw?.mesh === "off") for (const a of m.areas) if (a.section && !a.opening && !a.user_mesh) a.mesh = "none";
  if (raw?.mesh && typeof raw.mesh === "object") {
    const s: MeshSettings = {};
    if (raw.mesh.floor === "rectangular" || raw.mesh.floor === "general") s.floor = raw.mesh.floor;
    if (raw.mesh.floor_size !== undefined && raw.mesh.floor_size !== null) s.floor_size = num(raw.mesh.floor_size);
    if (raw.mesh.wall_size !== undefined && raw.mesh.wall_size !== null) s.wall_size = num(raw.mesh.wall_size);
    if (raw.mesh.refine === false) s.refine = false;
    m.mesh = s;
  }
  if (raw?.angle_limits && typeof raw.angle_limits === "object") {
    m.angle_limits = {
      column: num(raw.angle_limits.column ?? DEFAULT_ANGLE_LIMITS.column),
      beam_floor: num(raw.angle_limits.beam_floor ?? DEFAULT_ANGLE_LIMITS.beam_floor),
    };
  }
  if (raw?.beam_torsion_factor !== undefined && raw.beam_torsion_factor !== null && num(raw.beam_torsion_factor) > 0) m.beam_torsion_factor = num(raw.beam_torsion_factor);
  if (raw?.merge_tolerance !== undefined && raw.merge_tolerance !== null && num(raw.merge_tolerance) > 0) m.merge_tolerance = num(raw.merge_tolerance);
  if (raw?.gui && typeof raw.gui === "object") m.gui = clone(raw.gui);
  setMissingPropertyTypes(m);
  return m;
}

/**
 * Files saved before area sections had a property type: a section only walls use becomes a wall section,
 * every other one a slab section (the type changes no result, so a section used by both stays one section).
 */
function setMissingPropertyTypes(m: Model) {
  if (m.area_sections.every((s) => s.property_type)) return;
  const at = new Map(m.nodes.map((n) => [n.id, pos(n)]));
  const limit = (m.angle_limits ?? DEFAULT_ANGLE_LIMITS).beam_floor;
  const floors = new Map<Id, boolean>();
  for (const a of m.areas) {
    if (a.opening || !a.section) continue;
    const p = a.nodes.map((n) => at.get(n)).filter((x) => x !== undefined);
    if (p.length < 3) continue;
    floors.set(a.section, (floors.get(a.section) ?? false) || isFloor(p, limit));
  }
  for (const s of m.area_sections) if (!s.property_type) s.property_type = floors.get(s.id) === false ? "wall" : "slab";
}

/** The loads of a pattern (or of a case in files written before load patterns), cleaned. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readLoads(c: any): Pick<LoadPattern, "node_loads" | "frame_loads" | "area_loads"> {
  const id = (v: unknown) => String(v ?? "");
  return {
    // A joint load's `step` (one step of a multi-step pattern) is kept when it is a whole number from 1.
    node_loads: (c.node_loads ?? []).map((l: NodeLoad) => {
      const { step, ...rest } = l;
      return { ...rest, node: id(l.node), ...(Number.isInteger(step) && step! >= 1 ? { step } : {}) };
    }),
    // Older files: `member_loads` with `element`.
    frame_loads: (c.frame_loads ?? c.member_loads ?? []).map((l: FrameLoad & { element?: Id }) => {
      const { element, ...rest } = l;
      return { ...rest, frame: id(l.frame ?? element) };
    }),
    area_loads: (c.area_loads ?? []).map((l: AreaLoad) => ({ area: id(l.area), dir: l.dir, q: Number(l.q ?? 0) })),
  };
}

/** The pattern type a file without patterns most likely meant for a case of this name. */
export function guessPatternType(name: string, selfWeight: number): PatternType {
  if (/dead/i.test(name) || selfWeight) return "dead";
  if (/live/i.test(name)) return "live";
  if (/wind/i.test(name)) return "wind";
  return "other";
}

/**
 * Load patterns and cases. A file written before load patterns keeps its loads on the load cases: each
 * case becomes a pattern of the same name (the type the case gives, else from its name) and a case applying it
 * once, with the case's cracked settings; the results are the same.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readPatternsAndCases(raw: any): Pick<Model, "load_patterns" | "load_cases"> {
  const id = (v: unknown) => String(v ?? "");
  const num = (v: unknown) => (typeof v === "number" ? v : Number(v ?? 0));
  const cases = raw?.load_cases ?? [];
  if (!Array.isArray(raw?.load_patterns)) {
    return {
      load_patterns: cases.map((c: { id: unknown; self_weight?: unknown; type?: unknown }) => {
        const sw = num(c.self_weight ?? 0);
        const type = PATTERN_TYPES.includes(c.type as PatternType) ? (c.type as PatternType) : guessPatternType(id(c.id), sw);
        return { id: id(c.id), type, ...(sw ? { self_weight: sw } : {}), ...readLoads(c) };
      }),
      load_cases: cases.map((c: { id: unknown; cracked?: unknown }) => {
        const cracked = c.cracked && typeof c.cracked === "object" ? readCrackedCase(c.cracked) : undefined;
        return { id: id(c.id), loads: [{ pattern: id(c.id), scale: 1 }], ...(cracked ? { cracked } : {}) };
      }),
    };
  }
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const load_patterns: LoadPattern[] = raw.load_patterns.map((p: any) => {
    const out: LoadPattern = { id: id(p.id), type: PATTERN_TYPES.includes(p.type) ? p.type : "other", ...readLoads(p) };
    if (p.self_weight) out.self_weight = num(p.self_weight);
    if (AUTO_LATERAL.includes(p.auto)) out.auto = p.auto;
    if (Array.isArray(p.wind_loads) && p.wind_loads.length) {
      out.wind_loads = p.wind_loads.map((w: WindLoad) => {
        const r: WindLoad = { story: id(w.story), diaphragm: id(w.diaphragm), x: num(w.x), y: num(w.y) };
        for (const k of ["fx", "fy", "mz", "ecc_ratio"] as const) if (w[k]) r[k] = num(w[k]);
        if (w.set !== undefined && num(w.set) !== 1) r.set = num(w.set);
        return r;
      });
    }
    // Code settings are kept as the file has them (the solver checks them).
    if (p.seismic && typeof p.seismic === "object") out.seismic = structuredClone(p.seismic);
    if (p.seismic_spectrum && typeof p.seismic_spectrum === "object") out.seismic_spectrum = structuredClone(p.seismic_spectrum);
    if (p.wind && typeof p.wind === "object") out.wind = structuredClone(p.wind);
    if (p.wind_point === "coordinates") out.wind_point = "coordinates";
    if (["mass", "nearest-joint", "mass-moments"].includes(p.wind_semi_rigid)) out.wind_semi_rigid = p.wind_semi_rigid;
    if (p.reversible === true) out.reversible = true;
    return out;
  });
  const names = new Set(load_patterns.map((p) => p.id));
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const load_cases: LoadCase[] = cases.map((c: any) => {
    const loads = (c.loads ?? []).map((l: { pattern: unknown; scale?: unknown }) => ({ pattern: id(l.pattern), scale: num(l.scale ?? 1) }));
    // A case with loads of its own as well: they become a pattern of their own.
    const own = readLoads(c);
    if (own.node_loads.length || own.frame_loads.length || own.area_loads.length || c.self_weight) {
      let name = id(c.id);
      for (let k = 1; names.has(name); k++) name = `${id(c.id)}-loads${k > 1 ? k : ""}`;
      names.add(name);
      load_patterns.push({ id: name, type: "other", ...(c.self_weight ? { self_weight: num(c.self_weight) } : {}), ...own });
      loads.push({ pattern: name, scale: 1 });
    }
    const cracked = c.cracked && typeof c.cracked === "object" ? readCrackedCase(c.cracked) : undefined;
    return { id: id(c.id), loads, ...(cracked ? { cracked } : {}) };
  });
  return { load_patterns, load_cases };
}

/** A cracked case's settings as read from a file (only the numbers it has). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readCrackedCase(raw: any): CrackedCase {
  const out: CrackedCase = {};
  if (Number(raw.tolerance) > 0) out.tolerance = Number(raw.tolerance);
  if (Number(raw.max_iterations) >= 1) out.max_iterations = Math.round(Number(raw.max_iterations));
  if (raw.by_story === true) out.by_story = true;
  // Files saved before the two checks became one (`by_element`, `by_joint`) read as strict.
  if (raw.strict === true || raw.by_element === true || raw.by_joint === true) out.strict = true;
  if (raw.stay_cracked === true) out.stay_cracked = true;
  return out;
}

/** How cracked load cases converge, from the cracking settings: on the whole model, by story, or strict. */
export type ConvergeBy = "global" | "story" | "strict";
export function convergeBy(c: Cracking | undefined): ConvergeBy {
  return c?.strict ? "strict" : c?.by_story ? "story" : "global";
}

/** Cracking settings as read from a file. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readCracking(raw: any): Cracking {
  const n = (v: unknown) => Number(v ?? 0);
  const bars = (b: any): CrackingBars | undefined => (b && typeof b === "object" && n(b.bar_area) > 0 && n(b.spacing) > 0 ? { bar_area: n(b.bar_area), spacing: n(b.spacing) } : undefined);
  const out: Cracking = { cover_top: n(raw.cover_top), cover_bottom: n(raw.cover_bottom), bar_diameter: n(raw.bar_diameter) };
  if (raw.min_tension_ratio !== undefined && raw.min_tension_ratio !== null) out.min_tension_ratio = n(raw.min_tension_ratio);
  if (raw.inner === "1") out.inner = "1";
  if (n(raw.rebar_E) > 0) out.rebar_E = n(raw.rebar_E);
  const top = bars(raw.top);
  const bottom = bars(raw.bottom);
  if (top) out.top = top;
  if (bottom) out.bottom = bottom;
  if (raw.by_story === true) out.by_story = true;
  // Files saved before the two checks became one (`by_element`, `by_joint`) read as strict.
  if (raw.strict === true || raw.by_element === true || raw.by_joint === true) out.strict = true;
  if (raw.stay_cracked === true) out.stay_cracked = true;
  if (raw.triangles_as_quads === true) out.triangles_as_quads = true;
  if (raw.crack_beams === true) out.crack_beams = true;
  if (raw.rigid_vertical === true) out.rigid_vertical = true;
  for (const k of ["beam_cover_top", "beam_cover_bottom"] as const) if (raw[k] !== undefined && raw[k] !== null && n(raw[k]) >= 0) out[k] = n(raw[k]);
  const d = raw.designed;
  if (d && typeof d === "object" && Array.isArray(d.combos) && n(d.fy) > 0) {
    out.designed = { combos: d.combos.map((x: unknown) => String(x)), fy: n(d.fy) };
    if (n(d.phi) > 0) out.designed.phi = n(d.phi);
    if (d.ignore_beneficial_axial === true) out.designed.ignore_beneficial_axial = true;
    if (d.pattern_live_factor !== undefined && d.pattern_live_factor !== null && n(d.pattern_live_factor) >= 0) out.designed.pattern_live_factor = n(d.pattern_live_factor);
  }
  return out;
}

/** A section's beam bars as read from a file or a form: covers at least 0, areas above 0 kept (absent = none). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function readBeamBars(raw: any): BeamBars | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const n = (v: unknown) => Number(v ?? 0);
  const out: BeamBars = { cover_top: Math.max(0, n(raw.cover_top)), cover_bottom: Math.max(0, n(raw.cover_bottom)) };
  if (n(raw.top) > 0) out.top = n(raw.top);
  if (n(raw.bottom) > 0) out.bottom = n(raw.bottom);
  return out;
}

/**
 * Sets the model's cracking settings (null removes them; refused while a load case is cracked). Covers at
 * least 0, a bar diameter above 0, bars with an area and a spacing above 0, a ratio and modulus not negative.
 */
export function setCracking(m: Model, c: Cracking | null): Model {
  if (!c) {
    const used = m.load_cases.find((x) => x.cracked);
    if (used) throw new EditError(t("err.crackingUsed", { id: used.id }));
    const model = clone(m);
    delete model.cracking;
    return model;
  }
  if (!(c.cover_top >= 0) || !(c.cover_bottom >= 0) || !(c.bar_diameter > 0)) throw new EditError(t("err.crackingCover"));
  if (c.min_tension_ratio !== undefined && !(c.min_tension_ratio >= 0)) throw new EditError(t("err.crackingRatio"));
  if (c.rebar_E !== undefined && !(c.rebar_E > 0)) throw new EditError(t("err.crackingModulus"));
  for (const b of [c.top, c.bottom]) if (b && !(b.bar_area > 0 && b.spacing > 0)) throw new EditError(t("err.crackingBars"));
  for (const v of [c.beam_cover_top, c.beam_cover_bottom]) if (v !== undefined && !(v >= 0)) throw new EditError(t("err.crackingBeamCover"));
  if (c.designed) {
    const d = c.designed;
    if (!d.combos.length) throw new EditError(t("err.designNoCombos"));
    for (const id of d.combos) if (!m.load_combinations.some((x) => x.id === id) && !m.load_cases.some((x) => x.id === id)) throw new EditError(t("err.designCombo", { id }));
    if (!(d.fy > 0) || (d.phi !== undefined && !(d.phi > 0 && d.phi <= 1))) throw new EditError(t("err.designFy"));
  }
  const model = clone(m);
  model.cracking = readCracking(c);
  return model;
}

/** A frame's output stations as read from a file: a spacing or a number, kept as given (the analysis checks them). */
function readOutputStations(v: unknown): OutputStations | undefined {
  if (!v || typeof v !== "object") return undefined;
  const o = v as Record<string, unknown>;
  if (o.max_spacing !== undefined) return { max_spacing: Number(o.max_spacing) };
  if (o.min_number !== undefined) return { min_number: Number(o.min_number) };
  return undefined;
}

/**
 * Assign > Frame > Output Stations: the frames' output stations, a largest spacing (> 0) or a least number (a whole
 * number, 1 or more); null clears them (the middle of the clear length, the default).
 */
export function setFrameOutputStations(m: Model, frames: Id[], stations: OutputStations | null): Model {
  if (stations && "max_spacing" in stations && !(Number.isFinite(stations.max_spacing) && stations.max_spacing > 0)) throw new EditError(t("err.outputSpacing"));
  if (stations && "min_number" in stations && !(Number.isInteger(stations.min_number) && stations.min_number >= 1)) throw new EditError(t("err.outputNumber"));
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
 * Assign > Frame > Beam Cracking: whether the frames are considered in cracked load cases when the cracking settings
 * let beams crack (`false` keeps them at their full stiffness there; considered is the default and is not written).
 */
export function setFrameCracking(m: Model, frames: Id[], consider: boolean): Model {
  const set = new Set(frames);
  const model = clone(m);
  for (const f of model.frames) {
    if (!set.has(f.id)) continue;
    if (consider) delete f.cracking;
    else f.cracking = false;
  }
  return model;
}

/**
 * Assign > Shell > Floor Cracking: whether the areas are considered in cracked load cases (`false` keeps them at
 * their full stiffness there; considered is the default and is not written). Openings are skipped.
 */
export function setAreaCracking(m: Model, areas: Id[], consider: boolean): Model {
  const set = new Set(areas);
  const model = clone(m);
  for (const a of model.areas) {
    if (!set.has(a.id) || a.opening) continue;
    if (consider) delete a.cracking;
    else a.cracking = false;
  }
  return model;
}

/** A mass source as read from a file: files without patterns name load cases (pattern of the same name). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readMassSource(raw: any): MassSource {
  return {
    ...raw,
    loads: (raw.loads ?? []).map((l: { pattern?: unknown; case?: unknown; scale?: unknown }) => ({ pattern: String(l.pattern ?? l.case ?? ""), scale: Number(l.scale ?? 1) })),
  };
}

/** P-Delta options as read from a file: its loads like the mass source's (load cases name patterns). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readPDelta(raw: any): PDelta {
  const method = raw.method === "mass" || raw.method === "loads" ? raw.method : "none";
  return { method, loads: readMassSource(raw).loads };
}

export interface NewModelOptions {
  xSpacings: number[];
  ySpacings: number[];
  storyHeights: number[];
  title?: string;
  /** Display units of the new model (missing = SI); the model itself is always in kN, m. */
  units?: UnitSystem;
  /** The default materials' region (missing = United States). */
  region?: MaterialRegion;
}

/** Default materials: United States (Fy 345 MPa steel, 4000 psi concrete) or metric (S355 steel, C30/37 concrete). */
export type MaterialRegion = "us" | "metric";

/**
 * An empty 3D model with a grid, steel and concrete, a frame section, a slab and a wall section and the
 * load patterns Dead and Live with their cases, ready to draw. (Plane-frame analysis is an option set later: see `setPlaneFrame`.)
 */
export function newModel(o: NewModelOptions): Model {
  const grid: Grid = makeGrid(o.xSpacings, o.ySpacings, o.storyHeights);
  return {
    version: MODEL_FORMAT,
    title: o.title ?? "",
    dimension: "3D",
    units: { force: "kN", length: "m" },
    materials:
      o.region === "metric"
        ? [
            // S355 steel (E 210 GPa, Fy 355 MPa, Fu 490 MPa) and C30/37 concrete (Ecm 33 GPa, fck 30 MPa), 78.5 and 25 kN/m^3.
            { id: "Steel", type: "steel", E: 210e6, nu: 0.3, weight: 78.5, fy: 355e3, fu: 490e3 },
            { id: "Concrete", type: "concrete", E: 33e6, nu: 0.2, weight: 25, fc: 30e3 },
          ]
        : [
            // Default unit weights (490 and 150 lb/ft^3) in kN/m^3.
            // Strengths: Fy 345 MPa, Fu 450 MPa (a common structural steel); f'c 28 MPa (4000 psi).
            { id: "Steel", type: "steel", E: 200e6, nu: 0.3, weight: 76.9729, fy: 345e3, fu: 450e3 },
            { id: "Concrete", type: "concrete", E: 25e6, nu: 0.2, weight: 23.5631, fc: 28e3 },
          ],
    // A 300 x 300 mm square, so members can be drawn straight away.
    sections: [{ id: "FSEC1", ...rectangle(0.3, 0.3), depth: 0.3, width: 0.3 }],
    // Slab1 and Wall1, so areas can be drawn straight away.
    area_sections: [
      { id: "Slab1", type: "shell-thin", material: "Concrete", thickness: 0.2, property_type: "slab" },
      { id: "Deck1", type: "membrane", material: "Concrete", thickness: deckDepth(newDeck("Steel")), property_type: "deck", one_way: true, deck: newDeck("Steel") },
      { id: "Wall1", type: "shell-thin", material: "Concrete", thickness: 0.2, property_type: "wall" },
    ],
    areas: [],
    nodes: [],
    frames: [],
    supports: [],
    // Patterns Dead (self-weight multiplier 1) and Live, each with its own case.
    load_patterns: [
      { id: "Dead", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] },
      { id: "Live", type: "live", node_loads: [], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "Dead", loads: [{ pattern: "Dead", scale: 1 }] },
      { id: "Live", loads: [{ pattern: "Live", scale: 1 }] },
    ],
    load_combinations: [],
    springs: [],
    links: [],
    // Modal case (Eigen, 12 modes) with its default mass source.
    modal: { id: "Modal", modes: 12 },
    diaphragms: newDiaphragms(),
    gui: { grid, sectionShapes: { FSEC1: { shape: "rectangle", depth: 0.3, width: 0.3 } }, ...(o.units && o.units !== "SI" ? { units: o.units } : {}) },
  };
}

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

export function findNodeAt(m: Model, p: Vec3): ModelNode | undefined {
  return m.nodes.find((n) => dist(pos(n), p) <= SAME_POINT);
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

/**
 * Adds a joint at p, or returns the joint already there. A new joint at a story level above the base
 * gets the default diaphragm; a joint drawn on its own (`free`: the Joint tool, Joint by Coordinates) is
 * special and included in the mesh.
 */
export function addNode(m: Model, p: Vec3, opts: { free?: boolean } = {}): { model: Model; id: Id; created: boolean } {
  const found = findNodeAt(m, p);
  if (found) return { model: m, id: found.id, created: false };
  const id = String(nextNumber(m.nodes.map((n) => n.id), ""));
  const model = clone(m);
  const c = p.map((v) => Math.round(v * 1e9) / 1e9) as Vec3;
  const node: ModelNode = { id, x: c[0], y: c[1], z: c[2] };
  if (opts.free) {
    node.in_mesh = true;
    node.special = true;
  }
  Object.assign(node, drawnNodeDefaults(m, c));
  model.nodes.push(node);
  return { model, id, created: true };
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

/**
 * Adds a member between two joints. End i follows the end-order rule (whatever the click order); the
 * name is M plus a number (its label, C / B / D by its type, comes from labels.ts). Section "" draws a
 * null frame (no material, no stiffness).
 */
export function addFrame(m: Model, a: Id, b: Id, props: FrameProps): { model: Model; id: Id } {
  const na = nodeById(m, a);
  const nb = nodeById(m, b);
  if (!na || !nb) throw new EditError(t("err.unknownJoint"));
  if (a === b || dist(pos(na), pos(nb)) <= SAME_POINT) throw new EditError(t("err.memberSameJoint"));
  if (m.frames.some((e) => (e.nodes[0] === a && e.nodes[1] === b) || (e.nodes[0] === b && e.nodes[1] === a))) {
    throw new EditError(t("err.memberExists"));
  }
  const isNull = props.section === "";
  if (!isNull && !m.sections.some((s) => s.id === props.section)) throw new EditError(t("err.defineSection"));
  if (!isNull && !m.materials.some((s) => s.id === props.material)) throw new EditError(t("err.defineMaterial"));
  if (props.type === "truss" && m.sections.find((s) => s.id === props.section)?.nonprismatic) throw new EditError(t("err.npTrussDraw", { section: props.section }));
  const nodes: [Id, Id] = drawOrderReversed(pos(na), pos(nb)) ? [b, a] : [a, b];
  const id = FRAME_NAME + nextNumber(m.frames.map((e) => e.id), FRAME_NAME);
  const model = clone(m);
  model.frames.push(
    isNull
      ? { id, type: "frame", nodes, material: "", section: "" }
      : {
          id,
          type: props.type,
          nodes,
          material: compositeMaterial(m, props.section) ?? props.material,
          section: props.section,
          ...drawnFrameDefaults(m, pos(na), pos(nb)),
        },
  );
  return { model, id };
}

/** The beam torsion factor (null = none: torsion modifiers as given); above 0. */
export function setBeamTorsionFactor(m: Model, factor: number | null): Model {
  const model = clone(m);
  if (factor === null) {
    delete model.beam_torsion_factor;
    return model;
  }
  if (!(factor > 0)) throw new EditError(t("err.beamTorsion"));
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
  if (!(column > 0 && beam_floor > 0 && column + beam_floor <= 90)) throw new EditError(t("err.angleLimits"));
  model.angle_limits = { column, beam_floor };
  return model;
}

/**
 * Auto-mesh settings of the model: settings (missing fields = the defaults) or null for the defaults (no
 * `mesh` in the file). Areas analysed as one element are set per area (*Assign > Area Mesh Options*).
 */
export function setMeshSettings(m: Model, mesh: MeshSettings | null): Model {
  if (mesh) {
    for (const v of [mesh.floor_size, mesh.wall_size]) if (v !== undefined && !(v > 0 && Number.isFinite(v))) throw new EditError(t("err.meshSize"));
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

/**
 * Deletes joints, members, links and areas. A deleted joint takes its members, links, areas, support,
 * springs and loads with it, a deleted area its wind pressure coefficient; joints left with nothing attached go
 * too unless special.
 */
export function deleteObjects(m: Model, nodes: Id[], frames: Id[], links: Id[] = [], areas: Id[] = []): Model {
  const nodeSet = new Set(nodes);
  const elemSet = new Set(frames);
  const linkSet = new Set(links);
  const areaSet = new Set(areas);
  for (const e of m.frames) if (nodeSet.has(e.nodes[0]) || nodeSet.has(e.nodes[1])) elemSet.add(e.id);
  for (const l of m.links) if (nodeSet.has(l.nodes[0]) || nodeSet.has(l.nodes[1])) linkSet.add(l.id);
  for (const a of m.areas) if (a.nodes.some((n) => nodeSet.has(n))) areaSet.add(a.id);
  for (const n of leftAlone(m, elemSet, linkSet, areaSet)) nodeSet.add(n);
  const model = clone(m);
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
  return model;
}

/** Restrained DOFs of a joint, in the order ux, uy, uz, rx, ry, rz. */
export function restraintsOf(m: Model, node: Id): boolean[] {
  const s = m.supports.find((x) => x.node === node);
  if (!s) return [false, false, false, false, false, false];
  if (s.fix === "fixed") return [true, true, true, true, true, true];
  if (s.fix === "pinned") return [true, true, true, false, false, false];
  return DOFS.map((d) => (s.fix as Dof[]).includes(d));
}

export function fixFromFlags(flags: boolean[]): Fix | null {
  if (flags.every((f) => !f)) return null;
  if (flags.every((f) => f)) return "fixed";
  if (flags.slice(0, 3).every((f) => f) && flags.slice(3).every((f) => !f)) return "pinned";
  return DOFS.filter((_, i) => flags[i]);
}

/** Sets the restraints of joints (all false = no support). */
export function setRestraints(m: Model, nodes: Id[], flags: boolean[]): Model {
  const fix = fixFromFlags(flags);
  const set = new Set(nodes);
  const model = clone(m);
  model.supports = model.supports.filter((s) => !set.has(s.node));
  if (fix) for (const n of nodes) model.supports.push({ node: n, fix: Array.isArray(fix) ? [...fix] : fix });
  checkBodyRestraints(model);
  return model;
}

/** Spring stiffness of a joint, in the order ux, uy, uz, rx, ry, rz (0 = none). */
export function springsOf(m: Model, node: Id): number[] {
  const s = m.springs.find((x) => x.node === node);
  return DOFS.map((d) => s?.[d] ?? 0);
}

/**
 * Joint springs (global axes): "add" sums into the joints'
 * springs, "replace" sets them, "delete" removes them.
 */
export function setSprings(m: Model, nodes: Id[], values: number[], mode: LoadMode): Model {
  if (mode !== "delete" && !values.every((v) => Number.isFinite(v) && v >= 0)) {
    throw new EditError(t("err.springsNegative"));
  }
  const model = clone(m);
  for (const n of nodes) {
    const base = mode === "add" ? springsOf(model, n) : DOFS.map(() => 0);
    const next = mode === "delete" ? base : base.map((v, i) => v + values[i]);
    const i = model.springs.findIndex((x) => x.node === n);
    const spring: Spring = { node: n };
    DOFS.forEach((d, k) => {
      if (next[k]) spring[d] = next[k];
    });
    const keep = next.some((v) => v > 0);
    if (i >= 0 && keep) model.springs[i] = spring;
    else if (i >= 0) model.springs.splice(i, 1);
    else if (keep) model.springs.push(spring);
  }
  return model;
}

/** Added mass of a joint, in the order ux, uy, uz, rx, ry, rz (0 = none). */
export function massesOf(m: Model, node: Id): number[] {
  const s = m.masses?.find((x) => x.node === node);
  return DOFS.map((d) => s?.[d] ?? 0);
}

/** Added joint masses: "add" sums, "replace" sets, "delete" removes. */
export function setJointMasses(m: Model, nodes: Id[], values: number[], mode: LoadMode): Model {
  if (mode !== "delete" && !values.every((v) => Number.isFinite(v) && v >= 0)) throw new EditError(t("err.massNegative"));
  const model = clone(m);
  const list = [...(model.masses ?? [])];
  for (const n of nodes) {
    const base = mode === "add" ? massesOf(model, n) : DOFS.map(() => 0);
    const next = mode === "delete" ? base.map(() => 0) : base.map((v, i) => v + values[i]);
    const i = list.findIndex((x) => x.node === n);
    const jm: JointMass = { node: n };
    DOFS.forEach((d, k) => {
      if (next[k]) jm[d] = next[k];
    });
    const keep = next.some((v) => v > 0);
    if (i >= 0 && keep) list[i] = jm;
    else if (i >= 0) list.splice(i, 1);
    else if (keep) list.push(jm);
  }
  if (list.length) model.masses = list;
  else delete model.masses;
  return model;
}

/** A mass source with only the fields that differ from the defaults. */
export function cleanMassSource(raw: MassSource): MassSource | undefined {
  const out: MassSource = {};
  for (const k of ["elements", "joint_masses", "lateral_only", "lump_at_stories"] as const) if (raw[k] === false) out[k] = false;
  const loads = (raw.loads ?? []).filter((l) => l && l.pattern).map((l) => ({ pattern: String(l.pattern), scale: Number(l.scale ?? 1) }));
  if (loads.length) out.loads = loads;
  return Object.keys(out).length ? out : undefined;
}

/** P-Delta options as the model keeps them: none is left out, the mass method has no loads. */
export function cleanPDelta(raw: PDelta): PDelta | undefined {
  if (raw.method === "mass") return { method: "mass" };
  if (raw.method !== "loads") return undefined;
  const loads = (raw.loads ?? []).filter((l) => l && l.pattern).map((l) => ({ pattern: String(l.pattern), scale: Number(l.scale ?? 1) }));
  return { method: "loads", loads };
}

/** Define > P-Delta Options: the method and, for the iterative one, its load (at least one pattern). */
export function setPDelta(m: Model, pd: PDelta): Model {
  if (pd.method === "loads") {
    if (!pd.loads?.length) throw new EditError(t("err.pDeltaNoLoads"));
    for (const l of pd.loads) {
      if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError(t("err.massPattern", { id: l.pattern }));
      if (!Number.isFinite(l.scale)) throw new EditError(t("err.pDeltaScale"));
    }
  }
  const model = clone(m);
  const clean = cleanPDelta(pd);
  if (clean) model.p_delta = clean;
  else delete model.p_delta;
  return model;
}

/** A modal case from a file: Eigen, or Ritz with its starting loads. */
function readModal(raw: Record<string, unknown>): ModalCase {
  const id = (v: unknown) => String(v ?? "");
  const num = (v: unknown) => (typeof v === "number" ? v : Number(v ?? 0));
  const out: ModalCase = { id: id(raw.id ?? "Modal"), modes: Math.max(1, Math.round(num(raw.modes ?? 12))) };
  if (raw.type === "ritz") {
    out.type = "ritz";
    out.starts = (Array.isArray(raw.starts) ? raw.starts : []).map((s: Record<string, unknown>) => {
      const accel = RITZ_ACCELS.find((a) => a === s.accel);
      const st: RitzStart = accel ? { accel } : { pattern: id(s.pattern) };
      const c = Math.round(num(s.cycles ?? 0));
      if (c > 0) st.cycles = c;
      return st;
    });
  }
  return out;
}

/** Define > Mass Source and Modal Case: the mass source, and the modal case (null = none). */
export function setMassSource(m: Model, source: MassSource, modal: ModalCase | null): Model {
  for (const l of source.loads ?? []) {
    if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError(t("err.massPattern", { id: l.pattern }));
    if (!Number.isFinite(l.scale)) throw new EditError(t("err.massScale"));
  }
  if (modal && !(Number.isInteger(modal.modes) && modal.modes >= 1)) throw new EditError(t("err.modes"));
  if (modal && caseAndComboIds(m).includes(modal.id)) throw new EditError(t("err.modalName", { id: modal.id }));
  if (modal?.type === "ritz") {
    if (!modal.starts?.length) throw new EditError(t("err.ritzStarts"));
    for (const s of modal.starts) {
      if (s.pattern !== undefined && !m.load_patterns.some((p) => p.id === s.pattern)) throw new EditError(t("err.massPattern", { id: s.pattern }));
      if (s.cycles !== undefined && !(Number.isInteger(s.cycles) && s.cycles >= 0)) throw new EditError(t("err.ritzCycles"));
    }
  }
  if (!modal && m.spectrum_cases?.length) throw new EditError(t("err.modalForSpectrum", { list: m.spectrum_cases.map((c) => c.id).join(", ") }));
  const model = clone(m);
  const src = cleanMassSource(source);
  if (src) model.mass_source = src;
  else delete model.mass_source;
  if (modal) {
    model.modal = { id: modal.id.trim() || "Modal", modes: modal.modes };
    if (modal.type === "ritz") {
      model.modal.type = "ritz";
      model.modal.starts = modal.starts!.map((s) => ({ ...(s.accel ? { accel: s.accel } : { pattern: s.pattern }), ...(s.cycles ? { cycles: s.cycles } : {}) }));
    }
  }
  else delete model.modal;
  if (m.modal && m.modal.id !== model.modal?.id) renameNotRun(model, m.modal.id, model.modal?.id ?? null);
  return model;
}

/** Joints joined by rigid links, one group per rigid body (only joints that have links). */
/** A link property as read from a file (unknown directions dropped). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readLinkProperty(p: any): LinkProperty {
  const dirs = (v: unknown) => (Array.isArray(v) ? v.filter((d): d is LinkDir => (LINK_DIRS as readonly string[]).includes(d)) : []);
  const out: LinkProperty = { id: String(p?.id ?? "") };
  const fixed = dirs(p?.fixed);
  if (fixed.length) out.fixed = fixed;
  const k = Object.entries(p?.stiffness ?? {}).filter(([d]) => (LINK_DIRS as readonly string[]).includes(d));
  if (k.length) out.stiffness = Object.fromEntries(k.map(([d, v]) => [d, Number(v)]));
  for (const key of ["dj2", "dj3"] as const) if (p?.[key]) out[key] = Number(p[key]);
  return out;
}

export function rigidBodies(m: Model): Id[][] {
  const root = new Map<Id, Id>();
  const find = (x: Id): Id => {
    let r = x;
    while (root.get(r) !== r) r = root.get(r)!;
    return r;
  };
  for (const l of m.links) {
    if (l.type !== "rigid") continue;
    for (const n of l.nodes) if (!root.has(n)) root.set(n, n);
    root.set(find(l.nodes[0]), find(l.nodes[1]));
  }
  const groups = new Map<Id, Id[]>();
  for (const n of m.nodes) {
    if (!root.has(n.id)) continue;
    const r = find(n.id);
    groups.set(r, [...(groups.get(r) ?? []), n.id]);
  }
  return [...groups.values()];
}

/** Joints of one rigid body that both have restraints (the solver allows one), or null. */
export function bodyRestraintConflict(m: Model): [Id, Id] | null {
  for (const g of rigidBodies(m)) {
    const held = g.filter((n) => restraintsOf(m, n).some(Boolean));
    if (held.length > 1) return [held[0], held[1]];
  }
  return null;
}

function checkBodyRestraints(m: Model) {
  const c = bodyRestraintConflict(m);
  if (c) {
    throw new EditError(t("err.bodyConflict", { a: c[0], b: c[1] }));
  }
}

/**
 * Adds a rigid link between two joints (end order, names K1, K2…). The joints then move as one
 * rigid body.
 */
export function addLink(m: Model, a: Id, b: Id, property: Id | null = null): { model: Model; id: Id } {
  const na = nodeById(m, a);
  const nb = nodeById(m, b);
  if (!na || !nb) throw new EditError(t("err.unknownJoint"));
  if (a === b || dist(pos(na), pos(nb)) <= SAME_POINT) throw new EditError(t("err.linkSamePoint"));
  if (property !== null && !(m.link_properties ?? []).some((p) => p.id === property)) throw new EditError(t("err.linkPropertyUnknown", { id: property }));
  if (property === null && rigidBodies(m).some((g) => g.includes(a) && g.includes(b))) {
    throw new EditError(t("err.linkLoop", { a, b }));
  }
  // A linear link keeps its ends as drawn (its local axis 1 runs from the first joint to the second).
  const nodes: [Id, Id] = property === null && drawOrderReversed(pos(na), pos(nb)) ? [b, a] : [a, b];
  const id = LINK_NAME + nextNumber([...m.links.map((l) => l.id), ...m.frames.map((e) => e.id)], LINK_NAME);
  const model = clone(m);
  model.links.push(property === null ? { id, type: "rigid", nodes } : { id, type: "linear", nodes, property });
  checkBodyRestraints(model);
  return { model, id };
}

/**
 * A frame's part of a nonprismatic variation (`nonprismatic_part`) belongs to a nonprismatic section: on any other
 * section the analysis refuses it, so it goes.
 */
function dropStaleParts(model: Model) {
  const varying = new Set(model.sections.filter((s) => s.nonprismatic).map((s) => s.id));
  for (const e of model.frames) if (e.nonprismatic_part && !varying.has(e.section)) delete e.nonprismatic_part;
}

export function assignFrame(
  m: Model,
  frames: Id[],
  patch: Partial<Pick<Frame, "section" | "material" | "type" | "angle">>,
): Model {
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (patch.section !== undefined) e.section = patch.section;
    if (patch.material !== undefined) e.material = patch.material;
    // A composite section is transformed to its steel: its frames have that material.
    const steel = compositeMaterial(model, e.section);
    if (steel) e.material = steel;
    // A null frame (section "") has no material; a frame given a section needs one.
    if (patch.section === "") e.material = "";
    else if (e.section && !e.material) throw new EditError(t("err.frameMaterial", { id: e.id }));
    if (patch.type !== undefined) e.type = patch.type;
    if (e.type === "truss") delete e.releases; // a truss is pinned already
    if (patch.angle !== undefined) {
      if (patch.angle) e.angle = patch.angle;
      else delete e.angle;
    }
    const varying = model.sections.find((s) => s.id === e.section)?.nonprismatic;
    if (varying && e.type === "truss") throw new EditError(t("err.npTrussFrame", { id: e.id, section: e.section }));
    if (patch.section !== undefined && !varying) delete e.nonprismatic_part;
  }
  return model;
}

/** Refuses modifier values the solver would refuse (stiffness factors > 0, mass and weight >= 0). */
export function checkModifiers(kind: "frame" | "area", mods: FrameModifiers | AreaModifiers | undefined) {
  const bad = modifierProblem(kind, mods);
  if (bad) throw new EditError(t(bad.zeroAllowed ? "err.modifierZero" : "err.modifierPositive", { name: bad.name }));
}

/**
 * Sets property modifiers of frame objects (Assign > Frame > Property Modifiers): the given values
 * replace theirs, undefined ones are kept. They multiply the section's modifiers in the analysis.
 */
export function setFrameModifiers(m: Model, frames: Id[], values: Partial<Record<FrameModifier, number | undefined>>): Model {
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    const mods = withModifiers(FRAME_MODIFIERS, e.modifiers, values);
    checkModifiers("frame", mods);
    if (mods) e.modifiers = mods;
    else delete e.modifiers;
  }
  return model;
}

/** Releases in P V2 V3 T M2 M3 order without repeats, or undefined when there are none. */
export function cleanReleases(raw: Releases | undefined): Releases | undefined {
  const out: Releases = {};
  for (const end of ["i", "j"] as const) {
    const list = RELEASES.filter((r) => raw?.[end]?.includes(r));
    if (list.length) out[end] = list;
  }
  return out.i || out.j ? out : undefined;
}

/**
 * Why Assign > Frame Releases refuses a set of end releases (the member would be a mechanism of its own), or null.
 * Only assigning refuses them: a file's such releases are kept, Check Model says nothing and the solver takes them
 * (the member carries nothing in that component; docs/SOURCES.md).
 */
export function releaseProblem(rel: Releases | undefined): string | null {
  const at = (end: "i" | "j", r: Release) => !!rel?.[end]?.includes(r);
  const both = (r: Release) => at("i", r) && at("j", r);
  for (const r of ["P", "V2", "V3", "T"] as const) if (both(r)) return t("err.releaseBoth", { r });
  for (const [mom, shear] of [
    ["M3", "V2"],
    ["M2", "V3"],
  ] as const) {
    if (both(mom) && (at("i", shear) || at("j", shear))) return t("err.releaseShear", { m: mom, v: shear });
  }
  return null;
}

/**
 * Sets end length offsets and rigid-zone factor of frames (Assign > Frame End Length Offsets):
 * `offsets` "auto", given lengths or null (none). Given lengths must leave some clear length.
 */
export function setFrameOffsets(m: Model, frames: Id[], offsets: EndOffsets | null, rigidZone: number): Model {
  if (!(rigidZone >= 0 && rigidZone <= 1)) throw new EditError(t("err.rigidZone"));
  if (offsets && offsets !== "auto" && !(offsets.i >= 0 && offsets.j >= 0)) throw new EditError(t("err.offsetNegative"));
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (offsets && offsets !== "auto") {
      const [a, b] = e.nodes.map((n) => nodeById(model, n)!);
      if (offsets.i + offsets.j >= dist(pos(a), pos(b))) throw new EditError(t("err.offsetLong", { id: e.id }));
    }
    if (offsets) e.end_offsets = structuredClone(offsets);
    else delete e.end_offsets;
    if (offsets && rigidZone) e.rigid_zone = rigidZone;
    else delete e.rigid_zone;
  }
  return model;
}

/** Sets end releases of frames (Assign > Frame Releases), replacing theirs. Trusses take none. */
export function setFrameReleases(m: Model, frames: Id[], releases: Releases): Model {
  const rel = cleanReleases(releases);
  const problem = releaseProblem(rel);
  if (problem) throw new EditError(problem);
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (rel && e.type === "truss") throw new EditError(t("err.releaseTruss", { id: e.id }));
    if (rel) e.releases = structuredClone(rel);
    else delete e.releases;
  }
  return model;
}

export type LoadMode = "add" | "replace" | "delete";

export function patternOf(model: Model, patternId: Id): LoadPattern {
  const c = model.load_patterns.find((x) => x.id === patternId);
  if (!c) throw new EditError(t("err.unknownPattern", { id: patternId }));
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
        throw new EditError(t("err.loadRange", { id, length: fmtLen(l) }));
      }
      if (from > 1e-12) load.from = from;
      if (to < l * (1 - 1e-12)) load.to = to;
    } else {
      const x = at(spec.at);
      if (!(x >= 0 && x <= l * (1 + 1e-9))) throw new EditError(t("err.loadPoint", { id, length: fmtLen(l) }));
      load = { type: "point", frame: id, dir: spec.dir, p: spec.p, at: Math.min(x, l) };
    }
    if (e.type === "truss") throw new EditError(t("err.trussLoad", { id }));
    c.frame_loads.push(load);
  }
  return model;
}

const fmtLen = (l: number) => String(Math.round(l * 1e6) / 1e6);

/** Adds or edits a material. Renaming updates the members that use it. */
export function upsertMaterial(m: Model, oldId: Id | null, mat: Material): Model {
  checkNewId(m.materials.map((x) => x.id), oldId, mat.id, "material");
  if (!(mat.E > 0)) throw new EditError(t("err.EPositive"));
  if (!((mat.G ?? 0) > 0 || (mat.nu !== undefined && mat.nu > -1 && mat.nu < 0.5))) {
    throw new EditError(t("err.GorNu"));
  }
  if (mat.weight !== undefined && !(Number.isFinite(mat.weight) && mat.weight >= 0)) throw new EditError(t("err.weightNegative"));
  const type = mat.type ?? guessMaterialType(mat.E);
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined && !(Number.isFinite(mat[k]) && mat[k]! > 0)) throw new EditError(t("err.strengthPositive"));
  const model = clone(m);
  // Only the strengths of its type are kept.
  const clean: Material = { id: mat.id, type, E: mat.E, ...(mat.G !== undefined ? { G: mat.G } : {}), ...(mat.nu !== undefined ? { nu: mat.nu } : {}), ...(mat.weight ? { weight: mat.weight } : {}) };
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined) clean[k] = mat[k];
  if (type === "concrete" && mat.fr !== undefined) {
    if (!(Number.isFinite(mat.fr) && mat.fr > 0)) throw new EditError(t("err.strengthPositive"));
    clean.fr = mat.fr;
  }
  // An orthotropic material keeps its moduli; the edited E, G and nu are its e1, g12 and u12.
  const ortho = mat.orthotropic ?? (oldId === null ? undefined : m.materials.find((x) => x.id === oldId)?.orthotropic);
  if (ortho) {
    clean.orthotropic = {
      E: [mat.E, ortho.E[1], ortho.E[2]],
      nu: [mat.nu ?? ortho.nu[0], ortho.nu[1], ortho.nu[2]],
      G: [mat.G ?? ortho.G[0], ortho.G[1], ortho.G[2]],
    };
  }
  const i = oldId === null ? -1 : model.materials.findIndex((x) => x.id === oldId);
  if (i >= 0) model.materials[i] = clean;
  else model.materials.push(clean);
  if (oldId !== null && oldId !== mat.id) {
    for (const e of model.frames) if (e.material === oldId) e.material = mat.id;
    for (const a of model.area_sections) {
      if (a.material === oldId) a.material = mat.id;
      if (a.deck?.steel === oldId) a.deck.steel = mat.id;
    }
  }
  return model;
}

export function deleteMaterial(m: Model, id: Id): Model {
  const users = m.frames.filter((e) => e.material === id).length;
  if (users) throw new EditError(t("err.materialUsed", { id, n: users }));
  const areaUsers = m.area_sections.filter((a) => a.material === id || a.deck?.steel === id).length;
  if (areaUsers) throw new EditError(t("err.materialUsedAreas", { id, n: areaUsers }));
  const model = clone(m);
  model.materials = model.materials.filter((x) => x.id !== id);
  return model;
}

/** The steel material a section's composite shape is transformed to (its frames take it), if any. */
export function compositeMaterial(m: Model, sectionId: Id): Id | undefined {
  return m.sections.find((s) => s.id === sectionId)?.shape?.material;
}

/**
 * Adds or edits a frame section. Renaming updates the members that use it. `shape` records the
 * dimensions it was made from: a shape of `sectionShapes.ts` (its numbers in `sec`, from the solver),
 * an older app-only rectangle or I record, null for general properties, undefined to keep what is
 * recorded. Frames with a composite section take its steel material.
 */
export function upsertSection(m: Model, oldId: Id | null, sec: Section, shape?: SectionShape | ShapeSpec | null): Model {
  checkNewId(m.sections.map((x) => x.id), oldId, sec.id, "section");
  if (sec.nonprismatic) return upsertNonprismatic(m, oldId, sec.id, sec.nonprismatic);
  const model = upsertOrdinarySection(m, oldId, sec, shape);
  renameInSegments(model, oldId, sec.id);
  const referrers = sectionReferrers(model, sec.id);
  if (referrers.length && model.sections.find((x) => x.id === sec.id)?.I23) throw new EditError(t("err.referredI23", { id: sec.id, list: referrers.join(", ") }));
  return model;
}

/** The nonprismatic sections whose segments start or end at section `id`. */
export function sectionReferrers(m: Model, id: Id): Id[] {
  return m.sections.filter((s) => s.nonprismatic?.segments.some((g) => g.start === id || g.end === id)).map((s) => s.id);
}

/** A section's new name carried into the nonprismatic sections' segments. */
function renameInSegments(model: Model, oldId: Id | null, id: Id) {
  if (oldId === null || oldId === id) return;
  for (const s of model.sections)
    for (const g of s.nonprismatic?.segments ?? []) {
      if (g.start === oldId) g.start = id;
      if (g.end === oldId) g.end = id;
    }
}

/**
 * Adds or edits a nonprismatic section (docs/MODEL_FORMAT.md, `sections[].nonprismatic`): its segments each
 * from a start to an end section, both ordinary sections other than itself without I23, with an absolute
 * `length` or a share `var_length` (>= 0). It has no properties, shape or modifiers of its own. A section
 * another nonprismatic one refers to cannot become one, nor one that trusses use.
 */
function upsertNonprismatic(m: Model, oldId: Id | null, id: Id, np: Nonprismatic): Model {
  if (!np.segments.length) throw new EditError(t("err.npNoSegments"));
  const segments = np.segments.map((g, k) => {
    const n = k + 1;
    for (const ref of [g.start, g.end]) {
      if (ref === id || ref === oldId) throw new EditError(t("err.npSelf", { n }));
      const s = m.sections.find((x) => x.id === ref);
      if (!s) throw new EditError(t("err.npUnknown", { n, id: ref }));
      if (s.nonprismatic) throw new EditError(t("err.npNested", { n, id: ref }));
      if (s.I23) throw new EditError(t("err.npI23", { n, id: ref }));
    }
    const both = g.length !== undefined && g.var_length !== undefined;
    const v = g.length ?? g.var_length ?? 1;
    if (both || !(Number.isFinite(v) && v >= 0)) throw new EditError(t("err.npLength", { n }));
    const seg: Nonprismatic["segments"][number] = { start: g.start, end: g.end };
    if (g.length !== undefined) seg.length = v;
    else seg.var_length = v;
    seg.ei33 = g.ei33 ?? "linear";
    seg.ei22 = g.ei22 ?? "linear";
    return seg;
  });
  // All lengths 0 would leave the segments no extent along the frame.
  if (!segments.some((g) => (g.length ?? g.var_length ?? 0) > 0)) throw new EditError(t("err.npAllZero"));
  if (oldId !== null) {
    const referrers = sectionReferrers(m, oldId).filter((x) => x !== oldId);
    if (referrers.length) throw new EditError(t("err.referredNonprismatic", { id: oldId, list: referrers.join(", ") }));
    const trusses = m.frames.filter((e) => e.section === oldId && e.type === "truss").length;
    if (trusses) throw new EditError(t("err.npTruss", { id: oldId, n: trusses }));
  }
  const model = clone(m);
  const clean: Section = { id, A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments } };
  const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
  if (i >= 0) model.sections[i] = clean;
  else model.sections.push(clean);
  if (oldId !== null && oldId !== id) for (const e of model.frames) if (e.section === oldId) e.section = id;
  if (model.gui?.sectionShapes) {
    const shapes = { ...model.gui.sectionShapes };
    if (oldId !== null) delete shapes[oldId];
    delete shapes[id];
    model.gui = { ...model.gui, sectionShapes: shapes };
  }
  return model;
}

function upsertOrdinarySection(m: Model, oldId: Id | null, sec: Section, shape?: SectionShape | ShapeSpec | null): Model {
  for (const k of ["A", "I22", "I33", "J"] as const) {
    if (!(sec[k] > 0)) throw new EditError(t("err.propPositive", { prop: k }));
  }
  if ((sec.As2 ?? 0) < 0 || (sec.As3 ?? 0) < 0) throw new EditError(t("err.shearNegative"));
  const model = clone(m);
  const clean: Section = { id: sec.id, A: sec.A, I22: sec.I22, I33: sec.I33, J: sec.J };
  if (sec.As2) clean.As2 = sec.As2;
  if (sec.As3) clean.As3 = sec.As3;
  const mods = readModifiers(FRAME_MODIFIERS, sec.modifiers);
  checkModifiers("frame", mods);
  if (mods) clean.modifiers = mods;
  if (sec.stiff_zone) clean.stiff_zone = true;
  if (sec.beam_bars) {
    const b = sec.beam_bars;
    if (!(b.cover_top >= 0 && b.cover_bottom >= 0) || (b.top ?? 0) < 0 || (b.bottom ?? 0) < 0) throw new EditError(t("err.beamBars"));
    clean.beam_bars = readBeamBars(b);
  }
  const spec: ShapeSpec | undefined =
    shape && "type" in shape ? shape : shape === undefined && oldId !== null ? m.sections.find((x) => x.id === oldId)?.shape : undefined;
  if (spec) {
    clean.shape = clone(spec);
    if (sec.I23) clean.I23 = sec.I23;
    if (sec.centroid_offset && (sec.centroid_offset[0] || sec.centroid_offset[1])) clean.centroid_offset = [...sec.centroid_offset];
    if (sec.self_weight) clean.self_weight = sec.self_weight;
    if (sec.depth && sec.depth > 0) clean.depth = sec.depth;
    if (sec.width && sec.width > 0) clean.width = sec.width;
    for (const k of ["material", "fill", "encasement"] as const) {
      const id = spec[k];
      if (id !== undefined && !m.materials.some((x) => x.id === id)) throw new EditError(t("err.unknownMaterial", { id }));
    }
    const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
    if (i >= 0) model.sections[i] = clean;
    else model.sections.push(clean);
    for (const e of model.frames) {
      if (oldId !== null && oldId !== sec.id && e.section === oldId) e.section = sec.id;
      if (e.section === sec.id && spec.material) e.material = spec.material;
    }
    if (model.gui?.sectionShapes) {
      const shapes = { ...model.gui.sectionShapes };
      if (oldId !== null) delete shapes[oldId];
      delete shapes[sec.id];
      model.gui = { ...model.gui, sectionShapes: shapes };
    }
    dropStaleParts(model);
    return model;
  }
  // Depth and width (automatic end offsets): from the shape, else as given.
  const legacy = shape && !("type" in shape) ? shape : shape;
  const recorded = shape === undefined && oldId !== null ? m.gui?.sectionShapes?.[oldId] : ((legacy as SectionShape | null) ?? undefined);
  const [depth, width] = recorded
    ? [recorded.depth, recorded.shape === "rectangle" ? recorded.width : recorded.flangeWidth]
    : [sec.depth, sec.width];
  if (depth && depth > 0) clean.depth = depth;
  if (width && width > 0) clean.width = width;
  const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
  if (i >= 0) model.sections[i] = clean;
  else model.sections.push(clean);
  if (oldId !== null && oldId !== sec.id) for (const e of model.frames) if (e.section === oldId) e.section = sec.id;
  const shapes = { ...(model.gui?.sectionShapes ?? {}) };
  const kept = shape === undefined && oldId !== null ? shapes[oldId] : ((shape as SectionShape | null) ?? undefined);
  if (oldId !== null) delete shapes[oldId];
  if (kept) shapes[sec.id] = clone(kept);
  model.gui = { ...(model.gui ?? {}), sectionShapes: shapes };
  dropStaleParts(model);
  return model;
}

export function deleteSection(m: Model, id: Id): Model {
  const users = m.frames.filter((e) => e.section === id).length;
  if (users) throw new EditError(t("err.sectionUsed", { id, n: users }));
  const referrers = sectionReferrers(m, id).filter((x) => x !== id);
  if (referrers.length) throw new EditError(t("err.sectionInNonprismatic", { id, list: referrers.join(", ") }));
  const model = clone(m);
  model.sections = model.sections.filter((x) => x.id !== id);
  if (model.gui?.sectionShapes) delete model.gui.sectionShapes[id];
  return model;
}

/** Names of load cases and combinations (they share one name space). */
/** Names of load cases (linear static and response spectrum) and combinations: one list, no repeats. */
export const caseAndComboIds = (m: Model) => [...m.load_cases.map((x) => x.id), ...(m.spectrum_cases ?? []).map((x) => x.id), ...m.load_combinations.map((x) => x.id)];

/** A load pattern's settings (Define > Load Patterns). */
export interface PatternSpec {
  id: Id;
  type: PatternType;
  self_weight?: number;
}

/** The case that belongs to a pattern: the same name, applying only that pattern once. */
const ownCase = (m: Model, pattern: Id) =>
  m.load_cases.find((c) => c.id === pattern && c.loads.length === 1 && c.loads[0].pattern === pattern && c.loads[0].scale === 1);

/**
 * Adds a load pattern (with a load case of the same name applying it, when that name is free) or edits
 * one. Renaming follows into the cases and the mass source, and renames the pattern's own case too when
 * the new name is free. A pattern that is no longer of type Wind loses its user wind loads.
 */
export function upsertLoadPattern(m: Model, oldId: Id | null, spec: PatternSpec): Model {
  const id = spec.id.trim();
  checkNewId(m.load_patterns.map((x) => x.id), oldId, id, "pattern");
  if (!PATTERN_TYPES.includes(spec.type)) throw new EditError(t("err.patternType"));
  if (spec.self_weight !== undefined && !Number.isFinite(spec.self_weight)) throw new EditError(t("err.selfWeightNumber"));
  const model = clone(m);
  let p = oldId === null ? undefined : model.load_patterns.find((x) => x.id === oldId);
  const free = (name: Id) => !caseAndComboIds(model).includes(name) && model.modal?.id !== name;
  if (p) {
    if (oldId !== id) {
      const own = ownCase(model, oldId!);
      for (const c of model.load_cases) for (const l of c.loads) if (l.pattern === oldId) l.pattern = id;
      for (const l of model.mass_source?.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const l of model.p_delta?.loads ?? []) if (l.pattern === oldId) l.pattern = id;
      for (const s of model.shell_load_sets ?? []) for (const l of s.loads) if (l.pattern === oldId) l.pattern = id;
      for (const s of model.modal?.starts ?? []) if (s.pattern === oldId) s.pattern = id;
      if (own && free(id)) {
        own.id = id;
        for (const k of model.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
      }
      p.id = id;
    }
  } else {
    p = { id, type: spec.type, node_loads: [], frame_loads: [], area_loads: [] };
    model.load_patterns.push(p);
    if (free(id)) model.load_cases.push({ id, loads: [{ pattern: id, scale: 1 }] });
  }
  p.type = spec.type;
  if (spec.self_weight !== undefined) {
    if (spec.self_weight) p.self_weight = spec.self_weight;
    else delete p.self_weight;
  }
  // Automatic lateral loads belong to Wind and Seismic patterns only, each kind to its own type.
  if (!keepsAuto(p)) clearAuto(p);
  if (p.type !== "wind") delete p.reversible;
  if (p.type !== "wind") delete p.wind;
  if (p.type !== "seismic") delete p.seismic;
  if (p.type !== "seismic") delete p.seismic_spectrum;
  return model;
}

/**
 * Deletes a load pattern and its own case. Refused while another case applies it, the mass source takes
 * it, or a combination uses its own case.
 */
export function deleteLoadPattern(m: Model, id: Id): Model {
  const own = ownCase(m, id);
  const users = m.load_cases.filter((c) => c !== own && c.loads.some((l) => l.pattern === id)).map((c) => c.id);
  if (users.length) throw new EditError(t("err.patternInCase", { id, list: users.join(", ") }));
  if (m.mass_source?.loads?.some((l) => l.pattern === id)) throw new EditError(t("err.patternInMass", { id }));
  if (m.p_delta?.loads?.some((l) => l.pattern === id)) throw new EditError(t("err.patternInPDelta", { id }));
  const sets = (m.shell_load_sets ?? []).filter((s) => s.loads.some((l) => l.pattern === id)).map((s) => s.id);
  if (sets.length) throw new EditError(t("err.patternInLoadSet", { id, list: sets.join(", ") }));
  if (m.modal?.starts?.some((s) => s.pattern === id)) throw new EditError(t("err.patternInRitz", { id }));
  const combos = own ? combosUsing(m, "case", own.id) : [];
  if (combos.length) throw new EditError(t("err.caseInCombo", { id, list: combos.join(", ") }));
  const model = clone(m);
  model.load_patterns = model.load_patterns.filter((x) => x.id !== id);
  if (own) model.load_cases = model.load_cases.filter((x) => x.id !== own.id);
  return model;
}

/** Adds or edits a linear static load case: patterns times scale factors. Renaming follows into the combinations. */
export function setLoadCase(m: Model, oldId: Id | null, c: LoadCase): Model {
  const id = c.id.trim();
  checkNewId(caseAndComboIds(m), oldId, id, "case");
  if (m.modal?.id === id) throw new EditError(t("err.modalName", { id }));
  for (const l of c.loads) {
    if (!m.load_patterns.some((p) => p.id === l.pattern)) throw new EditError(t("err.unknownPattern", { id: l.pattern }));
    if (!Number.isFinite(l.scale)) throw new EditError(t("err.caseScale"));
  }
  if (c.cracked) {
    if (!m.cracking) throw new EditError(t("err.crackedNoSettings"));
    const { tolerance, max_iterations } = c.cracked;
    if (tolerance !== undefined && !(tolerance > 0)) throw new EditError(t("err.crackedTolerance"));
    if (max_iterations !== undefined && !(Number.isInteger(max_iterations) && max_iterations >= 1)) throw new EditError(t("err.crackedIterations"));
  }
  const model = clone(m);
  const clean: LoadCase = { id, loads: c.loads.map((l) => ({ pattern: l.pattern, scale: l.scale })), ...(c.cracked ? { cracked: readCrackedCase(c.cracked) } : {}) };
  const i = oldId === null ? -1 : model.load_cases.findIndex((x) => x.id === oldId);
  if (i >= 0) model.load_cases[i] = clean;
  else model.load_cases.push(clean);
  if (oldId !== null && oldId !== id) for (const k of model.load_combinations) for (const it of k.items) if (it.case === oldId) it.case = id;
  if (oldId !== null && oldId !== id) renameNotRun(model, oldId, id);
  return model;
}

/** Where user wind loads act and how they reach a semi-rigid diaphragm (absent = the defaults). */
export interface WindSettings {
  wind_point?: "coordinates";
  wind_semi_rigid?: LoadPattern["wind_semi_rigid"];
}

/**
 * The user wind loads of a Wind pattern (story forces Fx, Fy, Mz per story and diaphragm, at its centre
 * of mass or at (x, y)) and their settings; an empty list removes them.
 */
export function setWindLoads(m: Model, patternId: Id, rows: WindLoad[], settings: WindSettings = {}): Model {
  const model = clone(m);
  const p = patternOf(model, patternId);
  if (p.type !== "wind" && p.type !== "seismic") throw new EditError(t("err.windNotWind", { id: patternId }));
  const seismic = p.type === "seismic";
  const stories = new Set((withStories(m).stories ?? []).map((s) => s.id));
  const dias = new Set((m.diaphragms ?? []).map((d) => d.id));
  const clean: WindLoad[] = [];
  for (const r of rows) {
    if (!stories.has(r.story)) throw new EditError(t("err.windStory", { id: r.story }));
    if (!dias.has(r.diaphragm)) throw new EditError(t("err.diaphragmUnknown", { id: r.diaphragm }));
    const vals = [r.fx ?? 0, r.fy ?? 0, r.mz ?? 0, r.x, r.y];
    if (!vals.every(Number.isFinite)) throw new EditError(t("err.windNumbers"));
    const w: WindLoad = { story: r.story, diaphragm: r.diaphragm, x: r.x, y: r.y };
    for (const k of ["fx", "fy", "mz"] as const) if (r[k]) w[k] = r[k];
    if (r.set !== undefined && r.set !== 1) {
      if (!(Number.isInteger(r.set) && r.set >= 1)) throw new EditError(t("err.windSet"));
      w.set = r.set;
    }
    if (seismic && r.ecc_ratio) {
      if (!Number.isFinite(r.ecc_ratio)) throw new EditError(t("err.windNumbers"));
      w.ecc_ratio = r.ecc_ratio;
    }
    clean.push(w);
  }
  clearAuto(p);
  if (clean.length) {
    p.auto = seismic ? "user-seismic" : "user-wind";
    p.wind_loads = clean;
    if (settings.wind_point) p.wind_point = settings.wind_point;
    if (settings.wind_semi_rigid) p.wind_semi_rigid = settings.wind_semi_rigid;
  }
  return model;
}

/**
 * Whether a pattern's automatic lateral loads fit its type: each kind belongs to Wind or Seismic patterns
 * with its own settings (user loads: `wind_loads` rows; ASCE 7-16: `wind` or `seismic`; ASCE 7-22: `wind`
 * or `seismic_spectrum`; KDS 41 17 00: `seismic_spectrum`, seismic only; KDS 41 12 00: `wind`, wind only).
 */
function keepsAuto(p: LoadPattern): boolean {
  if (p.type === "wind") return p.auto === "user-wind" || ((p.auto === "asce7-16" || p.auto === "asce7-22" || p.auto === "kds41-12-00") && !!p.wind);
  if (p.type === "seismic") return p.auto === "user-seismic" || (p.auto === "asce7-16" && !!p.seismic) || ((p.auto === "asce7-22" || p.auto === "kds41-17-00") && !!p.seismic_spectrum);
  return false;
}

/** Removes a pattern's automatic lateral loads (user loads and every code's settings). */
function clearAuto(p: LoadPattern) {
  delete p.auto;
  delete p.wind_loads;
  delete p.wind_point;
  delete p.wind_semi_rigid;
  delete p.seismic;
  delete p.seismic_spectrum;
  delete p.wind;
}

/** The codes of automatic lateral loads (not user loads). */
export type CodeLoads = "asce7-16" | "asce7-22" | "kds41-17-00" | "kds41-12-00";

/**
 * A Wind or Seismic pattern's code loads: `wind` on a Wind pattern; on a Seismic one `seismic` (ASCE 7-16) or
 * `seismic_spectrum` (ASCE 7-22, KDS 41 17 00); null removes them (no automatic loads). KDS 41 17 00 goes on
 * Seismic patterns only, KDS 41 12 00 on Wind ones. Story, diaphragm and area names must be the model's; the
 * values are checked as the solver checks them (solver/src/seismic.rs and wind.rs, `check`).
 */
export function setCodeLoads(m: Model, patternId: Id, kind: CodeLoads, spec: Asce716Seismic | SeismicSpectrum | Asce716Wind | null): Model {
  const model = clone(m);
  const p = patternOf(model, patternId);
  if (p.type !== "wind" && p.type !== "seismic") throw new EditError(t("err.autoType", { id: patternId }));
  clearAuto(p);
  if (!spec) return model;
  if ((kind === "kds41-17-00" && p.type !== "seismic") || (kind === "kds41-12-00" && p.type !== "wind")) throw new EditError(t("err.autoCode", { id: patternId }));
  const stories = new Set((withStories(m).stories ?? []).map((s) => s.id));
  for (const st of [spec.top_story, spec.bottom_story]) if (st !== undefined && !stories.has(st)) throw new EditError(t("err.windStory", { id: st }));
  const nums = Object.values(spec).filter((v) => typeof v === "number") as number[];
  if (!nums.every(Number.isFinite)) throw new EditError(t("err.windNumbers"));
  p.auto = kind;
  if (p.type === "wind") {
    const w = spec as Asce716Wind;
    checkCodeWind(m, kind, w, stories);
    p.wind = structuredClone(w);
  } else {
    const q = spec as Asce716Seismic & SeismicSpectrum;
    // Ie has no default in ASCE 7-22 and KDS settings.
    if (!(q.r > 0) || ((kind !== "asce7-16" || q.ie !== undefined) && !(q.ie > 0))) throw new EditError(t("err.seismicR"));
    const period = q.period ?? "user";
    if (period === "user" && !(q.t !== undefined && q.t > 0)) throw new EditError(t("err.seismicPeriod"));
    // The period from the modes is at most Cu Ta: it needs Ct and x as the approximate one does.
    if (period !== "user" && !((q.ct ?? 0) > 0 && (q.x ?? 0) > 0)) throw new EditError(t("err.seismicCt"));
    if (!q.dir && !q.directions?.length) throw new EditError(t("err.seismicDirections"));
    if (q.ecc_ratio !== undefined && !(q.ecc_ratio >= 0)) throw new EditError(t("err.seismicEcc"));
    const seen = new Set<string>();
    // A diaphragm is known by the list or by the joints and areas naming it (as the solver takes it).
    const dias = new Set([...(m.diaphragms ?? []).map((d) => d.id), ...m.nodes.map((n) => n.diaphragm), ...(m.areas ?? []).map((a) => a.diaphragm)]);
    for (const o of q.ecc_overrides ?? []) {
      if (!stories.has(o.story)) throw new EditError(t("err.windStory", { id: o.story }));
      if (!dias.has(o.diaphragm)) throw new EditError(t("err.windDiaphragm", { id: o.diaphragm }));
      if (!(Number.isFinite(o.distance) && o.distance >= 0)) throw new EditError(t("err.seismicEcc"));
      const key = JSON.stringify([o.story, o.diaphragm]);
      if (seen.has(key)) throw new EditError(t("err.eccTwice", { story: o.story, diaphragm: o.diaphragm }));
      seen.add(key);
    }
    if (kind === "asce7-16") {
      if (!(q.ss >= 0) || !(q.s1 >= 0) || !(q.tl > 0)) throw new EditError(t("err.seismicValues"));
      p.seismic = structuredClone(q);
    } else {
      if (q.s1 !== undefined && !(q.s1 >= 0)) throw new EditError(t("err.seismicS1"));
      if (kind === "asce7-22" && q.method === 1) {
        const pts = q.spectrum ?? [];
        if (!((q.sds ?? 0) > 0)) throw new EditError(t("err.seismicSds"));
        if (pts.length < 2 || pts.some(([x, v]) => !(x >= 0 && v >= 0)) || pts.some((pt, i) => i > 0 && !(pt[0] > pts[i - 1][0]))) throw new EditError(t("err.seismicSpectrum"));
      } else if (kind === "asce7-22" || q.zone === undefined) {
        if (!((q.sds ?? 0) > 0 && (q.sd1 ?? 0) > 0)) throw new EditError(t("err.seismicSdsSd1"));
      } else if (q.zone === "User" && !((q.s ?? 0) > 0)) throw new EditError(t("err.seismicZoneS"));
      if (q.deep_stiff_site && q.zone === undefined) throw new EditError(t("err.deepSite"));
      if ((kind === "kds41-17-00" || q.method !== 1) && !((q.tl ?? 0) > 0)) throw new EditError(t("err.seismicTl"));
      p.seismic_spectrum = structuredClone(q);
    }
  }
  return model;
}

/** The checks of a pattern's wind settings beyond its numbers being numbers. */
function checkCodeWind(m: Model, kind: CodeLoads, w: Asce716Wind, stories: Set<Id>) {
  if (!(w.speed > 0)) throw new EditError(t("err.windSpeed"));
  const positive: (keyof Asce716Wind)[] = ["kzt", "ke", "gust", "kd", "importance", "damping", "damping_across", "damping_torsion", "damping_accel", "damping_accel_across", "damping_accel_torsion", "ce", "gd", "beta", "height", "width", "depth", "frequency_x", "frequency_y"];
  for (const k of positive) if (w[k] !== undefined && !((w[k] as number) > 0)) throw new EditError(t("err.windPositive"));
  for (const k of ["scale_along", "scale_across", "scale_torsion"] as const) if (w[k] !== undefined && !(w[k]! >= 0)) throw new EditError(t("err.windPositive"));
  if (w.parapet !== undefined && !(w.parapet >= 0)) throw new EditError(t("err.windPositive"));
  const frames = w.exposure_from === "frames" || w.exposure_from === "areas-and-frames";
  if (frames && !(w.solidity !== undefined && w.solidity > 0 && w.solidity <= 0.7)) throw new EditError(t("err.windSolidity"));
  if (kind === "kds41-12-00" && w.exposure_from && w.flexible && w.gd === undefined) throw new EditError(t("err.windFlexibleGd"));
  const areas = new Map((m.areas ?? []).map((a) => [a.id, a]));
  for (const c of w.area_cp ?? []) {
    const a = areas.get(c.area);
    if (!a) throw new EditError(t("err.windArea", { id: c.area }));
    if (a.opening) throw new EditError(t("err.windOpening", { id: c.area }));
    if (!Number.isFinite(c.cp)) throw new EditError(t("err.windNumbers"));
  }
  const dias = new Set((m.diaphragms ?? []).map((d) => d.id));
  for (const r of w.widths ?? []) {
    if (!stories.has(r.story)) throw new EditError(t("err.windStory", { id: r.story }));
    if (!dias.has(r.diaphragm)) throw new EditError(t("err.windDiaphragm", { id: r.diaphragm }));
  }
}

/** A pattern's ASCE 7-16 loads (`setCodeLoads` with that code). */
export function setAsce716(m: Model, patternId: Id, spec: Asce716Seismic | Asce716Wind | null): Model {
  return setCodeLoads(m, patternId, "asce7-16", spec);
}

/** Combinations that use a load case or combination directly. */
export function combosUsing(m: Model, kind: "case" | "combo", id: Id): Id[] {
  return m.load_combinations.filter((k) => k.items.some((it) => (kind === "case" ? it.case : it.combo) === id)).map((k) => k.id);
}

export function deleteLoadCase(m: Model, id: Id): Model {
  const users = combosUsing(m, "case", id);
  if (users.length) throw new EditError(t("err.caseInCombo", { id, list: users.join(", ") }));
  const model = clone(m);
  model.load_cases = model.load_cases.filter((x) => x.id !== id);
  renameNotRun(model, id, null);
  return model;
}

/** The cases a run can leave out, in the order they run: load cases, the modal case, spectrum cases. */
export function runCaseIds(m: Model): Id[] {
  return [...m.load_cases.map((c) => c.id), ...(m.modal ? [m.modal.id] : []), ...(m.spectrum_cases ?? []).map((c) => c.id)];
}

/** A case renamed (or deleted: `id` null) in the list of cases not to run; changes `m` in place. */
export function renameNotRun(m: Model, oldId: Id, id: Id | null) {
  if (!m.not_run?.includes(oldId)) return;
  m.not_run = m.not_run.flatMap((x) => (x !== oldId ? [x] : id === null ? [] : [id]));
  if (!m.not_run.length) delete m.not_run;
}

/** Analyze > Load Cases to Run: the cases set not to run (at least one case must run). */
export function setNotRun(m: Model, notRun: Id[]): Model {
  const all = runCaseIds(m);
  for (const id of notRun) if (!all.includes(id)) throw new EditError(t("err.unknownCase", { id }));
  if (all.length && all.every((id) => notRun.includes(id))) throw new EditError(t("err.nothingToRun"));
  const model = clone(m);
  const list = all.filter((id) => notRun.includes(id));
  if (list.length) model.not_run = list;
  else delete model.not_run;
  return model;
}

/** The cases (of `runCaseIds`) that have results: load and spectrum cases among them, the modal case with modal results. */
export function finishedCases(m: Model, r: Results | null): Set<Id> {
  const ids = new Set<Id>();
  if (!r) return ids;
  for (const c of r.cases) if (!c.combination) ids.add(c.id);
  if (r.modal && m.modal) ids.add(m.modal.id);
  return ids;
}

/**
 * The model a run analyses: the cases set not to run are left out, except those that have results
 * already, which run again so that their results stay (and combinations over old and new cases work).
 */
export function modelForRun(m: Model, r: Results | null): Model {
  if (!m.not_run?.length) return m;
  const done = finishedCases(m, r);
  const notRun = m.not_run.filter((id) => !done.has(id));
  const { not_run: _, ...rest } = m;
  return notRun.length ? { ...rest, not_run: notRun } : rest;
}

/**
 * What deleting the results of `ids` deletes: those cases, the spectrum cases with the modal case (they
 * are made from its modes), and every combination that uses one. `modal`: the modal results go too.
 */
export function resultsToDelete(m: Model, ids: Id[]): { ids: Set<Id>; modal: boolean } {
  const modal = m.modal !== undefined && ids.includes(m.modal.id);
  const cases = [...ids, ...(modal ? (m.spectrum_cases ?? []).map((c) => c.id) : [])];
  return { ids: new Set([...cases, ...combosNotRun(m, cases)]), modal };
}

/**
 * Combinations without results when `notRun` is left out: those with a part that does not run, nested
 * too. The modal case runs anyway while a spectrum case runs.
 */
export function combosNotRun(m: Model, notRun: Id[]): Id[] {
  const off = new Set(notRun);
  const dropped = new Set<Id>();
  for (let changed = true; changed; ) {
    changed = false;
    for (const k of m.load_combinations) {
      if (dropped.has(k.id)) continue;
      if (k.items.some((it) => (it.case !== undefined ? off.has(it.case) : it.combo !== undefined && dropped.has(it.combo)))) {
        dropped.add(k.id);
        changed = true;
      }
    }
  }
  return m.load_combinations.filter((k) => dropped.has(k.id)).map((k) => k.id);
}

/**
 * Adds or edits a load combination. Renaming updates the combinations that use it. Every part must
 * exist, scale factors must be numbers, and a combination may not contain itself.
 */
export function upsertCombination(m: Model, oldId: Id | null, combo: LoadCombination): Model {
  checkNewId(caseAndComboIds(m), oldId, combo.id, "combo");
  if (!combo.items.length) throw new EditError(t("err.comboEmpty"));
  for (const it of combo.items) {
    const ok =
      it.case !== undefined
        ? m.load_cases.some((c) => c.id === it.case) || (m.spectrum_cases ?? []).some((c) => c.id === it.case)
        : m.load_combinations.some((c) => c.id === it.combo);
    if (!ok) throw new EditError(t("err.comboUnknownPart", { id: (it.case ?? it.combo)! }));
    if (!Number.isFinite(it.scale)) throw new EditError(t("err.comboScale"));
  }
  const model = clone(m);
  const clean: LoadCombination = { id: combo.id, type: combo.type, items: combo.items.map((it) => ({ ...it })) };
  const i = oldId === null ? -1 : model.load_combinations.findIndex((x) => x.id === oldId);
  if (i >= 0) model.load_combinations[i] = clean;
  else model.load_combinations.push(clean);
  if (oldId !== null && oldId !== combo.id) {
    for (const k of model.load_combinations) for (const it of k.items) if (it.combo === oldId) it.combo = combo.id;
  }
  // No loops: walk down from the edited combination.
  const byId = new Map(model.load_combinations.map((k) => [k.id, k]));
  const reaches = (from: Id, seen: Set<Id>): boolean =>
    (byId.get(from)?.items ?? []).some((it) => it.combo !== undefined && (it.combo === combo.id || (!seen.has(it.combo) && (seen.add(it.combo), reaches(it.combo, seen)))));
  if (reaches(combo.id, new Set())) throw new EditError(t("err.comboLoop", { id: combo.id }));
  return model;
}

export function deleteCombination(m: Model, id: Id): Model {
  const users = combosUsing(m, "combo", id);
  if (users.length) throw new EditError(t("err.comboInCombo", { id, list: users.join(", ") }));
  const model = clone(m);
  model.load_combinations = model.load_combinations.filter((x) => x.id !== id);
  return model;
}

export function checkNewId(
  existing: Id[],
  oldId: Id | null,
  id: Id,
  what: "material" | "section" | "areaSection" | "pattern" | "case" | "combo" | "diaphragm" | "lineSpring" | "areaSpring" | "spectrumFunction" | "group" | "pierLabel" | "spandrelLabel" | "linkProperty" | "loadSet",
) {
  const w = t(`err.what.${what}` as Key);
  if (!id.trim()) throw new EditError(t("err.giveName", { what: w }));
  if (id !== oldId && existing.includes(id)) throw new EditError(t("err.nameExists", { what: w, id }));
}

/** Moves a joint. The caller re-applies the end-order rule (members may need reversing). */
export function moveNode(m: Model, id: Id, p: Vec3): Model {
  const other = findNodeAt(m, p);
  if (other && other.id !== id) throw new EditError(t("err.jointAtPoint", { id: other.id }));
  const model = clone(m);
  const n = model.nodes.find((x) => x.id === id);
  if (!n) throw new EditError(t("err.unknownJoint"));
  [n.x, n.y, n.z] = p;
  for (const e of model.frames) {
    if (!e.nodes.includes(id)) continue;
    const [a, b] = e.nodes.map((x) => nodeById(model, x)!);
    if (dist(pos(a), pos(b)) <= SAME_POINT) throw new EditError(t("err.zeroLength", { id: e.id }));
  }
  for (const a of model.areas) {
    if (!a.nodes.includes(id)) continue;
    const problem = shapeProblem(a.nodes.map((x) => pos(nodeById(model, x)!)), !oneElement(model, a));
    if (problem) throw new EditError(t("err.areaShape", { problem }));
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
  if (id.toLowerCase() === DISCONNECT) throw new EditError(t("err.diaphragmDisconnect"));
  checkNewId((m.diaphragms ?? []).map((d) => d.id), null, id, "diaphragm");
  const model = clone(m);
  model.diaphragms = [...(model.diaphragms ?? []), { id, ...(semiRigid ? { semi_rigid: true } : {}) }];
  return model;
}

/** Makes a diaphragm rigid or semi-rigid. */
export function setDiaphragmSemiRigid(m: Model, id: Id, semiRigid: boolean): Model {
  const model = clone(m);
  const d = (model.diaphragms ?? []).find((x) => x.id === id);
  if (!d) throw new EditError(t("err.diaphragmUnknown", { id }));
  if (semiRigid) d.semi_rigid = true;
  else delete d.semi_rigid;
  return model;
}

/** Deletes a diaphragm and its assignments (refused while user wind loads act on it). */
export function deleteDiaphragm(m: Model, id: Id): Model {
  const users = m.load_patterns.filter((p) => p.wind_loads?.some((w) => w.diaphragm === id)).map((p) => p.id);
  if (users.length) throw new EditError(t("err.diaphragmInWind", { id, list: users.join(", ") }));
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

/** Assigns a diaphragm (or none) to joints and areas (Assign > Diaphragm). */
export function setDiaphragm(m: Model, nodes: Id[], areas: Id[], diaphragm: Id | null): Model {
  const disconnect = diaphragm === DISCONNECT;
  if (diaphragm && !disconnect && !(m.diaphragms ?? []).some((d) => d.id === diaphragm)) throw new EditError(t("err.diaphragmUnknown", { id: diaphragm }));
  const [ns, as] = [new Set(nodes), new Set(disconnect ? [] : areas)];
  const model = clone(m);
  // Disconnect is a joint's choice only; areas keep theirs.
  for (const o of [...model.nodes.filter((n) => ns.has(n.id)), ...model.areas.filter((a) => as.has(a.id))]) {
    if (diaphragm) o.diaphragm = diaphragm;
    else delete o.diaphragm;
  }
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

/** A name not used yet: "NAME-copy", then "NAME-copy2", "NAME-copy3", … */
export function copyName(existing: Id[], id: Id): Id {
  const used = new Set(existing);
  let name = `${id}-copy`;
  for (let k = 2; used.has(name); k++) name = `${id}-copy${k}`;
  return name;
}

export type DefinitionKind = "material" | "section" | "areaSection" | "pattern" | "case" | "combo";

/** Duplicates a material, section, area section, load pattern (with all its loads) or load case. Returns the new id. */
export function copyDefinition(m: Model, kind: DefinitionKind, id: Id): { model: Model; id: Id } {
  const model = clone(m);
  const lists: Record<DefinitionKind, { id: Id }[]> = {
    material: model.materials,
    section: model.sections,
    areaSection: model.area_sections,
    pattern: model.load_patterns,
    case: model.load_cases,
    combo: model.load_combinations,
  };
  const list = lists[kind];
  const src = list.find((x) => x.id === id);
  if (!src) throw new EditError(t("err.unknownDefinition", { what: t(`err.what.${kind}` as Key), id }));
  const copy = { ...clone(src), id: copyName(kind === "case" || kind === "combo" ? caseAndComboIds(model) : list.map((x) => x.id), id) };
  list.splice(list.indexOf(src) + 1, 0, copy);
  const shape = kind === "section" ? model.gui?.sectionShapes?.[id] : undefined;
  if (shape) model.gui!.sectionShapes![copy.id] = clone(shape);
  return { model, id: copy.id };
}

/** Members that use a material or section. */
export function membersUsing(m: Model, kind: "material" | "section", id: Id): Id[] {
  return m.frames.filter((e) => (kind === "material" ? e.material : e.section) === id).map((e) => e.id);
}

/**
 * Adds or replaces a linear link property (`oldId` null: a new one); renaming carries its links along. Each
 * direction is fixed, a spring (stiffness 0 or more) or free.
 */
export function upsertLinkProperty(m: Model, oldId: Id | null, p: LinkProperty): Model {
  const id = p.id.trim();
  checkNewId((m.link_properties ?? []).map((x) => x.id), oldId, id, "linkProperty");
  const fixed = new Set(p.fixed ?? []);
  for (const [d, k] of Object.entries(p.stiffness ?? {})) {
    if (fixed.has(d as LinkDir)) throw new EditError(t("err.linkFixedAndSpring", { dir: d }));
    if (!(Number.isFinite(k) && (k as number) >= 0)) throw new EditError(t("err.linkStiffness"));
  }
  for (const k of ["dj2", "dj3"] as const) if (p[k] !== undefined && !Number.isFinite(p[k])) throw new EditError(t("err.linkStiffness"));
  const clean: LinkProperty = { id };
  const f = LINK_DIRS.filter((d) => fixed.has(d));
  if (f.length) clean.fixed = f;
  const k = LINK_DIRS.filter((d) => p.stiffness?.[d] !== undefined);
  if (k.length) clean.stiffness = Object.fromEntries(k.map((d) => [d, p.stiffness![d]!]));
  for (const key of ["dj2", "dj3"] as const) if (p[key]) clean[key] = p[key];
  const model = clone(m);
  const list = model.link_properties ?? [];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.link_properties = list;
  if (oldId !== null && oldId !== id) for (const l of model.links) if (l.property === oldId) l.property = id;
  return model;
}

/** Deletes a link property that no link uses. */
export function deleteLinkProperty(m: Model, id: Id): Model {
  const users = m.links.filter((l) => l.property === id).map((l) => l.id);
  if (users.length) throw new EditError(t("err.linkPropertyUsed", { id, list: users.slice(0, 5).join(", ") }));
  const model = clone(m);
  model.link_properties = (model.link_properties ?? []).filter((p) => p.id !== id);
  if (!model.link_properties.length) delete model.link_properties;
  return model;
}

/** Makes links rigid (`property` null) or linear with a link property (and optionally a local-axes angle). */
export function setLinkProperty(m: Model, links: Id[], property: Id | null, angle?: number): Model {
  if (property !== null && !(m.link_properties ?? []).some((p) => p.id === property)) throw new EditError(t("err.linkPropertyUnknown", { id: property }));
  const set = new Set(links);
  const model = clone(m);
  for (const l of model.links) {
    if (!set.has(l.id)) continue;
    if (property === null) {
      if (l.type === "rigid") continue;
      // A rigid link must not close a loop of rigid links.
      const others = { ...model, links: model.links.filter((x) => x.id !== l.id) };
      if (rigidBodies(others).some((g) => g.includes(l.nodes[0]) && g.includes(l.nodes[1]))) throw new EditError(t("err.linkLoop", { a: l.nodes[0], b: l.nodes[1] }));
      l.type = "rigid";
      delete l.property;
      delete l.angle;
    } else {
      l.type = "linear";
      l.property = property;
      if (angle !== undefined) {
        if (!Number.isFinite(angle)) throw new EditError(t("err.linkStiffness"));
        if (angle) l.angle = angle;
        else delete l.angle;
      }
    }
  }
  checkBodyRestraints(model);
  return model;
}
