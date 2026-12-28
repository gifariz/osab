import { effectiveYieldDeform, effectiveYieldForce, isHingeRelDeform, isHingeRelForce, yieldDeformOf, yieldForceOf } from "../hingeLaws";
import {
  applyMigratedWalls,
  claimedActions,
  dampsHingeSegments,
  effectiveHingeKind,
  findHingeEntry,
  frameHasFiberAndMomentHinges,
  hasLegacyWalls,
  isCapacityEntry,
  isSingleKind,
  isWallAction,
  type HingeEntryRef,
  type MigratedWalls,
} from "../hingeLibrary";
import { message, type Message } from "../messages";
import { dist, pos } from "../geometry";
import { modifierProblem, withModifiers } from "../modifiers";
import { FRAME_MODIFIERS, RELEASES } from "../types";
import type { AreaHinge, AreaModifiers, EndOffsets, Frame, FrameHinge, FrameModifier, FrameModifiers, HingeProperty, HingeYield, Id, Model, Release, Releases } from "../types";
import { nodeById } from "./objects";
import { EditError, clone, compositeMaterial } from "./shared";

/** Mutates `model` in place to assign frame properties. */
export function assignFrameInPlace(
  model: Model,
  frames: Id[],
  patch: Partial<Pick<Frame, "section" | "material" | "type" | "angle">>,
): void {
  const set = new Set(frames);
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
}

export function assignFrame(
  m: Model,
  frames: Id[],
  patch: Partial<Pick<Frame, "section" | "material" | "type" | "angle">>,
): Model {
  const model = clone(m);
  assignFrameInPlace(model, frames, patch);
  return model;
}

/** Refuses modifier values the solver would refuse (stiffness factors > 0, mass and weight >= 0). */
export function checkModifiers(kind: "frame" | "area", mods: FrameModifiers | AreaModifiers | undefined) {
  const bad = modifierProblem(kind, mods);
  if (bad) throw new EditError(bad.zeroAllowed ? "err.modifierZero" : "err.modifierPositive", { name: bad.name });
}

/**
 * Sets property modifiers of frame objects (Assign > Frame Assignments > Property Modifiers): the given values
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

/**
 * Assigns frame hinges to the selected frames (Assign > Frame > Frame Hinges), replacing theirs.
 * Skips trusses and null frames (returning their ids in `skipped`); refuses invalid rows or hinges at a released end.
 */
export function setFrameHinges(m: Model, frames: Id[], hinges: FrameHinge[]): { model: Model; skipped: Id[] } {
  const set = new Set(frames);
  const targetIds = m.frames.filter((e) => set.has(e.id) && e.type !== "truss" && !!e.section).map((e) => e.id);
  const frameLabel = (targetIds.length ? targetIds : frames).join(", ");
  const cleaned: FrameHinge[] = [];
  const entries: HingeEntryRef[] = [];
  for (let i = 0; i < hinges.length; i++) {
    const h = hinges[i];
    const entry = findHingeEntry(m, h.property);
    if (!entry) throw new EditError("err.hingePropertyUnknown", { id: h.property });
    const kind = effectiveHingeKind(entry.item);
    const isSingle = entry.source === "property" && isSingleKind(kind);
    const isFiberFrame = kind === "fiber-frame";
    if (!isSingle && !isFiberFrame) throw new EditError("err.hingeFrameOnlySingle", { id: entry.item.id });
    const cap = isCapacityEntry(entry.item);
    if (isFiberFrame && cap) throw new EditError("err.hingeNotBuilt", { what: "fiber-frame capacity" });
    const hasAt = h.at !== undefined && h.at !== null;
    if (cap) {
      if (hasAt && !(typeof h.at === "number" && Number.isFinite(h.at) && h.at >= 0 && h.at <= 1)) {
        throw new EditError("err.hingeAtRange");
      }
    } else if (!(typeof h.at === "number" && Number.isFinite(h.at) && h.at >= 0 && h.at <= 1)) {
      throw new EditError("err.hingeAtRange");
    }

    let cleanYield: HingeYield | undefined;
    if (isSingle && !cap) {
      const prop = entry.item as HingeProperty;
      const ym = yieldForceOf(h.yield);
      const yr = yieldDeformOf(h.yield);
      const y: HingeYield = {};
      if (ym !== undefined) {
        if (!(Number.isFinite(ym) && ym > 0)) throw new EditError("err.hingeYieldPositive");
        y.moment = ym;
      }
      if (yr !== undefined) {
        if (!(Number.isFinite(yr) && yr > 0)) throw new EditError("err.hingeYieldPositive");
        y.rotation = yr;
      }
      cleanYield = y.moment !== undefined || y.rotation !== undefined ? y : undefined;
      if (isHingeRelForce(prop) && effectiveYieldForce(prop, cleanYield) === undefined) {
        throw new EditError("err.hingeNeedYield", { id: prop.id, frame: frameLabel });
      }
      if (isHingeRelDeform(prop) && effectiveYieldDeform(prop, cleanYield) === undefined) {
        throw new EditError("err.hingeNeedYield", { id: prop.id, frame: frameLabel });
      }
    }

    const actions = claimedActions(entry.item);
    for (let j = 0; j < cleaned.length; j++) {
      const prevEntry = entries[j];
      const prevActions = claimedActions(prevEntry.item);
      const shared = actions.find((a) => prevActions.includes(a));
      if (!shared) continue;
      const prevCap = isCapacityEntry(prevEntry.item);
      if (cap !== prevCap) {
        throw new EditError("err.hingeConflict", { obj: frameLabel, a: prevEntry.item.id, b: entry.item.id, action: shared });
      }
      if (cap && prevCap) {
        const samePlace = cleaned[j].at === undefined || h.at === undefined || Math.abs(cleaned[j].at! - h.at!) <= 1e-9;
        if (samePlace) {
          throw new EditError("err.hingeConflict", { obj: frameLabel, a: prevEntry.item.id, b: entry.item.id, action: shared });
        }
      } else if (Math.abs((cleaned[j].at ?? 0) - (h.at ?? 0)) <= 1e-9) {
        throw new EditError("err.hingeDuplicate", { frame: frameLabel, dir: shared, at: String(h.at) });
      }
    }

    const row: FrameHinge = { property: entry.item.id };
    if (hasAt) row.at = h.at;
    if (cleanYield) row.yield = cleanYield;
    cleaned.push(row);
    entries.push(entry);
  }

  const nodeMap = new Map(m.nodes.map((n) => [n.id, n]));
  const hasDamp = dampsHingeSegments(m);
  const mixesFiberAndMoment = frameHasFiberAndMomentHinges(m, cleaned);

  const model = clone(m);
  const skipped: Id[] = [];
  for (const e of model.frames) {
    if (!set.has(e.id)) continue;
    if (e.type === "truss" || !e.section) {
      if (cleaned.length > 0) skipped.push(e.id);
      continue;
    }
    if (hasDamp && mixesFiberAndMoment) {
      throw new EditError("err.hingeDampFiberAndMoment", { id: e.id });
    }
    const monitored = (model.monitors ?? []).filter((mon) => mon.frame === e.id && mon.hinge !== undefined);
    if (monitored.length > 0) {
      const broken: Id[] = [];
      for (const mon of monitored) {
        const idx = mon.hinge!;
        const prev = e.hinges?.[idx];
        const next = cleaned[idx];
        const sameAt =
          (prev?.at === undefined && next?.at === undefined) ||
          (prev?.at !== undefined && next?.at !== undefined && Math.abs(next.at - prev.at) <= 1e-9);
        if (!prev || !next || next.property !== prev.property || !sameAt) {
          broken.push(mon.id);
        }
      }
      if (broken.length > 0) {
        throw new EditError("err.hingeMonitored", { id: e.id, list: broken.join(", ") });
      }
    }
    for (let i = 0; i < cleaned.length; i++) {
      if (isCapacityEntry(entries[i].item)) continue;
      const at = cleaned[i].at ?? 0;
      for (const dir of claimedActions(entries[i].item)) {
        if (at <= 1e-12 && e.releases?.i?.includes(dir)) {
          throw new EditError("err.hingeReleased", { id: e.id, dir });
        }
        if (at >= 1 - 1e-12 && e.releases?.j?.includes(dir)) {
          throw new EditError("err.hingeReleased", { id: e.id, dir });
        }
      }
    }
    // Fiber-frame clear length and non-overlapping removed-length checks (mirrors mesh/src/build/hinges.rs).
    const ni = nodeMap.get(e.nodes[0]);
    const nj = nodeMap.get(e.nodes[1]);
    if (ni && nj) {
      const len = Math.hypot(nj.x - ni.x, nj.y - ni.y, nj.z - ni.z);
      const offI = e.end_offsets && typeof e.end_offsets === "object" ? e.end_offsets.i : 0;
      const offJ = e.end_offsets && typeof e.end_offsets === "object" ? e.end_offsets.j : 0;
      const clear = Math.max(0, len - offI - offJ);
      const sA = offI;
      const sB = len - offJ;
      let totalLp = 0;
      const intervals: { lo: number; hi: number; id: Id }[] = [];
      for (let i = 0; i < cleaned.length; i++) {
        if (effectiveHingeKind(entries[i].item) !== "fiber-frame") continue;
        const lp = entries[i].item.length ?? 0;
        totalLp += lp;
        const sAlong = offI + (cleaned[i].at ?? 0) * clear;
        const clampedLp = Math.min(lp, clear);
        let lo = sAlong - 0.5 * clampedLp;
        let hi = sAlong + 0.5 * clampedLp;
        if (lo < sA) {
          lo = sA;
          hi = Math.min(sA + clampedLp, sB);
        } else if (hi > sB) {
          hi = sB;
          lo = Math.max(sB - clampedLp, sA);
        }
        intervals.push({ lo, hi, id: entries[i].item.id });
      }
      if (intervals.length > 0) {
        if (totalLp > clear + 1e-9 * Math.max(clear, 1)) {
          throw new EditError("err.hingeFfExceedsClear", { id: e.id, total: String(totalLp), clear: String(clear) });
        }
        intervals.sort((a, b) => a.lo - b.lo);
        for (let k = 0; k + 1 < intervals.length; k++) {
          if (intervals[k + 1].lo < intervals[k].hi - 1e-6) {
            throw new EditError("err.hingeFfOverlap", { id: e.id, a: intervals[k].id, b: intervals[k + 1].id });
          }
        }
      }
    }
    if (cleaned.length > 0) e.hinges = structuredClone(cleaned);
    else delete e.hinges;
  }
  return { model, skipped };
}

/**
 * Assigns hinge library entries (definitions or rules) to selected wall areas (Assign > Area > Area Hinges).
 * Converts legacy `wall_reinforcement` to library form first when `migrated` is provided.
 */
export function setAreaHinges(m: Model, areas: Id[], hinges: AreaHinge[], migrated?: MigratedWalls): Model {
  const baseModel = migrated && hasLegacyWalls(m) ? applyMigratedWalls(m, migrated) : m;
  const set = new Set(areas);
  const areaLabel = areas.join(", ");
  const cleaned: AreaHinge[] = [];
  const actionsSeen: { action: string; prop: Id }[] = [];

  for (const h of hinges) {
    const entry = findHingeEntry(baseModel, h.property);
    if (!entry) throw new EditError("err.hingePropertyUnknown", { id: h.property });
    const item = entry.item;
    const kind = item.type ?? "single";
    if (isSingleKind(kind) && !isCapacityEntry(item)) {
      throw new EditError("err.hingeNotBuilt", { what: "wall backbone" });
    }
    const actions = claimedActions(item);
    for (const act of actions) {
      if (!isWallAction(act)) throw new EditError("err.hingeWallAction", { id: item.id, dir: act });
      const prev = actionsSeen.find((x) => x.action === act);
      if (prev) {
        throw new EditError("err.hingeConflict", { obj: areaLabel, a: prev.prop, b: item.id, action: act });
      }
      actionsSeen.push({ action: act, prop: item.id });
    }
    const row: AreaHinge = { property: item.id };
    if (h.at === "top" || h.at === "bottom") row.at = h.at;
    cleaned.push(row);
  }

  const model = clone(baseModel);
  const secMap = new Map(model.area_sections.map((s) => [s.id, s]));
  for (const a of model.areas) {
    if (!set.has(a.id)) continue;
    if (cleaned.length > 0) {
      if (a.wall_reinforcement || secMap.get(a.section)?.wall_reinforcement) {
        throw new EditError("err.hingeWallReinfConflict", { id: a.id });
      }
      a.hinges = structuredClone(cleaned);
    } else {
      delete a.hinges;
    }
  }
  return model;
}
