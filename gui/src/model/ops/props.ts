import { readBeamBars } from "../io/normalize";
import { STRENGTHS, guessMaterialType } from "../materials";
import { readModifiers } from "../modifiers";
import type { ShapeSpec } from "../sectionShapes";
import { FRAME_MODIFIERS, LINK_DIRS } from "../types";
import type { Id, LinkDir, LinkProperty, Material, Model, Nonprismatic, Section, SectionShape } from "../types";
import { checkModifiers } from "./assigns";
import { EditError, checkNewId, clone } from "./shared";

/**
 * A frame's part of a nonprismatic variation (`nonprismatic_part`) belongs to a nonprismatic section: on any other
 * section the analysis refuses it, so it goes.
 */
function dropStaleParts(model: Model) {
  const varying = new Set(model.sections.filter((s) => s.nonprismatic).map((s) => s.id));
  for (const e of model.frames) if (e.nonprismatic_part && !varying.has(e.section)) delete e.nonprismatic_part;
}

/** Adds or edits a material. Renaming updates the members that use it. */
export function upsertMaterial(m: Model, oldId: Id | null, mat: Material): Model {
  checkNewId(m.materials.map((x) => x.id), oldId, mat.id, "material");
  if (!(mat.E > 0)) throw new EditError("err.EPositive");
  if (!((mat.G ?? 0) > 0 || (mat.nu !== undefined && mat.nu > -1 && mat.nu < 0.5))) {
    throw new EditError("err.GorNu");
  }
  if (mat.weight !== undefined && !(Number.isFinite(mat.weight) && mat.weight >= 0)) throw new EditError("err.weightNegative");
  const type = mat.type ?? guessMaterialType(mat.E);
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined && !(Number.isFinite(mat[k]) && mat[k]! > 0)) throw new EditError("err.strengthPositive");
  const model = clone(m);
  // Only the strengths of its type are kept.
  const clean: Material = { id: mat.id, type, E: mat.E, ...(mat.G !== undefined ? { G: mat.G } : {}), ...(mat.nu !== undefined ? { nu: mat.nu } : {}), ...(mat.weight ? { weight: mat.weight } : {}) };
  for (const k of STRENGTHS[type]) if (mat[k] !== undefined) clean[k] = mat[k];
  if (type === "concrete" && mat.fr !== undefined) {
    if (!(Number.isFinite(mat.fr) && mat.fr > 0)) throw new EditError("err.strengthPositive");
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
  if (users) throw new EditError("err.materialUsed", { id, n: users });
  const areaUsers = m.area_sections.filter((a) => a.material === id || a.deck?.steel === id).length;
  if (areaUsers) throw new EditError("err.materialUsedAreas", { id, n: areaUsers });
  const model = clone(m);
  model.materials = model.materials.filter((x) => x.id !== id);
  return model;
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
  if (referrers.length && model.sections.find((x) => x.id === sec.id)?.I23) throw new EditError("err.referredI23", { id: sec.id, list: referrers.join(", ") });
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
  if (!np.segments.length) throw new EditError("err.npNoSegments");
  const segments = np.segments.map((g, k) => {
    const n = k + 1;
    for (const ref of [g.start, g.end]) {
      if (ref === id || ref === oldId) throw new EditError("err.npSelf", { n });
      const s = m.sections.find((x) => x.id === ref);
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
    const referrers = sectionReferrers(m, oldId).filter((x) => x !== oldId);
    if (referrers.length) throw new EditError("err.referredNonprismatic", { id: oldId, list: referrers.join(", ") });
    const trusses = m.frames.filter((e) => e.section === oldId && e.type === "truss").length;
    if (trusses) throw new EditError("err.npTruss", { id: oldId, n: trusses });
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
    if (!(sec[k] > 0)) throw new EditError("err.propPositive", { prop: k });
  }
  if ((sec.As2 ?? 0) < 0 || (sec.As3 ?? 0) < 0) throw new EditError("err.shearNegative");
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
    if (!(b.cover_top >= 0 && b.cover_bottom >= 0) || (b.top ?? 0) < 0 || (b.bottom ?? 0) < 0) throw new EditError("err.beamBars");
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
      if (id !== undefined && !m.materials.some((x) => x.id === id)) throw new EditError("err.unknownMaterial", { id });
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
  if (users) throw new EditError("err.sectionUsed", { id, n: users });
  const referrers = sectionReferrers(m, id).filter((x) => x !== id);
  if (referrers.length) throw new EditError("err.sectionInNonprismatic", { id, list: referrers.join(", ") });
  const model = clone(m);
  model.sections = model.sections.filter((x) => x.id !== id);
  if (model.gui?.sectionShapes) delete model.gui.sectionShapes[id];
  return model;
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
    if (fixed.has(d as LinkDir)) throw new EditError("err.linkFixedAndSpring", { dir: d });
    if (!(Number.isFinite(k) && (k as number) >= 0)) throw new EditError("err.linkStiffness");
  }
  for (const k of ["dj2", "dj3"] as const) if (p[k] !== undefined && !Number.isFinite(p[k])) throw new EditError("err.linkStiffness");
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
  if (users.length) throw new EditError("err.linkPropertyUsed", { id, list: users.slice(0, 5).join(", ") });
  const model = clone(m);
  model.link_properties = (model.link_properties ?? []).filter((p) => p.id !== id);
  if (!model.link_properties.length) delete model.link_properties;
  return model;
}
