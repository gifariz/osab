import { readBeamBars } from "../io/normalize";
import { effectiveYieldDeform, effectiveYieldForce, hingeTypeOf, isHingeRelDeform, isHingeRelForce, validateHingeSide, validatePlasticPoints, yieldDeformOf, yieldForceOf } from "../hingeLaws";
import { applyMigratedWalls, effectiveAreaHinges, effectiveHingeKind, hasLegacyWalls, isRuleSource, isSingleKind, type GeneratedHinge, type MigratedWalls } from "../hingeLibrary";
import { STRENGTHS, guessMaterialType } from "../materials";
import { readModifiers } from "../modifiers";
import { asWritten, onlyReadBack, readBack } from "../readBack";
import { sectionShape, type ShapeSpec } from "../sectionShapes";
import { renameSectionInStages, stageSectionUses } from "../stages";
import { FRAME_MODIFIERS, LINK_DIRS } from "../types";
import type { HingeProperty, HingeRule, HingeYield, Hysteresis, Id, LinkDir, LinkLaw, LinkProperty, Material, Model, Nonprismatic, PivotParams, PlasticLaw, Section, SectionShape } from "../types";
import { checkModifiers } from "./assigns";
import { EditError, checkNewId, clone } from "./shared";

/** Notional size h_0 = 2 A / u: explicit value, else derived from rectangle or circle shape. */
export function sectionNotionalSize(sec: Section): number | undefined {
  if (sec.notional_size !== undefined && sec.notional_size > 0) return sec.notional_size;
  const shape = sec.shape;
  if (!shape) return undefined;
  if (shape.type === "rectangle") {
    const d = Number(shape.depth);
    const w = Number(shape.width);
    if (d > 0 && w > 0) return (d * w) / (d + w);
  } else if (shape.type === "circle") {
    const d = Number(shape.diameter);
    if (d > 0) return d / 2;
  }
  return undefined;
}

/**
 * A frame's part of a nonprismatic variation (`nonprismatic_part`) belongs to a nonprismatic section: on any other
 * section the analysis refuses it, so it goes.
 */
function dropStaleParts(model: Model) {
  const varying = new Set(model.sections.filter((s) => s.nonprismatic).map((s) => s.id));
  for (const e of model.frames) if (e.nonprismatic_part && !varying.has(e.section)) delete e.nonprismatic_part;
}

/** What a missing field of a concrete's time-dependent properties means. */
const TIME_DEFAULTS = { aging: false, creep: false, shrinkage: false, humidity: 0.5, shrinkage_start: 0, cement_s: 0.25, shrinkage_coefficient: 5 };

/** Mutates `model` in place to add or edit a material. Renaming updates the members that use it. */
export function upsertMaterialInPlace(model: Model, oldId: Id | null, mat: Material): void {
  checkNewId(model.materials.map((x) => x.id), oldId, mat.id, "material");
  if (!(mat.E > 0)) throw new EditError("err.EPositive");
  if (!((mat.G ?? 0) > 0 || (mat.nu !== undefined && mat.nu > -1 && mat.nu < 0.5))) {
    throw new EditError("err.GorNu");
  }
  if (mat.weight !== undefined && !(Number.isFinite(mat.weight) && mat.weight >= 0)) throw new EditError("err.weightNegative");
  const type = mat.type ?? guessMaterialType(mat.E);
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined && !(Number.isFinite(mat[k]) && mat[k]! > 0)) throw new EditError("err.strengthPositive");
  const prev = oldId === null ? undefined : model.materials.find((x) => x.id === oldId);
  // Start from the saved object so fields not shown by the form are kept; update only edited fields.
  const clean: Material = { ...(prev ?? {}), ...mat, id: mat.id, type, E: mat.E };
  if (mat.G !== undefined) clean.G = mat.G;
  else delete clean.G;
  if (mat.nu !== undefined) clean.nu = mat.nu;
  else delete clean.nu;
  if (mat.weight) clean.weight = mat.weight;
  else delete clean.weight;
  delete clean.fy;
  delete clean.fu;
  delete clean.fc;
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined) clean[k] = mat[k];
  if (type === "concrete" && mat.fr !== undefined) {
    if (!(Number.isFinite(mat.fr) && mat.fr > 0)) throw new EditError("err.strengthPositive");
    clean.fr = mat.fr;
  } else {
    delete clean.fr;
  }
  if ("nonlinear" in mat) {
    if (mat.nonlinear !== undefined) clean.nonlinear = clone(asWritten(prev?.nonlinear, mat.nonlinear, { energy_factor: 0 }));
    else delete clean.nonlinear;
  }
  if ("time" in mat) {
    if (mat.time !== undefined) clean.time = clone(asWritten(prev?.time, mat.time, TIME_DEFAULTS));
    else delete clean.time;
  }
  // An orthotropic material keeps its moduli; the edited E, G and nu are its e1, g12 and u12.
  const ortho = mat.orthotropic ?? prev?.orthotropic;
  if (ortho) {
    clean.orthotropic = {
      E: [mat.E, ortho.E[1], ortho.E[2]],
      nu: [mat.nu ?? ortho.nu[0], ortho.nu[1], ortho.nu[2]],
      G: [mat.G ?? ortho.G[0], ortho.G[1], ortho.G[2]],
    };
  }
  const i = oldId === null ? -1 : model.materials.findIndex((x) => x.id === oldId);
  if (i >= 0) model.materials[i] = readBack(prev, clean) as Material;
  else model.materials.push(clean);
  if (oldId !== null && oldId !== mat.id) {
    for (const e of model.frames) if (e.material === oldId) e.material = mat.id;
    for (const a of model.area_sections) {
      if (a.material === oldId) a.material = mat.id;
      if (a.deck?.steel === oldId) a.deck.steel = mat.id;
      if (a.wall_reinforcement?.concrete === oldId) a.wall_reinforcement.concrete = mat.id;
      if (a.wall_reinforcement?.steel === oldId) a.wall_reinforcement.steel = mat.id;
    }
    for (const a of model.areas) {
      if (a.wall_reinforcement?.concrete === oldId) a.wall_reinforcement.concrete = mat.id;
      if (a.wall_reinforcement?.steel === oldId) a.wall_reinforcement.steel = mat.id;
    }
  }
}

/** Adds or edits a material. Renaming updates the members that use it. */
export function upsertMaterial(m: Model, oldId: Id | null, mat: Material): Model {
  const model = clone(m);
  upsertMaterialInPlace(model, oldId, mat);
  return model;
}

/** Mutates `model` in place to delete an unused material. */
export function deleteMaterialInPlace(model: Model, id: Id): void {
  const users = model.frames.filter((e) => e.material === id).length;
  if (users) throw new EditError("err.materialUsed", { id, n: users });
  const areaUsers =
    model.area_sections.filter((a) => a.material === id || a.deck?.steel === id || a.wall_reinforcement?.concrete === id || a.wall_reinforcement?.steel === id).length +
    model.areas.filter((a) => a.wall_reinforcement?.concrete === id || a.wall_reinforcement?.steel === id).length;
  if (areaUsers) throw new EditError("err.materialUsedAreas", { id, n: areaUsers });
  model.materials = model.materials.filter((x) => x.id !== id);
}

export function deleteMaterial(m: Model, id: Id): Model {
  const model = clone(m);
  deleteMaterialInPlace(model, id);
  return model;
}

/** Mutates `model` in place to add or edit a frame section. Renaming updates the members and segments that use it. */
export function upsertSectionInPlace(model: Model, oldId: Id | null, sec: Section, shape?: SectionShape | ShapeSpec | null): void {
  checkNewId(model.sections.map((x) => x.id), oldId, sec.id, "section");
  if (sec.nonprismatic) {
    upsertNonprismaticInPlace(model, oldId, sec.id, sec.nonprismatic);
    return;
  }
  upsertOrdinarySectionInPlace(model, oldId, sec, shape);
  renameInSegments(model, oldId, sec.id);
  const referrers = sectionReferrers(model, sec.id);
  if (referrers.length && model.sections.find((x) => x.id === sec.id)?.I23) throw new EditError("err.referredI23", { id: sec.id, list: referrers.join(", ") });
}

/**
 * Adds or edits a frame section. Renaming updates the members that use it. `shape` records the
 * dimensions it was made from: a shape of `sectionShapes.ts` (its numbers in `sec`, from the solver),
 * an older app-only rectangle or I record, null for general properties, undefined to keep what is
 * recorded. Frames with a composite section take its steel material.
 */
export function upsertSection(m: Model, oldId: Id | null, sec: Section, shape?: SectionShape | ShapeSpec | null): Model {
  const model = clone(m);
  upsertSectionInPlace(model, oldId, sec, shape);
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
function upsertNonprismaticInPlace(model: Model, oldId: Id | null, id: Id, np: Nonprismatic): void {
  if (!np.segments.length) throw new EditError("err.npNoSegments");
  const segments = np.segments.map((g, k) => {
    const n = k + 1;
    for (const ref of [g.start, g.end]) {
      if (ref === id || ref === oldId) throw new EditError("err.npSelf", { n });
      const s = model.sections.find((x) => x.id === ref);
      if (!s) throw new EditError("err.npUnknown", { n, id: ref });
      if (s.nonprismatic) throw new EditError("err.npNested", { n, id: ref });
      if (s.I23) throw new EditError("err.npI23", { n, id: ref });
    }
    const both = g.length !== undefined && g.var_length !== undefined;
    const v = g.length ?? g.var_length ?? 1;
    if (both || !(Number.isFinite(v) && v >= 0)) throw new EditError("err.npLength", { n });
    const seg: Nonprismatic["segments"][number] = { start: g.start, end: g.end };
    if (g.length !== undefined) seg.length = v;
    else seg.var_length = v;
    seg.ei33 = g.ei33 ?? "linear";
    seg.ei22 = g.ei22 ?? "linear";
    return seg;
  });
  // All lengths 0 would leave the segments no extent along the frame.
  if (!segments.some((g) => (g.length ?? g.var_length ?? 0) > 0)) throw new EditError("err.npAllZero");
  if (oldId !== null) {
    const referrers = sectionReferrers(model, oldId).filter((x) => x !== oldId);
    if (referrers.length) throw new EditError("err.referredNonprismatic", { id: oldId, list: referrers.join(", ") });
    const trusses = model.frames.filter((e) => e.section === oldId && e.type === "truss").length;
    if (trusses) throw new EditError("err.npTruss", { id: oldId, n: trusses });
  }
  const clean: Section = { id, A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments } };
  const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
  if (i >= 0) model.sections[i] = clean;
  else model.sections.push(clean);
  if (oldId !== null && oldId !== id) {
    for (const e of model.frames) if (e.section === oldId) e.section = id;
    renameSectionInStages(model, oldId, id);
  }
  if (model.gui?.sectionShapes) {
    const shapes = { ...model.gui.sectionShapes };
    if (oldId !== null) delete shapes[oldId];
    delete shapes[id];
    model.gui = { ...model.gui, sectionShapes: shapes };
  }
}

/** What a shape gives a section: with one, the analysis takes these from it and does not read the section's own. */
const FROM_SHAPE = ["A", "I22", "I33", "J", "As2", "As3", "I23", "centroid_offset", "shear_centre_offset", "self_weight", "depth", "width"] as const;

/** `sec` with the numbers of `prev` as they are written there; those that are missing stay missing. */
function withNumbersOf(prev: Section, sec: Section): Section {
  const out: Partial<Section> = { ...sec };
  for (const k of FROM_SHAPE) delete out[k];
  return Object.assign(out, clone(Object.fromEntries(FROM_SHAPE.filter((k) => prev[k] !== undefined).map((k) => [k, prev[k]])))) as Section;
}

/** Whether two shapes are the same but for numbers read back; the drawing outline of a list section is not part of it. */
function sameShape(a: ShapeSpec, b: ShapeSpec): boolean {
  const given = (s: ShapeSpec) => Object.fromEntries(Object.entries(s).filter(([k, v]) => k !== "like" && v));
  return onlyReadBack(given(a), given(b));
}

/** Whether a section keeps its numbers: its shape stays. The transformed numbers of a composite section follow its materials. */
function keepsNumbers(prev: Section | undefined, sec: Section, spec: ShapeSpec | undefined): boolean {
  if (!prev?.shape || !spec || !sameShape(prev.shape, spec)) return false;
  return !(spec.fill ?? spec.encasement) || !prev.A || (["A", "I22", "I33", "J"] as const).every((k) => onlyReadBack(prev[k], sec[k]));
}

function upsertOrdinarySectionInPlace(model: Model, oldId: Id | null, sec: Section, shape?: SectionShape | ShapeSpec | null): void {
  const prev = oldId === null ? undefined : model.sections.find((x) => x.id === oldId);
  const given: ShapeSpec | undefined = shape && "type" in shape ? shape : shape === undefined ? prev?.shape : undefined;
  // In an older file the shape is the app's note beside the section's own numbers; it stays one until something needs the shape.
  const noted = prev && !prev.shape && given ? sectionShape(model, prev) : undefined;
  if (prev && noted && sameShape(noted, given!) && onlyReadBack([prev.beam_bars], [sec.beam_bars])) {
    return upsertOrdinarySectionInPlace(model, oldId, withNumbersOf(prev, sec), undefined);
  }
  const same = keepsNumbers(prev, sec, given) ? prev : undefined;
  for (const k of same ? [] : (["A", "I22", "I33", "J"] as const)) {
    if (!(sec[k] > 0)) throw new EditError("err.propPositive", { prop: k });
  }
  if ((sec.As2 ?? 0) < 0 || (sec.As3 ?? 0) < 0) throw new EditError("err.shearNegative");
  const clean: Section = { id: sec.id, A: sec.A, I22: sec.I22, I33: sec.I33, J: sec.J };
  if (sec.As2) clean.As2 = sec.As2;
  if (sec.As3) clean.As3 = sec.As3;
  if (sec.I23) clean.I23 = sec.I23;
  const mods = readModifiers(FRAME_MODIFIERS, sec.modifiers);
  checkModifiers("frame", mods);
  if (mods) clean.modifiers = mods;
  if (sec.stiff_zone) clean.stiff_zone = true;
  if (sec.beam_bars) {
    const b = sec.beam_bars;
    if (!(b.cover_top >= 0 && b.cover_bottom >= 0) || (b.top ?? 0) < 0 || (b.bottom ?? 0) < 0) throw new EditError("err.beamBars");
    clean.beam_bars = readBeamBars(b);
  }
  if ("notional_size" in sec) {
    if (sec.notional_size !== undefined) clean.notional_size = sec.notional_size;
  } else if (prev?.notional_size !== undefined) {
    clean.notional_size = prev.notional_size;
  }
  if ("reinforcement" in sec) {
    if (sec.reinforcement !== undefined) clean.reinforcement = clone(sec.reinforcement);
  } else if (prev?.reinforcement !== undefined) {
    clean.reinforcement = clone(prev.reinforcement);
  }
  const spec = same?.shape ?? given;
  if (spec) {
    clean.shape = clone(spec);
    if (sec.I23) clean.I23 = sec.I23;
    if (sec.centroid_offset && (sec.centroid_offset[0] || sec.centroid_offset[1])) clean.centroid_offset = [...sec.centroid_offset];
    if (sec.self_weight) clean.self_weight = sec.self_weight;
    if (sec.depth && sec.depth > 0) clean.depth = sec.depth;
    if (sec.width && sec.width > 0) clean.width = sec.width;
    for (const k of ["material", "fill", "encasement"] as const) {
      const id = spec[k];
      if (id !== undefined && !model.materials.some((x) => x.id === id)) throw new EditError("err.unknownMaterial", { id });
    }
    const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
    if (i >= 0) model.sections[i] = readBack(prev, same ? withNumbersOf(same, clean) : clean) as Section;
    else model.sections.push(clean);
    for (const e of model.frames) {
      if (oldId !== null && oldId !== sec.id && e.section === oldId) e.section = sec.id;
      if (e.section === sec.id && spec.material) e.material = spec.material;
    }
    if (oldId !== null && oldId !== sec.id) renameSectionInStages(model, oldId, sec.id);
    if (model.gui?.sectionShapes) {
      const shapes = { ...model.gui.sectionShapes };
      if (oldId !== null) delete shapes[oldId];
      delete shapes[sec.id];
      model.gui = { ...model.gui, sectionShapes: shapes };
    }
    dropStaleParts(model);
    return;
  }
  // Of a section given by numbers the windows do not show its centres and its weight; the weight goes with another area.
  if (prev && !prev.shape && !prev.nonprismatic) {
    if (prev.centroid_offset) clean.centroid_offset = [...prev.centroid_offset];
    if (prev.shear_centre_offset) clean.shear_centre_offset = [...prev.shear_centre_offset];
    if (prev.self_weight && onlyReadBack(prev.A, sec.A)) clean.self_weight = prev.self_weight;
  }
  // Depth and width (automatic end offsets): from the shape, else as given.
  const legacy = shape && !("type" in shape) ? shape : shape;
  const recorded = shape === undefined && oldId !== null ? model.gui?.sectionShapes?.[oldId] : ((legacy as SectionShape | null) ?? undefined);
  const [depth, width] = recorded
    ? [recorded.depth, recorded.shape === "rectangle" ? recorded.width : recorded.flangeWidth]
    : [sec.depth, sec.width];
  if (depth && depth > 0) clean.depth = depth;
  if (width && width > 0) clean.width = width;
  const i = oldId === null ? -1 : model.sections.findIndex((x) => x.id === oldId);
  if (i >= 0) model.sections[i] = readBack(prev, clean) as Section;
  else model.sections.push(clean);
  if (oldId !== null && oldId !== sec.id) {
    for (const e of model.frames) if (e.section === oldId) e.section = sec.id;
    renameSectionInStages(model, oldId, sec.id);
  }
  const shapes = { ...(model.gui?.sectionShapes ?? {}) };
  const kept = shape === undefined && oldId !== null ? shapes[oldId] : ((shape as SectionShape | null) ?? undefined);
  if (oldId !== null) delete shapes[oldId];
  if (kept) shapes[sec.id] = clone(kept);
  model.gui = { ...(model.gui ?? {}), sectionShapes: shapes };
  dropStaleParts(model);
}

/** Mutates `model` in place to delete an unused frame section. */
export function deleteSectionInPlace(model: Model, id: Id): void {
  const users = model.frames.filter((e) => e.section === id).length;
  if (users) throw new EditError("err.sectionUsed", { id, n: users });
  const referrers = sectionReferrers(model, id).filter((x) => x !== id);
  if (referrers.length) throw new EditError("err.sectionInNonprismatic", { id, list: referrers.join(", ") });
  const stageUsers = stageSectionUses(model, id);
  if (stageUsers.length) throw new EditError("err.sectionInStage", { id, list: stageUsers.join(", ") });
  model.sections = model.sections.filter((x) => x.id !== id);
  if (model.gui?.sectionShapes) delete model.gui.sectionShapes[id];
}

export function deleteSection(m: Model, id: Id): Model {
  const model = clone(m);
  deleteSectionInPlace(model, id);
  return model;
}

/** Members that use a material or section. */
export function membersUsing(m: Model, kind: "material" | "section", id: Id): Id[] {
  return m.frames.filter((e) => (kind === "material" ? e.material : e.section) === id).map((e) => e.id);
}

/**
 * Adds or edits the linear settings of a link property (`oldId` null: a new one); renaming carries its links along.
 * Each direction is fixed, a spring (stiffness 0 or more) or free; `nonlinear`, when given, sets the gap and hook
 * laws of nonlinear static cases ({} removes them), and when absent the edited property's laws are kept.
 */
export function upsertLinkProperty(m: Model, oldId: Id | null, p: LinkProperty): Model {
  const id = p.id.trim();
  checkNewId((m.link_properties ?? []).map((x) => x.id), oldId, id, "linkProperty");
  const fixed = new Set(p.fixed ?? []);
  for (const [d, k] of Object.entries(p.stiffness ?? {})) {
    if (fixed.has(d as LinkDir)) throw new EditError("err.linkFixedAndSpring", { dir: d });
    if (!(Number.isFinite(k) && (k as number) >= 0)) throw new EditError("err.linkStiffness");
  }
  for (const k of ["dj2", "dj3"] as const) if (p[k] !== undefined && !Number.isFinite(p[k])) throw new EditError("err.linkStiffness");
  const model = clone(m);
  const list = model.link_properties ?? [];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  const prev = i >= 0 ? list[i] : undefined;
  // Start from the saved property so any unshown fields are preserved.
  const clean: LinkProperty = { ...(prev ?? {}), id };
  const f = LINK_DIRS.filter((d) => fixed.has(d));
  if (f.length) clean.fixed = f;
  else delete clean.fixed;
  const k = LINK_DIRS.filter((d) => p.stiffness?.[d] !== undefined);
  if (k.length) clean.stiffness = Object.fromEntries(k.map((d) => [d, p.stiffness![d]!]));
  else delete clean.stiffness;
  for (const key of ["dj2", "dj3"] as const) {
    if (p[key]) clean[key] = p[key];
    else delete clean[key];
  }
  // Nonlinear laws: set when given ({} removes them), else kept from the edited property.
  const laws = p.nonlinear === undefined ? undefined : cleanLinkLaws(p.nonlinear, fixed, prev?.nonlinear);
  const nonlinear = p.nonlinear === undefined ? prev?.nonlinear : laws;
  if (nonlinear !== undefined && Object.keys(nonlinear).length) clean.nonlinear = nonlinear;
  else delete clean.nonlinear;
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.link_properties = list;
  if (oldId !== null && oldId !== id) for (const l of model.links) if (l.property === oldId) l.property = id;
  return model;
}

/** The directions that take a gap, hook or multilinear law in this version (docs/MODEL_FORMAT.md, `link_properties[].nonlinear`). */
export const LAW_DIRS: readonly LinkDir[] = ["U1"];

function cleanPivot(pivot: PivotParams | undefined): PivotParams {
  if (!pivot) throw new EditError("df.nlPivotPositive");
  const { alpha1, alpha2, beta1, beta2 } = pivot;
  if (![alpha1, alpha2, beta1, beta2].every((v) => typeof v === "number" && Number.isFinite(v) && v > 0)) {
    throw new EditError("df.nlPivotPositive");
  }
  return { alpha1, alpha2, beta1, beta2, eta: 0 };
}

function cleanLimits(limits: Record<Id, number> | undefined): Record<Id, number> | undefined {
  if (!limits) return undefined;
  const out: Record<Id, number> = {};
  for (const [k, v] of Object.entries(limits)) {
    if (!(typeof v === "number" && Number.isFinite(v) && v > 0)) throw new EditError("err.limitPositive", { id: k });
    out[k] = v;
  }
  return Object.keys(out).length ? out : undefined;
}

/**
 * A link property's nonlinear laws as kept, checked as the format checks them:
 * - gap, hook, multilinear: on U1 only, not on a fixed direction
 * - plastic: on any non-fixed direction (U1..R3)
 */
function cleanLinkLaws(
  laws: NonNullable<LinkProperty["nonlinear"]>,
  fixed: Set<LinkDir>,
  prevLaws?: NonNullable<LinkProperty["nonlinear"]>,
): NonNullable<LinkProperty["nonlinear"]> {
  const out: NonNullable<LinkProperty["nonlinear"]> = {};
  for (const [d, law] of Object.entries(laws) as [LinkDir, LinkLaw | undefined][]) {
    if (!law) continue;
    if (!LINK_DIRS.includes(d)) throw new EditError("err.linkLawDir", { dir: d, list: LINK_DIRS.join(", ") });
    if (fixed.has(d)) throw new EditError("err.linkLawFixed", { dir: d });
    if (law.law === "plastic") {
      if (!validatePlasticPoints(law.points)) throw new EditError("df.lkPlasticRule", { dir: d });
      const hysteresis: Hysteresis =
        law.hysteresis === "takeda" || law.hysteresis === "isotropic" || law.hysteresis === "pivot" ? law.hysteresis : "kinematic";
      const prevPlastic = prevLaws?.[d]?.law === "plastic" ? (prevLaws[d] as PlasticLaw) : undefined;
      const cleanLaw: PlasticLaw = {
        ...(prevPlastic ?? {}),
        law: "plastic",
        points: law.points.map(([x, y]) => [x, y]),
        hysteresis,
      };
      if (hysteresis === "pivot") cleanLaw.pivot = cleanPivot(law.pivot);
      else delete cleanLaw.pivot;
      if ("limits" in law) {
        const lim = cleanLimits(law.limits);
        if (lim) cleanLaw.limits = lim;
        else delete cleanLaw.limits;
      }
      if (law.static_stops !== undefined) cleanLaw.static_stops = clone(law.static_stops);
      out[d] = cleanLaw;
      continue;
    }
    if (!LAW_DIRS.includes(d)) throw new EditError("err.linkLawDir", { dir: d, list: LAW_DIRS.join(", ") });
    if (law.law === "multilinear") {
      out[d] = { law: "multilinear", points: checkLawPoints(d, law.points) };
      continue;
    }
    if (law.law !== "gap" && law.law !== "hook") throw new EditError("err.linkLawKind", { dir: d });
    if (!(Number.isFinite(law.stiffness) && law.stiffness > 0)) throw new EditError("err.linkLawStiffness", { dir: d });
    const opening = law.opening ?? 0;
    if (!(Number.isFinite(opening) && opening >= 0)) throw new EditError("err.linkLawOpening", { dir: d });
    out[d] = { law: law.law, stiffness: law.stiffness, ...(opening ? { opening } : {}) };
  }
  return out;
}

/**
 * A multilinear law's points as kept, checked as the format checks them: two or more pairs of numbers, the
 * deformations increasing from one point to the next, one point at (0, 0).
 */
export function checkLawPoints(d: LinkDir, points: unknown): [number, number][] {
  const list = Array.isArray(points) ? points : [];
  if (list.length < 2) throw new EditError("err.lawPointsCount", { dir: d });
  if (!list.every((p) => Array.isArray(p) && p.length === 2 && p.every((x) => typeof x === "number" && Number.isFinite(x)))) throw new EditError("err.lawPointsNumbers", { dir: d });
  const pts = list as [number, number][];
  for (let i = 1; i < pts.length; i++) if (!(pts[i][0] > pts[i - 1][0])) throw new EditError("err.lawPointsOrder", { dir: d });
  if (!pts.some((p) => p[0] === 0 && p[1] === 0)) throw new EditError("err.lawPointsOrigin", { dir: d });
  return pts.map((p) => [p[0], p[1]]);
}

/** Deletes a link property that no link uses. */
export function deleteLinkProperty(m: Model, id: Id): Model {
  const users = m.links.filter((l) => l.property === id).map((l) => l.id);
  if (users.length) throw new EditError("err.linkPropertyUsed", { id, list: users.slice(0, 5).join(", ") });
  const model = clone(m);
  model.link_properties = (model.link_properties ?? []).filter((p) => p.id !== id);
  if (!model.link_properties.length) delete model.link_properties;
  return model;
}

/** All ids currently used across hinge definitions and rules together (unique over both). */
function allHingeLibraryIds(m: Model): Id[] {
  return [...(m.hinge_properties ?? []).map((x) => x.id), ...(m.hinge_rules ?? []).map((x) => x.id)];
}

/** Renames a hinge property or rule id across frames, areas, and area sections. */
function renameHingeRefs(model: Model, oldId: Id, newId: Id) {
  for (const f of model.frames) {
    if (!f.hinges) continue;
    for (const h of f.hinges) if (h.property === oldId) h.property = newId;
  }
  for (const a of model.areas) {
    if (!a.hinges) continue;
    for (const h of a.hinges) if (h.property === oldId) h.property = newId;
  }
  for (const s of model.area_sections) {
    if (!s.hinges) continue;
    for (const h of s.hinges) if (h.property === oldId) h.property = newId;
  }
}

/** Objects referencing a hinge definition or rule id (for delete guard). */
function hingeRefUsers(m: Model, id: Id): Id[] {
  const frames = m.frames.filter((f) => f.hinges?.some((h) => h.property === id)).map((f) => f.id);
  const areas = m.areas.filter((a) => a.hinges?.some((h) => h.property === id)).map((a) => a.id);
  const secs = m.area_sections.filter((s) => s.hinges?.some((h) => h.property === id)).map((s) => s.id);
  return [...frames, ...areas, ...secs];
}

/** Adds or edits a hinge library definition (`oldId` null: a new one); renaming updates all assignments. */
export function upsertHingeProperty(m: Model, oldId: Id | null, p: HingeProperty, migrated?: MigratedWalls): Model {
  const baseModel = migrated && hasLegacyWalls(m) ? applyMigratedWalls(m, migrated) : m;
  const id = p.id.trim();
  checkNewId(allHingeLibraryIds(baseModel), oldId, id, "hingeProperty");

  const kind = effectiveHingeKind(p);
  const behaviour = p.behaviour ?? "backbone";

  if (kind === "p-m-m") throw new EditError("err.hingeNotBuilt", { what: `p-m-m ${behaviour}` });
  if (kind === "fiber-frame" && behaviour === "capacity") {
    throw new EditError("err.hingeNotBuilt", { what: "fiber-frame capacity" });
  }
  if (kind === "fiber-wall" && behaviour === "capacity") {
    throw new EditError("err.hingeNotBuilt", { what: "fiber-wall capacity" });
  }

  const model = clone(baseModel);
  const list = model.hinge_properties ?? [];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  const prev = i >= 0 ? list[i] : undefined;

  let clean: HingeProperty;

  if (kind === "fiber-frame") {
    if (!(typeof p.length === "number" && Number.isFinite(p.length) && p.length > 0)) {
      throw new EditError("err.hingeFfLength");
    }
    const rawActions = p.actions ?? [];
    if (rawActions.length > 0) {
      const seen = new Set<string>();
      for (const a of rawActions) {
        if (a !== "P" && a !== "M2" && a !== "M3") throw new EditError("err.hingeFfActions");
        if (seen.has(a)) throw new EditError("err.hingeFfActions");
        seen.add(a);
      }
      if (!seen.has("P") || (!seen.has("M2") && !seen.has("M3"))) {
        throw new EditError("err.hingeFfActions");
      }
    }
    const sec = p.section;
    const hasRect = !!sec?.rectangle;
    const hasFibs = (sec?.fibers?.length ?? 0) > 0;
    if (!sec || (!hasRect && !hasFibs) || (hasRect && hasFibs)) {
      throw new EditError("err.hingeFfSection");
    }
    clean = { ...(prev ?? {}), id, type: "fiber-frame", length: p.length };
    if (rawActions.length > 0) clean.actions = [...rawActions];
    else delete clean.actions;
    if (hasRect) {
      const rect = sec.rectangle!;
      if (!(Number.isFinite(rect.b) && rect.b > 0 && Number.isFinite(rect.h) && rect.h > 0)) {
        throw new EditError("err.hingeFfRectDims");
      }
      if (!rect.concrete?.trim() || !rect.steel?.trim()) {
        throw new EditError("err.hingeMaterialsRequired");
      }
      if (!(Number.isFinite(rect.cover) && rect.cover >= 0 && 2 * rect.cover < Math.min(rect.b, rect.h))) {
        throw new EditError("err.hingeFfCover");
      }
      if (
        !rect.bars ||
        !(Number.isFinite(rect.bars.area) && rect.bars.area > 0) ||
        !(Number.isInteger(rect.bars.count?.[0]) && rect.bars.count[0] >= 2) ||
        !(Number.isInteger(rect.bars.count?.[1]) && rect.bars.count[1] >= 2)
      ) {
        throw new EditError("err.hingeFfBars");
      }
      if (
        rect.fibers !== undefined &&
        (!(Number.isInteger(rect.fibers[0]) && rect.fibers[0] >= 1) || !(Number.isInteger(rect.fibers[1]) && rect.fibers[1] >= 1))
      ) {
        throw new EditError("err.hingeFfFibersGrid");
      }
      clean.section = {
        rectangle: {
          b: rect.b,
          h: rect.h,
          concrete: rect.concrete.trim(),
          steel: rect.steel.trim(),
          cover: rect.cover,
          bars: { area: rect.bars.area, count: [rect.bars.count[0], rect.bars.count[1]] },
          ...(rect.fibers ? { fibers: [rect.fibers[0], rect.fibers[1]] } : {}),
          ...(rect.bars_out_of_concrete !== undefined ? { bars_out_of_concrete: rect.bars_out_of_concrete } : {}),
        },
      };
    } else {
      for (const f of sec.fibers!) {
        if (!Number.isFinite(f.y) || !Number.isFinite(f.z) || !(Number.isFinite(f.area) && f.area > 0) || !f.material.trim()) {
          throw new EditError("err.hingeFiberInvalid");
        }
      }
      clean.section = {
        fibers: sec.fibers!.map((f) => ({ y: f.y, z: f.z, area: f.area, material: f.material.trim() })),
      };
    }
    delete clean.behaviour;
    delete clean.direction;
    delete clean.relative;
    delete clean.yield;
    delete clean.points;
    delete clean.negative;
    delete clean.beyond_last;
    delete clean.hysteresis;
    delete clean.pivot;
    delete clean.negative_limit;
    delete clean.limits;
    delete clean.capacity;
    delete clean.over;
    delete clean.horizontal;
    delete clean.layout;
    delete clean.thickness;
    delete clean.vertical;
    delete clean.strips;
    delete clean.concrete;
    delete clean.steel;
    delete clean.bars_out_of_concrete;
    delete clean.width;
    delete clean.fibers;
  } else if (kind === "fiber-wall") {
    const layout = p.layout ?? "even";
    clean = { ...(prev ?? {}), id, type: "fiber-wall", layout };
    delete clean.behaviour;
    delete clean.direction;
    delete clean.relative;
    delete clean.yield;
    delete clean.points;
    delete clean.negative;
    delete clean.beyond_last;
    delete clean.hysteresis;
    delete clean.pivot;
    delete clean.negative_limit;
    delete clean.limits;
    delete clean.capacity;
    delete clean.over;
    delete clean.horizontal;

    if (layout === "listed") {
      if (!(typeof p.width === "number" && Number.isFinite(p.width) && p.width > 0)) {
        throw new EditError("err.hingeWidthPositive");
      }
      if (!p.fibers || p.fibers.length === 0) throw new EditError("err.hingeFibersEmpty");
      for (const f of p.fibers) {
        if (!Number.isFinite(f.x) || !(Number.isFinite(f.area) && f.area > 0) || !f.material.trim()) {
          throw new EditError("err.hingeFiberInvalid");
        }
      }
      clean.width = p.width;
      clean.fibers = p.fibers.map((f) => ({ x: f.x, area: f.area, material: f.material.trim() }));
      delete clean.thickness;
      delete clean.vertical;
      delete clean.strips;
      delete clean.concrete;
      delete clean.steel;
      delete clean.bars_out_of_concrete;
    } else {
      if (p.thickness !== undefined && !(Number.isFinite(p.thickness) && p.thickness > 0)) {
        throw new EditError("err.hingeThicknessPositive");
      }
      if (!(typeof p.vertical === "number" && Number.isFinite(p.vertical) && p.vertical > 0 && p.vertical < 1)) {
        throw new EditError("err.hingeVerticalRange");
      }
      const nc = p.strips?.concrete ?? 7;
      const ns = p.strips?.steel ?? 6;
      if (!(Number.isInteger(nc) && nc >= 2 && Number.isInteger(ns) && ns >= 1)) {
        throw new EditError("err.hingeStripsInvalid");
      }
      if (!p.concrete?.trim() || !p.steel?.trim()) throw new EditError("err.hingeMaterialsRequired");
      if (p.thickness !== undefined) clean.thickness = p.thickness;
      else delete clean.thickness;
      clean.vertical = p.vertical;
      clean.strips = { concrete: nc, steel: ns };
      clean.concrete = p.concrete.trim();
      clean.steel = p.steel.trim();
      clean.bars_out_of_concrete = p.bars_out_of_concrete ?? true;
      delete clean.width;
      delete clean.fibers;
    }
  } else if (behaviour === "capacity") {
    const dir = p.direction ?? "V2";
    if (isRuleSource(p.capacity)) {
      throw new EditError("err.hingeSourceNotBuilt", { source: p.capacity.from });
    }
    const hasCap = p.capacity !== undefined;
    if (hasCap && !(typeof p.capacity === "number" && Number.isFinite(p.capacity) && p.capacity > 0)) {
      throw new EditError("err.hingeCapacityPositive");
    }
    if (p.horizontal !== undefined && !(Number.isFinite(p.horizontal) && p.horizontal >= 0 && p.horizontal < 1)) {
      throw new EditError("err.hingeHorizontalRange");
    }
    if (!hasCap && p.horizontal === undefined) {
      throw new EditError("err.hingeCapacityPositive");
    }
    clean = {
      ...(prev ?? {}),
      id,
      type: "single",
      behaviour: "capacity",
      direction: dir,
      ...(hasCap ? { capacity: p.capacity } : {}),
    };
    if (!hasCap) delete clean.capacity;
    if (p.over === "pier") clean.over = "pier";
    else delete clean.over;
    if (p.horizontal !== undefined) clean.horizontal = p.horizontal;
    else delete clean.horizontal;
    delete clean.relative;
    delete clean.yield;
    delete clean.points;
    delete clean.negative;
    delete clean.beyond_last;
    delete clean.hysteresis;
    delete clean.pivot;
    delete clean.negative_limit;
    delete clean.limits;
    delete clean.layout;
    delete clean.thickness;
    delete clean.vertical;
    delete clean.strips;
    delete clean.concrete;
    delete clean.steel;
    delete clean.bars_out_of_concrete;
    delete clean.width;
    delete clean.fibers;
  } else {
    // Single-DOF backbone (a4's hinge + F4 isotropic + F6 negative_limit).
    const dir = p.direction ?? "M3";
    const pts = p.points ?? [];
    if (!validateHingeSide(pts)) throw new EditError("err.hingePoints");
    if (p.negative !== undefined && !validateHingeSide(p.negative, true)) throw new EditError("err.hingePoints");

    clean = {
      ...(prev ?? {}),
      id,
      type: p.type ?? hingeTypeOf(dir),
      direction: dir,
      points: pts.map(([d, f], idx) => [idx === 0 ? 0 : d, f]),
    };
    delete clean.behaviour;
    delete clean.capacity;
    delete clean.over;
    delete clean.horizontal;
    delete clean.layout;
    delete clean.thickness;
    delete clean.vertical;
    delete clean.strips;
    delete clean.concrete;
    delete clean.steel;
    delete clean.bars_out_of_concrete;
    delete clean.width;
    delete clean.fibers;

    if (p.relative) {
      const rel: NonNullable<HingeProperty["relative"]> = {};
      if (p.relative.moment || p.relative.force) rel.moment = true;
      if (p.relative.rotation || p.relative.deformation) rel.rotation = true;
      if (rel.moment || rel.rotation) clean.relative = rel;
      else delete clean.relative;
    } else {
      delete clean.relative;
    }

    if (p.yield) {
      const ym = yieldForceOf(p.yield);
      const yr = yieldDeformOf(p.yield);
      const y: HingeYield = {};
      if (ym !== undefined) {
        if (!(Number.isFinite(ym) && ym > 0)) throw new EditError("err.hingeYieldPositive");
        y.moment = ym;
      }
      if (yr !== undefined) {
        if (!(Number.isFinite(yr) && yr > 0)) throw new EditError("err.hingeYieldPositive");
        y.rotation = yr;
      }
      if (y.moment !== undefined || y.rotation !== undefined) clean.yield = y;
      else delete clean.yield;
    } else {
      delete clean.yield;
    }

    if (p.negative) {
      clean.negative = p.negative.map(([d, f], idx) => [idx === 0 ? 0 : Math.abs(d), Math.abs(f)]);
    } else {
      delete clean.negative;
    }

    if (p.beyond_last === "zero") clean.beyond_last = "zero";
    else delete clean.beyond_last;

    const hys: Hysteresis =
      p.hysteresis === "takeda" || p.hysteresis === "isotropic" || p.hysteresis === "pivot" ? p.hysteresis : "kinematic";
    clean.hysteresis = hys;
    if (hys === "pivot") clean.pivot = cleanPivot(p.pivot);
    else delete clean.pivot;

    if (p.negative_limit !== undefined) {
      if (dir !== "M2" && dir !== "M3") throw new EditError("err.hingeNegLimitDir");
      const { ratio, relative_length } = p.negative_limit;
      if (!(Number.isFinite(ratio) && ratio > 0)) throw new EditError("err.hingeNegLimitRatio");
      if (relative_length !== undefined && !(Number.isFinite(relative_length) && relative_length > 0 && relative_length <= 1)) {
        throw new EditError("err.hingeNegLimitRelLen");
      }
      clean.negative_limit = relative_length !== undefined ? { ratio, relative_length } : { ratio };
    } else {
      delete clean.negative_limit;
    }

    if ("limits" in p) {
      const lim = cleanLimits(p.limits);
      if (lim) clean.limits = lim;
      else delete clean.limits;
    }
  }

  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.hinge_properties = list;
  if (oldId !== null && oldId !== id) renameHingeRefs(model, oldId, id);

  if (oldId !== null && isSingleKind(kind) && behaviour === "backbone") {
    const byId = new Map<Id, HingeProperty>(list.map((x) => [x.id, x]));
    const needYieldFrames: Id[] = [];
    const releasedFrames: Id[] = [];
    const dir = clean.direction!;
    for (const f of model.frames) {
      const hs = f.hinges;
      if (!hs?.some((h) => h.property === id)) continue;
      for (const h of hs) {
        if (h.property !== id) continue;
        if (
          (isHingeRelForce(clean) && effectiveYieldForce(clean, h.yield) === undefined) ||
          (isHingeRelDeform(clean) && effectiveYieldDeform(clean, h.yield) === undefined)
        ) {
          if (!needYieldFrames.includes(f.id)) needYieldFrames.push(f.id);
        }
        const at = h.at ?? 0;
        if (
          (at <= 1e-12 && f.releases?.i?.includes(dir)) ||
          (at >= 1 - 1e-12 && f.releases?.j?.includes(dir))
        ) {
          if (!releasedFrames.includes(f.id)) releasedFrames.push(f.id);
        }
      }
      for (let a = 0; a < hs.length; a++) {
        const pa = byId.get(hs[a].property);
        if (!pa || !isSingleKind(pa.type) || pa.behaviour === "capacity") continue;
        for (let b = a + 1; b < hs.length; b++) {
          const pb = byId.get(hs[b].property);
          if (!pb || !isSingleKind(pb.type) || pb.behaviour === "capacity") continue;
          if (pa.direction === pb.direction && Math.abs((hs[a].at ?? 0) - (hs[b].at ?? 0)) <= 1e-9) {
            throw new EditError("err.hingeDuplicate", { frame: f.id, dir: pa.direction!, at: String(hs[a].at ?? 0) });
          }
        }
      }
    }
    if (needYieldFrames.length > 0) {
      throw new EditError("err.hingeNeedYield", { id: clean.id, frame: needYieldFrames.join(", ") });
    }
    if (releasedFrames.length > 0) {
      throw new EditError("err.hingeReleased", { id: releasedFrames.join(", "), dir });
    }
  }
  return model;
}

/** Deletes a hinge definition that no frame, area, or area section uses. */
export function deleteHingeProperty(m: Model, id: Id): Model {
  const users = hingeRefUsers(m, id);
  if (users.length) throw new EditError("df.hpInUse", { ids: users.join(", ") });
  const model = clone(m);
  model.hinge_properties = (model.hinge_properties ?? []).filter((p) => p.id !== id);
  if (!model.hinge_properties.length) delete model.hinge_properties;
  return model;
}

/** Adds or edits a hinge library rule (`hinge_rules`). */
export function upsertHingeRule(m: Model, oldId: Id | null, r: HingeRule, migrated?: MigratedWalls): Model {
  const baseModel = migrated && hasLegacyWalls(m) ? applyMigratedWalls(m, migrated) : m;
  const id = r.id.trim();
  checkNewId(allHingeLibraryIds(baseModel), oldId, id, "hingeRule");

  const behaviour = r.behaviour ?? "backbone";
  if (r.type === "p-m-m") throw new EditError("err.hingeNotBuilt", { what: `p-m-m ${behaviour}` });
  if (r.type === "fiber-frame" && behaviour === "capacity") {
    throw new EditError("err.hingeNotBuilt", { what: "fiber-frame capacity" });
  }
  if (isSingleKind(r.type) && behaviour === "backbone") {
    throw new EditError("err.hingeNotBuilt", { what: "single backbone rule" });
  }
  if (r.type === "fiber-wall" && behaviour === "capacity") {
    throw new EditError("err.hingeNotBuilt", { what: "fiber-wall capacity" });
  }
  if (isSingleKind(r.type) && behaviour === "capacity") {
    if (isRuleSource(r.capacity)) throw new EditError("err.hingeSourceNotBuilt", { source: r.capacity.from });
    throw new EditError("err.hingeNotBuilt", { what: "single capacity rule" });
  }

  if (r.type === "fiber-frame") {
    if (!(typeof r.length === "number" && Number.isFinite(r.length) && r.length > 0)) {
      throw new EditError("err.hingeFfLength");
    }
    const rawActions = r.actions ?? [];
    if (rawActions.length > 0) {
      const seen = new Set<string>();
      for (const a of rawActions) {
        if (a !== "P" && a !== "M2" && a !== "M3") throw new EditError("err.hingeFfActions");
        if (seen.has(a)) throw new EditError("err.hingeFfActions");
        seen.add(a);
      }
      if (!seen.has("P") || (!seen.has("M2") && !seen.has("M3"))) {
        throw new EditError("err.hingeFfActions");
      }
    }
    const sec = r.section;
    if (sec?.fibers?.length) throw new EditError("err.hingeNotBuilt", { what: "fiber-frame listed rule" });
    const rr = sec?.rectangle;
    if (!rr) throw new EditError("err.hingeFfSection");
    if (isRuleSource(rr.b) && rr.b.from !== "section") throw new EditError("err.hingeSourceNotBuilt", { source: rr.b.from });
    if (!isRuleSource(rr.b) && rr.b !== undefined && !(Number.isFinite(rr.b) && rr.b > 0)) throw new EditError("err.hingeFfRectDims");
    if (isRuleSource(rr.h) && rr.h.from !== "section") throw new EditError("err.hingeSourceNotBuilt", { source: rr.h.from });
    if (!isRuleSource(rr.h) && rr.h !== undefined && !(Number.isFinite(rr.h) && rr.h > 0)) throw new EditError("err.hingeFfRectDims");
    if (isRuleSource(rr.concrete) && rr.concrete.from !== "section") throw new EditError("err.hingeSourceNotBuilt", { source: rr.concrete.from });
    if (!isRuleSource(rr.concrete) && rr.concrete !== undefined && !rr.concrete.trim()) throw new EditError("err.hingeMaterialsRequired");
    if (isRuleSource(rr.steel)) throw new EditError("err.hingeSourceNotBuilt", { source: rr.steel.from });
    if (typeof rr.steel !== "string" || !rr.steel.trim()) throw new EditError("err.hingeMaterialsRequired");
    if (!(typeof rr.cover === "number" && Number.isFinite(rr.cover) && rr.cover >= 0)) throw new EditError("err.hingeFfCover");
    if (
      !rr.bars ||
      !(Number.isFinite(rr.bars.area) && rr.bars.area > 0) ||
      !(Number.isInteger(rr.bars.count?.[0]) && rr.bars.count[0] >= 2) ||
      !(Number.isInteger(rr.bars.count?.[1]) && rr.bars.count[1] >= 2)
    ) {
      throw new EditError("err.hingeFfBars");
    }
    if (
      rr.fibers !== undefined &&
      (!(Number.isInteger(rr.fibers[0]) && rr.fibers[0] >= 1) || !(Number.isInteger(rr.fibers[1]) && rr.fibers[1] >= 1))
    ) {
      throw new EditError("err.hingeFfFibersGrid");
    }
    const model = clone(baseModel);
    const list = model.hinge_rules ?? [];
    const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
    const prev = i >= 0 ? list[i] : undefined;
    const clean: HingeRule = {
      ...(prev ?? {}),
      id,
      type: "fiber-frame",
      length: r.length,
      section: {
        rectangle: {
          b: rr.b ?? { from: "section" },
          h: rr.h ?? { from: "section" },
          concrete: rr.concrete ?? { from: "section" },
          steel: rr.steel.trim(),
          cover: rr.cover,
          bars: { area: rr.bars.area, count: [rr.bars.count[0], rr.bars.count[1]] },
          ...(rr.fibers ? { fibers: [rr.fibers[0], rr.fibers[1]] } : {}),
          ...(rr.bars_out_of_concrete !== undefined ? { bars_out_of_concrete: rr.bars_out_of_concrete } : {}),
        },
      },
    };
    if (rawActions.length > 0) clean.actions = [...rawActions];
    else delete clean.actions;
    delete clean.behaviour;
    delete clean.direction;
    delete clean.layout;
    delete clean.thickness;
    delete clean.vertical;
    delete clean.strips;
    delete clean.concrete;
    delete clean.steel;
    delete clean.bars_out_of_concrete;
    if (i >= 0) list[i] = clean;
    else list.push(clean);
    model.hinge_rules = list;
    if (oldId !== null && oldId !== id) renameHingeRefs(model, oldId, id);
    return model;
  }

  // fiber-wall even rule
  if (r.layout === "listed") throw new EditError("err.hingeNotBuilt", { what: "fiber-wall listed rule" });
  if (isRuleSource(r.thickness) && r.thickness.from !== "section") {
    throw new EditError("err.hingeSourceNotBuilt", { source: r.thickness.from });
  }
  if (!isRuleSource(r.thickness) && r.thickness !== undefined && !(Number.isFinite(r.thickness) && r.thickness > 0)) {
    throw new EditError("err.hingeThicknessPositive");
  }
  if (isRuleSource(r.vertical)) throw new EditError("err.hingeSourceNotBuilt", { source: r.vertical.from });
  if (!(typeof r.vertical === "number" && Number.isFinite(r.vertical) && r.vertical > 0 && r.vertical < 1)) {
    throw new EditError("err.hingeVerticalRange");
  }
  if (isRuleSource(r.concrete) && r.concrete.from !== "section") {
    throw new EditError("err.hingeSourceNotBuilt", { source: r.concrete.from });
  }
  if (isRuleSource(r.steel)) throw new EditError("err.hingeSourceNotBuilt", { source: r.steel.from });
  if (typeof r.steel !== "string" || !r.steel.trim()) throw new EditError("err.hingeMaterialsRequired");
  if (!isRuleSource(r.concrete) && r.concrete !== undefined && !r.concrete.trim()) {
    throw new EditError("err.hingeMaterialsRequired");
  }
  const nc = r.strips?.concrete ?? 7;
  const ns = r.strips?.steel ?? 6;
  if (!(Number.isInteger(nc) && nc >= 2 && Number.isInteger(ns) && ns >= 1)) {
    throw new EditError("err.hingeStripsInvalid");
  }

  const model = clone(baseModel);
  const list = model.hinge_rules ?? [];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  const prev = i >= 0 ? list[i] : undefined;
  const clean: HingeRule = {
    ...(prev ?? {}),
    id,
    type: "fiber-wall",
    layout: "even",
    thickness: r.thickness ?? { from: "section" },
    vertical: r.vertical,
    strips: { concrete: nc, steel: ns },
    concrete: r.concrete ?? { from: "section" },
    steel: r.steel.trim(),
    bars_out_of_concrete: r.bars_out_of_concrete ?? true,
  };
  delete clean.behaviour;

  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.hinge_rules = list;
  if (oldId !== null && oldId !== id) renameHingeRefs(model, oldId, id);
  return model;
}

/** Deletes a hinge rule that no area, area section, or frame uses. */
export function deleteHingeRule(m: Model, id: Id, migrated?: MigratedWalls): Model {
  const baseModel = migrated && hasLegacyWalls(m) ? applyMigratedWalls(m, migrated) : m;
  const users = hingeRefUsers(baseModel, id);
  if (users.length) throw new EditError("df.hpInUse", { ids: users.join(", ") });
  const model = clone(baseModel);
  model.hinge_rules = (model.hinge_rules ?? []).filter((r) => r.id !== id);
  if (!model.hinge_rules.length) delete model.hinge_rules;
  return model;
}

/**
 * Copies a generated hinge entry as a new editable user definition (`hinge_properties`) and points
 * the chosen areas to it (copy as editable).
 */
export function copyGeneratedHinge(m: Model, gen: GeneratedHinge, newId: Id, targetAreas: Id[], migrated?: MigratedWalls): Model {
  const id = newId.trim();
  const def: HingeProperty = { ...structuredClone(gen.definition), id };
  const model = upsertHingeProperty(m, null, def, migrated);
  if (targetAreas.length > 0) {
    const picked = new Set(targetAreas);
    const secMap = new Map(model.area_sections.map((s) => [s.id, s]));
    for (const a of model.areas) {
      if (!picked.has(a.id)) continue;
      const eff = effectiveAreaHinges(a, secMap.get(a.section));
      a.hinges = eff.map((h) => (h.property === gen.rule ? { ...h, property: id } : { ...h }));
    }
  }
  return model;
}
