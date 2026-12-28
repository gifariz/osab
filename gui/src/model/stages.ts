// Helpers for construction-stage load cases (`load_cases[].nonlinear.stages`).

import type { CaseResult, Id, LoadCase, Model, Results, Stage, StageLoadOn, StepTable } from "./types";
import { EditError } from "./ops/shared";
import { message, type Text } from "./messages";

/** Whether a load case is a construction-stage case (owns `nonlinear.stages`). */
export const isStagedCase = (c: Pick<LoadCase, "nonlinear"> | undefined): boolean =>
  Array.isArray(c?.nonlinear?.stages);

/** The display name of stage `index` (0-based): its `name` if non-empty, else `"Stage N"`. */
export function stageDisplayName(stage: Pick<Stage, "name"> | undefined, index: number): string {
  const n = stage?.name?.trim();
  return n ? n : `Stage ${index + 1}`;
}

/**
 * Resolves a stage's group name to its objects (matching `solver/src/model/stages.rs` `Stage::resolve`):
 * a listed group of that name wins; else the exact word `"All"` resolves to every joint, frame, link
 * and area in the model; anything else (including `"ALL"` or `"all"`) is unknown (`null`).
 */
export function resolveStageGroup(
  m: Model,
  groupId: Id,
): { nodes: Id[]; frames: Id[]; links: Id[]; areas: Id[] } | null {
  const g = (m.groups ?? []).find((x) => x.id === groupId);
  if (g) {
    return {
      nodes: g.nodes ?? [],
      frames: g.frames ?? [],
      links: g.links ?? [],
      areas: g.areas ?? [],
    };
  }
  if (groupId === "All") {
    return {
      nodes: m.nodes.map((n) => n.id),
      frames: m.frames.map((f) => f.id),
      links: m.links.map((l) => l.id),
      areas: m.areas.map((a) => a.id),
    };
  }
  return null;
}

/** Whether a `change` entry's group targets frame sections vs. area sections. */
function changeGroupKind(m: Model, groupId: Id): "frame" | "area" | "both" | "empty" {
  const g = resolveStageGroup(m, groupId);
  const hasFrames = (g?.frames.length ?? 0) > 0;
  const hasAreas = (g?.areas.length ?? 0) > 0;
  if (hasFrames && hasAreas) return "both";
  if (hasFrames) return "frame";
  if (hasAreas) return "area";
  return "empty";
}

function formatUse(caseId: Id, stage: Stage, index: number): string {
  return `${caseId} (${stageDisplayName(stage, index)})`;
}

/** Stages that reference a group (`add`, `remove`, `change`, or `loads[].on`). */
export function stageGroupUses(m: Model, groupId: Id): string[] {
  const out: string[] = [];
  for (const c of m.load_cases) {
    const stages = c.nonlinear?.stages;
    if (!Array.isArray(stages)) continue;
    stages.forEach((s, i) => {
      const used =
        (s.add ?? []).some((x) => x.group === groupId) ||
        (s.remove ?? []).some((x) => x.group === groupId) ||
        (s.change ?? []).some((x) => x.group === groupId) ||
        (s.loads ?? []).some((l) => typeof l.on === "object" && l.on !== null && l.on.group === groupId);
      if (used) out.push(formatUse(c.id, s, i));
    });
  }
  return out;
}

/** Stages that reference a load pattern (`loads[].pattern`). */
export function stagePatternUses(m: Model, patternId: Id): string[] {
  const out: string[] = [];
  for (const c of m.load_cases) {
    const stages = c.nonlinear?.stages;
    if (!Array.isArray(stages)) continue;
    stages.forEach((s, i) => {
      if ((s.loads ?? []).some((l) => l.pattern === patternId)) out.push(formatUse(c.id, s, i));
    });
  }
  return out;
}

/** Stages that reference a frame section (`change[].section`). */
export function stageSectionUses(m: Model, sectionId: Id): string[] {
  const out: string[] = [];
  const alsoArea = m.area_sections.some((s) => s.id === sectionId);
  for (const c of m.load_cases) {
    const stages = c.nonlinear?.stages;
    if (!Array.isArray(stages)) continue;
    stages.forEach((s, i) => {
      const used = (s.change ?? []).some((ch) => {
        if (ch.section !== sectionId) return false;
        const kind = changeGroupKind(m, ch.group);
        return kind === "frame" || kind === "both" || (kind === "empty" && !alsoArea);
      });
      if (used) out.push(formatUse(c.id, s, i));
    });
  }
  return out;
}

/** Stages that reference an area section (`change[].section`). */
export function stageAreaSectionUses(m: Model, sectionId: Id): string[] {
  const out: string[] = [];
  const alsoFrame = m.sections.some((s) => s.id === sectionId);
  for (const c of m.load_cases) {
    const stages = c.nonlinear?.stages;
    if (!Array.isArray(stages)) continue;
    stages.forEach((s, i) => {
      const used = (s.change ?? []).some((ch) => {
        if (ch.section !== sectionId) return false;
        const kind = changeGroupKind(m, ch.group);
        return kind === "area" || kind === "both" || (kind === "empty" && !alsoFrame);
      });
      if (used) out.push(formatUse(c.id, s, i));
    });
  }
  return out;
}

/** Renames a group across every stage of every load case in `m` (mutates `m`). */
export function renameGroupInStages(m: Model, oldId: Id, id: Id) {
  for (const c of m.load_cases) {
    for (const s of c.nonlinear?.stages ?? []) {
      for (const a of s.add ?? []) if (a.group === oldId) a.group = id;
      for (const r of s.remove ?? []) if (r.group === oldId) r.group = id;
      for (const ch of s.change ?? []) if (ch.group === oldId) ch.group = id;
      for (const l of s.loads ?? []) {
        if (typeof l.on === "object" && l.on !== null && l.on.group === oldId) l.on.group = id;
      }
    }
  }
}

/** Renames a load pattern across every stage of every load case in `m` (mutates `m`). */
export function renamePatternInStages(m: Model, oldId: Id, id: Id) {
  for (const c of m.load_cases) {
    for (const s of c.nonlinear?.stages ?? []) {
      for (const l of s.loads ?? []) if (l.pattern === oldId) l.pattern = id;
    }
  }
}

/** Renames a frame section across every stage of every load case in `m` (mutates `m`). */
export function renameSectionInStages(m: Model, oldId: Id, id: Id) {
  const alsoArea = m.area_sections.some((s) => s.id === oldId);
  for (const c of m.load_cases) {
    for (const s of c.nonlinear?.stages ?? []) {
      for (const ch of s.change ?? []) {
        if (ch.section !== oldId) continue;
        const kind = changeGroupKind(m, ch.group);
        if (kind === "frame" || kind === "both" || (kind === "empty" && !alsoArea)) ch.section = id;
      }
    }
  }
}

/** Renames an area section across every stage of every load case in `m` (mutates `m`). */
export function renameAreaSectionInStages(m: Model, oldId: Id, id: Id) {
  const alsoFrame = m.sections.some((s) => s.id === oldId);
  for (const c of m.load_cases) {
    for (const s of c.nonlinear?.stages ?? []) {
      for (const ch of s.change ?? []) {
        if (ch.section !== oldId) continue;
        const kind = changeGroupKind(m, ch.group);
        if (kind === "area" || kind === "both" || (kind === "empty" && !alsoFrame)) ch.section = id;
      }
    }
  }
}

/**
 * Cleans a stage on Apply: omits default values (empty name, days 0, scale 1, loads "keep", empty lists),
 * always writes `on`, and preserves unknown/future fields (e.g. `age`).
 */
export function cleanStage(raw: Stage): Stage {
  const out = structuredClone(raw) as Stage & Record<string, unknown>;
  const name = typeof out.name === "string" ? out.name.trim() : "";
  if (name) out.name = name;
  else delete out.name;

  if (typeof out.days === "number" && Number.isFinite(out.days) && out.days !== 0) out.days = out.days;
  else delete out.days;

  if (Array.isArray(out.remove) && out.remove.length > 0) {
    out.remove = out.remove.map((r) => ({ ...r, group: String(r.group) }));
  } else {
    delete out.remove;
  }

  if (Array.isArray(out.change) && out.change.length > 0) {
    out.change = out.change.map((ch) => {
      const item = { ...ch, group: String(ch.group), section: String(ch.section) };
      if (item.loads === "drop") item.loads = "drop";
      else delete item.loads;
      return item;
    });
  } else {
    delete out.change;
  }

  if (Array.isArray(out.add) && out.add.length > 0) {
    out.add = out.add.map((a) => ({ ...a, group: String(a.group) }));
  } else {
    delete out.add;
  }

  if (Array.isArray(out.loads) && out.loads.length > 0) {
    out.loads = out.loads.map((l) => {
      const on: StageLoadOn =
        typeof l.on === "object" && l.on !== null ? { ...l.on, group: String(l.on.group) } : l.on;
      const item = { ...l, pattern: String(l.pattern), on };
      if (typeof item.scale === "number" && Number.isFinite(item.scale) && item.scale !== 1) item.scale = item.scale;
      else delete item.scale;
      return item;
    });
  } else {
    delete out.loads;
  }

  return out;
}

/** A copy of `m` containing `loadCase` and any predecessor load cases in its `continue_from` chain (in model order), for checking stages via `backend.mesh`. */
export function singleStagedCaseModel(m: Model, loadCase: LoadCase): Model {
  const copy = structuredClone(m);
  const byId = new Map(m.load_cases.map((c) => [c.id, c]));
  const needed = new Set<Id>();
  for (let cur = loadCase.nonlinear?.continue_from; cur !== undefined && !needed.has(cur); ) {
    const prev = byId.get(cur);
    if (!prev) break;
    needed.add(prev.id);
    cur = prev.nonlinear?.continue_from ?? prev.stiffness_from;
  }
  const chain = m.load_cases.filter((c) => needed.has(c.id) && c.id !== loadCase.id).map((c) => structuredClone(c));
  copy.load_cases = [...chain, structuredClone(loadCase)];
  copy.load_combinations = [];
  delete copy.modal;
  delete copy.modal_cases;
  delete copy.spectrum_cases;
  delete copy.buckling_cases;
  delete copy.history_cases;
  delete copy.not_run;
  return copy;
}

export interface ParsedStageMessage {
  /** 0-based stage index if the message belongs to a specific stage of `caseId`, else `null` (shown at top of form). */
  stageIndex: number | null;
  text: string;
}

/**
 * Routes a solver/mesh refusal message to a stage of `caseId` (if it starts with `"load case <caseId>: stage <name>: "`),
 * matching by the model's own stage names and taking the longest match (so a stage name containing `": "` works).
 * Any message of this case without a stage, or any other message, returns `stageIndex: null`.
 */
export function parseStageMessage(message: string, caseId: Id, stages: readonly Pick<Stage, "name">[]): ParsedStageMessage {
  const casePrefix = `load case ${caseId}: `;
  const idx = message.indexOf(casePrefix);
  if (idx < 0 || (idx > 0 && !message.slice(0, idx).endsWith(": "))) {
    return { stageIndex: null, text: message };
  }
  const rest = message.slice(idx + casePrefix.length);
  if (!rest.startsWith("stage ")) {
    return { stageIndex: null, text: message };
  }
  const afterStage = rest.slice("stage ".length);
  let bestIndex: number | null = null;
  let bestLen = -1;
  stages.forEach((s, i) => {
    const name = stageDisplayName(s, i);
    if ((afterStage.startsWith(`${name}: `) || afterStage === name) && name.length > bestLen) {
      bestLen = name.length;
      bestIndex = i;
    }
  });
  return { stageIndex: bestIndex, text: message };
}

/**
 * Checks whether `model`'s stage names for `caseId` still match the results' `resultStageNames`.
 * Returns the model's stage list if they match, or `null` if the model was edited after the run
 * (different stage names or fewer stages than results).
 */
export function modelStagesMatch(
  model: Model | null | undefined,
  caseId: Id,
  resultStageNames?: readonly string[] | null,
): Stage[] | null {
  const lc = model?.load_cases.find((c) => c.id === caseId);
  if (!lc || !isStagedCase(lc)) return null;
  const stages = lc.nonlinear!.stages!;
  if (resultStageNames && resultStageNames.length > 0) {
    if (resultStageNames.length > stages.length) return null;
    for (let i = 0; i < resultStageNames.length; i++) {
      if (resultStageNames[i] !== stageDisplayName(stages[i], i)) return null;
    }
  }
  return stages;
}

/**
 * Cumulative days before 0-based `stageIndex` (a stage's own days pass after its loads).
 * Returns `null` when `stages` is null or no stage in the case has days > 0.
 */
export function stageDayAt(stages: readonly Stage[] | null | undefined, stageIndex: number): number | null {
  if (!stages || !stages.some((s) => (s.days ?? 0) > 0)) return null;
  let sum = 0;
  for (let i = 0; i < stageIndex && i < stages.length; i++) {
    sum += stages[i]?.days ?? 0;
  }
  return sum;
}

export interface ParsedStoppedStage {
  stoppedStageIndex: number | null;
  stoppedStageName: string | null;
  reason: string;
  /** 0-based index of the stage whose results are shown (`-1` when stopped in stage 0, `null` if unknown). */
  shownStageIndex: number | null;
  shownStageName: string | null;
}

/** Parses a staged case's `stopped` text into stopped/shown stage indices and names (no i18n dependency). */
export function parseStoppedStage(
  model: Model | null | undefined,
  caseId: Id,
  stopped: string,
  table?: StepTable | null,
): ParsedStoppedStage {
  const lc = model?.load_cases.find((c) => c.id === caseId);
  const modelStages = lc && isStagedCase(lc) ? lc.nonlinear!.stages! : [];
  const stageNames = table?.stages?.length ? table.stages : modelStages.map((s, i) => stageDisplayName(s, i));

  if (stopped.startsWith("stage ")) {
    const after = stopped.slice("stage ".length);
    let bestIdx: number | null = null;
    let bestLen = -1;
    stageNames.forEach((name, i) => {
      if ((after.startsWith(`${name}: `) || after === name) && name.length > bestLen) {
        bestLen = name.length;
        bestIdx = i;
      }
    });
    if (bestIdx !== null) {
      const name = stageNames[bestIdx];
      const reason = after.startsWith(`${name}: `) ? after.slice(name.length + 2) : "";
      if (bestIdx === 0) {
        return { stoppedStageIndex: 0, stoppedStageName: name, reason, shownStageIndex: -1, shownStageName: null };
      }
      return {
        stoppedStageIndex: bestIdx,
        stoppedStageName: name,
        reason,
        shownStageIndex: bestIdx - 1,
        shownStageName: stageNames[bestIdx - 1],
      };
    }
    const colon = after.indexOf(": ");
    if (colon >= 0) {
      return {
        stoppedStageIndex: null,
        stoppedStageName: after.slice(0, colon),
        reason: after.slice(colon + 2),
        shownStageIndex: null,
        shownStageName: null,
      };
    }
  }
  return { stoppedStageIndex: null, stoppedStageName: null, reason: stopped, shownStageIndex: null, shownStageName: null };
}

// ---- Part 5: stage inventory (present parts and sections after stage n) ----

export interface StageInventory {
  frames: Set<Id>;
  areas: Set<Id>;
  links: Set<Id>;
  nodes: Set<Id>;
  frameSections: Map<Id, Id>;
  areaSections: Map<Id, Id>;
}

/** Direct predecessor case id of any load, modal, buckling, or history case. */
function caseSourceId(model: Model, id: Id): Id | undefined {
  const lc = model.load_cases.find((c) => c.id === id);
  if (lc) return lc.nonlinear?.continue_from ?? lc.stiffness_from;
  const hc = (model.history_cases ?? []).find((h) => h.id === id);
  if (hc) return hc.continue_from;
  const mc = (model.modal_cases ?? (model.modal ? [model.modal] : [])).find((x) => x.id === id);
  if (mc) return mc.stiffness_from;
  const bk = (model.buckling_cases ?? []).find((x) => x.id === id);
  if (bk) return bk.stiffness_from;
  return undefined;
}

/** Whether `caseId` itself is staged or its predecessor chain contains a staged case. */
export function chainHasStaged(model: Model, caseId: Id): boolean {
  const seen = new Set<Id>();
  for (let cur: Id | undefined = caseId; cur !== undefined && !seen.has(cur); ) {
    seen.add(cur);
    const lc = model.load_cases.find((c) => c.id === cur);
    if (lc && isStagedCase(lc)) return true;
    cur = caseSourceId(model, cur);
  }
  return false;
}

/** The static load case id that a history case's `continue_from` chain starts from, if its chain holds a staged case. */
export function stagedHistorySource(model: Model, historyId: Id): Id | undefined {
  const seen = new Set<Id>();
  let cur: Id | undefined = historyId;
  while (cur !== undefined && !seen.has(cur)) {
    seen.add(cur);
    const hc = (model.history_cases ?? []).find((h) => h.id === cur);
    if (hc) {
      cur = hc.continue_from;
      continue;
    }
    const lc = model.load_cases.find((c) => c.id === cur);
    if (lc && chainHasStaged(model, lc.id)) return lc.id;
    return undefined;
  }
  return undefined;
}

function populateNodes(model: Model, inv: StageInventory) {
  inv.nodes.clear();
  for (const f of model.frames) {
    if (inv.frames.has(f.id)) {
      inv.nodes.add(f.nodes[0]);
      inv.nodes.add(f.nodes[1]);
    }
  }
  for (const a of model.areas) {
    if (inv.areas.has(a.id)) {
      for (const nid of a.nodes) inv.nodes.add(nid);
    }
  }
  for (const l of model.links) {
    if (inv.links.has(l.id)) {
      inv.nodes.add(l.nodes[0]);
      inv.nodes.add(l.nodes[1]);
    }
  }
}

/** Inventory with every sectioned object present (after an ordinary nonlinear static case with no staged ancestor). */
function wholeSectionedInventory(model: Model): StageInventory {
  const frames = new Set<Id>();
  const areas = new Set<Id>();
  const links = new Set<Id>();
  const frameSections = new Map<Id, Id>();
  const areaSections = new Map<Id, Id>();
  for (const f of model.frames) {
    if (f.section && f.section !== "None") {
      frames.add(f.id);
      frameSections.set(f.id, f.section);
    }
  }
  for (const a of model.areas) {
    if (a.section && a.section !== "None" && !a.opening) {
      areas.add(a.id);
      areaSections.set(a.id, a.section);
    }
  }
  for (const l of model.links) links.add(l.id);
  const inv: StageInventory = { frames, areas, links, nodes: new Set(), frameSections, areaSections };
  populateNodes(model, inv);
  return inv;
}

interface BuiltState {
  inv: StageInventory;
  /** Latest section of a frame/area (kept when removed and added back). */
  keptFrameSections: Map<Id, Id>;
  keptAreaSections: Map<Id, Id>;
  /** `"frame:id"` or `"area:id"` -> where its section changed (for self-weight refusal across chains). */
  changed: Map<string, { stage: string; caseId?: Id }>;
}

function emptyBuiltState(): BuiltState {
  return {
    inv: { frames: new Set(), areas: new Set(), links: new Set(), nodes: new Set(), frameSections: new Map(), areaSections: new Map() },
    keptFrameSections: new Map(),
    keptAreaSections: new Map(),
    changed: new Map(),
  };
}

function cloneBuiltState(s: BuiltState): BuiltState {
  return {
    inv: {
      frames: new Set(s.inv.frames),
      areas: new Set(s.inv.areas),
      links: new Set(s.inv.links),
      nodes: new Set(s.inv.nodes),
      frameSections: new Map(s.inv.frameSections),
      areaSections: new Map(s.inv.areaSections),
    },
    keptFrameSections: new Map(s.keptFrameSections),
    keptAreaSections: new Map(s.keptAreaSections),
    changed: new Map(s.changed),
  };
}

function applyStages(model: Model, state: BuiltState, stages: Stage[], lastIndex: number, sourceCaseId?: Id) {
  const origFrameSec = new Map(model.frames.map((f) => [f.id, f.section]));
  const origAreaSec = new Map(model.areas.map((a) => [a.id, a.section]));
  const frameSecIds = new Set(model.sections.map((s) => s.id));
  const areaSecIds = new Set(model.area_sections.map((s) => s.id));
  const last = Math.min(lastIndex, stages.length - 1);

  for (let i = 0; i <= last; i++) {
    const st = stages[i];
    const stageName = stageDisplayName(st, i);
    // 1. Remove
    for (const rem of st.remove ?? []) {
      const g = resolveStageGroup(model, rem.group);
      if (!g) continue;
      for (const fid of g.frames) {
        state.inv.frames.delete(fid);
        state.inv.frameSections.delete(fid);
      }
      for (const aid of g.areas) {
        state.inv.areas.delete(aid);
        state.inv.areaSections.delete(aid);
      }
      for (const lid of g.links) state.inv.links.delete(lid);
    }
    // 2. Change section
    for (const ch of st.change ?? []) {
      const g = resolveStageGroup(model, ch.group);
      if (!g) continue;
      if (ch.section && frameSecIds.has(ch.section)) {
        for (const fid of g.frames) {
          if (state.inv.frames.has(fid)) {
            state.inv.frameSections.set(fid, ch.section);
            state.keptFrameSections.set(fid, ch.section);
            state.changed.set(`frame:${fid}`, { stage: stageName, caseId: sourceCaseId });
          }
        }
      }
      if (ch.section && areaSecIds.has(ch.section)) {
        for (const aid of g.areas) {
          if (state.inv.areas.has(aid)) {
            state.inv.areaSections.set(aid, ch.section);
            state.keptAreaSections.set(aid, ch.section);
            state.changed.set(`area:${aid}`, { stage: stageName, caseId: sourceCaseId });
          }
        }
      }
    }
    // 3. Add (a changed section stays when the part comes in again)
    for (const addItem of st.add ?? []) {
      const g = resolveStageGroup(model, addItem.group);
      if (!g) continue;
      for (const fid of g.frames) {
        const sec = state.keptFrameSections.get(fid) ?? origFrameSec.get(fid);
        if (sec && sec !== "None") {
          state.inv.frames.add(fid);
          state.inv.frameSections.set(fid, sec);
        }
      }
      for (const aid of g.areas) {
        const sec = state.keptAreaSections.get(aid) ?? origAreaSec.get(aid);
        if (sec && sec !== "None") {
          state.inv.areas.add(aid);
          state.inv.areaSections.set(aid, sec);
        }
      }
      for (const lid of g.links) {
        if (model.links.some((l) => l.id === lid)) state.inv.links.add(lid);
      }
    }
  }
  populateNodes(model, state.inv);
}

/** Built state at the END of `caseId` (recursive through `continue_from` / `stiffness_from`). */
function builtAtEnd(model: Model, caseId: Id, visited = new Set<Id>()): BuiltState | null {
  if (visited.has(caseId)) return null;
  visited.add(caseId);
  const lc = model.load_cases.find((c) => c.id === caseId);
  if (lc) {
    const prevId = lc.nonlinear?.continue_from ?? lc.stiffness_from;
    const before = prevId !== undefined ? builtAtEnd(model, prevId, visited) : null;
    if (isStagedCase(lc)) {
      const st = before ? cloneBuiltState(before) : emptyBuiltState();
      const stages = lc.nonlinear!.stages!;
      if (stages.length) applyStages(model, st, stages, stages.length - 1, lc.id);
      return st;
    }
    if (before) return before;
    if (lc.nonlinear) {
      const inv = wholeSectionedInventory(model);
      return {
        inv,
        keptFrameSections: new Map(inv.frameSections),
        keptAreaSections: new Map(inv.areaSections),
        changed: new Map(),
      };
    }
    return null;
  }
  const src = caseSourceId(model, caseId);
  return src !== undefined ? builtAtEnd(model, src, visited) : null;
}

/**
 * ONE function: works out from `caseId` and `model` what is present after 0-based `stageIndex`
 * (starting from the end of `continue_from` when set, then remove, change, add in solver order;
 * a joint is present when a frame, area or link at it is present; and each present frame/area's section).
 * `stageIndex < 0` returns the inventory before stage 0 (empty when starting from zero, or the predecessor's end).
 */
export function stageInventory(model: Model, caseId: Id, stageIndex: number): StageInventory | null {
  const lc = model.load_cases.find((c) => c.id === caseId);
  if (!lc || !isStagedCase(lc)) return null;
  const stages = lc.nonlinear!.stages!;
  const before = lc.nonlinear?.continue_from ? builtAtEnd(model, lc.nonlinear.continue_from, new Set([caseId])) : null;
  const state = before ? cloneBuiltState(before) : emptyBuiltState();
  if (stageIndex >= 0 && stages.length) {
    applyStages(model, state, stages, stageIndex, lc.id);
  }
  return state.inv;
}

/** End inventory for any case (staged, linear, modal, buckling, nonlinear, direct history) whose chain includes a staged case; null otherwise. */
export function caseEndInventory(model: Model, caseId: Id): StageInventory | null {
  if (!chainHasStaged(model, caseId)) return null;
  return builtAtEnd(model, caseId)?.inv ?? null;
}

/** Checks staged chains (solver/src/check/stages.rs): auto lateral loads on incomplete building, kept P-Delta on section change/re-add, and self-weight on changed section across chains. */
export function checkStagedChains(model: Model) {
  if (!model.load_cases.some((c) => isStagedCase(c))) return;

  const keptPDeltaOf = (c: LoadCase): Id | undefined => {
    if (c.nonlinear?.geometry === "p-delta") return undefined;
    const seen = new Set<Id>([c.id]);
    for (let cur = c.nonlinear?.continue_from; cur !== undefined && !seen.has(cur); ) {
      seen.add(cur);
      const prev = model.load_cases.find((x) => x.id === cur);
      if (!prev) return undefined;
      if (prev.nonlinear?.geometry === "p-delta") return prev.id;
      cur = prev.nonlinear?.continue_from;
    }
    return undefined;
  };

  for (const c of model.load_cases) {
    if (!isStagedCase(c) && chainHasStaged(model, c.id)) {
      const hasLateral = c.loads.some((pl) => {
        const p = model.load_patterns.find((x) => x.id === pl.pattern);
        return !!p && (!!p.wind_loads?.length || p.auto !== undefined || p.wind !== undefined || p.seismic !== undefined || p.seismic_spectrum !== undefined);
      });
      if (hasLateral) {
        const inv = caseEndInventory(model, c.id);
        const named = c.nonlinear?.continue_from ?? c.stiffness_from ?? c.id;
        if (inv) {
          const missing: Text[] = [];
          for (const f of model.frames) {
            if (!f.section || f.section === "None") continue;
            if (!inv.frames.has(f.id)) missing.push(message("err.stagedObjFrame", { id: f.id }));
          }
          for (const a of model.areas) {
            if (!a.section || a.section === "None" || a.opening) continue;
            if (!inv.areas.has(a.id)) missing.push(message("err.stagedObjArea", { id: a.id }));
          }
          for (const l of model.links) {
            if (!inv.links.has(l.id)) missing.push(message("err.stagedObjLink", { id: l.id }));
          }
          if (missing.length) {
            const count = missing.length;
            const noun = message(count === 1 ? "err.stagedObjOne" : "err.stagedObjMany");
            const head: Text = { parts: missing.slice(0, 5), separator: ", " };
            const shown: Text = count > 5 ? message("err.stagedMore", { items: head, n: count - 5 }) : head;
            throw new EditError("err.stagedAutoLateralMissing", { id: c.id, count: String(count), noun, named, shown });
          }
        }
      }
      continue;
    }
    if (!isStagedCase(c)) continue;

    const stages = c.nonlinear!.stages!;
    const before = c.nonlinear?.continue_from ? builtAtEnd(model, c.nonlinear.continue_from, new Set([c.id])) : null;
    const state = before ? cloneBuiltState(before) : emptyBuiltState();
    const keeps = keptPDeltaOf(c);
    const gone = new Set<string>();

    for (let i = 0; i < stages.length; i++) {
      const s = stages[i];
      const stageName = stageDisplayName(s, i);
      if (keeps) {
        let what: Text | null = null;
        for (const addItem of s.add ?? []) {
          const g = resolveStageGroup(model, addItem.group);
          if (!g) continue;
          const backF = g.frames.find((id) => gone.has(`frame:${id}`));
          const backA = g.areas.find((id) => gone.has(`area:${id}`));
          const backL = g.links.find((id) => gone.has(`link:${id}`));
          if (backF) { what = message("err.stagedAddsBack", { object: message("err.stagedObjFrame", { id: backF }) }); break; }
          if (backA) { what = message("err.stagedAddsBack", { object: message("err.stagedObjArea", { id: backA }) }); break; }
          if (backL) { what = message("err.stagedAddsBack", { object: message("err.stagedObjLink", { id: backL }) }); break; }
        }
        if (!what && (s.change?.length ?? 0) > 0) what = message("err.stagedChangesSection");
        if (what) {
          throw new EditError("err.stagedKeptPDelta", { id: c.id, stage: stageName, what, from: keeps });
        }
        for (const rem of s.remove ?? []) {
          const g = resolveStageGroup(model, rem.group);
          if (!g) continue;
          for (const id of g.frames) gone.add(`frame:${id}`);
          for (const id of g.areas) gone.add(`area:${id}`);
          for (const id of g.links) gone.add(`link:${id}`);
        }
      }

      // Track newly added in this stage so `on: "added"` works for self-weight check
      const prevFrames = new Set(state.inv.frames);
      const prevAreas = new Set(state.inv.areas);
      applyStages(model, state, [s], 0, c.id);
      const addedFrames = new Set([...state.inv.frames].filter((id) => !prevFrames.has(id)));
      const addedAreas = new Set([...state.inv.areas].filter((id) => !prevAreas.has(id)));

      for (const l of s.loads ?? []) {
        const p = model.load_patterns.find((x) => x.id === l.pattern);
        if (!p || (p.self_weight ?? 0) * (l.scale ?? 1) === 0) continue;
        const groupSet = typeof l.on === "object" && l.on !== null ? resolveStageGroup(model, l.on.group) : null;
        for (const [key, info] of state.changed) {
          const [kind, objId] = key.split(":");
          const present = kind === "frame" ? state.inv.frames.has(objId) : state.inv.areas.has(objId);
          if (!present) continue;
          let acts = false;
          if (l.on === "all") acts = true;
          else if (l.on === "added") acts = kind === "frame" ? addedFrames.has(objId) : addedAreas.has(objId);
          else if (groupSet) acts = kind === "frame" ? groupSet.frames.includes(objId) : groupSet.areas.includes(objId);
          if (acts) {
            const object = message(kind === "frame" ? "err.stagedObjFrame" : "err.stagedObjArea", { id: objId });
            const where = info.caseId && info.caseId !== c.id
              ? message("err.stagedStageOfCase", { stage: info.stage, case: info.caseId })
              : message("err.stagedStage", { stage: info.stage });
            throw new EditError("err.stagedSelfWeightChanged", { id: c.id, stage: stageName, pattern: l.pattern, object, where });
          }
        }
      }
    }
  }
}

/** Thickness of an area section id in `model` (NaN if missing/non-positive). */
function areaSectionThickness(model: Model, secId: Id | undefined): number {
  if (!secId) return NaN;
  const sec = model.area_sections.find((x) => x.id === secId);
  return sec?.thickness && sec.thickness > 0 ? sec.thickness : NaN;
}

/** Collects areas whose thickness changes across the given 0-based stage indices of staged case `caseId`. */
function changingThicknessInCase(model: Model, caseId: Id, stageIndices: number[]): Set<Id> {
  const seen = new Map<Id, number>();
  const changed = new Set<Id>();
  for (const idx of stageIndices) {
    const inv = stageInventory(model, caseId, idx);
    if (!inv) continue;
    for (const [aid, secId] of inv.areaSections) {
      const th = areaSectionThickness(model, secId);
      if (!Number.isFinite(th)) continue;
      const prev = seen.get(aid);
      if (prev === undefined) seen.set(aid, th);
      else if (Math.abs(prev - th) > 1e-12) changed.add(aid);
    }
  }
  return changed;
}

/** Collects all staged load case ids referenced (directly or transitively) by load combination `comboId`. */
function stagedCasesInCombination(model: Model, comboId: Id, visited = new Set<Id>()): Id[] {
  if (visited.has(comboId)) return [];
  visited.add(comboId);
  const combo = model.load_combinations.find((x) => x.id === comboId);
  if (!combo) return [];
  const out: Id[] = [];
  for (const it of combo.items) {
    if (!it.case) continue;
    const lc = model.load_cases.find((x) => x.id === it.case);
    if (lc && isStagedCase(lc)) {
      if (!out.includes(lc.id)) out.push(lc.id);
    } else if (model.load_combinations.some((x) => x.id === it.case)) {
      for (const id of stagedCasesInCombination(model, it.case, visited)) {
        if (!out.includes(id)) out.push(id);
      }
    }
  }
  return out;
}

export interface StageResultContext {
  /** IDs of objects absent in this result (null when nothing should be hidden, e.g. non-staged, combo, or edited model). */
  absent: { nodes: Id[]; frames: Id[]; links: Id[]; areas: Id[] } | null;
  /** Area -> section ID active in this stage (null for Max/Min/combo or non-staged/edited). */
  areaSections: Map<Id, Id> | null;
  /** Areas whose thickness changes across stages in this Max/Min or combination (must show no shell stress). */
  noStressAreas: Set<Id>;
}

/**
 * Computes absent objects and area section/thickness overrides for a `CaseResult`.
 * - Single stage step or `"last"` (including stopped): hides absent parts, uses that stage's area sections.
 * - Max/Min of a staged case: hides only parts absent in ALL saved stages; suppresses stress on areas with changing thickness.
 * - Combination: hides nothing; suppresses stress on areas whose thickness changes in any referenced staged case.
 * - Edited model whose stage names no longer match `table.stages`: hides nothing, no overrides.
 */
export function stageResultContext(
  model: Model,
  _results: Results | null | undefined,
  c: CaseResult | undefined,
  table?: StepTable | null,
): StageResultContext {
  const empty: StageResultContext = { absent: null, areaSections: null, noStressAreas: new Set() };
  if (!c) return empty;

  const absentOf = (present: { nodes: Set<Id>; frames: Set<Id>; links: Set<Id>; areas: Set<Id> }) => ({
    nodes: model.nodes.filter((n) => !present.nodes.has(n.id)).map((n) => n.id),
    frames: model.frames.filter((f) => !present.frames.has(f.id)).map((f) => f.id),
    links: model.links.filter((l) => !present.links.has(l.id)).map((l) => l.id),
    areas: model.areas.filter((a) => !present.areas.has(a.id)).map((a) => a.id),
  });

  // Combination: hide a part only when NO leaf case in it has it; suppress stress on areas with changing thickness.
  if (c.combination !== undefined) {
    const noStress = new Set<Id>();
    for (const scId of stagedCasesInCombination(model, c.id)) {
      const lc = model.load_cases.find((x) => x.id === scId);
      const n = lc?.nonlinear?.stages?.length ?? 0;
      const allIdx = Array.from({ length: n }, (_, i) => i);
      for (const aid of changingThicknessInCase(model, scId, allIdx)) noStress.add(aid);
    }
    const leafIds: Id[] = [];
    const collectLeaves = (comboId: Id, seen = new Set<Id>()) => {
      if (seen.has(comboId)) return;
      seen.add(comboId);
      const combo = model.load_combinations.find((x) => x.id === comboId);
      if (!combo) return;
      for (const it of combo.items) {
        if (it.case) leafIds.push(it.case);
        else if (it.combo) collectLeaves(it.combo, seen);
      }
    };
    collectLeaves(c.id);
    let comboAbsent: StageResultContext["absent"] = null;
    if (leafIds.length > 0 && leafIds.every((lid) => chainHasStaged(model, lid))) {
      const present = { nodes: new Set<Id>(), frames: new Set<Id>(), links: new Set<Id>(), areas: new Set<Id>() };
      for (const lid of leafIds) {
        const inv = caseEndInventory(model, lid);
        if (!inv) continue;
        inv.nodes.forEach((id) => present.nodes.add(id));
        inv.frames.forEach((id) => present.frames.add(id));
        inv.links.forEach((id) => present.links.add(id));
        inv.areas.forEach((id) => present.areas.add(id));
      }
      comboAbsent = absentOf(present);
    }
    return { absent: comboAbsent, areaSections: null, noStressAreas: noStress };
  }

  const matched = modelStagesMatch(model, c.id, table?.stages);
  if (!matched) {
    // If c.id is itself a staged case whose stage names no longer match `table.stages` (edited model), hide nothing.
    const selfLc = model.load_cases.find((x) => x.id === c.id);
    if (selfLc && isStagedCase(selfLc)) return empty;
    // Non-staged case whose predecessor chain includes a staged case (linear, nonlinear, direct history).
    const inv = caseEndInventory(model, c.id);
    if (!inv) return empty;
    return { absent: absentOf(inv), areaSections: inv.areaSections, noStressAreas: new Set() };
  }

  // Max or Min of a staged case: hide only what is present in NONE of the saved stages.
  if (c.step === "max" || c.step === "min") {
    const savedIndices = table?.rows.length
      ? [...new Set(table.rows.map((r) => r.stage - 1))].filter((i) => i >= 0 && i < matched.length)
      : matched.map((_, i) => i);
    const present = { nodes: new Set<Id>(), frames: new Set<Id>(), links: new Set<Id>(), areas: new Set<Id>() };
    for (const idx of savedIndices) {
      const inv = stageInventory(model, c.id, idx);
      if (!inv) continue;
      inv.nodes.forEach((id) => present.nodes.add(id));
      inv.frames.forEach((id) => present.frames.add(id));
      inv.links.forEach((id) => present.links.add(id));
      inv.areas.forEach((id) => present.areas.add(id));
    }
    return {
      absent: absentOf(present),
      areaSections: null,
      noStressAreas: changingThicknessInCase(model, c.id, savedIndices),
    };
  }

  // Specific saved step of a staged case.
  if (typeof c.step === "number") {
    const row = table?.rows.find((r) => r.number === c.step);
    if (!row) return empty;
    const inv = stageInventory(model, c.id, row.stage - 1);
    if (!inv) return empty;
    return { absent: absentOf(inv), areaSections: inv.areaSections, noStressAreas: new Set() };
  }

  // Single result ("last" or stopped without step table).
  let stageIdx = matched.length - 1;
  if (c.stopped) {
    const info = parseStoppedStage(model, c.id, c.stopped, table);
    if (info.shownStageIndex === null) return empty;
    stageIdx = info.shownStageIndex;
  }
  const inv = stageInventory(model, c.id, stageIdx);
  if (!inv) return empty;
  return { absent: absentOf(inv), areaSections: inv.areaSections, noStressAreas: new Set() };
}

/**
 * Absent object sets for a single-stage result (never for Max/Min or combinations, where zeros are kept).
 * Used by result views (Hinge States, diagrams, contours, reactions) and result tables so absent parts
 * never display false zero values, whether "Hide parts that are not there" is on or off.
 */
export function stageAbsentSets(
  model: Model,
  results: Results | null | undefined,
  c: CaseResult | undefined,
  table?: StepTable | null,
): { nodes: Set<Id>; frames: Set<Id>; links: Set<Id>; areas: Set<Id> } | null {
  if (!c || c.combination !== undefined || c.step === "max" || c.step === "min") return null;
  const ctx = stageResultContext(model, results, c, table);
  if (!ctx.absent) return null;
  return {
    nodes: new Set(ctx.absent.nodes),
    frames: new Set(ctx.absent.frames),
    links: new Set(ctx.absent.links),
    areas: new Set(ctx.absent.areas),
  };
}

/**
 * Shell thickness for `area` in `c`:
 * - returns `NaN` when `area` is in `noStressAreas` (thickness changes across stages at Max/Min/combo),
 * - uses the stage's area section when viewing a specific stage,
 * - otherwise falls back to the model's drawn area section.
 */
export function stageShellThickness(
  model: Model,
  results: Results | null | undefined,
  c: CaseResult | undefined,
  areaId: Id,
  table?: StepTable | null,
): number {
  const ctx = stageResultContext(model, results, c, table);
  if (ctx.noStressAreas.has(areaId)) return NaN;
  const secId = ctx.areaSections?.get(areaId) ?? model.areas.find((a) => a.id === areaId)?.section;
  return areaSectionThickness(model, secId);
}
