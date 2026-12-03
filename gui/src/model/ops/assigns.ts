import { message, type Message } from "../messages";
import { dist, pos } from "../geometry";
import { modifierProblem, withModifiers } from "../modifiers";
import { FRAME_MODIFIERS, RELEASES } from "../types";
import type { AreaModifiers, EndOffsets, Frame, FrameModifier, FrameModifiers, Id, Model, Release, Releases } from "../types";
import { nodeById } from "./objects";
import { EditError, clone, compositeMaterial } from "./shared";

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
    else if (e.section && !e.material) throw new EditError("err.frameMaterial", { id: e.id });
    if (patch.type !== undefined) e.type = patch.type;
    if (e.type === "truss") delete e.releases; // a truss is pinned already
    if (patch.angle !== undefined) {
      if (patch.angle) e.angle = patch.angle;
      else delete e.angle;
    }
    const varying = model.sections.find((s) => s.id === e.section)?.nonprismatic;
    if (varying && e.type === "truss") throw new EditError("err.npTrussFrame", { id: e.id, section: e.section });
    if (patch.section !== undefined && !varying) delete e.nonprismatic_part;
  }
  return model;
}

/** Refuses modifier values the solver would refuse (stiffness factors > 0, mass and weight >= 0). */
export function checkModifiers(kind: "frame" | "area", mods: FrameModifiers | AreaModifiers | undefined) {
  const bad = modifierProblem(kind, mods);
  if (bad) throw new EditError(bad.zeroAllowed ? "err.modifierZero" : "err.modifierPositive", { name: bad.name });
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
export function releaseProblem(rel: Releases | undefined): Message | null {
  const at = (end: "i" | "j", r: Release) => !!rel?.[end]?.includes(r);
  const both = (r: Release) => at("i", r) && at("j", r);
  for (const r of ["P", "V2", "V3", "T"] as const) if (both(r)) return message("err.releaseBoth", { r });
  for (const [mom, shear] of [
    ["M3", "V2"],
    ["M2", "V3"],
  ] as const) {
    if (both(mom) && (at("i", shear) || at("j", shear))) return message("err.releaseShear", { m: mom, v: shear });
  }
  return null;
}

/**
 * Sets end length offsets and rigid-zone factor of frames (Assign > Frame End Length Offsets):
 * `offsets` "auto", given lengths or null (none). Given lengths must leave some clear length.
 */
export function setFrameOffsets(m: Model, frames: Id[], offsets: EndOffsets | null, rigidZone: number): Model {
  if (!(rigidZone >= 0 && rigidZone <= 1)) throw new EditError("err.rigidZone");
  if (offsets && offsets !== "auto" && !(offsets.i >= 0 && offsets.j >= 0)) throw new EditError("err.offsetNegative");
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (offsets && offsets !== "auto") {
      const [a, b] = e.nodes.map((n) => nodeById(model, n)!);
      if (offsets.i + offsets.j >= dist(pos(a), pos(b))) throw new EditError("err.offsetLong", { id: e.id });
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
  if (problem) throw new EditError(problem.key, problem.params);
  const set = new Set(frames);
  const model = clone(m);
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (rel && e.type === "truss") throw new EditError("err.releaseTruss", { id: e.id });
    if (rel) e.releases = structuredClone(rel);
    else delete e.releases;
  }
  return model;
}
