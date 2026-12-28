// Pure hinge library lookups and types.
// Generated entries, names, sources, widths, and applied wall fibers come solely from the model crate
// via `backend.generatedHinges` and `backend.appliedWallHinge` (never recomputed in TypeScript).

import type {
  Area,
  AreaHinge,
  AreaSection,
  FrameHinge,
  HingeBehaviour,
  HingeDirection,
  HingeKind,
  HingeProperty,
  HingeRule,
  Id,
  Model,
  RayleighDamping,
  RuleSource,
  RuleValue,
} from "./types";

export interface GeneratedSource {
  field: string;
  value: string;
  from: string;
}

export interface GeneratedHinge {
  /** Shared display name, e.g. `"FW (t 0.2)"` in m or `"FW (t 200)"` in mm. */
  name: string;
  /** The rule id that generated this entry. */
  rule: Id;
  kind: HingeKind;
  behaviour: HingeBehaviour;
  /** Resolved typed definition (suitable for "copy as editable"). */
  definition: HingeProperty;
  /** Provenance of each sourced field (e.g. `"section W200"`). */
  sources: GeneratedSource[];
  /** Area (or frame) ids sharing this generated entry. */
  objects: Id[];
}

export interface HingeRefusal {
  property: Id;
  area?: Id;
  message: string;
}

/** Library-form rules and wall assignments computed by `Model::to_library_form()` for legacy `wall_reinforcement` models. */
export interface MigratedWalls {
  hinge_rules: HingeRule[];
  section_hinges: Record<Id, AreaHinge[]>;
  area_hinges: Record<Id, AreaHinge[]>;
}

export interface GeneratedHingesReply {
  generated: GeneratedHinge[];
  errors: HingeRefusal[];
  migrated?: MigratedWalls;
  /** Set when the backend call failed so Define > Hinges and Object Properties can display the error. */
  loadError?: string;
}

export const EMPTY_HINGE_LIBRARY: GeneratedHingesReply = {
  generated: [],
  errors: [],
};

export interface AppliedWallFiber {
  x: number;
  area: number;
  material: Id;
  steel: boolean;
}

export interface AppliedFiberWall {
  area: Id;
  property: Id;
  generated_name?: string;
  width: number;
  thickness: number;
  sources: GeneratedSource[];
  fibers: AppliedWallFiber[];
}

export type HingeEntryRef =
  | { source: "property"; item: HingeProperty }
  | { source: "rule"; item: HingeRule };

export function isRuleSource<T>(v: RuleValue<T> | undefined): v is RuleSource {
  return !!v && typeof v === "object" && "from" in v && typeof (v as RuleSource).from === "string";
}

export function effectiveHingeKind(p: Pick<HingeProperty, "type">): HingeKind {
  return p.type ?? "single";
}

export function isSingleKind(k: HingeKind | undefined): boolean {
  const eff = k ?? "single";
  return eff === "single" || eff === "moment-rotation" || eff === "force-deformation";
}

export function isCapacityEntry(e: Pick<HingeProperty | HingeRule, "behaviour">): boolean {
  return e.behaviour === "capacity";
}

export function isWallAction(d: HingeDirection | undefined): boolean {
  return d === "P" || d === "V2" || d === "M3";
}

export function claimedActions(e: Pick<HingeProperty | HingeRule, "type" | "direction" | "actions">): HingeDirection[] {
  const k = e.type ?? "single";
  if (isSingleKind(k)) return e.direction ? [e.direction] : [];
  if (k === "fiber-wall") return ["P", "M3"];
  if (k === "fiber-frame") return e.actions && e.actions.length > 0 ? [...e.actions] : ["P", "M2", "M3"];
  return ["P", "M2", "M3"];
}

/** Whether a Rayleigh damping specification has a non-zero stiffness-proportional coefficient `a1` (mirrors `solver::damping::has_stiffness_part`). */
export function rayleighHasStiffnessPart(r: RayleighDamping): boolean {
  if (r.period_ratios && r.ratios) {
    const [r1, r2] = r.period_ratios;
    const [z1, z2] = r.ratios;
    if (!(r1 > 0 && r2 > 0 && r1 !== r2)) return false;
    const a = z1 / r1;
    const b = z2 / r2;
    return Math.abs(b - a) > 1e-12 * Math.max(Math.abs(a), Math.abs(b), 1);
  }
  if (r.periods && r.ratios) {
    const [t1, t2] = r.periods;
    const [z1, z2] = r.ratios;
    if (!(t1 > 0 && t2 > 0 && t1 !== t2)) return false;
    const a = z1 / t1;
    const b = z2 / t2;
    return Math.abs(b - a) > 1e-12 * Math.max(Math.abs(a), Math.abs(b), 1);
  }
  if (r.frequencies && r.ratios) {
    const [f1, f2] = r.frequencies;
    const [z1, z2] = r.ratios;
    if (!(f1 > 0 && f2 > 0 && f1 !== f2)) return false;
    const a = z1 * f1;
    const b = z2 * f2;
    return Math.abs(b - a) > 1e-12 * Math.max(Math.abs(a), Math.abs(b), 1);
  }
  return (r.stiffness ?? 0) !== 0;
}

/** Whether any direct history damps frame hinge segments (`"initial"` or `"member"` with stiffness-proportional Rayleigh damping). */
export function dampsHingeSegments(m: Pick<Model, "history_cases">): boolean {
  return (m.history_cases ?? []).some((c) => {
    if (c.type !== "direct") return false;
    const r = c.damping?.rayleigh;
    if (!r) return false;
    const choice = r.hinges ?? "initial";
    return (choice === "initial" || choice === "member") && rayleighHasStiffnessPart(r);
  });
}

/** Whether a frame's hinge list mixes a `fiber-frame` hinge with a single-backbone `M2` or `M3` moment hinge. */
export function frameHasFiberAndMomentHinges(m: Pick<Model, "hinge_properties" | "hinge_rules">, hinges: FrameHinge[]): boolean {
  let hasFiberFrame = false;
  let hasMomentBackbone = false;
  for (const h of hinges) {
    const entry = findHingeEntry(m as Model, h.property);
    if (!entry) continue;
    const kind = effectiveHingeKind(entry.item);
    if (kind === "fiber-frame") hasFiberFrame = true;
    else if (
      entry.source === "property" &&
      isSingleKind(kind) &&
      !isCapacityEntry(entry.item) &&
      (entry.item.direction === "M2" || entry.item.direction === "M3")
    ) {
      hasMomentBackbone = true;
    }
  }
  return hasFiberFrame && hasMomentBackbone;
}

export function findHingeEntry(model: Model, id: Id): HingeEntryRef | null {
  const p = model.hinge_properties?.find((x) => x.id === id);
  if (p) return { source: "property", item: p };
  const r = model.hinge_rules?.find((x) => x.id === id);
  if (r) return { source: "rule", item: r };
  return null;
}

export function effectiveAreaHinges(area: Area, section: AreaSection | undefined): AreaHinge[] {
  if (area.hinges && area.hinges.length > 0) return area.hinges;
  return section?.hinges ?? [];
}

/** True when any area section or area still carries legacy `wall_reinforcement`. */
export function hasLegacyWalls(model: Model): boolean {
  return model.area_sections.some((s) => !!s.wall_reinforcement) || model.areas.some((a) => !!a.wall_reinforcement);
}

/**
 * Returns a copy of `model` with its legacy `wall_reinforcement` fields replaced by the
 * `Model::to_library_form()` rules and wall assignments, leaving all other fields untouched.
 */
export function applyMigratedWalls(model: Model, migrated: MigratedWalls): Model {
  const next = structuredClone(model);
  if (migrated.hinge_rules.length > 0) {
    next.hinge_rules = structuredClone(migrated.hinge_rules);
  } else {
    delete next.hinge_rules;
  }
  for (const s of next.area_sections) {
    delete s.wall_reinforcement;
    const hs = migrated.section_hinges[s.id];
    if (hs && hs.length > 0) s.hinges = structuredClone(hs);
    else delete s.hinges;
  }
  for (const a of next.areas) {
    delete a.wall_reinforcement;
    const hs = migrated.area_hinges[a.id];
    if (hs && hs.length > 0) a.hinges = structuredClone(hs);
    else delete a.hinges;
  }
  return next;
}

const viewCache = new WeakMap<Model, { migrated: MigratedWalls; view: Model }>();

/**
 * Read-only view of `model` where legacy `wall_reinforcement` appears as its migrated library rules
 * and wall assignments without mutating `model` itself.
 */
export function viewModelWithLibrary(model: Model, reply: GeneratedHingesReply | undefined): Model {
  const migrated = reply?.migrated;
  if (!migrated || !hasLegacyWalls(model)) return model;
  const hit = viewCache.get(model);
  if (hit && hit.migrated === migrated) return hit.view;
  const view = applyMigratedWalls(model, migrated);
  viewCache.set(model, { migrated, view });
  return view;
}

/** All frames, areas, and area sections referencing a definition or rule id. */
export function objectsUsingHinge(model: Model, id: Id): { frames: Id[]; areas: Id[]; areaSections: Id[] } {
  const frames = model.frames.filter((f) => f.hinges?.some((h) => h.property === id)).map((f) => f.id);
  const secMap = new Map(model.area_sections.map((s) => [s.id, s]));
  const areaSections = model.area_sections.filter((s) => s.hinges?.some((h) => h.property === id)).map((s) => s.id);
  const areas = model.areas
    .filter((a) => effectiveAreaHinges(a, secMap.get(a.section)).some((h) => h.property === id))
    .map((a) => a.id);
  return { frames, areas, areaSections };
}

/** Cached O(1) lookup tables over a backend `GeneratedHingesReply`. */
export interface HingeLibraryIndex {
  reply: GeneratedHingesReply;
  /** Key: `"${areaId}\0${ruleId}"` -> generated name. */
  byAreaRule: Map<string, string>;
  /** Key: `"${areaId}\0${propertyId}"` -> refusal message. */
  errorByAreaProp: Map<string, string>;
  /** Key: `propertyId` -> first refusal message for that rule/definition. */
  errorByProp: Map<string, string>;
}

const indexCache = new WeakMap<GeneratedHingesReply, HingeLibraryIndex>();

export function indexHingeLibrary(reply: GeneratedHingesReply): HingeLibraryIndex {
  const cached = indexCache.get(reply);
  if (cached) return cached;
  const byAreaRule = new Map<string, string>();
  for (const g of reply.generated) {
    for (const obj of g.objects) {
      byAreaRule.set(`${obj}\0${g.rule}`, g.name);
    }
  }
  const errorByAreaProp = new Map<string, string>();
  const errorByProp = new Map<string, string>();
  for (const e of reply.errors) {
    if (!errorByProp.has(e.property)) errorByProp.set(e.property, e.message);
    if (e.area !== undefined) {
      const k = `${e.area}\0${e.property}`;
      if (!errorByAreaProp.has(k)) errorByAreaProp.set(k, e.message);
    }
  }
  const idx: HingeLibraryIndex = { reply, byAreaRule, errorByAreaProp, errorByProp };
  indexCache.set(reply, idx);
  return idx;
}

/** O(1) generated name lookup for an area's hinge assignment from a backend reply. */
export function generatedNameFromReply(
  reply: GeneratedHingesReply | undefined,
  areaId: Id,
  propertyId: Id,
): string | undefined {
  if (!reply) return undefined;
  return indexHingeLibrary(reply).byAreaRule.get(`${areaId}\0${propertyId}`);
}

/** O(1) solver refusal lookup for a property/rule (optionally scoped to one area). */
export function refusalFromReply(
  reply: GeneratedHingesReply | undefined,
  propertyId: Id,
  areaId?: Id,
): string | undefined {
  if (!reply) return undefined;
  const idx = indexHingeLibrary(reply);
  if (areaId !== undefined) {
    return idx.errorByAreaProp.get(`${areaId}\0${propertyId}`);
  }
  return idx.errorByProp.get(propertyId);
}
