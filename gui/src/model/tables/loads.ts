// Editable table definitions for Joint Loads and Frame Loads (STEP 17).
// Positional keys (`${patternId}\0${index}`): two equal rows are two distinct rows.

import { modelUnits } from "../../units/display";
import { dist, pos } from "../geometry";
import { pointOnFrame, stretchOnFrame } from "../ops/loads";
import { t } from "./helpers";
import {
  FORCES,
  type FrameLoad,
  type Id,
  type LoadDir,
  type LoadPattern,
  type Model,
  type NodeLoad,
} from "../types";
import { mergeRowValues, optNum, reqNum, reqText, reqWord } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

export const LOAD_DIRS: readonly LoadDir[] = ["X", "Y", "Z", "1", "2", "3"];
const FRAME_LOAD_TYPES = ["uniform", "trapezoidal", "point"] as const;
type FrameLoadType = (typeof FRAME_LOAD_TYPES)[number];

function parsePosKey(key: string): { pattern: Id; index: number } | null {
  const sep = key.lastIndexOf("\0");
  if (sep < 0) return null;
  const pattern = key.slice(0, sep);
  const index = Number(key.slice(sep + 1));
  if (!Number.isInteger(index) || index < 0) return null;
  return { pattern, index };
}

function rowFromNodeLoad(pattern: Id, idx: number, nl: NodeLoad): TableRow {
  const values: RowValues = { pattern, node: nl.node };
  for (const f of FORCES) values[f] = nl[f] ?? 0;
  return { key: `${pattern}\0${idx}`, values };
}

export const jointLoadsTableDef: TableDef = {
  id: "jointLoads",
  columns: [
    { field: "pattern", label: "col.loadPattern", kind: "names", required: true, choices: (m) => m.load_patterns.map((p) => p.id) },
    { field: "node", label: "col.joint", kind: "names", required: true, choices: (m) => m.nodes.map((n) => n.id) },
    { field: "fx", label: "FX", kind: "number", quantity: "force" },
    { field: "fy", label: "FY", kind: "number", quantity: "force" },
    { field: "fz", label: "FZ", kind: "number", quantity: "force" },
    { field: "mx", label: "MX", kind: "number", quantity: "moment" },
    { field: "my", label: "MY", kind: "number", quantity: "moment" },
    { field: "mz", label: "MZ", kind: "number", quantity: "moment" },
  ],
  rows(model: Model): TableRow[] {
    const out: TableRow[] = [];
    for (const p of model.load_patterns) {
      p.node_loads.forEach((nl, i) => out.push(rowFromNodeLoad(p.id, i, nl)));
    }
    return out;
  },
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const patById = new Map<Id, LoadPattern>(draft.load_patterns.map((p) => [p.id, p]));
    const nodeIds = new Set<Id>(draft.nodes.map((n) => n.id));
    const removedSet = new Set<string>(change.remove);

    const buildLoad = (raw: RowValues, key: string, prevStep?: number): { pattern: Id; load: NodeLoad } | null => {
      const start = errors.length;
      const pattern = reqText(raw.pattern, key, "pattern", errors);
      const node = reqText(raw.node, key, "node", errors);
      const vals = FORCES.map((f) => optNum(raw[f], key, f, errors) ?? 0);
      if (errors.length > start || !pattern || !node) return null;
      if (!patById.has(pattern)) {
        errors.push({ key, field: "pattern", message: t("tbl.err.unknownRef", { id: pattern }) });
        return null;
      }
      if (!nodeIds.has(node)) {
        errors.push({ key, field: "node", message: t("tbl.err.unknownRef", { id: node }) });
        return null;
      }
      const load: NodeLoad = { node };
      if (prevStep !== undefined) load.step = prevStep;
      FORCES.forEach((f, i) => {
        if (vals[i] !== 0) load[f] = vals[i];
      });
      return { pattern, load };
    };

    const deletions: Array<{ pattern: Id; index: number }> = [];
    for (const key of change.remove) {
      const pos = parsePosKey(key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.node_loads.length) {
        errors.push({ key, field: "pattern", message: t("tbl.err.missingRow", { key }) });
      } else {
        deletions.push(pos);
      }
    }

    const updates: Array<{ pos: { pattern: Id; index: number }; next: { pattern: Id; load: NodeLoad } }> = [];
    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const pos = parsePosKey(item.key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.node_loads.length) {
        errors.push({ key: item.key, field: "pattern", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const orig = pat.node_loads[pos.index];
      const merged = mergeRowValues(rowFromNodeLoad(pos.pattern, pos.index, orig).values, item.values);
      const built = buildLoad(merged, item.key, orig.step);
      if (built) updates.push({ pos, next: built });
    }

    const additions: Array<{ pattern: Id; load: NodeLoad }> = [];
    for (let i = 0; i < change.add.length; i++) {
      const built = buildLoad(change.add[i], `add:${i}`);
      if (built) additions.push(built);
    }

    if (errors.length > 0) return;

    // Work on nullable slots per pattern so positional indices never collide or shift mid-apply.
    const slots = new Map<Id, Array<NodeLoad | null>>();
    for (const p of draft.load_patterns) slots.set(p.id, [...p.node_loads]);

    for (const d of deletions) {
      slots.get(d.pattern)![d.index] = null;
    }
    for (const u of updates) {
      if (u.next.pattern === u.pos.pattern) {
        slots.get(u.pos.pattern)![u.pos.index] = u.next.load;
      } else {
        slots.get(u.pos.pattern)![u.pos.index] = null;
        slots.get(u.next.pattern)!.push(u.next.load);
      }
    }
    for (const a of additions) {
      slots.get(a.pattern)!.push(a.load);
    }

    for (const p of draft.load_patterns) {
      p.node_loads = slots.get(p.id)!.filter((x): x is NodeLoad => x !== null);
    }
  },
};

/** `from` and `to` are distances from end i, empty for the frame's own ends; a point load's place is in `from`. */
function rowFromFrameLoad(pattern: Id, idx: number, fl: FrameLoad): TableRow {
  const values: RowValues = {
    pattern,
    frame: fl.frame,
    type: fl.type,
    dir: fl.dir,
    w: fl.type === "uniform" ? fl.w : fl.type === "trapezoidal" ? fl.w1 : undefined,
    w2: fl.type === "trapezoidal" ? fl.w2 : undefined,
    p: fl.type === "point" ? fl.p : undefined,
    from: fl.type === "point" ? fl.at : fl.from,
    to: fl.type === "point" ? undefined : fl.to,
  };
  return { key: `${pattern}\0${idx}`, values };
}

export const frameLoadsTableDef: TableDef = {
  id: "frameLoads",
  columns: [
    { field: "pattern", label: "col.loadPattern", kind: "names", required: true, choices: (m) => m.load_patterns.map((p) => p.id) },
    { field: "frame", label: "col.frame", kind: "names", required: true, choices: (m) => m.frames.map((f) => f.id) },
    { field: "type", label: "col.type", kind: "words", required: true, choices: FRAME_LOAD_TYPES },
    { field: "dir", label: "col.direction", kind: "words", required: true, choices: LOAD_DIRS },
    { field: "w", label: "w / w1", kind: "number", quantity: "forcePerLength" },
    { field: "w2", label: "w2", kind: "number", quantity: "forcePerLength" },
    { field: "p", label: "P", kind: "number", quantity: "force" },
    { field: "from", label: "col.from", kind: "number", quantity: "distance" },
    { field: "to", label: "col.to", kind: "number", quantity: "distance" },
  ],
  rows(model: Model): TableRow[] {
    const out: TableRow[] = [];
    for (const p of model.load_patterns) {
      p.frame_loads.forEach((fl, i) => out.push(rowFromFrameLoad(p.id, i, fl)));
    }
    return out;
  },
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const patById = new Map<Id, LoadPattern>(draft.load_patterns.map((p) => [p.id, p]));
    const frameById = new Map(draft.frames.map((f) => [f.id, f]));
    const nodeById = new Map(draft.nodes.map((n) => [n.id, n]));
    const removedSet = new Set<string>(change.remove);
    const U = modelUnits(draft);

    // `edited`: a row of the model (`load`) and what was changed in it. A load whose place was not edited keeps it as it is.
    const buildLoad = (raw: RowValues, key: string, edited?: { load: FrameLoad; values: RowValues }): { pattern: Id; load: FrameLoad } | null => {
      const start = errors.length;
      const pattern = reqText(raw.pattern, key, "pattern", errors);
      const frame = reqText(raw.frame, key, "frame", errors);
      const type = reqWord(raw.type, FRAME_LOAD_TYPES, key, "type", errors) as FrameLoadType | null;
      const dir = reqWord(raw.dir, LOAD_DIRS, key, "dir", errors) as LoadDir | null;
      if (errors.length > start || !pattern || !frame || !type || !dir) return null;
      if (!patById.has(pattern)) {
        errors.push({ key, field: "pattern", message: t("tbl.err.unknownRef", { id: pattern }) });
        return null;
      }
      const member = frameById.get(frame);
      if (!member) {
        errors.push({ key, field: "frame", message: t("tbl.err.unknownRef", { id: frame }) });
        return null;
      }
      const [a, b] = member.nodes.map((n) => nodeById.get(n));
      const len = a && b ? dist(pos(a), pos(b)) : 0;
      const kept = edited && !["frame", "type", "from", "to"].some((f) => f in edited.values) ? edited.load : null;
      const offFrame = (field: "from" | "to") => errors.push({ key, field, message: t("tbl.err.offFrame", { id: frame, length: U.show(len, "distance"), unit: U.label("distance") }) });

      /** The stretch of a distributed load, or null with its errors. */
      const stretch = (): { from?: number; to?: number } | null => {
        if (kept && kept.type !== "point") return { ...("from" in kept ? { from: kept.from } : {}), ...("to" in kept ? { to: kept.to } : {}) };
        const from = optNum(raw.from, key, "from", errors);
        const to = optNum(raw.to, key, "to", errors);
        if (from === null || to === null) return null;
        const place = stretchOnFrame(from, to, len);
        if (place) return place;
        const off = (["from", "to"] as const).filter((f) => ((v) => v !== undefined && pointOnFrame(v, len) === null)(f === "from" ? from : to));
        if (off.length) off.forEach(offFrame);
        else errors.push({ key, field: to === undefined ? "from" : "to", message: t("tbl.err.fromTo") });
        return null;
      };

      if (type === "uniform") {
        const w = reqNum(raw.w, key, "w", errors);
        const place = stretch();
        if (w === null || !place) return null;
        return { pattern, load: { type: "uniform", frame, dir, w, ...place } };
      }
      if (type === "trapezoidal") {
        const w1 = reqNum(raw.w, key, "w", errors);
        const w2 = reqNum(raw.w2, key, "w2", errors);
        const place = stretch();
        if (w1 === null || w2 === null || !place) return null;
        return { pattern, load: { type: "trapezoidal", frame, dir, w1, w2, ...place } };
      }
      const p = reqNum(raw.p, key, "p", errors);
      if (kept?.type === "point") return p === null ? null : { pattern, load: { type: "point", frame, dir, p, at: kept.at } };
      const typed = optNum(raw.from, key, "from", errors);
      if (typed === undefined) errors.push({ key, field: "from", message: t("tbl.err.pointPlace") });
      const at = typed === undefined || typed === null ? null : pointOnFrame(typed, len);
      if (typeof typed === "number" && at === null) offFrame("from");
      if (p === null || at === null) return null;
      return { pattern, load: { type: "point", frame, dir, p, at } };
    };

    const deletions: Array<{ pattern: Id; index: number }> = [];
    for (const key of change.remove) {
      const pos = parsePosKey(key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.frame_loads.length) {
        errors.push({ key, field: "pattern", message: t("tbl.err.missingRow", { key }) });
      } else {
        deletions.push(pos);
      }
    }

    const updates: Array<{ pos: { pattern: Id; index: number }; next: { pattern: Id; load: FrameLoad } }> = [];
    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const pos = parsePosKey(item.key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.frame_loads.length) {
        errors.push({ key: item.key, field: "pattern", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const orig = pat.frame_loads[pos.index];
      const merged = mergeRowValues(rowFromFrameLoad(pos.pattern, pos.index, orig).values, item.values);
      const built = buildLoad(merged, item.key, { load: orig, values: item.values });
      if (built) updates.push({ pos, next: built });
    }

    const additions: Array<{ pattern: Id; load: FrameLoad }> = [];
    for (let i = 0; i < change.add.length; i++) {
      const built = buildLoad(change.add[i], `add:${i}`);
      if (built) additions.push(built);
    }

    if (errors.length > 0) return;

    const slots = new Map<Id, Array<FrameLoad | null>>();
    for (const p of draft.load_patterns) slots.set(p.id, [...p.frame_loads]);

    for (const d of deletions) slots.get(d.pattern)![d.index] = null;
    for (const u of updates) {
      if (u.next.pattern === u.pos.pattern) {
        slots.get(u.pos.pattern)![u.pos.index] = u.next.load;
      } else {
        slots.get(u.pos.pattern)![u.pos.index] = null;
        slots.get(u.next.pattern)!.push(u.next.load);
      }
    }
    for (const a of additions) slots.get(a.pattern)!.push(a.load);

    for (const p of draft.load_patterns) {
      p.frame_loads = slots.get(p.id)!.filter((x): x is FrameLoad => x !== null);
    }
  },
};
