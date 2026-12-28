import { FileUnitsError, noteConversion, toKnM } from "../fileUnits";
import { isFloor } from "../area";
import { readDeck } from "../deck";
import { MATERIAL_TYPES, STRENGTHS, guessMaterialType } from "../materials";
import { pos } from "../geometry";
import { readModifiers } from "../modifiers";
import { DEFAULT_ANGLE_LIMITS } from "../objectTypes";
import type { ShapeSpec } from "../sectionShapes";
import { readGroup } from "../groups";
import { readWallLabel } from "../wallLabels";
import { readSpectrumCase, readSpectrumFunction } from "../spectrum";
import { cleanReleases } from "../ops/assigns";
import { EditError, clone, readCrackedCase, readCracking } from "../ops/shared";
import { cleanMassSource, cleanPDelta } from "../ops/supports";
import { tidyCaseSet, usesFormat3 } from "../caseSet";
import { readMonitor } from "../monitors";
import { readTimeLists } from "../timeHistory";
import {
  AREA_MODIFIERS,
  AUTO_LATERAL,
  DOFS,
  FRAME_MODIFIERS,
  type BeamBars,
  type Area,
  type AreaLoad,
  type AreaSection,
  type ComboItem,
  type CreepReinforcement,
  type Fix,
  type Frame,
  type MaterialTime,
  type OutputStations,
  type SectionReinforcement,
  type Id,
  type Link,
  type LoadCase,
  type LoadCombination,
  type ShellLoadSet,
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
  type Section,
  type Spring,
  type JointMass,
  type MassSource,
  type ModalCase,
  RITZ_ACCELS,
  CHORD_STIFFNESSES,
  type RitzStart,
  type PDelta,
  type Vec3,
  LINK_DIRS,
  type LinkDir,
  type LinkProperty,
  type FrameHinge,
  type AreaHinge,
  type HingeProperty,
  type HingeRule,
  type NonlinearMaterial,
  type WallReinforcement,
  type Acceptance,
} from "../types";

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
 * The newest model file format this app reads (the solver's `MODEL_FORMAT`). Files without `version` are older
 * ones; their old field names are read below. A change to the file's layout or meaning raises it, with an
 * upgrade step for the files before (docs/MODEL_FORMAT.md, *File format version*). Format 2 adds the nonlinear
 * fields, format 3 the case set (several modal cases and mass sources, a case's own stiffness), format 4 a new
 * meaning: a floor or beam without `cracking` is not considered in cracked load cases (before: considered),
 * format 5 memory (plastic links, frame hinges, nonlinear materials and wall reinforcement, direct-integration
 * histories, simplified wall and slab elements, fiber and hinge monitors). A model is written with the lowest
 * format whose fields or meaning it uses (`fileFormat`).
 */
export const MODEL_FORMAT = 5;
/** The format of a model that uses none of the format-2 fields. */
export const FIRST_FORMAT = 1;
/** The format that brought the nonlinear fields. */
export const NONLINEAR_FORMAT = 2;
/** The format that brought the case set (`modal_cases`, `mass_sources`, a case's own stiffness). */
export const CASE_SET_FORMAT = 3;
/** The format from which a floor or beam without `cracking` is not considered in cracked load cases. */
export const CRACKING_FORMAT = 4;
/** The format that brought plastic links, frame hinges, fiber walls, direct histories and simplified elements. */
export const MEMORY_FORMAT = 5;

/**
 * Whether a model uses a format-5 field (the solver's `Model::format_5_field`): wall reinforcement on sections
 * or areas, nonlinear material curves, simplified wall/slab elements, plastic link laws or link laws on U2–R3,
 * frame hinge properties or frame hinges, wall fiber or frame hinge monitors, event-stepping / max_steps on
 * nonlinear static cases, or a direct-integration history case.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function usesFormat5(m: any): boolean {
  const list = (v: unknown) => (Array.isArray(v) ? (v as Record<string, unknown>[]) : []);
  const obj = (v: unknown) => !!v && typeof v === "object" && !Array.isArray(v) && Object.keys(v as object).length > 0;
  return (
    list(m?.area_sections).some((s) => obj(s?.wall_reinforcement) || obj(s?.creep_reinforcement)) ||
    list(m?.areas).some((a) => obj(a?.wall_reinforcement) || obj(a?.creep_reinforcement)) ||
    list(m?.materials).some((x) => obj(x?.nonlinear) || obj(x?.time)) ||
    list(m?.sections).some((s) => (s?.notional_size !== undefined && s?.notional_size !== null) || obj(s?.reinforcement)) ||
    (m?.wall_element !== undefined && m?.wall_element !== "shell") ||
    (m?.slab_element !== undefined && m?.slab_element !== "shell") ||
    list(m?.link_properties).some((p) => {
      const nl = p?.nonlinear;
      if (!nl || typeof nl !== "object") return false;
      return Object.entries(nl as Record<string, unknown>).some(
        ([dir, law]) => dir !== "U1" || (law && typeof law === "object" && (law as { law?: unknown }).law === "plastic"),
      );
    }) ||
    list(m?.hinge_properties).length > 0 ||
    list(m?.hinge_rules).length > 0 ||
    list(m?.area_sections).some((s) => Array.isArray(s?.hinges) && s.hinges.length > 0) ||
    list(m?.areas).some((a) => Array.isArray(a?.hinges) && a.hinges.length > 0) ||
    list(m?.frames).some((f) => Array.isArray(f?.hinges) && f.hinges.length > 0) ||
    list(m?.monitors).some(
      (mon) =>
        (mon?.wall !== undefined && mon?.wall !== null) ||
        (mon?.frame !== undefined && mon?.frame !== null) ||
        mon?.measure === "velocity" ||
        mon?.measure === "acceleration" ||
        (typeof mon?.measure === "string" && mon.measure.startsWith("plastic.")),
    ) ||
    list(m?.load_cases).some((c) => {
      const nl = c?.nonlinear as Record<string, unknown> | undefined;
      return (
        !!nl &&
        typeof nl === "object" &&
        (nl.geometry === "large" ||
          (nl.events !== undefined && nl.events !== null) ||
          (nl.max_steps !== undefined && nl.max_steps !== null) ||
          (nl.tolerance !== undefined && nl.tolerance !== null) ||
          (nl.iterations !== undefined && nl.iterations !== null) ||
          (nl.stages !== undefined && nl.stages !== null) ||
          (nl.save_stages !== undefined && nl.save_stages !== null) ||
          (nl.stage_steps !== undefined && nl.stage_steps !== null) ||
          nl.time_effects === true ||
          (nl.time_steps !== undefined && nl.time_steps !== null) ||
          (nl.time_grid !== undefined && nl.time_grid !== null) ||
          (nl.frame_creep !== undefined && nl.frame_creep !== null))
      );
    }) ||
    list(m?.history_cases).some((c) => c?.type === "direct" || c?.nonlinear === true || c?.method !== undefined)
  );
}

/**
 * Whether a model uses cracking (the solver's `Model::uses_cracking`): cracking settings, a cracked load case, or a
 * floor or beam marked. Only such a file needs the format-4 meaning of `cracking`.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function usesCracking(m: any): boolean {
  const list = (v: unknown) => (Array.isArray(v) ? (v as Record<string, unknown>[]) : []);
  return (
    (!!m?.cracking && typeof m.cracking === "object") ||
    list(m?.load_cases).some((c) => c?.cracked !== undefined && c?.cracked !== null) ||
    list(m?.areas).some((a) => typeof a?.cracking === "boolean") ||
    list(m?.frames).some((f) => typeof f?.cracking === "boolean")
  );
}

/**
 * The format a model is written with (the solver's `Model::format_needed`): 5 when it uses a format-5 field,
 * else 4 when it uses cracking (its `cracking` marks then have the format-4 meaning), else 3 when it uses a
 * field of the case set, else 2 when it uses a nonlinear field (a gap or hook law, a one-sided spring, a
 * nonlinear static case, `stiffness_from`), else 1.
 */
export function fileFormat(
  m: Pick<Model, "link_properties" | "springs" | "line_spring_props" | "area_spring_props" | "load_cases" | "mass_sources" | "modal_cases" | "modal" | "spectrum_cases" | "monitors"> &
    Partial<
      Pick<
        Model,
        | "materials"
        | "area_sections"
        | "hinge_properties"
        | "wall_element"
        | "slab_element"
        | "time_functions"
        | "ground_motions"
        | "record_sets"
        | "history_cases"
        | "buckling_cases"
        | "load_combinations"
        | "cracking"
        | "areas"
        | "frames"
      >
    >,
): number {
  if (usesFormat5(m)) return MEMORY_FORMAT;
  if (usesCracking(m)) return CRACKING_FORMAT;
  if (usesFormat3(m)) return CASE_SET_FORMAT;
  const some = (o: object | undefined) => !!o && Object.keys(o).length > 0;
  const nonlinear =
    (m.link_properties ?? []).some((p) => some(p.nonlinear)) ||
    (m.springs ?? []).some((s) => some(s.one_sided)) ||
    (m.line_spring_props ?? []).some((p) => some(p.one_sided)) ||
    (m.area_spring_props ?? []).some((p) => some(p.one_sided)) ||
    (m.load_cases ?? []).some((c) => c.nonlinear !== undefined || c.stiffness_from !== undefined);
  return nonlinear ? NONLINEAR_FORMAT : FIRST_FORMAT;
}

/** The model with the `version` it is written with (`fileFormat`); the same object when it has it already. */
export function withFileFormat(m: Model): Model {
  const version = fileFormat(m);
  return m.version === version ? m : { ...m, version };
}

/** A nonlinear field kept as the file gives it (an object: one-sided directions, a gap or hook law, a nonlinear
 * case's settings); the solver checks it. Absent when the file has none. */
function keepObject(v: unknown): Record<string, unknown> | undefined {
  return v && typeof v === "object" && !Array.isArray(v) && Object.keys(v).length ? (clone(v) as Record<string, unknown>) : undefined;
}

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
    if (e instanceof FileUnitsError) throw new EditError(e.kind === "units" ? "err.fileUnitsUnknown" : "err.fileUnitsFields", { units: e.units, detail: e.detail });
    throw e;
  }
  const id = (v: unknown) => String(v ?? "");
  const num = (v: unknown) => (typeof v === "number" ? v : Number(v ?? 0));
  const version = raw?.version;
  if (typeof version === "number" && version > MODEL_FORMAT) throw new EditError("err.newerFormat", { v: version, max: MODEL_FORMAT });
  // A file older than format 4 that uses cracking: a floor or beam without `cracking` was considered there, so it is
  // marked `true` here (saved again, the file keeps its results). From format 4 on only `true` marks one.
  const oldCracking = !(typeof version === "number" && version >= CRACKING_FORMAT) && usesCracking(raw);
  const considered = (v: unknown) => (oldCracking ? v !== false : v === true);
  const m: Model = {
    version: FIRST_FORMAT,
    title: raw?.title ?? "",
    dimension: raw?.dimension === "2D" || raw?.dimension === "grid" || raw?.dimension === "gravity" ? raw.dimension : "3D",
    units: { force: raw?.units?.force ?? "kN", length: raw?.units?.length ?? "m" },
    materials: (raw?.materials ?? []).map((x: Material) => {
      // An orthotropic material may leave out E, G and nu: they are its e1, g12 and u12.
      const o = x.orthotropic && typeof x.orthotropic === "object" ? x.orthotropic : undefined;
      const three = (v: unknown) => (Array.isArray(v) ? v.map(num) : [NaN, NaN, NaN]) as [number, number, number];
      const ortho = o ? { E: three(o.E), nu: three(o.nu), G: three(o.G) } : undefined;
      const E = x.E ?? ortho?.E[0];
      const nl = keepObject(x.nonlinear);
      const hyst = typeof nl?.hysteresis === "string" ? nl.hysteresis : undefined;
      const mat: Material = { id: id(x.id), type: MATERIAL_TYPES.some(([k]) => k === x.type) ? x.type : guessMaterialType(num(E), hyst), E: num(E) };
      if (x.G !== undefined && x.G !== null) mat.G = num(x.G);
      else if (ortho) mat.G = ortho.G[0];
      if (x.nu !== undefined && x.nu !== null) mat.nu = num(x.nu);
      else if (ortho) mat.nu = ortho.nu[0];
      if (x.weight) mat.weight = num(x.weight);
      for (const k of STRENGTHS[mat.type!]) if (Number(x[k]) > 0) mat[k] = num(x[k]);
      if (mat.type === "concrete" && Number(x.fr) > 0) mat.fr = num(x.fr);
      if (ortho) mat.orthotropic = ortho;
      if (nl) mat.nonlinear = nl as unknown as NonlinearMaterial;
      const tm = keepObject(x.time);
      if (tm) mat.time = tm as unknown as MaterialTime;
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
      if (Array.isArray(s.shear_centre_offset)) sec.shear_centre_offset = [num(s.shear_centre_offset[0]), num(s.shear_centre_offset[1])];
      if (num(s.self_weight) > 0) sec.self_weight = num(s.self_weight);
      if (s.shape && typeof s.shape === "object" && typeof (s.shape as ShapeSpec).type === "string") sec.shape = clone(s.shape);
      if (s.stiff_zone === true) sec.stiff_zone = true;
      const bb = readBeamBars(s.beam_bars);
      if (bb) sec.beam_bars = bb;
      if (s.notional_size !== undefined && s.notional_size !== null && Number.isFinite(Number(s.notional_size))) sec.notional_size = num(s.notional_size);
      const reinf = keepObject(s.reinforcement);
      if (reinf) sec.reinforcement = reinf as unknown as SectionReinforcement;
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
      if (considered(e.cracking)) el.cracking = true;
      if (e.nonprismatic_part && typeof e.nonprismatic_part === "object") el.nonprismatic_part = clone(e.nonprismatic_part);
      const os = readOutputStations(e.output_stations);
      if (os) el.output_stations = os;
      if (e.object) el.object = id(e.object);
      if (e.label) el.label = id(e.label);
      if (Array.isArray(e.hinges) && e.hinges.length) {
        el.hinges = e.hinges.map((h: FrameHinge) => ({
          ...clone(h),
          property: id(h.property),
          ...(h.at !== undefined && h.at !== null ? { at: num(h.at) } : {}),
        }));
      }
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
      ...(c.of !== undefined && c.of !== null ? { of: c.of } : {}),
    })),
    springs: (raw?.springs ?? []).map((sp: Spring) => {
      const out: Spring = { node: id(sp.node) };
      for (const d of DOFS) if (sp[d]) out[d] = num(sp[d]);
      const oneSided = keepObject(sp.one_sided);
      if (oneSided) out.one_sided = oneSided;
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
    ...(Array.isArray(raw?.mass_sources) && raw.mass_sources.length ? { mass_sources: raw.mass_sources.map(readNamedSource) } : {}),
    ...(raw?.modal && typeof raw.modal === "object" ? { modal: readModal(raw.modal) } : {}),
    ...(Array.isArray(raw?.modal_cases) && raw.modal_cases.length ? { modal_cases: raw.modal_cases.map(readModal) } : {}),
    ...(Array.isArray(raw?.monitors) && raw.monitors.length ? { monitors: raw.monitors.map(readMonitor) } : {}),
    ...readTimeLists(raw),
    links: (raw?.links ?? []).map((l: Link) => ({
      id: id(l.id),
      type: l.type === "linear" ? ("linear" as const) : ("rigid" as const),
      nodes: [id(l.nodes?.[0]), id(l.nodes?.[1])] as [Id, Id],
      ...(l.type === "linear" && l.property !== undefined ? { property: id(l.property) } : {}),
      ...(l.type === "linear" && l.angle ? { angle: Number(l.angle) } : {}),
      ...(l.type === "linear" && Array.isArray(l.direction) && l.direction.length === 3
        ? { direction: [num(l.direction[0]), num(l.direction[1]), num(l.direction[2])] as Vec3 }
        : {}),
      ...(l.label ? { label: id(l.label) } : {}),
    })),
    ...(Array.isArray(raw?.link_properties) && raw.link_properties.length ? { link_properties: raw.link_properties.map(readLinkProperty) } : {}),
    ...(Array.isArray(raw?.hinge_properties) && raw.hinge_properties.length ? { hinge_properties: raw.hinge_properties.map(readHingeProperty) } : {}),
    ...(Array.isArray(raw?.hinge_rules) && raw.hinge_rules.length ? { hinge_rules: raw.hinge_rules.map(readHingeRule) } : {}),
    area_sections: (raw?.area_sections ?? []).map((s: AreaSection) => {
      const mods = readModifiers(AREA_MODIFIERS, s.modifiers);
      const deck = s.property_type === "deck" ? readDeck(s.deck) : null;
      const wr = readWallReinforcement(s.wall_reinforcement);
      const cr = keepObject(s.creep_reinforcement);
      const hinges = readAreaHinges(s.hinges);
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
        ...(wr ? { wall_reinforcement: wr } : {}),
        ...(cr ? { creep_reinforcement: cr as unknown as CreepReinforcement } : {}),
        ...(hinges ? { hinges } : {}),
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
      if (considered(a.cracking) && !a.opening) out.cracking = true;
      if (a.load_set && !a.opening) out.load_set = id(a.load_set);
      const wr = !a.opening ? readWallReinforcement(a.wall_reinforcement) : undefined;
      if (wr) out.wall_reinforcement = wr;
      const cr = !a.opening ? keepObject(a.creep_reinforcement) : undefined;
      if (cr) out.creep_reinforcement = cr as unknown as CreepReinforcement;
      const hinges = !a.opening ? readAreaHinges(a.hinges) : undefined;
      if (hinges) out.hinges = hinges;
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
      const oneSided = keepObject(p.one_sided);
      if (oneSided) out.one_sided = oneSided;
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
  if (raw?.on_instability === "stop") m.on_instability = "stop";
  if (raw?.insertion_offsets === "drawing-only") m.insertion_offsets = "drawing-only";
  if (raw?.drilling_stiffness === "off") m.drilling_stiffness = "off";
  if (raw?.edge_ties === "off") m.edge_ties = "off";
  if (raw?.wall_poisson === "off") m.wall_poisson = "off";
  if (raw?.wall_element === "simplified") m.wall_element = "simplified";
  if (raw?.slab_element === "simplified") m.slab_element = "simplified";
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
  if (Array.isArray(raw?.limit_states)) {
    m.limit_states = raw.limit_states.map((s: Record<string, unknown>) => ({ ...clone(s), id: id(s?.id) }));
  }
  if (raw?.acceptance && typeof raw.acceptance === "object" && !Array.isArray(raw.acceptance)) {
    const acc = clone(raw.acceptance) as Record<string, unknown>;
    if (Array.isArray(acc.checks)) {
      acc.checks = acc.checks.map((c: Record<string, unknown>) => ({
        ...c,
        id: id(c?.id),
        ...(c?.over !== undefined && c?.over !== null ? { over: id(c.over) } : {}),
        ...(c?.limit_state !== undefined && c?.limit_state !== null ? { limit_state: id(c.limit_state) } : {}),
      }));
    }
    m.acceptance = acc as Acceptance;
  }
  if (raw?.gui && typeof raw.gui === "object") m.gui = clone(raw.gui);
  setMissingPropertyTypes(m);
  tidyCaseSet(m);
  m.version = fileFormat(m);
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
        return { id: id(c.id), loads: [{ pattern: id(c.id), scale: 1 }], ...(cracked ? { cracked } : {}), ...readNonlinearCase(c) };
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
    // Keep the code settings as written. The file format requires a number for Ie.
    for (const key of ["seismic", "seismic_spectrum"] as const) {
      const spec = p[key];
      if (spec && typeof spec === "object") {
        if (!Number.isFinite(spec.ie)) throw new EditError("err.fileSeismicIe", { id: out.id });
        out[key] = structuredClone(spec);
      }
    }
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
    return { id: id(c.id), loads, ...(cracked ? { cracked } : {}), ...readNonlinearCase(c) };
  });
  return { load_patterns, load_cases };
}

/** A load case's nonlinear fields as the file gives them (the ids as text): `nonlinear`, `stiffness_from`. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readNonlinearCase(c: any): Pick<LoadCase, "nonlinear" | "stiffness_from" | "stiffness"> {
  const out: Pick<LoadCase, "nonlinear" | "stiffness_from" | "stiffness"> = {};
  const n = c?.nonlinear;
  if (n && typeof n === "object" && !Array.isArray(n)) {
    const nl = { ...clone(n), ...(n.continue_from !== undefined && n.continue_from !== null ? { continue_from: String(n.continue_from) } : {}) };
    if (Array.isArray(nl.stages)) nl.stages = nl.stages.map(readStage);
    out.nonlinear = nl;
  }
  if (c?.stiffness_from !== undefined && c?.stiffness_from !== null) out.stiffness_from = String(c.stiffness_from);
  if (c?.stiffness === "unstressed") out.stiffness = "unstressed";
  return out;
}

/** A stage read from a file: turns ids into text and keeps every field as given (including future/unknown fields). */
function readStage(raw: unknown): unknown {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return raw;
  const s = raw as Record<string, unknown>;
  const idStr = (v: unknown) => (v !== undefined && v !== null ? String(v) : v);
  const out: Record<string, unknown> = { ...s };
  if (Array.isArray(s.add)) {
    out.add = s.add.map((x: unknown) =>
      x && typeof x === "object" && !Array.isArray(x)
        ? { ...(x as Record<string, unknown>), ...((x as Record<string, unknown>).group !== undefined ? { group: idStr((x as Record<string, unknown>).group) } : {}) }
        : x,
    );
  }
  if (Array.isArray(s.remove)) {
    out.remove = s.remove.map((x: unknown) =>
      x && typeof x === "object" && !Array.isArray(x)
        ? { ...(x as Record<string, unknown>), ...((x as Record<string, unknown>).group !== undefined ? { group: idStr((x as Record<string, unknown>).group) } : {}) }
        : x,
    );
  }
  if (Array.isArray(s.change)) {
    out.change = s.change.map((x: unknown) => {
      if (!x || typeof x !== "object" || Array.isArray(x)) return x;
      const o = x as Record<string, unknown>;
      return {
        ...o,
        ...(o.group !== undefined ? { group: idStr(o.group) } : {}),
        ...(o.section !== undefined ? { section: idStr(o.section) } : {}),
      };
    });
  }
  if (Array.isArray(s.loads)) {
    out.loads = s.loads.map((x: unknown) => {
      if (!x || typeof x !== "object" || Array.isArray(x)) return x;
      const o = x as Record<string, unknown>;
      const item: Record<string, unknown> = { ...o, ...(o.pattern !== undefined ? { pattern: idStr(o.pattern) } : {}) };
      if (o.on && typeof o.on === "object" && !Array.isArray(o.on) && "group" in (o.on as Record<string, unknown>)) {
        const onObj = o.on as Record<string, unknown>;
        item.on = { ...onObj, group: idStr(onObj.group) };
      }
      return item;
    });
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

/** A frame's output stations as read from a file: a spacing or a number, kept as given (the analysis checks them). */
function readOutputStations(v: unknown): OutputStations | undefined {
  if (!v || typeof v !== "object") return undefined;
  const o = v as Record<string, unknown>;
  if (o.max_spacing !== undefined) return { max_spacing: Number(o.max_spacing) };
  if (o.min_number !== undefined) return { min_number: Number(o.min_number) };
  return undefined;
}

/** A mass source as read from a file: files without patterns name load cases (pattern of the same name). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readMassSource(raw: any): MassSource {
  return {
    ...raw,
    loads: (raw.loads ?? []).map((l: { pattern?: unknown; case?: unknown; scale?: unknown }) => ({ pattern: String(l.pattern ?? l.case ?? ""), scale: Number(l.scale ?? 1) })),
  };
}

/** A mass source of the list `mass_sources`: its name, then the fields the single source keeps. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readNamedSource(raw: any): MassSource {
  const src = raw && typeof raw === "object" ? cleanMassSource(readMassSource(raw)) : undefined;
  return { ...(raw?.id !== undefined && raw?.id !== null ? { id: String(raw.id) } : {}), ...src };
}

/** P-Delta options as read from a file: its loads like the mass source's (load cases name patterns). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readPDelta(raw: any): PDelta {
  const method = raw.method === "mass" || raw.method === "loads" ? raw.method : "none";
  const out: PDelta = { method, loads: readMassSource(raw).loads };
  const chord = CHORD_STIFFNESSES.find((g) => g === raw.geometric_stiffness);
  if (chord) out.geometric_stiffness = chord;
  return out;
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
  if (raw.mass_source !== undefined && raw.mass_source !== null) out.mass_source = id(raw.mass_source);
  if (raw.stiffness_from !== undefined && raw.stiffness_from !== null) out.stiffness_from = id(raw.stiffness_from);
  if (raw.stiffness === "unstressed") out.stiffness = "unstressed";
  return out;
}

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
  const laws = keepObject(p?.nonlinear);
  if (laws) out.nonlinear = laws as LinkProperty["nonlinear"];
  return out;
}

/** A frame hinge property as the file gives it (id as text, every other field kept). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readHingeProperty(p: any): HingeProperty {
  const out = clone(p) as HingeProperty;
  out.id = String(p?.id ?? "");
  return out;
}

/** A hinge rule as the file gives it (id as text, every other field kept). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readHingeRule(r: any): HingeRule {
  const out = clone(r) as HingeRule;
  out.id = String(r?.id ?? "");
  return out;
}

/** Area hinge assignments as the file gives them (property ids as text, every other field kept). */
function readAreaHinges(v: unknown): AreaHinge[] | undefined {
  if (!Array.isArray(v) || !v.length) return undefined;
  return v.map((h: AreaHinge) => ({
    ...clone(h),
    property: String(h?.property ?? ""),
  }));
}

/** Wall reinforcement as the file gives it (material ids as text, every other field kept). */
function readWallReinforcement(v: unknown): WallReinforcement | undefined {
  const o = keepObject(v);
  if (!o) return undefined;
  const out = o as unknown as WallReinforcement;
  if (out.concrete !== undefined && out.concrete !== null) out.concrete = String(out.concrete);
  if (out.steel !== undefined && out.steel !== null) out.steel = String(out.steel);
  return out;
}
