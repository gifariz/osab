// Edits of `limit_states` and `acceptance` (Define > Acceptance): mirrors `solver/src/check/acceptance.rs`.
// Renames of limit states follow into materials, hinge properties, plastic link laws, and acceptance checks;
// deletions are refused while any of those still names the limit state. Changes no analysis result.

import type {
  Acceptance,
  AcceptanceCheck,
  Area,
  AreaHinge,
  CapacitySpec,
  FactorOn,
  ForceTarget,
  HingeProperty,
  Id,
  LimitState,
  Model,
  PierCapacity,
  Vec3,
} from "../types";
import {
  applyMigratedWalls,
  effectiveAreaHinges,
  effectiveHingeKind,
  findHingeEntry,
  hasLegacyWalls,
  isCapacityEntry,
  isSingleKind,
  type MigratedWalls,
} from "../hingeLibrary";
import { areaAxes } from "../area";
import { pos } from "../geometry";
import { withStories } from "./settings";
import { EditError, clone } from "./shared";

const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

const hasOwn = (o: Record<string, unknown> | undefined, k: string): boolean =>
  !!o && Object.prototype.hasOwnProperty.call(o, k);

export const FORCE_NAMES = ["P", "V2", "V3", "T", "M2", "M3"] as const;
export const LINK_DIRECTIONS = ["U1", "U2", "U3", "R1", "R2", "R3"] as const;

const FORCE_NAME_SET = new Set<string>(FORCE_NAMES);
const LINK_DIR_SET = new Set<string>(LINK_DIRECTIONS);

/** The load combinations that are `type: "mean"` and named as `record_sets[].mean`, in record-set order. */
export function recordSetMeanCombos(m: Pick<Model, "record_sets" | "load_combinations">): Id[] {
  const meanCombos = new Set(m.load_combinations.filter((c) => c.type === "mean").map((c) => c.id));
  const out: Id[] = [];
  for (const rs of m.record_sets ?? []) {
    if (rs.mean && meanCombos.has(rs.mean) && !out.includes(rs.mean)) out.push(rs.mean);
  }
  return out;
}

/** Unique pier labels assigned on areas or frames, in model order. */
export function modelPierIds(m: Pick<Model, "areas" | "frames">): Id[] {
  const out: Id[] = [];
  for (const a of m.areas ?? []) {
    if (a.pier && !out.includes(a.pier)) out.push(a.pier);
  }
  for (const f of m.frames ?? []) {
    if (f.pier && !out.includes(f.pier)) out.push(f.pier);
  }
  return out;
}

/** Story ids of the model as a run takes them: its grid's (models drawn in the app) or its own, in model order. */
export function modelStoryIds(m: Model): string[] {
  return (withStories(m).stories ?? []).map((s) => s.id);
}

/** Whether these points are a wall and a column of a pier: 0.001 of the sine for a wall's normal, 0.001 m in plan. */
const UPRIGHT = 0.001;

/**
 * Each pier label with a story where it has forces, as `pier\0story` (mirrors `solver/src/prepare/walls.rs`): vertical
 * walls and vertical frames with the label, at the story that holds their highest joint.
 */
export function pierStories(m: Model): Set<string> {
  const levels = withStories(m).stories ?? [];
  const joints = new Map(m.nodes.map((n) => [n.id, pos(n)]));
  const labels = new Set((m.pier_labels ?? []).map((l) => l.id));
  const all = [...joints.values()];
  const size = Math.max(1, ...[0, 1, 2].map((d) => all.reduce((h, p) => Math.max(h, p[d]), -Infinity) - all.reduce((l, p) => Math.min(l, p[d]), Infinity)));
  const tol = 1e-9 * size;
  const out = new Set<string>();
  const add = (pier: Id | undefined, ids: Id[], upright: (p: Vec3[]) => boolean) => {
    if (!pier || !labels.has(pier) || !ids.every((id) => joints.has(id))) return;
    const p = ids.map((id) => joints.get(id)!);
    if (!upright(p)) return;
    const top = Math.max(...p.map((q) => q[2]));
    const story = levels.length < 2 ? "" : (levels.slice(1).find((s) => top <= s.z + tol) ?? levels[levels.length - 1]).id;
    out.add(`${pier}\0${story}`);
  };
  for (const a of m.areas ?? []) {
    if (a.section || a.opening) add(a.pier, a.nodes, (p) => p.length >= 3 && Math.abs(areaAxes(p)[2][2]) < UPRIGHT);
  }
  for (const f of m.frames ?? []) {
    if (f.section) add(f.pier, f.nodes, ([i, j]) => Math.hypot(j[0] - i[0], j[1] - i[1]) <= UPRIGHT);
  }
  return out;
}

/**
 * Everything in `m` that names limit state `id`:
 * materials[].nonlinear.limits, hinge_properties[].limits, link_properties[].nonlinear.<dir>.limits,
 * and acceptance.checks[].limit_state (using `checks` when given, else `m.acceptance?.checks`).
 */
export function limitStateUsers(m: Model, id: Id, checks?: AcceptanceCheck[]): string[] {
  const users: string[] = [];
  const push = (u: string) => {
    if (!users.includes(u)) users.push(u);
  };
  for (const mat of m.materials) {
    if (hasOwn(mat.nonlinear?.limits, id)) push(mat.id);
  }
  for (const hp of m.hinge_properties ?? []) {
    if (hasOwn(hp.limits, id)) push(hp.id);
  }
  for (const lp of m.link_properties ?? []) {
    const nl = lp.nonlinear ?? {};
    for (const law of Object.values(nl)) {
      if (law && "limits" in law && hasOwn(law.limits, id)) {
        push(lp.id);
        break;
      }
    }
  }
  for (const ch of checks ?? m.acceptance?.checks ?? []) {
    if (ch.quantity === "components" && ch.limit_state === id) push(ch.id);
  }
  return users;
}

function renameKeys<T>(rec: Record<string, T> | undefined, renames: Map<Id, Id>): Record<string, T> | undefined {
  if (!rec) return rec;
  let changed = false;
  for (const k of Object.keys(rec)) {
    if (renames.has(k)) {
      changed = true;
      break;
    }
  }
  if (!changed) return rec;
  const out: Record<string, T> = {};
  for (const [k, v] of Object.entries(rec)) {
    out[renames.get(k) ?? k] = v;
  }
  return out;
}

export interface AcceptanceEdit {
  limit_states: LimitState[];
  checks: AcceptanceCheck[];
  /** Map from original limit state id to its renamed id. */
  renames?: Record<Id, Id>;
}

const KNOWN_CHECK_KEYS = new Set([
  "id",
  "quantity",
  "at",
  "limit",
  "limit_state",
  "force",
  "gamma",
  "phi",
  "factor_on",
  "piers",
  "targets",
  "over",
  "statistic",
]);

function cleanLimitState(raw: LimitState, id: Id): LimitState {
  const out = clone(raw) as unknown as Record<string, unknown>;
  out.id = id;
  return out as unknown as LimitState;
}

function checkCapacity(cid: Id, target: string, cap: CapacitySpec | undefined): void {
  if (typeof cap === "object" && cap !== null && "from" in cap) {
    throw new EditError("err.accCapacityFrom", { id: cid, target, from: String(cap.from ?? "") });
  }
  if (!(finite(cap) && cap > 0)) {
    throw new EditError("err.accCapacity", { id: cid, target });
  }
}

function checkSharedGravityCase(m: Model, cid: Id, over: Id): void {
  const combo = m.load_combinations.find((c) => c.id === over);
  let gravityCase: Id | undefined;
  for (const item of combo?.items ?? []) {
    const caseId = item.case ?? item.combo;
    if (!caseId) continue;
    const cf = (m.history_cases ?? []).find((h) => h.id === caseId)?.continue_from;
    if (!cf) {
      throw new EditError("err.accNoGravity", { id: cid, record: caseId });
    }
    if (gravityCase !== undefined) {
      if (gravityCase !== cf) {
        throw new EditError("err.accDiffGravity", { id: cid, first: gravityCase, other: cf });
      }
    } else {
      gravityCase = cf;
    }
  }
  if (!gravityCase) {
    throw new EditError("err.accNoGravityAny", { id: cid });
  }
}

function cleanCheck(
  raw: AcceptanceCheck,
  cid: Id,
  over: Id,
  statistic: "mean" | "max",
  ls?: Id,
): AcceptanceCheck {
  const src = raw as unknown as Record<string, unknown>;
  const out: Record<string, unknown> = {};
  const isDrift = raw.quantity === "story_drift";
  const isComp = raw.quantity === "components";
  const isForce = raw.quantity === "force";
  const isCap = raw.quantity === "capacity";
  const hasFactors = isForce || isCap;
  const hasEnd = isDrift && raw.at === "end";
  const forceAt = isForce && (raw.at === "top" || raw.at === "bottom") ? raw.at : undefined;
  const piers = isForce && raw.piers && raw.piers.length > 0 ? clone(raw.piers) : undefined;
  const targets = isForce && raw.targets && raw.targets.length > 0 ? clone(raw.targets) : undefined;
  const factorOn: FactorOn | undefined =
    hasFactors && (raw.factor_on === "earthquake" || raw.factor_on === "total") ? raw.factor_on : undefined;

  // Keep existing keys in their original order, omitting keys that do not apply to this quantity.
  for (const [k, v] of Object.entries(src)) {
    if (v === undefined) continue;
    if (k === "id") out.id = cid;
    else if (k === "quantity") out.quantity = raw.quantity;
    else if (k === "over") out.over = over;
    else if (k === "statistic") out.statistic = statistic;
    else if (k === "limit") {
      if (isDrift) out.limit = raw.limit;
    } else if (k === "at") {
      if (hasEnd) out.at = "end";
      else if (forceAt) out.at = forceAt;
    } else if (k === "limit_state") {
      if (isComp) out.limit_state = ls;
    } else if (k === "force") {
      if (isForce && raw.force) out.force = raw.force;
    } else if (k === "gamma") {
      if (hasFactors && raw.gamma !== undefined) out.gamma = raw.gamma;
    } else if (k === "phi") {
      if (hasFactors && raw.phi !== undefined) out.phi = raw.phi;
    } else if (k === "factor_on") {
      if (factorOn) out.factor_on = factorOn;
    } else if (k === "piers") {
      if (piers) out.piers = piers;
    } else if (k === "targets") {
      if (targets) out.targets = targets;
    } else if (!KNOWN_CHECK_KEYS.has(k)) {
      out[k] = clone(v);
    }
  }

  // Ensure every required key for this quantity is present.
  if (!hasOwn(out, "id")) out.id = cid;
  if (!hasOwn(out, "quantity")) out.quantity = raw.quantity;
  if (isDrift) {
    if (!hasOwn(out, "limit")) out.limit = raw.limit;
    if (hasEnd && !hasOwn(out, "at")) out.at = "end";
  } else if (isComp) {
    if (!hasOwn(out, "limit_state")) out.limit_state = ls;
  } else if (isForce) {
    if (raw.force && !hasOwn(out, "force")) out.force = raw.force;
    if (forceAt && !hasOwn(out, "at")) out.at = forceAt;
    if (raw.gamma !== undefined && !hasOwn(out, "gamma")) out.gamma = raw.gamma;
    if (raw.phi !== undefined && !hasOwn(out, "phi")) out.phi = raw.phi;
    if (factorOn && !hasOwn(out, "factor_on")) out.factor_on = factorOn;
    if (piers && !hasOwn(out, "piers")) out.piers = piers;
    if (targets && !hasOwn(out, "targets")) out.targets = targets;
  } else if (isCap) {
    if (raw.gamma !== undefined && !hasOwn(out, "gamma")) out.gamma = raw.gamma;
    if (raw.phi !== undefined && !hasOwn(out, "phi")) out.phi = raw.phi;
    if (factorOn && !hasOwn(out, "factor_on")) out.factor_on = factorOn;
  }
  if (!hasOwn(out, "over")) out.over = over;
  if (!hasOwn(out, "statistic")) out.statistic = statistic;

  return out as unknown as AcceptanceCheck;
}

/**
 * Replaces `limit_states` and `acceptance.checks` atomically:
 * - Validates limit state ids (non-empty without trimming, unique) and check fields (`solver/src/check/acceptance.rs`).
 * - Applies `renames` to materials, hinge properties, plastic link laws, and checks.
 * - Refuses deleting a limit state still referenced by any component or remaining check.
 * - Keeps unknown fields and key order on limit states, checks, and `acceptance`, keeps empty objects/lists when
 *   the file wrote them out, and returns `m` unchanged when nothing differs.
 */
export function setAcceptance(m: Model, input: AcceptanceEdit): Model {
  const newLsSet = new Set<Id>();
  const cleanLimitStates: LimitState[] = [];
  for (let i = 0; i < input.limit_states.length; i++) {
    const raw = input.limit_states[i];
    const id = String(raw.id ?? "");
    if (id.length === 0) throw new EditError("err.lsEmpty", { row: i + 1 });
    if (newLsSet.has(id)) throw new EditError("err.lsDuplicate", { id });
    newLsSet.add(id);
    cleanLimitStates.push(cleanLimitState(raw, id));
  }

  const renames = new Map<Id, Id>();
  for (const [oldId, nextId] of Object.entries(input.renames ?? {})) {
    if (oldId !== nextId && newLsSet.has(nextId)) renames.set(oldId, nextId);
  }

  // Remap check limit_state references for any renamed limit state if not already updated by the caller.
  const checksMapped: AcceptanceCheck[] = input.checks.map((ch) => {
    if (ch.quantity === "components" && ch.limit_state !== undefined && renames.has(ch.limit_state) && !newLsSet.has(ch.limit_state)) {
      const next = clone(ch);
      next.limit_state = renames.get(ch.limit_state)!;
      return next;
    }
    return ch;
  });

  // Refuse deleting any original limit state still named by materials, hinges, links, or remaining checks.
  for (const orig of m.limit_states ?? []) {
    if (newLsSet.has(orig.id) || renames.has(orig.id)) continue;
    const users = limitStateUsers(m, orig.id, checksMapped);
    if (users.length) throw new EditError("err.limitStateInUse", { id: orig.id, list: users.join(", ") });
  }

  const validMeans = new Set(recordSetMeanCombos(m));
  const knownPiers = new Set(modelPierIds(m));
  const knownStories = new Set(modelStoryIds(m));
  const knownLinks = new Set((m.links ?? []).map((l) => l.id));
  const knownFrames = new Set((m.frames ?? []).map((f) => f.id));
  const knownAreas = new Set((m.areas ?? []).map((a) => a.id));
  const seenChecks = new Set<Id>();
  const cleanChecks: AcceptanceCheck[] = [];

  for (let i = 0; i < checksMapped.length; i++) {
    const raw = checksMapped[i];
    const cid = String(raw.id ?? "");
    if (cid.length === 0) throw new EditError("err.accCheckEmpty", { row: i + 1 });
    if (seenChecks.has(cid)) throw new EditError("err.accCheckDuplicate", { id: cid });
    seenChecks.add(cid);

    const over = String(raw.over ?? "");
    if (!over || !validMeans.has(over)) throw new EditError("err.accOver", { id: cid, over: over || "—" });
    if (raw.statistic !== "mean" && raw.statistic !== "max") throw new EditError("err.accStatistic", { id: cid });

    if (raw.quantity === "story_drift") {
      if (!(finite(raw.limit) && raw.limit > 0)) throw new EditError("err.accLimit", { id: cid });
      cleanChecks.push(cleanCheck(raw, cid, over, raw.statistic));
    } else if (raw.quantity === "components") {
      const ls = String(raw.limit_state ?? "");
      if (!ls || !newLsSet.has(ls)) throw new EditError("err.accUnknownLimitState", { id: cid, ls: ls || "—" });
      cleanChecks.push(cleanCheck(raw, cid, over, raw.statistic, ls));
    } else if (raw.quantity === "force") {
      if (raw.at === "end") throw new EditError("err.accAtEndForce", { id: cid });
      if (raw.gamma !== undefined && !(finite(raw.gamma) && raw.gamma > 0)) {
        throw new EditError("err.accGamma", { id: cid });
      }
      if (raw.phi !== undefined && !(finite(raw.phi) && raw.phi > 0 && raw.phi <= 1)) {
        throw new EditError("err.accPhi", { id: cid });
      }
      const piers: PierCapacity[] = raw.piers ?? [];
      const targets: ForceTarget[] = raw.targets ?? [];
      if (piers.length === 0 && targets.length === 0) {
        throw new EditError("err.accForceNeedsTargets", { id: cid });
      }
      if (raw.force !== undefined && !FORCE_NAME_SET.has(raw.force)) {
        throw new EditError("err.accForceUnknown", { id: cid, force: raw.force });
      }
      if (piers.length > 0) {
        if (!raw.force) throw new EditError("err.accPiersNeedForce", { id: cid });
        if (raw.at !== "top" && raw.at !== "bottom") throw new EditError("err.accPiersNeedAt", { id: cid });
        const seenPiers = new Set<string>();
        const pierCuts = pierStories(m);
        for (const row of piers) {
          const pk = `${row.pier}\0${row.story}`;
          if (seenPiers.has(pk)) {
            throw new EditError("err.accDupPier", { id: cid, pier: row.pier, story: row.story });
          }
          seenPiers.add(pk);
          if (!knownPiers.has(row.pier)) {
            throw new EditError("err.accUnknownPier", { id: cid, pier: row.pier || "—" });
          }
          if (!knownStories.has(row.story)) {
            throw new EditError("err.accUnknownStory", { id: cid, story: row.story || "—" });
          }
          if (!pierCuts.has(pk)) {
            throw new EditError("err.accPierNoCut", { id: cid, pier: row.pier, story: row.story });
          }
          checkCapacity(cid, `pier ${row.pier} at story ${row.story}`, row.capacity);
        }
      }
      for (const target of targets) {
        if ("link" in target) {
          if (!knownLinks.has(target.link)) {
            throw new EditError("err.accUnknownLink", { id: cid, link: target.link || "—" });
          }
          if (!LINK_DIR_SET.has(target.direction)) {
            throw new EditError("err.accUnknownLinkDir", { id: cid, link: target.link, dir: target.direction || "—" });
          }
          checkCapacity(cid, `link ${target.link} ${target.direction}`, target.capacity);
        } else if ("frame" in target) {
          if (!knownFrames.has(target.frame)) {
            throw new EditError("err.accUnknownFrame", { id: cid, frame: target.frame || "—" });
          }
          if (!FORCE_NAME_SET.has(target.force)) {
            throw new EditError("err.accUnknownFrameForce", { id: cid, frame: target.frame, force: target.force || "—" });
          }
          if (!(Number.isInteger(target.station) && target.station >= 0)) {
            throw new EditError("err.accStation", { id: cid, frame: target.frame });
          }
          checkCapacity(cid, `frame ${target.frame} ${target.force}`, target.capacity);
        } else if ("wall" in target) {
          if (!knownAreas.has(target.wall)) {
            throw new EditError("err.accUnknownWall", { id: cid, wall: target.wall || "—" });
          }
          if (!FORCE_NAME_SET.has(target.force)) {
            throw new EditError("err.accUnknownWallForce", { id: cid, wall: target.wall, force: target.force || "—" });
          }
          checkCapacity(cid, `wall ${target.wall} ${target.force}`, target.capacity);
          throw new EditError("err.accWallShearNotBuilt", { id: cid, wall: target.wall });
        }
      }

      // Every record in the set must continue the same gravity case (mirrors solver/src/check/acceptance.rs).
      checkSharedGravityCase(m, cid, over);

      cleanChecks.push(cleanCheck(raw, cid, over, raw.statistic));
    } else if (raw.quantity === "capacity") {
      if (raw.gamma !== undefined && !(finite(raw.gamma) && raw.gamma > 0)) {
        throw new EditError("err.accGamma", { id: cid });
      }
      if (raw.phi !== undefined && !(finite(raw.phi) && raw.phi > 0 && raw.phi <= 1)) {
        throw new EditError("err.accPhi", { id: cid });
      }

      let hasCapHinge = false;
      for (const f of m.frames ?? []) {
        for (const h of f.hinges ?? []) {
          const entry = findHingeEntry(m, h.property);
          if (entry && isCapacityEntry(entry.item) && typeof entry.item.capacity === "number") hasCapHinge = true;
        }
      }
      const secById = new Map((m.area_sections ?? []).map((s) => [s.id, s]));
      for (const a of m.areas ?? []) {
        for (const h of effectiveAreaHinges(a, secById.get(a.section))) {
          const entry = findHingeEntry(m, h.property);
          if (entry && isCapacityEntry(entry.item) && typeof entry.item.capacity === "number") {
            if (entry.item.over !== "pier") {
              throw new EditError("err.accCapWallOverNotBuilt", { id: cid, area: a.id });
            }
            hasCapHinge = true;
          }
        }
      }
      if (!hasCapHinge) {
        throw new EditError("err.accCapNeedsHinge", { id: cid });
      }

      checkSharedGravityCase(m, cid, over);
      cleanChecks.push(cleanCheck(raw, cid, over, raw.statistic));
    } else {
      throw new EditError("err.accQuantity", { id: cid });
    }
  }

  const model = clone(m);

  // Follow limit state renames into materials, hinge properties, and plastic link laws.
  if (renames.size > 0) {
    for (const mat of model.materials) {
      if (mat.nonlinear?.limits) mat.nonlinear.limits = renameKeys(mat.nonlinear.limits, renames);
    }
    for (const hp of model.hinge_properties ?? []) {
      if (hp.limits) hp.limits = renameKeys(hp.limits, renames);
    }
    for (const lp of model.link_properties ?? []) {
      for (const law of Object.values(lp.nonlinear ?? {})) {
        if (law && "limits" in law && law.limits) law.limits = renameKeys(law.limits, renames);
      }
    }
  }

  if (cleanLimitStates.length > 0) {
    model.limit_states = cleanLimitStates;
  } else if (m.limit_states !== undefined && m.limit_states.length === 0) {
    model.limit_states = [];
  } else {
    delete model.limit_states;
  }

  const otherAcc: Record<string, unknown> = {};
  if (m.acceptance) {
    for (const [k, v] of Object.entries(m.acceptance as unknown as Record<string, unknown>)) {
      if (k !== "checks" && v !== undefined) otherAcc[k] = clone(v);
    }
  }

  if (cleanChecks.length > 0) {
    model.acceptance = { ...otherAcc, checks: cleanChecks } as Acceptance;
  } else if (m.acceptance?.checks !== undefined && m.acceptance.checks.length === 0) {
    model.acceptance = { ...otherAcc, checks: [] } as Acceptance;
  } else if (Object.keys(otherAcc).length > 0) {
    model.acceptance = otherAcc as Acceptance;
  } else if (m.acceptance !== undefined && m.acceptance.checks === undefined) {
    model.acceptance = {} as Acceptance;
  } else {
    delete model.acceptance;
  }

  // No-op Apply: return the original model reference so no undo entry is recorded and dirty stays unchanged.
  if (
    renames.size === 0 &&
    hasOwn(model as unknown as Record<string, unknown>, "limit_states") ===
      hasOwn(m as unknown as Record<string, unknown>, "limit_states") &&
    hasOwn(model as unknown as Record<string, unknown>, "acceptance") ===
      hasOwn(m as unknown as Record<string, unknown>, "acceptance") &&
    JSON.stringify(model.limit_states) === JSON.stringify(m.limit_states) &&
    JSON.stringify(model.acceptance) === JSON.stringify(m.acceptance)
  ) {
    return m;
  }

  return model;
}

/**
 * Story that a wall area belongs to (mirrors `design/src/acceptance.rs::story_of_area`):
 * the first story whose elevation `z` is at or above the area's highest node (within 1 mm),
 * falling back to the top story.
 */
export function storyOfArea(
  m: Model,
  area: Pick<Area, "nodes">,
  nodeZ?: Map<Id, number>,
): Id | undefined {
  const stories = withStories(m).stories ?? [];
  if (stories.length === 0) return undefined;
  let topZ = Number.NEGATIVE_INFINITY;
  for (const nid of area.nodes) {
    const z = nodeZ ? nodeZ.get(nid) : m.nodes.find((n) => n.id === nid)?.z;
    if (z !== undefined && z > topZ) topZ = z;
  }
  if (!Number.isFinite(topZ)) return undefined;
  const tol = 1e-3;
  const hit = stories.find((st) => st.z >= topZ - tol);
  return (hit ?? stories[stories.length - 1]).id;
}

export interface ParsedCapacityRow {
  line: number;
  pier: string;
  story: string;
  capacityText: string;
  capacity: number | null;
  tooManyColumns?: boolean;
}

/**
 * Parses a pier-story-capacity list (tab-, semicolon-, comma-, or whitespace-separated).
 * Skips blank lines and an optional first-row heading only when its third column holds no digit
 * and its first two columns are not a known pier and story.
 */
export function parseCapacityListText(
  text: string,
  known?: { piers?: ReadonlySet<string>; stories?: ReadonlySet<string> },
): ParsedCapacityRow[] {
  const rawLines = text.replace(/\r\n?/g, "\n").split("\n");
  const out: ParsedCapacityRow[] = [];
  let sawFirstData = false;
  for (let i = 0; i < rawLines.length; i++) {
    const trimmed = rawLines[i].trim();
    if (!trimmed) continue;
    const parts = trimmed.includes("\t")
      ? trimmed.split("\t")
      : trimmed.includes(";")
        ? trimmed.split(";")
        : (trimmed.match(/,/g) ?? []).length >= 2
          ? trimmed.split(",")
          : trimmed.split(/\s+/);
    if (parts.length < 3) {
      sawFirstData = true;
      out.push({
        line: i + 1,
        pier: (parts[0] ?? "").trim(),
        story: (parts[1] ?? "").trim(),
        capacityText: (parts[2] ?? "").trim(),
        capacity: null,
      });
      continue;
    }
    const pier = parts[0].trim();
    const story = parts[1].trim();
    const extraNonEmpty = parts.slice(3).some((s) => s.trim() !== "");
    const capacityText = extraNonEmpty
      ? parts.slice(2).map((s) => s.trim()).filter((s) => s !== "").join(", ")
      : parts[2].trim();
    const num = extraNonEmpty ? NaN : Number(capacityText);
    const cap = !extraNonEmpty && capacityText !== "" && Number.isFinite(num) ? num : null;
    if (!sawFirstData) {
      sawFirstData = true;
      const hasDigit = /\d/.test(capacityText);
      const isKnownPierStory = !!(known?.piers?.has(pier) && known?.stories?.has(story));
      if (!extraNonEmpty && !hasDigit && !isKnownPierStory) continue; // Header row (e.g. "Pier\tStory\tCapacity").
    }
    out.push({
      line: i + 1,
      pier,
      story,
      capacityText,
      capacity: cap,
      ...(extraNonEmpty ? { tooManyColumns: true } : {}),
    });
  }
  return out;
}

export interface PierCapacityUnmatched {
  line: number;
  pier: string;
  story: string;
  capacityText: string;
  reason: "pier" | "story" | "no_walls" | "capacity" | "duplicate" | "columns";
}

export interface PierCapacityImportResult {
  model: Model;
  matchedRows: number;
  createdProperties: Id[];
  assignedAreas: number;
  unmatched: PierCapacityUnmatched[];
}

function isPierV2Capacity(p: HingeProperty): boolean {
  return (
    isSingleKind(effectiveHingeKind(p)) &&
    p.behaviour === "capacity" &&
    p.direction === "V2" &&
    p.over === "pier"
  );
}

function uniqueCapPropId(used: Set<Id>, cap: number): Id {
  const base = `V2-${Number(cap.toPrecision(6))}`;
  if (!used.has(base)) {
    used.add(base);
    return base;
  }
  let n = 2;
  while (used.has(`${base}-${n}`)) n++;
  const id = `${base}-${n}`;
  used.add(id);
  return id;
}

/**
 * Imports a `(pier, story, capacity)` list into the hinge library:
 * - One capacity-only V2 entry over `"pier"` per distinct positive capacity (reusing any matching entry).
 * - Assigned to every wall area matching `(pier, story)`, keeping each wall's section hinges intact.
 * - Rows matching no pier, no story, no wall area, or with an invalid capacity are returned in `unmatched`.
 */
export function importPierCapacityList(
  m: Model,
  rows: ParsedCapacityRow[],
  migrated?: MigratedWalls,
): PierCapacityImportResult {
  const knownPiers = new Set(modelPierIds(m));
  const knownStories = new Set(modelStoryIds(m));
  const nodeZ = new Map<Id, number>();
  for (const n of m.nodes) nodeZ.set(n.id, n.z);

  const areasByPierStory = new Map<string, Id[]>();
  for (const a of m.areas ?? []) {
    if (!a.pier) continue;
    const st = storyOfArea(m, a, nodeZ);
    if (!st) continue;
    const key = `${a.pier}\0${st}`;
    const list = areasByPierStory.get(key) ?? [];
    list.push(a.id);
    areasByPierStory.set(key, list);
  }

  const unmatched: PierCapacityUnmatched[] = [];
  const matchedByKey = new Map<string, { row: ParsedCapacityRow; areaIds: Id[]; capacity: number }>();

  for (const row of rows) {
    if (row.tooManyColumns) {
      unmatched.push({ line: row.line, pier: row.pier, story: row.story, capacityText: row.capacityText, reason: "columns" });
      continue;
    }
    if (row.capacity === null || !Number.isFinite(row.capacity) || !(row.capacity > 0)) {
      unmatched.push({ line: row.line, pier: row.pier, story: row.story, capacityText: row.capacityText, reason: "capacity" });
      continue;
    }
    if (!knownPiers.has(row.pier)) {
      unmatched.push({ line: row.line, pier: row.pier, story: row.story, capacityText: row.capacityText, reason: "pier" });
      continue;
    }
    if (!knownStories.has(row.story)) {
      unmatched.push({ line: row.line, pier: row.pier, story: row.story, capacityText: row.capacityText, reason: "story" });
      continue;
    }
    const key = `${row.pier}\0${row.story}`;
    const areaIds = areasByPierStory.get(key);
    if (!areaIds || areaIds.length === 0) {
      unmatched.push({ line: row.line, pier: row.pier, story: row.story, capacityText: row.capacityText, reason: "no_walls" });
      continue;
    }
    const prev = matchedByKey.get(key);
    if (prev) {
      unmatched.push({
        line: prev.row.line,
        pier: prev.row.pier,
        story: prev.row.story,
        capacityText: prev.row.capacityText,
        reason: "duplicate",
      });
    }
    matchedByKey.set(key, { row, areaIds, capacity: row.capacity });
  }

  unmatched.sort((a, b) => a.line - b.line);
  const matched = [...matchedByKey.values()];

  if (matched.length === 0) {
    return { model: m, matchedRows: 0, createdProperties: [], assignedAreas: 0, unmatched };
  }

  if (hasLegacyWalls(m) && !migrated) {
    throw new EditError("err.hingeWallReinfConflict", { id: matched[0].areaIds[0] });
  }

  const baseModel = migrated && hasLegacyWalls(m) ? applyMigratedWalls(m, migrated) : m;
  const model = clone(baseModel);
  const props: HingeProperty[] = model.hinge_properties ? [...model.hinge_properties] : [];
  const usedIds = new Set<Id>([
    ...props.map((p) => p.id),
    ...(model.hinge_rules ?? []).map((r) => r.id),
  ]);

  const capToPropId = new Map<number, Id>();
  for (const p of props) {
    if (isPierV2Capacity(p) && typeof p.capacity === "number" && !capToPropId.has(p.capacity)) {
      capToPropId.set(p.capacity, p.id);
    }
  }

  const createdProperties: Id[] = [];
  const areaById = new Map<Id, Area>();
  for (const a of model.areas ?? []) areaById.set(a.id, a);
  const secById = new Map((model.area_sections ?? []).map((s) => [s.id, s]));
  const assignedAreaSet = new Set<Id>();

  const propById = () => new Map(props.map((p) => [p.id, p]));

  for (const item of matched) {
    let propId = capToPropId.get(item.capacity);
    if (!propId) {
      propId = uniqueCapPropId(usedIds, item.capacity);
      props.push({
        id: propId,
        type: "single",
        behaviour: "capacity",
        direction: "V2",
        capacity: item.capacity,
        over: "pier",
      });
      capToPropId.set(item.capacity, propId);
      createdProperties.push(propId);
    }

    const pMap = propById();
    for (const aid of item.areaIds) {
      const a = areaById.get(aid);
      if (!a) continue;
      const baseHinges: AreaHinge[] =
        a.hinges !== undefined ? clone(a.hinges) : clone(secById.get(a.section)?.hinges ?? []);
      const firstCapIdx = baseHinges.findIndex((h) => {
        const p = pMap.get(h.property);
        return p !== undefined && isPierV2Capacity(p);
      });
      const nextHinges: AreaHinge[] = [];
      let placed = false;
      for (let idx = 0; idx < baseHinges.length; idx++) {
        const h = baseHinges[idx];
        const p = pMap.get(h.property);
        if (p !== undefined && isPierV2Capacity(p)) {
          if (idx === firstCapIdx) {
            nextHinges.push({ property: propId });
            placed = true;
          }
          // Any second/additional V2 pier capacity entry (e.g. top and bottom) is replaced by the single new entry.
          continue;
        }
        nextHinges.push(h);
      }
      if (!placed) nextHinges.push({ property: propId });
      a.hinges = nextHinges;
      assignedAreaSet.add(aid);
    }
  }

  model.hinge_properties = props;

  return {
    model,
    matchedRows: matched.length,
    createdProperties,
    assignedAreas: assignedAreaSet.size,
    unmatched,
  };
}

