// Monitors (file format 3; format 5 adds joint velocity/acceleration, plastic link measures, wall fiber strains,
// and frame hinge measures): named measures of the response that a case's histories follow along its steps.
// The app's side of the solver's `model/monitors.rs` and `check/cases.rs`: the same fields, read losslessly as the
// file gives them, and the same checks.

import { storyLevels } from "./stories";
import type {
  Area,
  BaseComponent,
  FiberMeasure,
  Frame,
  HingeDirection,
  Id,
  JointMeasure,
  LinkDir,
  LinkMeasure,
  Model,
  Monitor,
  MonitorDof,
  MonitorMeasure,
  PlasticMeasure,
} from "./types";

export const MONITOR_DOFS: readonly MonitorDof[] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];
export const BASE_COMPONENTS: readonly BaseComponent[] = ["FX", "FY", "FZ", "MX", "MY", "MZ"];
export const JOINT_MEASURES: readonly JointMeasure[] = ["velocity", "acceleration"];
export const LINK_MEASURES: readonly LinkMeasure[] = [
  "deformation.U1", "deformation.U2", "deformation.U3", "deformation.R1", "deformation.R2", "deformation.R3",
  "force.P", "force.V2", "force.V3", "force.T", "force.M2", "force.M3",
];
export const PLASTIC_MEASURES: readonly PlasticMeasure[] = [
  "plastic.U1", "plastic.U2", "plastic.U3", "plastic.R1", "plastic.R2", "plastic.R3",
];
export const ALL_LINK_MEASURES: readonly (LinkMeasure | PlasticMeasure)[] = [...LINK_MEASURES, ...PLASTIC_MEASURES];
export const FIBER_MEASURES: readonly FiberMeasure[] = [
  "fiber.concrete_compression", "fiber.concrete_tension", "fiber.steel_compression", "fiber.steel_tension",
];

/** The kinds of measure a monitor can pick in the forms, in the forms' order. */
export const MONITOR_KINDS = ["joint", "storyDrift", "base", "link", "fiber", "hinge", "strain", "terms"] as const;
export type MonitorKind = (typeof MONITOR_KINDS)[number];
/** Every kind of measure a monitor can carry in a file. */
export type AnyMonitorKind = MonitorKind;

const KNOWN_MONITOR_KEYS = new Set([
  "id",
  "joint",
  "dof",
  "story_drift",
  "base",
  "link",
  "wall",
  "frame",
  "hinge",
  "measure",
  "strain",
  "terms",
]);

/** Unknown extra fields carried on `mon`, cloned for lossless round-trip on edit. */
export function unknownMonitorFields(mon?: Monitor): Record<string, unknown> {
  if (!mon) return {};
  const extra: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(mon as unknown as Record<string, unknown>)) {
    if (!KNOWN_MONITOR_KEYS.has(k) && v !== undefined) extra[k] = structuredClone(v);
  }
  return extra;
}

const HINGE_DIR_MEASURES: Record<HingeDirection, readonly (LinkMeasure | PlasticMeasure)[]> = {
  P: ["deformation.U1", "plastic.U1", "force.P"],
  V2: ["deformation.U2", "plastic.U2", "force.V2"],
  V3: ["deformation.U3", "plastic.U3", "force.V3"],
  T: ["deformation.R1", "plastic.R1", "force.T"],
  M2: ["deformation.R2", "plastic.R2", "force.M2"],
  M3: ["deformation.R3", "plastic.R3", "force.M3"],
};

const LINK_DIRS: readonly LinkDir[] = ["U1", "U2", "U3", "R1", "R2", "R3"];

/** Whether the model has at least one direct-integration history case (`solver/src/check/cases.rs`). */
export function hasDirectHistory(m: Pick<Model, "history_cases">): boolean {
  return (m.history_cases ?? []).some((h) => h.type === "direct");
}

/** Whether an area is a wall with wall reinforcement on itself or its section (`solver/src/model/fibers.rs`). */
export function areaHasWallReinforcement(m: Pick<Model, "area_sections">, a: Area): boolean {
  const sec = (m.area_sections ?? []).find((s) => s.id === a.section);
  return !!sec && !!(a.wall_reinforcement || sec.wall_reinforcement);
}

/** Areas that carry wall reinforcement (from the area itself or its area section). */
export function reinforcedWalls(m: Pick<Model, "areas" | "area_sections">): Area[] {
  return m.areas.filter((a) => areaHasWallReinforcement(m, a));
}

/** Frames that carry at least one frame hinge. */
export function framesWithHinges(m: Pick<Model, "frames">): Frame[] {
  return m.frames.filter((f) => (f.hinges?.length ?? 0) > 0);
}

/** Plastic measures available on `linkId`: one per direction whose link property has a plastic law. */
export function linkPlasticMeasures(m: Pick<Model, "links" | "link_properties">, linkId: Id): PlasticMeasure[] {
  const link = m.links.find((l) => l.id === linkId);
  if (!link?.property) return [];
  const prop = (m.link_properties ?? []).find((p) => p.id === link.property);
  if (!prop?.nonlinear) return [];
  const out: PlasticMeasure[] = [];
  for (const dir of LINK_DIRS) {
    if (prop.nonlinear[dir]?.law === "plastic") out.push(`plastic.${dir}`);
  }
  return out;
}

/** Measures for a frame hinge in its property's direction (falls back to all link measures if property is missing). */
export function hingeMeasuresFor(
  m: Pick<Model, "frames" | "hinge_properties">,
  frameId: Id,
  hingeIndex: number,
): readonly (LinkMeasure | PlasticMeasure)[] {
  const frame = m.frames.find((f) => f.id === frameId);
  const hinge = frame?.hinges?.[hingeIndex];
  if (!hinge) return ALL_LINK_MEASURES;
  const prop = (m.hinge_properties ?? []).find((p) => p.id === hinge.property);
  return prop?.direction ? HINGE_DIR_MEASURES[prop.direction] : ALL_LINK_MEASURES;
}

/** Monitor kinds available in the form for `m` (always keeping `editingKind` when editing an existing monitor). */
export function availableMonitorKinds(m: Model, editingKind?: MonitorKind): MonitorKind[] {
  return MONITOR_KINDS.filter((k) => {
    if (k === editingKind) return true;
    if (k === "link") return m.links.length > 0;
    if (k === "fiber") return reinforcedWalls(m).length > 0;
    if (k === "hinge") return framesWithHinges(m).length > 0;
    return true;
  });
}

/** Whether a monitor is a valid target for nonlinear static displacement control (`solver/src/check/nonlinear.rs`). */
export function isControlMonitor(mon: Monitor): boolean {
  const k = monitorKind(mon);
  if (k === "joint") return mon.measure === undefined;
  return k === "terms" || k === "fiber";
}

/** A problem of a monitor: a message key and its values (the solver's check, in the app's words). */
export interface MonitorProblem {
  key:
    | "err.monitorJointDof"
    | "err.monitorJointMeasure"
    | "err.monitorKinematicsJoint"
    | "err.monitorDirectHistory"
    | "err.monitorLinkMeasure"
    | "err.monitorWallMeasure"
    | "err.monitorWallReinforcement"
    | "err.monitorFrameHinge"
    | "err.monitorHingeIndex"
    | "err.monitorNoMeasure"
    | "err.monitorTwoMeasures"
    | "err.monitorJoint"
    | "err.monitorStory"
    | "err.monitorLink"
    | "err.monitorWall"
    | "err.monitorFrame"
    | "err.monitorStrain"
    | "err.monitorNoTerms"
    | "err.monitorFactor"
    | "err.monitorValue";
  params: Record<string, string>;
}

const problem = (key: MonitorProblem["key"], params: Record<string, string> = {}): MonitorProblem => ({ key, params });

const isJointKinematics = (m: unknown): m is JointMeasure => m === "velocity" || m === "acceleration";
const isFiberMeasure = (m: unknown): m is FiberMeasure => (FIBER_MEASURES as readonly unknown[]).includes(m);

/** The kinds of measure a monitor gives (exactly one when it is right), or a problem of a half-given pair. */
export function measuresOf(mon: Monitor): AnyMonitorKind[] | MonitorProblem {
  const found: AnyMonitorKind[] = [];
  const hasLink = mon.link !== undefined;
  const hasWall = mon.wall !== undefined;
  const hasFrame = mon.frame !== undefined || mon.hinge !== undefined;

  let jointConsumedMeasure = false;
  if ((mon.joint === undefined) !== (mon.dof === undefined)) return problem("err.monitorJointDof");
  if (mon.joint !== undefined) {
    if (mon.measure === undefined) {
      found.push("joint");
    } else if (isJointKinematics(mon.measure)) {
      found.push("joint");
      jointConsumedMeasure = true;
    } else if (!hasLink && !hasWall && !hasFrame) {
      return problem("err.monitorJointMeasure");
    } else {
      found.push("joint");
    }
  }
  if (mon.story_drift !== undefined) found.push("storyDrift");
  if (mon.base !== undefined) found.push("base");

  const otherMeasure = jointConsumedMeasure ? undefined : mon.measure;
  if (hasWall) {
    if (!isFiberMeasure(otherMeasure)) return problem("err.monitorWallMeasure");
    if (hasLink || hasFrame) return problem("err.monitorTwoMeasures");
    found.push("fiber");
  } else {
    if (isFiberMeasure(otherMeasure)) return problem("err.monitorWallMeasure");
    if (isJointKinematics(otherMeasure)) return problem("err.monitorKinematicsJoint");
    if (hasLink && hasFrame) return problem("err.monitorTwoMeasures");
    if (hasLink) {
      if (otherMeasure === undefined) return problem("err.monitorLinkMeasure");
      found.push("link");
    } else if (hasFrame) {
      if (mon.frame === undefined || mon.hinge === undefined || otherMeasure === undefined) return problem("err.monitorFrameHinge");
      found.push("hinge");
    } else if (otherMeasure !== undefined) {
      return problem("err.monitorLinkMeasure");
    }
  }
  if (mon.strain !== undefined) found.push("strain");
  if (mon.terms !== undefined) found.push("terms");
  return found;
}

/** The one kind of measure of a monitor (undefined when it has none or more than one). */
export function monitorKind(mon: Monitor): AnyMonitorKind | undefined {
  const k = measuresOf(mon);
  return Array.isArray(k) && k.length === 1 ? k[0] : undefined;
}

/**
 * What is wrong with a monitor in model `m` (null: nothing), as the solver's `check_monitors`: one measure, known
 * values, every joint, story, link, reinforced wall, and frame hinge named exists, direct history present for
 * velocity/acceleration, a strain gauge's joints different and apart, terms not empty and their factors numbers.
 * Names are checked by the commands.
 */
export function monitorProblem(m: Model, mon: Monitor): MonitorProblem | null {
  const kinds = measuresOf(mon);
  if (!Array.isArray(kinds)) return kinds;
  if (kinds.length === 0) return problem("err.monitorNoMeasure");
  if (kinds.length > 1) return problem("err.monitorTwoMeasures");
  const joint = (j: Id) => (m.nodes.some((n) => n.id === j) ? null : problem("err.monitorJoint", { joint: j }));
  const known = <T extends string>(list: readonly T[], v: unknown) => (list.includes(v as T) ? null : problem("err.monitorValue", { value: String(v) }));
  switch (kinds[0]) {
    case "joint": {
      const bad = known(MONITOR_DOFS, mon.dof) ?? joint(mon.joint!);
      if (bad) return bad;
      if (isJointKinematics(mon.measure) && !hasDirectHistory(m)) return problem("err.monitorDirectHistory");
      return null;
    }
    case "storyDrift": {
      const s = mon.story_drift!;
      if (s.direction !== "X" && s.direction !== "Y") return problem("err.monitorValue", { value: String(s.direction) });
      return storyLevels(m).some((st) => st.id === s.story) ? null : problem("err.monitorStory", { story: s.story });
    }
    case "base":
      return known(BASE_COMPONENTS, mon.base);
    case "link":
      return known(ALL_LINK_MEASURES, mon.measure) ?? (m.links.some((l) => l.id === mon.link) ? null : problem("err.monitorLink", { link: mon.link! }));
    case "fiber": {
      const bad = known(FIBER_MEASURES, mon.measure);
      if (bad) return bad;
      const area = m.areas.find((a) => a.id === mon.wall);
      if (!area) return problem("err.monitorWall", { wall: mon.wall! });
      return areaHasWallReinforcement(m, area) ? null : problem("err.monitorWallReinforcement", { wall: mon.wall! });
    }
    case "hinge": {
      const bad = known(ALL_LINK_MEASURES, mon.measure);
      if (bad) return bad;
      const frame = m.frames.find((f) => f.id === mon.frame);
      if (!frame) return problem("err.monitorFrame", { frame: mon.frame! });
      const count = frame.hinges?.length ?? 0;
      if (!Number.isInteger(mon.hinge) || mon.hinge! < 0 || mon.hinge! >= count) {
        return problem("err.monitorHingeIndex", { frame: mon.frame!, count: String(count), index: String(mon.hinge) });
      }
      return null;
    }
    case "strain": {
      const [a, b] = mon.strain!.joints;
      const bad = joint(a) ?? joint(b);
      if (bad) return bad;
      const na = m.nodes.find((n) => n.id === a)!;
      const nb = m.nodes.find((n) => n.id === b)!;
      return a === b || (na.x === nb.x && na.y === nb.y && na.z === nb.z) ? problem("err.monitorStrain") : null;
    }
    case "terms": {
      const terms = mon.terms!;
      if (!terms.length) return problem("err.monitorNoTerms");
      for (const t of terms) {
        const bad = known(MONITOR_DOFS, t.dof) ?? joint(t.joint);
        if (bad) return bad;
        if (t.factor !== undefined && !Number.isFinite(t.factor)) return problem("err.monitorFactor", { joint: t.joint });
      }
      return null;
    }
  }
}

/** A monitor as the file gives it: its name, its measure fields, and any unknown fields kept losslessly. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function readMonitor(raw: any): Monitor {
  const id = (v: unknown) => String(v ?? "");
  const out: Record<string, unknown> = { id: id(raw?.id) };
  if (raw?.joint !== undefined && raw.joint !== null) out.joint = id(raw.joint);
  if (raw?.dof !== undefined && raw.dof !== null) out.dof = raw.dof;
  if (raw?.story_drift && typeof raw.story_drift === "object") out.story_drift = { story: id(raw.story_drift.story), direction: raw.story_drift.direction };
  if (raw?.base !== undefined && raw.base !== null) out.base = raw.base;
  if (raw?.link !== undefined && raw.link !== null) out.link = id(raw.link);
  if (raw?.wall !== undefined && raw.wall !== null) out.wall = id(raw.wall);
  if (raw?.frame !== undefined && raw.frame !== null) out.frame = id(raw.frame);
  if (raw?.hinge !== undefined && raw.hinge !== null) out.hinge = Number(raw.hinge);
  if (raw?.measure !== undefined && raw.measure !== null) out.measure = raw.measure as MonitorMeasure;
  if (raw?.strain && typeof raw.strain === "object") {
    const j = Array.isArray(raw.strain.joints) ? raw.strain.joints : [];
    out.strain = { joints: [id(j[0]), id(j[1])] };
  }
  if (Array.isArray(raw?.terms)) {
    out.terms = raw.terms.map((t: { joint?: unknown; dof?: MonitorDof; factor?: unknown }) => ({
      joint: id(t?.joint),
      dof: t?.dof as MonitorDof,
      ...(t?.factor !== undefined && t.factor !== 1 ? { factor: Number(t.factor) } : {}),
    }));
  }
  if (raw && typeof raw === "object") {
    for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
      if (!KNOWN_MONITOR_KEYS.has(k) && v !== undefined) out[k] = structuredClone(v);
    }
  }
  return out as unknown as Monitor;
}
